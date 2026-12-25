//! The same thread for the mail of Outlook.com and Microsoft 365, over Microsoft Graph. Nobody has to turn anything on for that: whoever signs in and
//! accepts is in. Folders are labels here as they are over IMAP, so the books and all plans are the same, and only the talk with the service is another one.
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use super::{Clerk, FLAGS, Result, Trouble, clock, no, unreadable, yes};
use crate::imap::books::{self, Folder, Head, Known, Place, Role, SEEN, STAR, Sending};
use crate::imap::talk::{coded, plain};
use crate::imap::{Secret, crlf};
use crate::mime::{self, Part, header};
use crate::query::Query;
use crate::sync::{Method, Reply};
use crate::worker::Request;
use crate::{index, people, when, words};

use base64::prelude::*;
use serde::Deserialize;
use serde_json::{Value as Json, json};

/// Sends a request over the connection of the whole app.
pub type Ask = Box<dyn Fn(Request, super::Done) + Send>;

/// So many requests are under way for one mailbox. Microsoft turns the fifth one away.
const AT_ONCE: usize = 4;
/// So many questions go into one request.
const TOGETHER: usize = 20;
/// So many mails are in one page of a listing. Each one comes with its headers.
const PAGE: usize = 100;
/// The newest mails of the Inbox, which are looked at while the rest is still being listed.
const NEWEST: usize = 25;
/// With more than so many bytes of files, the text of a mail comes before them.
const LARGE: usize = 1 << 20;
/// A mail with larger files goes up in pieces. One request may have 4 MB, and a mail grows by a third on the way.
const WHOLE: usize = 2_900_000;
/// A file goes up in pieces from this size on, and only from there.
const SMALL: usize = 3_000_000;
/// A piece of a file on its way up. It has to be a multiple of 320 KB.
const PIECE: usize = 10 * (320 << 10);
/// Between the names of a folder and one in it. Hardly anybody has it in a name.
const BETWEEN: &str = "\\";
const ROW: &str = "id,conversationId,internetMessageId,receivedDateTime,sentDateTime,isRead,isDraft,flag,hasAttachments,parentFolderId,from,toRecipients,ccRecipients,bccRecipients,replyTo,subject,bodyPreview,internetMessageHeaders";
const FILES: &str = "$select=id,name,contentType,size,isInline,microsoft.graph.fileAttachment/contentId&$top=250";
const FOLDER: &str = "$select=id,displayName,childFolderCount,totalItemCount,unreadItemCount&$top=250";
/// The folders that every mailbox has, and what they are for. The last ones hold no mail of the person.
const KNOWN: [(&str, &str); 8] = [
    ("inbox", "\\inbox"), ("sentitems", "\\sent"), ("drafts", "\\drafts"), ("deleteditems", "\\trash"), ("junkemail", "\\junk"), ("archive", "\\archive"), ("outbox", ""), ("conversationhistory", ""),
];

pub(super) struct Line {
    ask: Ask,
    /// What the folders that every mailbox has are for, by their names at the service.
    known: HashMap<String, &'static str>,
    /// How many mails lie in each folder, and how many of them are unread.
    counts: HashMap<i64, (u32, u32)>,
    /// Until when the service wants to be left alone, and how often in a row it said so.
    quiet: Option<Instant>,
    tired: u32,
    /// The text of the drafts that were put there since the start, as a number.
    kept: HashMap<u32, u64>,
    /// What came to the Inbox while its listing was still on its way.
    early: BTreeSet<u32>,
    /// To which conversation the window counts the draft of this question.
    pub(super) hint: Option<u64>,
    /// Folders that hold another number of mails at the service than here, with both numbers, and when all of a folder was last read because of that.
    odd: HashMap<i64, [(u32, u32); 2]>,
    healed: HashMap<i64, Instant>,
}

impl Line {
    pub fn new(ask: Ask) -> Self {
        Self { ask, known: HashMap::new(), counts: HashMap::new(), quiet: None, tired: 0, kept: HashMap::new(), early: BTreeSet::new(), hint: None, odd: HashMap::new(), healed: HashMap::new() }
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Person {
    #[serde(rename = "emailAddress")]
    who: Who,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Who {
    name: Option<String>,
    address: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Flag {
    #[serde(rename = "flagStatus")]
    status: String,
}

#[derive(Deserialize)]
struct Named {
    name: String,
    value: String,
}

/// The service writes `null` for a list with nothing in it.
fn or_none<'a, D: serde::Deserializer<'a>, T: Deserialize<'a>>(from: D) -> std::result::Result<Vec<T>, D::Error> {
    Option::<Vec<T>>::deserialize(from).map(Option::unwrap_or_default)
}

/// A mail as the service tells of it. A change may name only what is new.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Mail {
    id: String,
    #[serde(rename = "@removed")]
    removed: Option<Json>,
    conversation_id: Option<String>,
    internet_message_id: Option<String>,
    received_date_time: Option<String>,
    sent_date_time: Option<String>,
    is_read: Option<bool>,
    flag: Option<Flag>,
    has_attachments: Option<bool>,
    parent_folder_id: Option<String>,
    from: Option<Person>,
    #[serde(deserialize_with = "or_none")]
    to_recipients: Vec<Person>,
    #[serde(deserialize_with = "or_none")]
    cc_recipients: Vec<Person>,
    #[serde(deserialize_with = "or_none")]
    bcc_recipients: Vec<Person>,
    #[serde(deserialize_with = "or_none")]
    reply_to: Vec<Person>,
    subject: Option<String>,
    body_preview: Option<String>,
    #[serde(deserialize_with = "or_none")]
    internet_message_headers: Vec<Named>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Shelf {
    id: String,
    display_name: String,
    child_folder_count: u32,
    total_item_count: u32,
    unread_item_count: u32,
    #[serde(rename = "@odata.type")]
    kind: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Attached {
    id: String,
    name: Option<String>,
    content_type: Option<String>,
    size: usize,
    is_inline: bool,
    content_id: Option<String>,
    #[serde(rename = "@odata.type")]
    kind: String,
}

#[derive(Deserialize)]
struct Page<T> {
    value: Vec<T>,
    #[serde(rename = "@odata.nextLink")]
    next: Option<String>,
    #[serde(rename = "@odata.deltaLink")]
    delta: Option<String>,
}

/// One question among several.
struct Asked {
    method: Method,
    path: String,
    body: Option<Json>,
}

impl Asked {
    fn get(path: String) -> Self {
        Self { method: Method::Get, path, body: None }
    }
}

fn read<T: for<'a> Deserialize<'a>>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body).map_err(|_| Trouble::Away("Outlook gave an answer that cannot be read.".into()))
}

/// A text as a part of an address.
fn escaped(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, byte| {
        if byte.is_ascii_alphanumeric() || b"-_.~=".contains(&byte) { out.push(char::from(byte)) } else { out.push_str(&format!("%{byte:02X}")) }
        out
    })
}

/// `2026-12-25T06:12:00Z` in milliseconds since 1970.
fn time(text: &str) -> Option<i64> {
    let (day, clock) = text.split_once('T')?;
    let mut day = day.split('-');
    let (year, month, day) = (day.next()?, day.next()?.parse::<usize>().ok()?, day.next()?);
    let month = MONTHS.get(month.checked_sub(1)?)?;
    books::date(&format!("{day} {month} {year} {} +0000", clock.trim_end_matches('Z').split('.').next()?))
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// The time of a search, as the service wants it: a day.
fn day(time: u32) -> String {
    let (day, month, year, _) = super::day(i64::from(time) + i64::from(when::offset(time)));
    format!("{year}-{:02}-{day:02}", MONTHS.iter().position(|name| *name == month).map_or(1, |n| n + 1))
}

fn written(people: &[Person]) -> String {
    let each = people.iter().filter_map(|person| {
        let address = person.who.address.as_deref().unwrap_or_default().trim();
        let name = person.who.name.as_deref().unwrap_or_default().trim().replace(['\r', '\n'], " ");
        if address.is_empty() && name.is_empty() {
            return None;
        }
        if name.is_empty() || name.eq_ignore_ascii_case(address) {
            return Some(address.to_string());
        }
        let is_plain = name.chars().all(|letter| letter.is_alphanumeric() || " -'".contains(letter));
        Some(format!("{} <{address}>", if is_plain { name } else { format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\"")) }))
    });
    each.collect::<Vec<_>>().join(", ")
}

impl Mail {
    fn flags(&self, before: u8) -> u8 {
        let bit = |on: Option<bool>, bit: u8| match on { Some(true) => bit, Some(false) => 0, None => before & bit };
        bit(self.is_read, SEEN) | bit(self.flag.as_ref().map(|flag| flag.status == "flagged"), STAR)
    }

    /// Whether it tells everything about the mail and not only what is new.
    fn is_whole(&self) -> bool {
        self.received_date_time.is_some() && self.is_read.is_some()
    }

    fn sender(&self) -> String {
        self.from.as_ref().and_then(|from| from.who.address.clone()).unwrap_or_default().to_lowercase()
    }

    fn conversation(&self) -> Option<u64> {
        self.conversation_id.as_deref().filter(|id| !id.is_empty()).map(|id| books::number(&["conversation", id]))
    }

    /// The number of a mail, the same for each copy of it, and for a draft the same as for the mail that it becomes.
    fn identity(&self, marker: &str) -> u64 {
        let marker = if marker.is_empty() { &self.id } else { marker };
        books::number(&["graph", marker.trim().trim_matches(['<', '>']), &self.sender(), self.subject.as_deref().unwrap_or_default().trim()])
    }

    /// What a list shows of it.
    fn headers(&self) -> Vec<(String, String)> {
        let mut all: Vec<(String, String)> = vec![];
        let mut put = |name: &str, value: String| if !value.is_empty() { all.push((name.into(), value)) };
        put("From", self.from.as_ref().map_or(String::new(), |from| written(std::slice::from_ref(from))));
        put("To", written(&self.to_recipients));
        put("Cc", written(&self.cc_recipients));
        put("Bcc", written(&self.bcc_recipients));
        put("Reply-To", written(&self.reply_to));
        put("Subject", self.subject.clone().unwrap_or_default());
        put("Message-ID", self.internet_message_id.clone().unwrap_or_default());
        for line in &self.internet_message_headers {
            let is_wanted = ["Date", "List-Id", "List-Unsubscribe", "List-Unsubscribe-Post", "Authentication-Results", "Received", "In-Reply-To", "References"].iter().any(|name| line.name.eq_ignore_ascii_case(name));
            // The newest line of a kind stands first.
            if is_wanted && !all.iter().any(|(name, _)| name.eq_ignore_ascii_case(&line.name)) {
                all.push((line.name.clone(), line.value.split_whitespace().collect::<Vec<_>>().join(" ")));
            }
        }
        all
    }
}

impl Attached {
    fn part(&self) -> Part {
        let is_mail = self.kind.ends_with("itemAttachment");
        let kind = self.content_type.clone().filter(|kind| kind.contains('/')).unwrap_or_else(|| if is_mail { "message/rfc822" } else { "application/octet-stream" }.into()).to_lowercase();
        let mut name = self.name.clone().unwrap_or_default().replace(['"', '\r', '\n'], " ");
        if is_mail && !name.to_lowercase().ends_with(".eml") {
            name.push_str(".eml");
        }
        let mut headers = vec![("Content-Type".into(), format!("{kind}; name=\"{name}\"")), ("Content-Disposition".into(), format!("{}; filename=\"{name}\"", if self.is_inline { "inline" } else { "attachment" }))];
        headers.extend(self.content_id.as_ref().filter(|id| !id.is_empty()).map(|id| ("Content-ID".into(), format!("<{}>", id.trim_matches(['<', '>'])))));
        Part { kind, headers, at: self.id.clone(), body: None, size: self.size, parts: vec![] }
    }
}

/// A mail of this text and these files.
fn made(headers: Vec<(String, String)>, kind: &str, text: &str, files: &[Attached]) -> Part {
    let text = Part { kind: kind.into(), headers: vec![("Content-Type".into(), format!("{kind}; charset=utf-8"))], at: "text".into(), body: Some(text.into()), size: text.len(), parts: vec![] };
    if files.is_empty() {
        return Part { headers, ..text };
    }
    Part { kind: "multipart/mixed".into(), headers, at: String::new(), body: None, size: 0, parts: std::iter::once(text).chain(files.iter().map(Attached::part)).collect() }
}

impl Clerk {
    pub(super) fn is_graph(&self) -> bool {
        !self.service.graph.is_empty()
    }

    // Asking.

    fn request(&self, method: Method, path: &str, kind: &'static str, body: Option<Vec<u8>>) -> Request {
        let url = if path.starts_with("https://") || path.starts_with("http://") { path.into() } else { format!("{}{path}", self.service.graph) };
        let token = match &self.secret { Secret::Word(word) | Secret::Token(word) => word.clone() };
        // A mail keeps its name wherever it is moved to.
        Request { method, url, token, kind, body, more: vec![("Prefer", format!("IdType=\"ImmutableId\", odata.maxpagesize={PAGE}"))] }
    }

    /// Sends these at the same time, and gives the answers in the same order.
    fn send_all(&mut self, all: Vec<Request>) -> Result<Vec<Reply>> {
        if self.line.quiet.is_some_and(|until| clock() < until) {
            return Err(Trouble::Away("Outlook asks for a pause.".into()));
        }
        let mut replies = vec![];
        let mut all = all.into_iter().peekable();
        while all.peek().is_some() {
            let (send, got) = channel();
            let mut some = vec![];
            for (n, request) in all.by_ref().take(AT_ONCE).enumerate() {
                let send = send.clone();
                (self.line.ask)(request, Box::new(move |reply| drop(send.send((n, reply)))));
                some.push(Reply::Lost);
            }
            drop(send);
            loop {
                match got.recv_timeout(Duration::from_millis(50)) {
                    Ok((n, reply)) => some[n] = reply,
                    Err(RecvTimeoutError::Disconnected) => break,
                    // Whoever ends this waits for it, and then nobody carries requests out any more.
                    Err(RecvTimeoutError::Timeout) if self.desk.with(|queue| queue.closed) => return Err(Trouble::Lost("the app goes".into())),
                    Err(RecvTimeoutError::Timeout) => {}
                }
            }
            replies.append(&mut some);
        }
        Ok(replies)
    }

    /// The service has had enough for now.
    fn pause(&mut self, seconds: Option<u64>) {
        self.line.tired += 1;
        let seconds = seconds.unwrap_or(5 << self.line.tired.min(5)).clamp(1, 300);
        self.line.quiet = Some(clock() + Duration::from_secs(seconds));
    }

    /// The body of a good answer.
    fn good(&mut self, reply: Reply, method: Method) -> Result<Vec<u8>> {
        match reply {
            Reply::Answer(200..=299, body) => {
                self.line.tired = 0;
                Ok(body)
            }
            Reply::Answer(code, body) => Err(self.refusal(code, &serde_json::from_slice(&body).unwrap_or_default(), method)),
            Reply::Unsent => Err(Trouble::Away(String::new())),
            Reply::Lost => Err(Trouble::Lost(String::new())),
        }
    }

    fn refusal(&mut self, code: u16, body: &Json, method: Method) -> Trouble {
        let why = body["error"]["message"].as_str().unwrap_or_default().trim();
        let why = if why.is_empty() { format!("Outlook gave the answer {code}.") } else { why.to_string() };
        match code {
            401 => Trouble::Refused(why),
            429 | 503 => {
                self.pause(None);
                Trouble::Away(why)
            }
            // It may have been done.
            500.. if method != Method::Get => Trouble::Lost(why),
            500.. => Trouble::Away(why),
            _ => Trouble::No(why),
        }
    }

    fn ask(&mut self, method: Method, path: &str, body: Option<&Json>) -> Result<Vec<u8>> {
        let request = self.request(method, path, if body.is_some() { "application/json" } else { "" }, body.map(|body| body.to_string().into_bytes()).or_else(|| (method == Method::Post).then(Vec::new)));
        let reply = self.send_all(vec![request])?.pop().unwrap_or(Reply::Lost);
        self.good(reply, method)
    }

    /// Asks many things in few requests. Each one has an answer of its own, with its code.
    fn ask_together(&mut self, all: &[Asked]) -> Result<Vec<(u16, Json)>> {
        let mut answers = vec![(0, Json::Null); all.len()];
        let mut left: Vec<usize> = (0..all.len()).collect();
        for turn in 0..4 {
            let (mut again, mut wait) = (vec![], 0);
            for some in left.chunks(TOGETHER) {
                let each = some.iter().map(|n| {
                    let mut one = json!({ "id": n.to_string(), "method": match all[*n].method { Method::Get => "GET", Method::Post => "POST", Method::Put => "PUT", Method::Patch => "PATCH", Method::Delete => "DELETE" }, "url": all[*n].path });
                    one["headers"] = json!({ "Prefer": "IdType=\"ImmutableId\"" });
                    if let Some(body) = &all[*n].body {
                        one["headers"]["Content-Type"] = "application/json".into();
                        one["body"] = body.clone();
                    }
                    one
                });
                #[derive(Deserialize)]
                struct Answers {
                    responses: Vec<Answer>,
                }
                #[derive(Deserialize)]
                struct Answer {
                    id: String,
                    status: u16,
                    #[serde(default)]
                    headers: HashMap<String, String>,
                    #[serde(default)]
                    body: Json,
                }
                let body = json!({ "requests": each.collect::<Vec<_>>() });
                let body = self.ask(Method::Post, "/$batch", Some(&body))?;
                for answer in read::<Answers>(&body)?.responses {
                    let Some(n) = answer.id.parse::<usize>().ok().filter(|n| *n < all.len()) else { continue };
                    if answer.status == 429 {
                        let seconds = answer.headers.iter().find(|(name, _)| name.eq_ignore_ascii_case("Retry-After")).and_then(|(_, value)| value.parse().ok());
                        wait = wait.max(seconds.unwrap_or(1));
                        again.push(n);
                    }
                    answers[n] = (answer.status, answer.body);
                }
            }
            left = again;
            if left.is_empty() {
                break;
            }
            // It was not done, so it can be asked once more.
            if turn == 3 || wait > 10 {
                self.pause(Some(wait));
                break;
            }
            let until = Instant::now() + Duration::from_secs(wait);
            while Instant::now() < until && !self.desk.with(|queue| queue.closed) {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        if let Some((_, body)) = answers.iter().find(|(code, _)| *code == 401) {
            return Err(self.refusal(401, &body.clone(), Method::Get));
        }
        Ok(answers)
    }

    /// All pages of a list.
    fn pages<T: for<'a> Deserialize<'a>>(&mut self, path: String) -> Result<Vec<T>> {
        let (mut all, mut next) = (vec![], Some(path));
        while let Some(path) = next {
            let body = self.ask(Method::Get, &path, None)?;
            let page: Page<T> = read(&body)?;
            all.extend(page.value);
            next = page.next.map(|link| self.own(link)).transpose()?;
        }
        Ok(all)
    }

    /// An address that the service gave to go on with. The key of the account goes to nobody else.
    fn own(&self, link: String) -> Result<String> {
        let home = |url: &str| url.split('/').take(3).map(str::to_ascii_lowercase).collect::<Vec<_>>().join("/");
        if home(&link) == home(&self.service.graph) { Ok(link) } else { Err(Trouble::No("Outlook gave an address that is not its own.".into())) }
    }

    // Folders.

    fn folder_id(&self, folder: i64) -> Result<String> {
        self.books.link(folder)?.map(|(id, _)| id).ok_or_else(|| Trouble::No("There is no such folder any more.".into()))
    }

    /// Reads which folders there are, and how many mails lie in them.
    pub(super) fn graph_list(&mut self) -> Result<()> {
        if self.line.known.is_empty() {
            let asked: Vec<Asked> = KNOWN.iter().map(|(name, _)| Asked::get(format!("/me/mailFolders/{name}?$select=id"))).collect();
            let answers = self.ask_together(&asked)?;
            if let Some((code, body)) = answers.first().filter(|(code, _)| *code != 200) {
                return Err(self.refusal(*code, body, Method::Get));
            }
            for ((code, body), (_, what)) in answers.iter().zip(KNOWN) {
                match (code, body["id"].as_str()) {
                    (200, Some(id)) => _ = self.line.known.insert(id.into(), what),
                    // Not every mailbox has all of them. Only a clear no says so.
                    (404, _) => {}
                    _ => {
                        self.line.known.clear();
                        return Err(Trouble::Away("Outlook did not name its folders.".into()));
                    }
                }
            }
        }
        // Each folder with its path. A folder in another one comes after it.
        let mut all: Vec<(String, Shelf)> = vec![];
        let mut open: Vec<(String, String)> = vec![(String::new(), "/me/mailFolders".into())];
        while !open.is_empty() {
            let mut inside = vec![];
            for (under, path) in std::mem::take(&mut open) {
                for one in self.pages::<Shelf>(format!("{path}?{FOLDER}"))? {
                    let what = self.line.known.get(&one.id).copied();
                    // A search that looks like a folder has the mail of others in it.
                    if what == Some("") || one.kind.ends_with("mailSearchFolder") {
                        continue;
                    }
                    let name = coded(one.display_name.trim()).replace(BETWEEN, "-");
                    let name = if under.is_empty() { name } else { format!("{under}{BETWEEN}{name}") };
                    if one.child_folder_count > 0 {
                        inside.push((name.clone(), format!("/me/mailFolders/{}/childFolders", escaped(&one.id))));
                    }
                    all.push((if what == Some("\\inbox") { "INBOX".into() } else { name }, one));
                }
            }
            open = inside;
        }
        let mut taken = HashSet::new();
        all.retain(|(name, _)| taken.insert(name.clone()));
        // Who has another name now is still the same.
        for (name, one) in &all {
            if let Some(folder) = self.books.linked(&one.id)?.and_then(|id| self.books.folder(id)).filter(|folder| folder.name != *name) {
                self.books.rename(folder.id, name)?;
            }
        }
        let listed: Vec<(Vec<String>, String, String)> = all.iter().map(|(name, one)| (self.line.known.get(&one.id).map(|what| (*what).to_string()).into_iter().collect(), BETWEEN.into(), name.clone())).collect();
        self.books.list_folders(&listed)?;
        self.books.drop_links()?;
        self.line.counts.clear();
        for (name, one) in &all {
            let Some(mut folder) = self.books.folders().iter().find(|folder| folder.name == *name).cloned() else { continue };
            match self.books.link(folder.id)? {
                Some((id, _)) if id == one.id => {}
                old => {
                    if old.is_some() {
                        // Another folder with the name of one that is gone.
                        self.books.forget(folder.id)?;
                        (folder.next, folder.low) = (0, 0);
                        self.books.looked(&folder)?;
                    }
                    self.books.set_link(folder.id, &one.id, "")?;
                }
            }
            self.line.counts.insert(folder.id, (one.total_item_count, one.unread_item_count));
        }
        Ok(())
    }

    /// Brings the books up to date. The Inbox is asked each time, and the others when their counts say that something happened there.
    pub(super) fn graph_look(&mut self, everywhere: bool) -> Result<()> {
        let everywhere = everywhere || self.stale || self.books.folders().is_empty();
        self.booked(false, |this| {
            if !everywhere && let Some(inbox) = this.books.with_role(Role::Inbox).map(|folder| folder.id) {
                this.graph_look_into(inbox)?;
                if !this.books.is_missing_one()? {
                    return Ok(());
                }
            }
            this.graph_list()?;
            let is_listed = this.is_listed()?;
            for mut folder in this.books.folders().to_vec() {
                if folder.next == 0 && !is_listed {
                    (folder.next, folder.low) = (1, 2);
                    this.books.looked(&folder)?;
                }
                let is_late = this.flagged.get(&folder.id).is_none_or(|at| clock() > *at + FLAGS);
                let count = this.line.counts.get(&folder.id).copied();
                if folder.role == Role::Inbox || is_late || folder.next == 0 || count.is_some() && count != Some(this.books.count(folder.id)?) {
                    this.graph_look_into(folder.id)?;
                    this.heal(&folder, count)?;
                }
            }
            this.round = Some(clock());
            Ok(())
        }).inspect_err(|_| {
            // What was read is not kept, so all of it is read once more.
            self.flagged.clear();
        })?;
        (self.stale, self.stirred) = (false, false);
        Ok(())
    }

    /// The changes should lead to what the service counts in a folder. The count was taken a moment before, so only one that stays another twice in a row says
    /// that a change was never told. Then all of the folder is read once more, and not more often than once a day.
    fn heal(&mut self, folder: &Folder, count: Option<(u32, u32)>) -> Result<()> {
        let ours = self.books.count(folder.id)?;
        let Some(theirs) = count.filter(|theirs| *theirs != ours) else {
            self.line.odd.remove(&folder.id);
            return Ok(());
        };
        let is_again = self.line.odd.insert(folder.id, [theirs, ours]) == Some([theirs, ours]);
        if is_again && self.is_listed()? && self.line.healed.get(&folder.id).is_none_or(|at| clock() > *at + Duration::from_secs(86_400)) && let Some((name, _)) = self.books.link(folder.id)? {
            self.line.healed.insert(folder.id, clock());
            self.books.set_link(folder.id, &name, "")?;
            self.graph_look_into(folder.id)?;
        }
        Ok(())
    }

    fn first_page(id: &str) -> String {
        format!("/me/mailFolders/{}/messages/delta?$select={ROW}&$orderby=receivedDateTime%20desc", escaped(id))
    }

    pub(super) fn graph_look_into(&mut self, id: i64) -> Result<()> {
        let Some(folder) = self.books.folder(id).cloned() else { return Ok(()) };
        let Some((name, link)) = self.books.link(id)? else { return Ok(()) };
        if folder.low != 1 && !self.is_listed()? {
            // The listing comes to all of it. Until then only the newest mails are news.
            if folder.role == Role::Inbox {
                let body = self.ask(Method::Get, &format!("/me/mailFolders/{}/messages?$select={ROW}&$orderby=receivedDateTime%20desc&$top={NEWEST}", escaped(&name)), None)?;
                let mut newest = HashSet::new();
                self.take(&folder, read::<Page<Json>>(&body)?.value, Some(&mut newest))?;
                self.line.early.extend(newest);
            }
            return Ok(());
        }
        // Without a place to go on from, all of the folder is read, and what is in no page is gone.
        let mut seen = link.is_empty().then(HashSet::new);
        let mut next = if link.is_empty() { Self::first_page(&name) } else { link };
        loop {
            let page = match self.ask(Method::Get, &next, None) {
                Ok(body) => read::<Page<Json>>(&body)?,
                // The service forgets a place after some time.
                Err(Trouble::No(_)) if seen.is_none() => {
                    (seen, next) = (Some(HashSet::new()), Self::first_page(&name));
                    continue;
                }
                Err(trouble) => return Err(trouble),
            };
            self.take(&folder, page.value, seen.as_mut())?;
            match (page.next, page.delta) {
                (Some(link), _) => next = self.own(link)?,
                (None, Some(link)) => {
                    let link = self.own(link)?;
                    self.books.set_link(id, &name, &link)?;
                    break;
                }
                (None, None) => return Err(Trouble::Away("Outlook gave a list without an end.".into())),
            }
        }
        if let Some(seen) = seen {
            for uid in self.books.uids(id)?.into_iter().filter(|uid| !seen.contains(uid)) {
                self.books.remove(id, uid)?;
            }
        }
        self.flagged.insert(id, clock());
        Ok(self.books.looked(&Folder { next: 1, low: 1, ..folder })?)
    }

    /// Writes down what a page says about the mails of a folder.
    fn take(&mut self, folder: &Folder, page: Vec<Json>, mut seen: Option<&mut HashSet<u32>>) -> Result<()> {
        let mut heads = vec![];
        for one in page {
            let mail = Mail::deserialize(&one).unwrap_or_default();
            if mail.id.is_empty() {
                continue;
            }
            let uid = self.books.uid(&mail.id)?;
            if mail.removed.is_some() {
                self.books.remove(folder.id, uid)?;
                if let Some(seen) = &mut seen {
                    seen.remove(&uid);
                }
                continue;
            }
            if let Some(seen) = &mut seen {
                seen.insert(uid);
            }
            let known = self.place(folder.id, uid)?;
            if let Some(place) = known {
                self.books.flag(folder.id, uid, mail.flags(place.flags))?;
                continue;
            }
            if !mail.is_whole() {
                // Something happened to a mail that came here without a word.
                let answer = self.ask_together(&[Asked::get(format!("/me/messages/{}?$select={ROW}", escaped(&mail.id)))])?.pop();
                if let Some((200, body)) = answer {
                    let mail = Mail::deserialize(&body).unwrap_or_default();
                    heads.extend(self.head(uid, &mail, &body)?.filter(|_| mail.is_whole()));
                }
                continue;
            }
            heads.extend(self.head(uid, &mail, &one)?);
        }
        Ok(self.books.put(folder, &heads)?)
    }

    fn place(&self, folder: i64, uid: u32) -> Result<Option<Place>> {
        Ok(match self.books.at(folder, uid)? {
            Some(known) => self.books.places(known.n)?.into_iter().find(|place| (place.folder, place.uid) == (folder, uid)),
            None => None,
        })
    }

    /// What the books keep of a mail. Its row stays until the list asks for it.
    fn head(&mut self, uid: u32, mail: &Mail, whole: &Json) -> Result<Option<Head>> {
        let mut own = self.books.own(uid)?;
        // One of ours, although nobody heard how it is called.
        if own.is_none() && let Some(marker) = mail.internet_message_id.as_deref().map(|marker| marker.trim().trim_matches(['<', '>'])) && let Some(thread) = self.books.meant(marker)? {
            self.books.set_own(uid, marker, thread)?;
            own = Some((marker.into(), thread));
        }
        let marker = own.as_ref().map_or_else(|| mail.internet_message_id.clone().unwrap_or_default(), |(marker, _)| marker.clone());
        let (sent, came) = (mail.sent_date_time.as_deref().and_then(time).unwrap_or(0), mail.received_date_time.as_deref().and_then(time).unwrap_or(0));
        let came = if came == 0 || sent > 0 && came - sent > 7 * 86_400_000 { sent } else { came };
        let is_own = own.is_some();
        let own_thread = own.map(|(_, thread)| thread).filter(|thread| *thread != 0);
        let conversation = mail.conversation().map(|theirs| -> Result<u64> {
            if let Some(ours) = own_thread {
                self.books.join_talk(theirs, ours)?;
            }
            Ok(self.books.talk(theirs)?)
        }).transpose()?;
        let mut row = whole.clone();
        if let Some(row) = row.as_object_mut() {
            row.insert("internetMessageHeaders".into(), mail.headers().into_iter().filter(|(name, _)| mail.internet_message_headers.iter().any(|line| line.name.eq_ignore_ascii_case(name))).map(|(name, value)| json!({ "name": name, "value": value })).collect());
        }
        self.books.set_row(uid, &row.to_string())?;
        // A mail of ours may have got another marker on its way out, and a copy of it only knows that one.
        let id = mail.identity(&marker);
        if is_own && let Some(theirs) = mail.internet_message_id.as_deref().filter(|theirs| theirs.trim_matches(['<', '>']) != marker.trim_matches(['<', '>'])) {
            self.books.join_talk(mail.identity(theirs), id)?;
        }
        let id = self.books.talk(id)?;
        Ok(Some(Head {
            uid,
            flags: mail.flags(0),
            // How large its files are is asked when somebody wants the mail.
            size: usize::from(mail.has_attachments != Some(true)),
            came,
            headers: vec![("Message-ID".into(), marker.clone())],
            id: Some(id),
            thread: own_thread.or(conversation),
        }))
    }

    /// Lists some more mails for the first time. False when all are listed.
    pub(super) fn graph_list_more(&mut self) -> Result<bool> {
        let order = |role: Role| match role { Role::Inbox => 0, Role::Sent => 1, Role::Trash | Role::Spam => 3, _ => 2 };
        let Some(folder) = self.books.folders().iter().filter(|folder| folder.low != 1).min_by_key(|folder| (order(folder.role), folder.id)).cloned() else { return Ok(false) };
        let Some((name, link)) = self.books.link(folder.id)? else { return Ok(false) };
        let path = if link.is_empty() { Self::first_page(&name) } else { link.clone() };
        let page = match self.ask(Method::Get, &path, None) {
            Ok(body) => read::<Page<Json>>(&body)?,
            Err(Trouble::No(why)) => {
                if path == Self::first_page(&name) {
                    return Err(Trouble::No(why));
                }
                self.books.set_link(folder.id, &name, "")?;
                return Ok(true);
            }
            Err(trouble) => return Err(trouble),
        };
        if link.is_empty() {
            // What was known of it may have left since, and no page of a listing that begins now would say so.
            self.books.forget(folder.id)?;
        }
        self.take(&folder, page.value, None)?;
        let is_last = page.next.is_none();
        let link = page.next.or(page.delta).map(|link| self.own(link)).transpose()?.unwrap_or_default();
        self.books.set_link(folder.id, &name, &link)?;
        self.books.looked(&Folder { next: 1, low: if is_last { 1 } else { 2 }, ..folder })?;
        if is_last {
            self.flagged.insert(folder.id, clock());
            if folder.role == Role::Inbox {
                // What came and went while the listing was on its way is not sure to be in any page.
                let mut places = vec![];
                for uid in std::mem::take(&mut self.line.early) {
                    places.extend(self.place(folder.id, uid)?);
                }
                self.graph_verify(&places)?;
            }
        }
        Ok(true)
    }

    // Reading.

    /// Where these mails are, by what the service calls them. The ones that are nowhere have their answer.
    fn named(&self, ids: &[u64], fetched: &mut BTreeMap<u64, Reply>) -> Result<Vec<(Known, Place, String)>> {
        let mut all = vec![];
        for id in ids {
            let mut found = None;
            if let Some(known) = self.books.mail(*id)? && let Some(place) = self.where_is(&known)? && let Some(name) = self.books.name(place.uid)? {
                found = Some((known, place, name));
            }
            match found {
                Some(found) => all.push(found),
                None => _ = fetched.insert(*id, no(404, "Not found")),
            }
        }
        Ok(all)
    }

    /// Which files these mails have.
    fn files(&mut self, names: &[&str]) -> Result<Vec<Option<Vec<Attached>>>> {
        let asked: Vec<Asked> = names.iter().map(|name| Asked::get(format!("/me/messages/{}/attachments?{FILES}", escaped(name)))).collect();
        self.ask_together(&asked)?.into_iter().map(|(code, body)| match code {
            200 => Page::<Attached>::deserialize(body).map(|page| Some(page.value)).map_err(|error| Trouble::Away(format!("Outlook gave a list that cannot be read: {error}"))),
            404 | 410 => Ok(None),
            // To say that a mail has no files because nobody answered would be wrong for good.
            _ => Err(self.refusal(code, &body, Method::Get)),
        }).collect()
    }

    /// Fetches some of these mails, a few at the same time.
    pub(super) fn graph_fetch(&mut self, ids: &[u64], fetched: &mut BTreeMap<u64, Reply>) -> Result<()> {
        self.fresh()?;
        let mut some = self.named(ids, fetched)?;
        some.truncate(AT_ONCE);
        let unknown: Vec<usize> = (0..some.len()).filter(|n| some[*n].1.size == 0).collect();
        if !unknown.is_empty() {
            let names: Vec<&str> = unknown.iter().map(|n| &*some[*n].2).collect();
            let sizes: Vec<usize> = self.files(&names)?.into_iter().map(|files| files.map_or(1, |files| files.iter().map(|file| file.size).sum::<usize>().max(1))).collect();
            self.booked(true, |this| {
                for (n, size) in unknown.iter().zip(sizes) {
                    some[*n].1.size = size;
                    this.books.place(some[*n].0.n, some[*n].1)?;
                }
                Ok(())
            })?;
        }
        let (large, whole): (Vec<_>, Vec<_>) = some.into_iter().partition(|(_, place, _)| place.size > LARGE);
        let asked = whole.iter().map(|(_, _, name)| self.request(Method::Get, &format!("/me/messages/{}/$value", escaped(name)), "", None)).collect();
        let mut gone = vec![];
        for ((known, place, _), reply) in whole.iter().zip(self.send_all(asked)?) {
            match self.good(reply, Method::Get) {
                Ok(raw) => {
                    let mut part = mime::read(&raw);
                    self.vouch(&mut part.headers);
                    let nameless = part.header("Message-ID").trim().is_empty();
                    fetched.insert(known.id, self.told_whole(known, &part.gmail("w"), nameless)?);
                    self.books.set_row(place.uid, "")?;
                }
                Err(Trouble::No(_)) => gone.push(*known),
                Err(trouble) => return Err(trouble),
            }
        }
        for (known, _, name) in &large {
            match self.graph_parts(name)? {
                Some(part) => _ = fetched.insert(known.id, self.told_whole(known, &part.gmail("g"), false)?),
                None => gone.push(*known),
            }
        }
        self.missing(&gone, fetched)
    }

    /// The service did not give these. The next look tells whether they are gone.
    fn missing(&mut self, gone: &[Known], fetched: &mut BTreeMap<u64, Reply>) -> Result<()> {
        if gone.is_empty() {
            return Ok(());
        }
        self.look(true)?;
        for known in gone {
            let is_there = match self.books.mail(known.id)? { Some(now) => self.where_is(&now)?.is_some(), None => false };
            fetched.insert(known.id, if is_there { self.told_whole(known, &unreadable(), true)? } else { no(404, "Not found") });
        }
        Ok(())
    }

    /// A mail with large files: its text, and what the files are called.
    fn graph_parts(&mut self, name: &str) -> Result<Option<Part>> {
        let asked = [Asked::get(format!("/me/messages/{}?$select={ROW},body", escaped(name))), Asked::get(format!("/me/messages/{}/attachments?{FILES}", escaped(name)))];
        let mut answers = self.ask_together(&asked)?.into_iter();
        let (Some((200, mail)), Some((200, files))) = (answers.next(), answers.next()) else { return Ok(None) };
        let files = Page::<Attached>::deserialize(files).map(|page| page.value).unwrap_or_default();
        let mut headers = Mail::deserialize(&mail).unwrap_or_default().headers();
        self.vouch(&mut headers);
        let kind = if mail["body"]["contentType"].as_str() == Some("text") { "text/plain" } else { "text/html" };
        Ok(Some(made(headers, kind, mail["body"]["content"].as_str().unwrap_or_default(), &files)))
    }

    /// What a list shows of these mails. Most of it came with the listing.
    pub(super) fn graph_rows(&mut self, ids: &[u64], fetched: &mut BTreeMap<u64, Reply>) -> Result<()> {
        self.fresh()?;
        let mut some = self.named(ids, fetched)?;
        some.truncate(PAGE);
        let mut rows: Vec<Option<Json>> = vec![];
        for (_, place, _) in &some {
            rows.push(self.books.row(place.uid)?.and_then(|row| serde_json::from_str(&row).ok()));
        }
        let without: Vec<usize> = (0..some.len()).filter(|n| rows[*n].is_none()).collect();
        if !without.is_empty() {
            let asked: Vec<Asked> = without.iter().map(|n| Asked::get(format!("/me/messages/{}?$select={ROW}", escaped(&some[*n].2)))).collect();
            for (n, (code, body)) in without.iter().zip(self.ask_together(&asked)?) {
                match code {
                    200 => rows[*n] = Some(body),
                    404 | 410 => {}
                    _ => return Err(self.refusal(code, &body, Method::Get)),
                }
            }
        }
        let mails: Vec<Option<Mail>> = rows.into_iter().map(|row| Mail::deserialize(row?).ok()).collect();
        let with: Vec<usize> = (0..some.len()).filter(|n| mails[*n].as_ref().is_some_and(|mail| mail.has_attachments == Some(true))).collect();
        let mut files: HashMap<usize, Vec<Attached>> = HashMap::new();
        if !with.is_empty() {
            let names: Vec<&str> = with.iter().map(|n| &*some[*n].2).collect();
            files = with.iter().copied().zip(self.files(&names)?.into_iter().map(Option::unwrap_or_default)).collect();
        }
        let (mut gone, mut told) = (vec![], vec![]);
        for (n, (known, place, _)) in some.iter().enumerate() {
            let Some(mail) = &mails[n] else {
                gone.push(*known);
                continue;
            };
            let mut headers = mail.headers();
            self.vouch(&mut headers);
            let files = files.remove(&n).unwrap_or_default();
            let part = made(headers, "text/plain", mail.body_preview.as_deref().unwrap_or_default(), &files);
            fetched.insert(known.id, self.told_whole(known, &part.gmail("g"), part.header("Message-ID").is_empty())?);
            told.push((known.n, *place, files.iter().map(|file| file.size).sum::<usize>().max(1)));
        }
        self.booked(true, |this| {
            for (n, place, size) in told {
                this.books.set_row(place.uid, "")?;
                if place.size == 0 {
                    this.books.place(n, Place { size, ..place })?;
                }
            }
            Ok(())
        })?;
        self.missing(&gone, fetched)
    }

    /// A mail as it was sent.
    pub(super) fn graph_whole(&mut self, known: &Known) -> Result<Option<Vec<u8>>> {
        let Some(name) = self.where_is(known)?.map(|place| self.books.name(place.uid)).transpose()?.flatten() else { return Ok(None) };
        match self.ask(Method::Get, &format!("/me/messages/{}/$value", escaped(&name)), None) {
            Ok(raw) => Ok(Some(raw)),
            Err(Trouble::No(_)) => Ok(None),
            Err(trouble) => Err(trouble),
        }
    }

    pub(super) fn graph_file(&mut self, known: &Known, at: &str) -> Result<Option<Vec<u8>>> {
        let Some(name) = self.where_is(known)?.map(|place| self.books.name(place.uid)).transpose()?.flatten() else { return Ok(None) };
        match self.ask(Method::Get, &format!("/me/messages/{}/attachments/{}/$value", escaped(&name), escaped(at)), None) {
            Ok(raw) => Ok(Some(raw)),
            Err(Trouble::No(_)) => Ok(None),
            Err(trouble) => Err(trouble),
        }
    }

    // Changing.

    /// Whether these copies are where the books say. See `verify`.
    pub(super) fn graph_verify(&mut self, places: &[Place]) -> Result<bool> {
        let mut asked = vec![];
        for place in places {
            asked.push(Asked::get(format!("/me/messages/{}?$select=isRead,flag,parentFolderId", escaped(&self.books.name(place.uid)?.unwrap_or_default()))));
        }
        let (mut same, answers) = (true, self.ask_together(&asked)?);
        for (place, (code, body)) in places.iter().zip(answers) {
            let mail = Mail::deserialize(&body).unwrap_or_default();
            match code {
                200 if mail.parent_folder_id == Some(self.folder_id(place.folder)?) => {
                    let flags = mail.flags(place.flags);
                    if flags != place.flags {
                        self.books.flag(place.folder, place.uid, flags)?;
                        same = false;
                    }
                }
                200 | 404 | 410 => {
                    self.books.remove(place.folder, place.uid)?;
                    (self.stale, same) = (true, false);
                }
                _ => return Err(self.refusal(code, &body, Method::Get)),
            }
        }
        Ok(same)
    }

    /// Does one thing with each of these mails, and gives those with which it worked. A mail that is not there any more is taken out of the books.
    fn each(&mut self, folder: i64, uids: &[u32], what: impl Fn(String) -> Asked) -> Result<Vec<(u32, Json)>> {
        let mut asked = vec![];
        for uid in uids {
            asked.push(what(format!("/me/messages/{}", escaped(&self.books.name(*uid)?.unwrap_or_default()))));
        }
        let (mut done, mut trouble) = (vec![], None);
        // Some of it may be done, and the next look brings it.
        let answers = self.ask_together(&asked).inspect_err(|_| self.stale = true)?;
        for ((uid, asked), (code, body)) in uids.iter().zip(&asked).zip(answers) {
            match code {
                200..=299 => done.push((*uid, body)),
                404 | 410 => {
                    self.books.remove(folder, *uid)?;
                    self.stale = true;
                }
                // Never answered.
                0 => trouble = Some(Trouble::Lost("some of it had no answer".into())),
                _ => trouble = Some(self.refusal(code, &body, asked.method)),
            }
        }
        match trouble {
            Some(trouble) => {
                // The rest was done, and the next look brings it.
                self.stale = true;
                Err(trouble)
            }
            None => Ok(done),
        }
    }

    pub(super) fn graph_mark(&mut self, folder: i64, on: bool, flag: &str, uids: &[u32]) -> Result<()> {
        let is_seen = flag == "\\Seen";
        let body = if is_seen { json!({ "isRead": on }) } else { json!({ "flag": { "flagStatus": if on { "flagged" } else { "notFlagged" } } }) };
        let bit = if is_seen { SEEN } else { STAR };
        for (uid, _) in self.each(folder, uids, |path| Asked { method: Method::Patch, path, body: Some(body.clone()) })? {
            if let Some(place) = self.place(folder, uid)? {
                self.books.flag(folder, uid, if on { place.flags | bit } else { place.flags & !bit })?;
            }
        }
        Ok(())
    }

    pub(super) fn graph_transfer(&mut self, from: i64, to: i64, uids: &[u32], is_move: bool) -> Result<()> {
        let body = json!({ "destinationId": self.folder_id(to)? });
        let how = if is_move { "move" } else { "copy" };
        for (uid, answer) in self.each(from, uids, |path| Asked { method: Method::Post, path: format!("{path}/{how}"), body: Some(body.clone()) })? {
            let (Some(place), Some(known)) = (self.place(from, uid)?, self.books.at(from, uid)?) else { continue };
            let new = answer["id"].as_str().map(|id| self.books.uid(id)).transpose()?.unwrap_or(uid);
            self.books.place(known.n, Place { folder: to, uid: new, ..place })?;
            if is_move {
                self.books.remove(from, uid)?;
            }
        }
        Ok(())
    }

    pub(super) fn graph_expunge(&mut self, folder: i64, uids: &[u32]) -> Result<()> {
        for (uid, _) in self.each(folder, uids, |path| Asked { method: Method::Delete, path, body: None })? {
            self.books.remove(folder, uid)?;
        }
        Ok(())
    }

    // Labels.

    /// Makes a folder, and those it lies in.
    pub(super) fn graph_make(&mut self, name: &str) -> Result<()> {
        let (mut path, mut under) = (String::new(), None::<String>);
        for part in name.split(BETWEEN) {
            path = if path.is_empty() { part.into() } else { format!("{path}{BETWEEN}{part}") };
            if let Some(folder) = self.books.folders().iter().find(|folder| folder.name.eq_ignore_ascii_case(&path)).map(|folder| folder.id) {
                under = Some(self.folder_id(folder)?);
                continue;
            }
            let at = under.as_ref().map_or_else(|| "/me/mailFolders".into(), |id| format!("/me/mailFolders/{}/childFolders", escaped(id)));
            let body = self.ask(Method::Post, &at, Some(&json!({ "displayName": plain(part) })))?;
            under = Some(read::<Shelf>(&body)?.id);
        }
        Ok(())
    }

    pub(super) fn graph_rename(&mut self, folder: &Folder, name: &str) -> Result<()> {
        let id = self.folder_id(folder.id)?;
        let split = |name: &str| name.rsplit_once(BETWEEN).map_or((String::new(), name.to_string()), |(under, last)| (under.into(), last.into()));
        let ((old, before), (new, last)) = (split(&folder.name), split(name));
        if last != before {
            self.ask(Method::Patch, &format!("/me/mailFolders/{}", escaped(&id)), Some(&json!({ "displayName": plain(&last) })))?;
        }
        if old != new {
            let to = if new.is_empty() {
                "msgfolderroot".into()
            } else {
                if !self.books.folders().iter().any(|folder| folder.name == new) {
                    self.graph_make(&new)?;
                    self.booked(false, Self::graph_list)?;
                }
                let to = self.books.folders().iter().find(|folder| folder.name == new).map(|folder| folder.id).ok_or_else(|| Trouble::No("There is no such folder any more.".into()))?;
                self.folder_id(to)?
            };
            self.ask(Method::Post, &format!("/me/mailFolders/{}/move", escaped(&id)), Some(&json!({ "destinationId": to })))?;
        }
        Ok(())
    }

    /// Throws a folder away that has nothing in it.
    pub(super) fn graph_drop(&mut self, folder: &Folder) -> Result<bool> {
        let path = format!("/me/mailFolders/{}", escaped(&self.folder_id(folder.id)?));
        let body = self.ask(Method::Get, &format!("{path}?$select=id,totalItemCount,childFolderCount"), None)?;
        let now: Shelf = read(&body)?;
        if now.total_item_count + now.child_folder_count > 0 {
            return Ok(false);
        }
        self.ask(Method::Delete, &path, None)?;
        self.booked(false, Self::graph_list)?;
        Ok(true)
    }

    // Writing.

    /// Puts a draft there and gives what the books know of it then.
    pub(super) fn graph_append(&mut self, folder: &Folder, raw: &[u8]) -> Result<Known> {
        let raw = crlf(raw);
        let (small, files) = if raw.len() > WHOLE { slim(&raw) } else { (raw.to_vec(), vec![]) };
        let path = format!("/me/mailFolders/{}/messages", escaped(&self.folder_id(folder.id)?));
        let headers = mime::headers(&raw).0;
        let marker = books::marker(&headers).unwrap_or_default().to_string();
        // A new version stays in the conversation of the one before, and an answer goes where the window has it.
        let thread = match self.books.meant(&marker)?.or(self.line.hint) {
            Some(thread) => thread,
            None => self.books.belongs(&headers, &marker)?,
        };
        self.books.mean(&marker, thread)?;
        let request = self.request(Method::Post, &path, "text/plain", Some(BASE64_STANDARD.encode(&small).into_bytes()));
        let reply = self.send_all(vec![request])?.pop().unwrap_or(Reply::Lost);
        let body: Json = read(&self.good(reply, Method::Post)?)?;
        let mail = Mail::deserialize(&body).unwrap_or_default();
        if mail.id.is_empty() {
            return Err(Trouble::Lost("the draft has no name".into()));
        }
        for file in &files {
            if let Err(trouble) = self.upload(&mail.id, file) {
                // A draft without its files must not stay.
                let _ = self.ask(Method::Delete, &format!("/me/messages/{}", escaped(&mail.id)), None);
                return Err(trouble);
            }
        }
        let known = self.booked(false, |this| {
            let uid = this.books.uid(&mail.id)?;
            this.books.set_own(uid, &marker, thread)?;
            this.line.kept.insert(uid, books::number(&[&String::from_utf8_lossy(&raw)]));
            let came = i64::from(when::now()) * 1000;
            this.books.put(folder, &[Head { uid, flags: SEEN, size: raw.len(), came, headers: headers.clone(), id: None, thread: Some(thread) }])?;
            let known = this.books.at(folder.id, uid)?.ok_or_else(|| Trouble::Lost("the draft is not to be seen".into()))?;
            // The answers come in the conversation that the service has just begun, and belong to this one.
            mail.conversation().map(|theirs| this.books.join_talk(theirs, thread)).transpose()?;
            Ok(known)
        })?;
        Ok(known)
    }

    /// Puts a file into a draft. A large one goes up in pieces.
    fn upload(&mut self, mail: &str, file: &File) -> Result<()> {
        if file.bytes.len() < SMALL {
            let body = json!({ "@odata.type": "#microsoft.graph.fileAttachment", "name": file.name, "contentType": file.kind, "contentBytes": BASE64_STANDARD.encode(&file.bytes), "isInline": !file.id.is_empty(), "contentId": file.id });
            return self.ask(Method::Post, &format!("/me/messages/{}/attachments", escaped(mail)), Some(&body)).map(drop);
        }
        let about = json!({ "AttachmentItem": { "attachmentType": "file", "name": file.name, "contentType": file.kind, "size": file.bytes.len(), "isInline": !file.id.is_empty(), "contentId": file.id } });
        let body = self.ask(Method::Post, &format!("/me/messages/{}/attachments/createUploadSession", escaped(mail)), Some(&about))?;
        let url = read::<Json>(&body)?["uploadUrl"].as_str().unwrap_or_default().to_string();
        let mut from = 0;
        while from < file.bytes.len() {
            let to = (from + PIECE).min(file.bytes.len());
            let mut sent = Reply::Lost;
            // The same piece can go once more, because the address counts them.
            for _ in 0..3 {
                let more = vec![("Content-Range", format!("bytes {from}-{}/{}", to - 1, file.bytes.len()))];
                // The address itself is the key, and the one of the account must not go with it.
                let request = Request { method: Method::Put, url: url.clone(), token: String::new(), kind: "application/octet-stream", body: Some(file.bytes[from..to].to_vec()), more };
                sent = self.send_all(vec![request])?.pop().unwrap_or(Reply::Lost);
                if matches!(sent, Reply::Answer(200..=499, _)) {
                    break;
                }
            }
            self.good(sent, Method::Put)?;
            from = to;
        }
        Ok(())
    }

    /// Takes drafts away. One that went out has the same name among the sent mails, so where it is counts.
    pub(super) fn graph_drop_drafts(&mut self, folder: i64, uids: &[u32]) -> Result<()> {
        let mut places = vec![];
        for uid in uids {
            places.extend(self.place(folder, *uid)?);
        }
        self.booked(false, |this| {
            this.graph_verify(&places)?;
            let mut there = vec![];
            for uid in uids {
                there.extend(this.place(folder, *uid)?.map(|place| place.uid));
            }
            this.graph_expunge(folder, &there)
        })
    }

    pub(super) fn graph_send(&mut self, mark: u64, draft: Known, raw: Option<&[u8]>) -> Result<Reply> {
        let Some(folder) = self.books.with_role(Role::Drafts).cloned() else { return Ok(no(404, "Not found")) };
        let of = |known: &Known, this: &Self| -> Result<Option<u32>> { Ok(this.books.places(known.n)?.iter().find(|place| place.folder == folder.id).map(|place| place.uid)) };
        let mut draft = draft;
        if let Some(raw) = raw {
            let headers = mime::headers(raw).0;
            if ["To", "Cc", "Bcc"].iter().all(|name| people::addresses(header(&headers, name)).is_empty()) {
                return Ok(no(400, "The mail has no recipient."));
            }
            let text = books::number(&[&String::from_utf8_lossy(&crlf(raw))]);
            if of(&draft, self)?.and_then(|uid| self.line.kept.get(&uid)) != Some(&text) {
                draft = self.graph_append(&folder, raw)?;
            }
            // Also when the text is there already: an earlier try may have ended before this.
            self.drop_drafts(mark, draft.id)?;
        }
        let Some(uid) = of(&draft, self)? else { return Ok(no(404, "Not found")) };
        let name = self.books.name(uid)?.unwrap_or_default();
        // As the service has it, because the sent mail is known by that.
        let Some((200, mail)) = self.ask_together(&[Asked::get(format!("/me/messages/{}?$select=id,from,subject,internetMessageId", escaped(&name)))])?.pop() else { return Ok(no(404, "Not found")) };
        let mail = Mail::deserialize(&mail).unwrap_or_default();
        let own = self.books.own(uid)?.map(|(marker, _)| marker);
        let marker = own.clone().or_else(|| mail.internet_message_id.clone()).unwrap_or_default();
        if own.is_none() {
            // The service may give it another marker on the way out.
            self.books.set_own(uid, &marker, draft.thread)?;
        }
        let id = mail.identity(&marker);
        self.books.set_sending(mark, Sending::Maybe, &[])?;
        let sent = self.ask(Method::Post, &format!("/me/messages/{}/send", escaped(&name)), None);
        match sent {
            Ok(_) => {}
            Err(Trouble::Lost(_)) => return Ok(Reply::Lost),
            Err(trouble) => {
                self.books.set_sending(mark, Sending::Not, &[])?;
                return Err(trouble);
            }
        }
        self.books.set_sending(mark, Sending::Done, &[])?;
        self.line.kept.remove(&uid);
        self.round = None;
        // It is no draft any more, and among the sent mails it shows up after a moment. Whatever goes wrong from here on is no reason to say that it is not on its way.
        let mut there = None;
        for pause in [0, 150, 350, 700, 1_300] {
            std::thread::sleep(Duration::from_millis(pause));
            let answer = self.ask_together(&[Asked::get(format!("/me/messages/{}?$select={ROW}", escaped(&name)))]).ok().and_then(|mut all| all.pop());
            there = answer.filter(|(code, _)| *code == 200).and_then(|(_, body)| {
                let mail = Mail::deserialize(&body).ok()?;
                let folder = self.books.linked(mail.parent_folder_id.as_deref()?).ok()??;
                Some((self.books.folder(folder)?.clone(), body))
            }).filter(|(now, _)| now.id != folder.id);
            if there.is_some() || self.desk.with(|queue| queue.closed) {
                break;
            }
        }
        self.booked(false, |this| {
            this.books.remove(folder.id, uid)?;
            if let Some((now, body)) = there {
                this.take(&now, vec![body], None)?;
            }
            Ok(())
        })?;
        Ok(yes(&json!({ "id": format!("{id:x}"), "threadId": format!("{:x}", draft.thread) })))
    }

    // Searching.

    pub(super) fn graph_search(&mut self, query: &Query) -> Result<Vec<u64>> {
        let (mut place, mut only) = (None, (None, None));
        let mut text = String::new();
        if !keys(query, &mut place, &mut only, &mut text) {
            return Ok(vec![]);
        }
        let folder = match &place {
            Some(name) => match self.books.folders().iter().find(|folder| self.is_called(folder, name)) {
                Some(folder) => Some(folder.clone()),
                None => return Ok(vec![]),
            },
            None => None,
        };
        let at = folder.as_ref().map(|folder| self.folder_id(folder.id)).transpose()?.map_or_else(|| "/me".into(), |id| format!("/me/mailFolders/{}", escaped(&id)));
        let text = text.trim();
        let how = if text.is_empty() { "$orderby=receivedDateTime%20desc".into() } else { format!("$search=%22{}%22", escaped(&text.replace('\\', "\\\\").replace('"', "\\\""))) };
        let body = match self.ask(Method::Get, &format!("{at}/messages?{how}&$select={ROW}&$top=250"), None) {
            Err(Trouble::No(_)) => return Ok(vec![]),
            body => body?,
        };
        let mut found: Vec<Known> = vec![];
        self.booked(true, |this| {
            for one in read::<Page<Json>>(&body)?.value {
                let mail = Mail::deserialize(&one).unwrap_or_default();
                let Some(folder) = this.books.linked(mail.parent_folder_id.as_deref().unwrap_or_default())?.and_then(|id| this.books.folder(id)).cloned() else { continue };
                let flags = mail.flags(0);
                let is = |want: Option<bool>, bit: u8| want.is_none_or(|want| want == (flags & bit != 0));
                if place.is_none() && matches!(folder.role, Role::Trash | Role::Spam) || !is(only.0, SEEN) || !is(only.1, STAR) {
                    continue;
                }
                let uid = this.books.uid(&mail.id)?;
                if this.books.at(folder.id, uid)?.is_none() {
                    // From a part of the folder that the first listing has not reached.
                    this.take(&folder, vec![one], None)?;
                }
                found.extend(this.books.at(folder.id, uid)?);
            }
            Ok(())
        })?;
        found.sort_by_key(|known| (std::cmp::Reverse(known.date), known.id));
        found.dedup_by_key(|known| known.id);
        Ok(found.into_iter().map(|known| known.id).collect())
    }
}

/// A search as Outlook writes it. What it has no word for is looked at here: whether a mail is read and flagged.
fn keys(query: &Query, place: &mut Option<String>, only: &mut (Option<bool>, Option<bool>), text: &mut String) -> bool {
    let quoted = |word: &str| if word.chars().all(char::is_alphanumeric) { word.to_string() } else { format!("\"{}\"", word.replace('"', " ")) };
    let key = match query {
        Query::All(all) => return all.iter().all(|one| keys(one, place, only, text)),
        Query::Any(all) => {
            let mut each = vec![];
            for one in all {
                // A place or a flag inside of a choice cannot be said.
                let (mut own, mut inside, mut flags) = (String::new(), None, (None, None));
                if !keys(one, &mut inside, &mut flags, &mut own) || inside.is_some() || flags != (None, None) {
                    return false;
                }
                each.push(format!("({})", own.trim()));
            }
            format!("({})", each.join(" OR "))
        }
        Query::Word { word, parts, .. } | Query::Phrase { typed: word, parts, .. } => {
            let name = match *parts { words::FROM => "from:", words::TO => "to:", words::SUBJECT => "subject:", _ => "" };
            format!("{name}{}", quoted(word))
        }
        Query::Flag { flag: index::UNREAD, set } => {
            only.0 = Some(!*set);
            return true;
        }
        Query::Flag { flag: index::FLAGGED, set } => {
            only.1 = Some(*set);
            return true;
        }
        Query::Flag { .. } => return true,
        Query::In(name) => {
            *place = Some(name.clone());
            return true;
        }
        Query::Since(time) => format!("received>={}", day(*time)),
        Query::Before(time) => format!("received<{}", day(*time)),
    };
    if !text.is_empty() {
        text.push_str(" AND ");
    }
    text.push_str(&key);
    true
}

/// A file that is too large to go up within its mail.
struct File {
    name: String,
    kind: String,
    /// By which the text names it, for a picture in the text.
    id: String,
    bytes: Vec<u8>,
}

/// The same mail without its large files, and these.
fn slim(raw: &[u8]) -> (Vec<u8>, Vec<File>) {
    fn leaves<'a>(part: &'a Part, all: &mut Vec<&'a Part>) {
        if part.parts.is_empty() { all.push(part) } else { part.parts.iter().for_each(|part| leaves(part, all)) }
    }
    let whole = mime::read(raw);
    let (mut all, mut files, mut away, mut left) = (vec![], vec![], HashSet::new(), raw.len());
    leaves(&whole, &mut all);
    all.retain(|part| !part.is_text() || !part.name().is_empty());
    // The largest ones go first, until the rest fits.
    all.sort_by_key(|part| std::cmp::Reverse(part.size));
    for part in all {
        if left <= WHOLE {
            break;
        }
        left = left.saturating_sub(part.size / 3 * 4);
        away.insert(&*part.at);
        files.push(File { name: part.name(), kind: part.kind.clone(), id: part.header("Content-ID").trim().trim_matches(['<', '>']).into(), bytes: part.body.clone().unwrap_or_default() });
    }
    (mime::without(raw, &|at| away.contains(at)), files)
}
