//! An invented mailbox at Microsoft, as Microsoft Graph shows it. It turns questions away, loses answers and forgets how far somebody has read, and the
//! program that talks to it can be killed between any two of its questions.
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use engine::imap::books::{mark, number};
use engine::imap::office::{LATER, Office};
use engine::imap::{Secret, Service, wire};
use engine::mime::{self, Part};
use engine::sync::{Call, Method, Reply};
use engine::worker::Request;
use serde_json::{Value as Json, json};

use crate::Side;
use crate::gmail::{Labels, Random};
use crate::imap::{beside, day, end};

pub const API: &str = "https://graph.example/v1.0";
pub const WORD: &str = "the key of this hour";

#[derive(Debug)]
pub struct Habits {
    /// A change says only what is new about a mail.
    brief: bool,
    /// So many mails are in a page.
    page: usize,
    /// Has no folder for the archive.
    few: bool,
    /// Every draft begins a conversation of its own, also an answer.
    splits: bool,
    /// Gives a mail that goes out another Message-ID.
    renames: bool,
    /// A mail that went out shows up a moment later.
    slow: bool,
    /// Percent of questions that go wrong.
    pub trouble: u64,
}

#[derive(Clone)]
pub struct Letter {
    pub id: String,
    pub folder: String,
    talk: String,
    /// The Message-ID that the service tells, and the one by which the engine knows it.
    marker: String,
    first: String,
    thread: u64,
    came: i64,
    pub seen: bool,
    pub star: bool,
    draft: bool,
    /// Its last change, and when it came into this folder.
    changed: u64,
    entered: u64,
    pub raw: Arc<Vec<u8>>,
    /// Files that came after the rest.
    pub files: Vec<(String, String, Vec<u8>)>,
}

pub struct Folder {
    pub id: String,
    pub name: String,
    like: &'static str,
    pub under: String,
}

pub struct World {
    r: Random,
    now: i64,
    pub habits: Habits,
    pub folders: Vec<Folder>,
    pub letters: Vec<Letter>,
    /// What left a folder, and when.
    gone: Vec<(u64, String, String)>,
    changes: u64,
    /// How far back it remembers.
    oldest: u64,
    numbers: u32,
    pub sent: HashMap<String, u32>,
    said: HashMap<String, String>,
    arrived: u32,
    threads: HashMap<String, (u64, String)>,
    fuse: Option<u32>,
    dead: bool,
    books: PathBuf,
    pub word: String,
    /// On its way out since so many questions.
    out: Option<(String, u32)>,
    uploads: HashMap<String, (String, String, String, Vec<u8>, usize)>,
    pub log: Vec<String>,
}

pub struct Graph {
    pub world: Arc<Mutex<World>>,
    office: Option<Office>,
    news: Arc<AtomicBool>,
    start: i64,
}

pub fn lock(world: &Mutex<World>) -> MutexGuard<'_, World> {
    world.lock().unwrap_or_else(PoisonError::into_inner)
}

fn moment(ms: i64) -> String {
    let text = day(ms, false);
    let words: Vec<&str> = text.split(' ').collect();
    let month = 1 + ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().position(|name| *name == words[1]).unwrap();
    format!("{}-{month:02}-{:02}T{}Z", words[2], words[0].parse::<u32>().unwrap(), words[3])
}

fn plain(text: &str) -> String {
    let (bytes, mut out, mut at) = (text.as_bytes(), vec![], 0);
    while at < bytes.len() {
        if bytes[at] == b'%' {
            out.push(u8::from_str_radix(&text[at + 1..at + 3], 16).unwrap());
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

fn people(text: &str) -> Json {
    text.split(',').map(str::trim).filter(|one| !one.is_empty()).map(|one| {
        let (name, address) = one.split_once('<').map_or((one, one), |(name, address)| (name.trim(), address.trim_end_matches('>')));
        json!({ "emailAddress": { "name": name.trim_matches('"'), "address": address } })
    }).collect()
}

impl Letter {
    fn read(&self) -> Part {
        mime::read(&self.raw)
    }

    fn body(&self) -> String {
        let part = self.read();
        let text = if part.parts.is_empty() { part.body } else { part.parts[0].body.clone() };
        String::from_utf8(text.unwrap_or_default()).unwrap().replace("\r\n", "\n").trim_end().into()
    }

    fn all_files(&self) -> Vec<(String, String, Vec<u8>)> {
        let part = self.read();
        part.parts.iter().filter(|part| !part.name().is_empty()).map(|part| (part.name(), part.kind.clone(), part.body.clone().unwrap_or_default())).chain(self.files.iter().cloned()).collect()
    }

    fn number(&self) -> u64 {
        let part = self.read();
        let from = part.header("From").rsplit('<').next().unwrap_or_default().trim_end_matches('>').to_lowercase();
        number(&["graph", &self.first, &from, part.header("Subject").trim()])
    }

    fn json(&self) -> Json {
        let part = self.read();
        let is_folded = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let lines: Vec<Json> = part.headers.iter().map(|(name, value)| json!({ "name": name, "value": is_folded(value) })).collect();
        json!({
            "@odata.etag": format!("W/\"{}\"", self.changed), "id": self.id, "conversationId": self.talk, "internetMessageId": format!("<{}>", self.marker), "receivedDateTime": moment(self.came),
            "sentDateTime": moment(self.came), "isRead": self.seen, "isDraft": self.draft, "flag": { "flagStatus": if self.star { "flagged" } else { "notFlagged" } }, "hasAttachments": !self.all_files().is_empty(),
            "parentFolderId": self.folder, "from": people(part.header("From"))[0], "toRecipients": people(part.header("To")), "ccRecipients": people(part.header("Cc")), "bccRecipients": people(part.header("Bcc")),
            "replyTo": people(part.header("Reply-To")), "subject": part.header("Subject"), "bodyPreview": self.body().chars().take(255).collect::<String>().replace("<p>", "").replace("</p>", ""),
            "body": { "contentType": if self.body().starts_with('<') { "html" } else { "text" }, "content": self.body() }, "internetMessageHeaders": if self.draft { Json::Null } else { lines.into() },
        })
    }
}

/// Only what was asked for.
fn some(mut all: Json, asked: &BTreeMap<String, String>) -> Json {
    if let (Some(select), Some(all)) = (asked.get("$select"), all.as_object_mut()) {
        let wanted: Vec<&str> = select.split(',').collect();
        all.retain(|name, _| name == "id" || name.starts_with('@') || wanted.contains(&&**name));
    }
    all
}

fn no(code: u16, name: &str) -> (u16, Json) {
    (code, json!({ "error": { "code": name, "message": format!("The invented mailbox says {name}.") } }))
}

type Answer = (u16, Json);

impl World {
    fn new_id(&mut self) -> String {
        self.numbers += 1;
        format!("AAk-{}_x=", self.numbers)
    }

    pub fn make(&mut self, name: &str, like: &'static str, under: &str) -> String {
        let id = self.new_id();
        self.folders.push(Folder { id: id.clone(), name: name.into(), like, under: under.into() });
        id
    }

    fn folder(&mut self, label: &str) -> String {
        let (name, like) = match label {
            "INBOX" => ("Inbox", "inbox"),
            "SENT" => ("Sent Items", "sentitems"),
            "DRAFT" => ("Drafts", "drafts"),
            "TRASH" => ("Deleted Items", "deleteditems"),
            "SPAM" => ("Junk Email", "junkemail"),
            "" => ("Archive", if self.habits.few { "" } else { "archive" }),
            own => (own, ""),
        };
        if let Some(folder) = self.folders.iter().find(|folder| folder.name.eq_ignore_ascii_case(name)) {
            return folder.id.clone();
        }
        self.make(name, like, "")
    }

    fn label(&self, folder: &str) -> String {
        let name = &self.folders.iter().find(|one| one.id == folder).unwrap().name;
        match &**name {
            "Inbox" => "INBOX", "Sent Items" => "SENT", "Drafts" => "DRAFT", "Deleted Items" => "TRASH", "Junk Email" => "SPAM", "Archive" => "",
            own => return own.replace("label_", "Label_"),
        }.into()
    }

    fn change(&mut self) -> u64 {
        self.changes += 1;
        self.changes
    }

    fn leave(&mut self, id: &str, folder: &str) {
        let change = self.change();
        self.gone.push((change, folder.into(), id.into()));
    }

    /// Puts a mail into a folder. It keeps its name wherever it goes.
    fn go(&mut self, id: &str, to: &str) {
        let n = self.letters.iter().position(|letter| letter.id == id).unwrap();
        let from = std::mem::replace(&mut self.letters[n].folder, to.into());
        if from != to {
            self.leave(id, &from);
        }
        let change = self.change();
        (self.letters[n].changed, self.letters[n].entered) = (change, change);
    }

    fn erase(&mut self, id: &str) {
        if let Some(n) = self.letters.iter().position(|letter| letter.id == id) {
            let letter = self.letters.remove(n);
            self.leave(id, &letter.folder);
        }
    }

    fn copy(&mut self, id: &str, to: &str) -> String {
        let (new, change) = (self.new_id(), self.change());
        let letter = self.letters.iter().find(|letter| letter.id == id).unwrap().clone();
        self.letters.push(Letter { id: new.clone(), folder: to.into(), changed: change, entered: change, ..letter });
        new
    }

    /// Counts a question. When the program dies here, its files are those of this very moment.
    fn burn(&mut self) {
        match &mut self.fuse {
            Some(0) => {
                self.fuse = None;
                self.dead = true;
                self.log.push("killed here".into());
                for end in ["", "-wal"] {
                    let _ = std::fs::copy(beside(&self.books, end), beside(&self.books, &format!("-kept{end}")));
                }
            }
            Some(left) => *left -= 1,
            None => {}
        }
    }

    /// What comes over the network.
    pub fn answer(&mut self, request: &Request) -> Reply {
        if self.dead {
            return Reply::Lost;
        }
        let trouble = self.habits.trouble;
        let bad = if self.r.chance(trouble) { self.r.below(5) } else { 9 };
        match bad {
            0 => return Reply::Unsent,
            1 => return Reply::Answer(429, no(429, "TooManyRequests").1.to_string().into()),
            2 => return Reply::Answer(503, vec![]),
            _ => {}
        }
        let (code, body) = self.carry_out(request);
        self.log.push(format!("         {:?} {} -> {code}", request.method, plain(&request.url).split("&$orderby").next().unwrap().chars().take(150).collect::<String>()));
        self.burn();
        if self.dead || bad == 3 || bad == 4 && request.method != Method::Get {
            self.log.push("         and nobody hears of it".into());
            return Reply::Lost;
        }
        Reply::Answer(code, body)
    }

    fn carry_out(&mut self, request: &Request) -> (u16, Vec<u8>) {
        let body = request.body.clone().unwrap_or_default();
        if let Some(id) = request.url.strip_prefix("https://upload.example/") {
            assert!(request.token.is_empty(), "the key of the account goes to nobody else");
            let range = &request.more.iter().find(|(name, _)| *name == "Content-Range").unwrap().1;
            let (from, whole) = (range["bytes ".len()..].split('-').next().unwrap().parse::<usize>().unwrap(), range.rsplit('/').next().unwrap().parse::<usize>().unwrap());
            let (letter, name, kind, bytes, size) = self.uploads.get_mut(id).unwrap();
            assert!(whole == *size && from == bytes.len() && (body.len().is_multiple_of(320 << 10) || from + body.len() == whole), "{range}");
            bytes.extend(body);
            if bytes.len() == whole {
                let letter = self.letters.iter_mut().find(|one| one.id == *letter).unwrap();
                letter.files.push((name.clone(), kind.clone(), bytes.clone()));
                return (201, vec![]);
            }
            return (200, b"{}".to_vec());
        }
        let path = request.url.strip_prefix(API).unwrap_or_else(|| panic!("{} is somewhere else", request.url));
        // Whoever signs in is asked only whether there is a mailbox, and the name of its Inbox is not kept.
        assert!(path == "/me/mailFolders/inbox?$select=id" || request.more.iter().any(|(name, value)| *name == "Prefer" && value.contains("ImmutableId")), "every question asks for names that stay");
        assert!(body.len() < 4 << 20, "one question may have 4 MB");
        if request.token != self.word {
            return (401, no(401, "InvalidAuthenticationToken").1.to_string().into());
        }
        if path != "/$batch" {
            let is_json = request.kind == "application/json";
            let (code, body) = self.one(request.method, path, &if is_json { serde_json::from_slice(&body).unwrap() } else { Json::String(String::from_utf8(body).unwrap()) });
            return (code, match body { Json::String(raw) => raw.into(), Json::Null => vec![], body => body.to_string().into() });
        }
        let all: Json = serde_json::from_slice(&body).unwrap();
        let all = all["requests"].as_array().unwrap();
        assert!((1..=20).contains(&all.len()), "one question holds at most twenty");
        let mut answers = vec![];
        for one in all {
            assert!(one["headers"]["Prefer"].as_str().unwrap().contains("ImmutableId"));
            let trouble = self.habits.trouble / 2;
            let bad = if self.r.chance(trouble) { self.r.below(3) } else { 9 };
            let method = match one["method"].as_str().unwrap() { "GET" => Method::Get, "POST" => Method::Post, "PATCH" => Method::Patch, "DELETE" => Method::Delete, other => panic!("{other}") };
            let (code, body) = match bad {
                0 => no(429, "ApplicationThrottled"),
                1 => no(503, "ServiceUnavailable"),
                _ if self.dead => continue,
                _ => {
                    self.log.push(format!("           {} {}", one["method"], plain(one["url"].as_str().unwrap()).chars().take(110).collect::<String>()));
                    let answer = self.one(method, one["url"].as_str().unwrap(), &one["body"]);
                    self.burn();
                    // Done, and it says otherwise.
                    if bad == 2 && method != Method::Get { no(504, "GatewayTimeout") } else { answer }
                }
            };
            answers.push(json!({ "id": one["id"], "status": code, "headers": { "Retry-After": "0" }, "body": body }));
        }
        // They come in any order.
        answers.reverse();
        (200, json!({ "responses": answers }).to_string().into())
    }

    fn one(&mut self, method: Method, path: &str, body: &Json) -> Answer {
        if let Some((id, left)) = self.out.take() {
            if left == 0 { self.file(&id) } else { self.out = Some((id, left - 1)) }
        }
        let (path, asked) = path.split_once('?').unwrap_or((path, ""));
        let asked: BTreeMap<String, String> = asked.split('&').filter_map(|one| one.split_once('=')).map(|(name, value)| (name.into(), plain(value))).collect();
        let segments: Vec<String> = path.trim_start_matches('/').split('/').map(plain).collect();
        let segments: Vec<&str> = segments.iter().map(|one| &**one).collect();
        let letter = |world: &Self, id: &str| world.letters.iter().find(|letter| letter.id == id).cloned();
        let folder = |world: &Self, id: &str| world.folders.iter().find(|folder| folder.id == id || !folder.like.is_empty() && folder.like == id).map(|folder| folder.id.clone());
        match (method, &segments[1..]) {
            (Method::Get, ["mailFolders"]) => (200, json!({ "value": self.shown("", &asked) })),
            (Method::Get, ["mailFolders", id]) => match folder(self, id) {
                Some(id) => (200, some(self.about(&id), &asked)),
                None => no(404, "ErrorItemNotFound"),
            },
            (Method::Get, ["mailFolders", id, "childFolders"]) => (200, json!({ "value": self.shown(id, &asked) })),
            (Method::Post, ["mailFolders"] | ["mailFolders", _, "childFolders"]) => {
                let (name, under) = (body["displayName"].as_str().unwrap(), segments.get(2).copied().unwrap_or_default());
                if self.folders.iter().any(|folder| folder.under == under && folder.name.eq_ignore_ascii_case(name)) {
                    return no(409, "ErrorFolderExists");
                }
                let id = self.make(name, "", under);
                (201, self.about(&id))
            }
            (Method::Post, ["mailFolders", id, "move"]) => {
                let to = body["destinationId"].as_str().unwrap();
                self.folders.iter_mut().find(|folder| folder.id == *id).unwrap().under = if to == "msgfolderroot" { "" } else { to }.into();
                (201, self.about(id))
            }
            (Method::Patch, ["mailFolders", id]) => {
                self.folders.iter_mut().find(|folder| folder.id == *id).unwrap().name = body["displayName"].as_str().unwrap().into();
                (200, self.about(id))
            }
            (Method::Delete, ["mailFolders", id]) => {
                self.folders.retain(|folder| folder.id != *id);
                (204, Json::Null)
            }
            (Method::Get, ["mailFolders", id, "messages", "delta"]) => self.delta(id, &asked),
            (Method::Get, ["mailFolders", id, "messages"]) => (200, json!({ "value": self.list(Some(id), &asked) })),
            (Method::Get, ["messages"]) => (200, json!({ "value": self.list(None, &asked) })),
            (Method::Post, ["mailFolders", id, "messages"]) => self.draft(id, body.as_str().unwrap()),
            (method, ["messages", id, rest @ ..]) => match letter(self, id) {
                None => no(404, "ErrorItemNotFound"),
                Some(letter) => self.with(method, &letter, rest, &asked, body),
            },
            (method, other) => panic!("nobody has {method:?} {other:?}"),
        }
    }

    fn with(&mut self, method: Method, letter: &Letter, rest: &[&str], asked: &BTreeMap<String, String>, body: &Json) -> Answer {
        let id = &letter.id;
        match (method, rest) {
            (Method::Get, []) => (200, some(letter.json(), asked)),
            (Method::Get, ["$value"]) => (200, Json::String(String::from_utf8(letter.raw.to_vec()).unwrap())),
            (Method::Get, ["attachments"]) => {
                assert!(asked["$select"].contains("contentId") && !asked["$select"].contains("contentBytes"));
                let all = letter.all_files().into_iter().enumerate().map(|(n, (name, kind, bytes))| {
                    json!({ "@odata.type": "#microsoft.graph.fileAttachment", "id": format!("AAf={n}"), "name": name, "contentType": kind, "size": bytes.len(), "isInline": false, "contentId": null })
                });
                (200, json!({ "value": all.collect::<Vec<_>>() }))
            }
            (Method::Get, ["attachments", at, "$value"]) => (200, Json::String(String::from_utf8(letter.all_files()[at["AAf=".len()..].parse::<usize>().unwrap()].2.clone()).unwrap())),
            (Method::Post, ["attachments"]) => {
                let file = (body["name"].as_str().unwrap().into(), body["contentType"].as_str().unwrap().into(), BASE64_STANDARD.decode(body["contentBytes"].as_str().unwrap()).unwrap());
                assert!(file.2.len() < 3 << 20);
                self.letters.iter_mut().find(|one| one.id == *id).unwrap().files.push(file);
                (201, json!({}))
            }
            (Method::Post, ["attachments", "createUploadSession"]) => {
                let (about, name) = (&body["AttachmentItem"], self.new_id());
                let text = |name: &str| about[name].as_str().unwrap().to_string();
                self.uploads.insert(name.clone(), (id.clone(), text("name"), text("contentType"), vec![], about["size"].as_u64().unwrap() as usize));
                (201, json!({ "uploadUrl": format!("https://upload.example/{name}") }))
            }
            (Method::Patch, []) => {
                let change = self.change();
                let letter = self.letters.iter_mut().find(|one| one.id == *id).unwrap();
                letter.changed = change;
                letter.seen = body["isRead"].as_bool().unwrap_or(letter.seen);
                letter.star = body["flag"]["flagStatus"].as_str().map_or(letter.star, |flag| flag == "flagged");
                (200, letter.json())
            }
            (Method::Post, ["move"]) => {
                self.go(id, body["destinationId"].as_str().unwrap());
                (201, json!({ "id": id }))
            }
            (Method::Post, ["copy"]) => {
                let new = self.copy(id, body["destinationId"].as_str().unwrap());
                (201, json!({ "id": new }))
            }
            (Method::Delete, []) => {
                self.erase(id);
                (204, Json::Null)
            }
            (Method::Post, ["send"]) => {
                if !letter.draft {
                    return no(400, "ErrorInvalidRequest");
                }
                let part = letter.read();
                assert!(part.header("To") == "b@mail.example" && part.header("Bcc") == "c@mail.example", "both get it");
                *self.sent.entry(letter.first.clone()).or_default() += 1;
                self.said.insert(letter.first.clone(), letter.body());
                self.log.push("         the mail is out".into());
                if self.habits.slow { self.out = Some((id.clone(), 1)) } else { self.file(id) }
                (202, Json::Null)
            }
            other => panic!("nobody has {other:?}"),
        }
    }

    /// Puts a mail that went out among the sent ones.
    fn file(&mut self, id: &str) {
        let (to, now) = (self.folder("SENT"), self.now);
        self.go(id, &to);
        self.numbers += 1;
        let (renames, number) = (self.habits.renames, self.numbers);
        let letter = self.letters.iter_mut().find(|one| one.id == *id).unwrap();
        (letter.draft, letter.seen, letter.came) = (false, true, now);
        if renames {
            letter.marker = format!("sent-{number}@outlook.example");
        }
    }

    fn about(&self, id: &str) -> Json {
        let folder = self.folders.iter().find(|folder| folder.id == id).unwrap();
        let inside = || self.letters.iter().filter(|letter| letter.folder == id);
        json!({
            "id": id, "displayName": folder.name, "parentFolderId": folder.under, "childFolderCount": self.folders.iter().filter(|one| one.under == id).count(), "totalItemCount": inside().count(),
            "unreadItemCount": inside().filter(|letter| !letter.seen).count(),
        })
    }

    fn shown(&self, under: &str, asked: &BTreeMap<String, String>) -> Vec<Json> {
        self.folders.iter().filter(|folder| folder.under == under).map(|folder| some(self.about(&folder.id), asked)).collect()
    }

    fn list(&self, folder: Option<&str>, asked: &BTreeMap<String, String>) -> Vec<Json> {
        let words: Vec<String> = asked.get("$search").map_or(vec![], |text| text.trim_matches('"').split(" AND ").map(str::to_lowercase).collect());
        let mut all: Vec<&Letter> = self.letters.iter().filter(|letter| folder.is_none_or(|folder| letter.folder == folder)).filter(|letter| {
            let part = letter.read();
            words.iter().all(|word| match word.split_once(':') {
                Some(("from", who)) => part.header("From").to_lowercase().contains(who),
                Some(("subject", what)) => part.header("Subject").to_lowercase().contains(what),
                Some(other) => panic!("{other:?}"),
                None => word.strip_prefix("received>=").map_or_else(|| String::from_utf8_lossy(&letter.raw).to_lowercase().contains(word), |from| moment(letter.came).as_str() >= from),
            })
        }).collect();
        all.sort_by_key(|letter| std::cmp::Reverse(letter.came));
        all.into_iter().take(asked.get("$top").map_or(10, |top| top.parse().unwrap())).map(|letter| some(letter.json(), asked)).collect()
    }

    /// What is in a folder, page by page, and later what changed in it.
    fn delta(&self, folder: &str, asked: &BTreeMap<String, String>) -> Answer {
        if !self.folders.iter().any(|one| one.id == folder) {
            return no(404, "ErrorItemNotFound");
        }
        let select = asked.get("$select").map_or(String::new(), |select| format!("&$select={select}"));
        let link = |name: &str, token: String| format!("{API}/me/mailFolders/{}/messages/delta?${name}token={token}{select}", folder.replace('=', "%3D"));
        let token = |name: &str| asked.get(name).map(|token| token.split('.').map(String::from).collect::<Vec<_>>());
        if let Some(token) = token("$deltatoken") {
            let since: u64 = token[0].parse().unwrap();
            if since < self.oldest {
                return no(410, "SyncStateNotFound");
            }
            let mut all: Vec<(u64, Json)> = self.gone.iter().filter(|(change, from, id)| *change > since && from == folder && !self.letters.iter().any(|letter| letter.id == *id && letter.folder == folder))
                .map(|(change, _, id)| (*change, json!({ "id": id, "@removed": { "reason": "deleted" } }))).collect();
            all.extend(self.letters.iter().filter(|letter| letter.folder == folder && letter.changed > since).map(|letter| {
                let whole = some(letter.json(), asked);
                (letter.changed, if self.habits.brief && letter.entered <= since { json!({ "id": letter.id, "isRead": letter.seen, "flag": whole["flag"] }) } else { whole })
            }));
            all.sort_by_key(|(change, _)| *change);
            let is_more = all.len() > self.habits.page;
            all.truncate(self.habits.page);
            let upto = if is_more { all.last().unwrap().0 } else { self.changes };
            // Between pages only the name of the link is another one.
            let value: Vec<Json> = all.into_iter().map(|(_, one)| one).collect();
            return (200, if is_more { json!({ "value": value, "@odata.nextLink": link("delta", upto.to_string()) }) } else { json!({ "value": value, "@odata.deltaLink": link("delta", upto.to_string()) }) });
        }
        let (start, after) = token("$skiptoken").map_or((self.changes, (i64::MAX, String::new())), |token| (token[0].parse().unwrap(), (token[1].parse().unwrap(), token[2].clone())));
        if start < self.oldest {
            return no(410, "SyncStateNotFound");
        }
        let mut all: Vec<&Letter> = self.letters.iter().filter(|letter| letter.folder == folder && (std::cmp::Reverse(letter.came), &letter.id) > (std::cmp::Reverse(after.0), &after.1)).collect();
        all.sort_by_key(|letter| (std::cmp::Reverse(letter.came), letter.id.clone()));
        let is_more = all.len() > self.habits.page;
        all.truncate(self.habits.page);
        let next = all.last().map(|letter| format!("{start}.{}.{}", letter.came, letter.id.replace('=', "%3D")));
        let value: Vec<Json> = all.into_iter().map(|letter| some(letter.json(), asked)).collect();
        (200, if is_more { json!({ "value": value, "@odata.nextLink": link("skip", next.unwrap()) }) } else { json!({ "value": value, "@odata.deltaLink": link("delta", start.to_string()) }) })
    }

    /// A mail as MIME becomes a draft.
    fn draft(&mut self, folder: &str, body: &str) -> Answer {
        let raw = BASE64_STANDARD.decode(body).unwrap();
        let marker = mime::read(&raw).header("Message-ID").trim_matches(['<', '>']).to_string();
        let thread = self.threads.get(&marker).map_or_else(|| mark(&marker), |(thread, _)| *thread);
        let talk = self.letters.iter().find(|letter| letter.thread == thread).map(|letter| letter.talk.clone()).filter(|_| !self.habits.splits);
        let (id, talk, change, came) = (self.new_id(), talk.unwrap_or_else(|| format!("talk {}", self.numbers)), self.change(), self.now);
        self.letters.push(Letter {
            id: id.clone(), folder: folder.into(), talk, first: marker.clone(), marker, thread, came, seen: true, star: false, draft: true, changed: change, entered: change, raw: Arc::new(raw), files: vec![],
        });
        (201, self.letters.last().unwrap().json())
    }

    pub fn arrive(&mut self, labels: &[&str], thread: Option<u64>, date: i64, raw: Option<Vec<u8>>) -> u64 {
        self.arrived += 1;
        let n = self.arrived;
        let raw = raw.unwrap_or_else(|| {
            let top = format!("Received: from x by mx.mail.example\r\nMessage-ID: <in-{n}@mail.example>\r\nDate: {}\r\nFrom: Ratna <ratna@mail.example>\r\nTo: a@mail.example\r\nSubject: number {n} \"so\"\r\n", day(date, false));
            if n.is_multiple_of(4) {
                format!("{top}Content-Type: multipart/mixed; boundary=\"cut\"\r\n\r\n--cut\r\nContent-Type: text/html\r\n\r\n<p>text {n}</p>\r\n--cut\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"a.pdf\"\r\n\r\nPDF\r\n--cut--\r\n").into()
            } else {
                format!("{top}Content-Type: text/plain; charset=utf-8\r\n\r\ntext {n}, déjà vu\r\n").into()
            }
        });
        let talk = thread.and_then(|thread| self.letters.iter().find(|letter| letter.thread == thread)).map(|letter| letter.talk.clone());
        let is_new = talk.is_none();
        let talk = talk.unwrap_or_else(|| format!("talk of {n}"));
        let thread = thread.filter(|_| !is_new).unwrap_or_else(|| number(&["conversation", &talk]));
        let marker = format!("in-{n}@mail.example");
        let mut wanted = 0;
        for label in labels.iter().filter(|label| **label != "UNREAD") {
            let (id, folder, change) = (self.new_id(), self.folder(&label.replace("Label_", "label_")), self.change());
            self.letters.push(Letter {
                id, folder, talk: talk.clone(), marker: marker.clone(), first: marker.clone(), thread, came: date, seen: !labels.contains(&"UNREAD"), star: false, draft: false, changed: change, entered: change,
                raw: Arc::new(raw.clone()), files: vec![],
            });
            wanted = self.letters.last().unwrap().number();
        }
        wanted
    }
}

impl Graph {
    pub fn new(mut r: Random, now: i64, books: &Path) -> Self {
        let habits = Habits { brief: r.chance(60), page: *r.of(&[1, 3, 50]), few: r.chance(30), splits: r.chance(50), renames: r.chance(50), slow: r.chance(15), trouble: *r.of(&[0, 2, 5, 10]) };
        let mut world = World {
            r, now, habits, folders: vec![], letters: vec![], gone: vec![], changes: 10, oldest: 0, numbers: 0, sent: HashMap::new(), said: HashMap::new(), arrived: 0, threads: HashMap::new(), fuse: None, dead: false,
            books: beside(books, "-books"), word: WORD.into(), out: None, uploads: HashMap::new(), log: vec![],
        };
        for label in ["INBOX", "SENT", "DRAFT", "TRASH", "SPAM", "", "label_1", "label_2"] {
            if !world.habits.few || !label.is_empty() {
                world.folder(label);
            }
        }
        world.make("Outbox", "outbox", "");
        Self { world: Arc::new(Mutex::new(world)), office: None, news: Arc::default(), start: now }
    }

    fn world(&self) -> MutexGuard<'_, World> {
        lock(&self.world)
    }

    fn find<T>(&self, wanted: u64, what: impl FnOnce(&Letter) -> T) -> Option<T> {
        self.world().letters.iter().find(|letter| letter.number() == wanted).map(what)
    }

    /// Without the mails that the program never sees.
    pub fn service() -> Service {
        Service { name: "Invented".into(), user: "a@mail.example".into(), keeps: true, graph: API.into(), ..Service::default() }
    }
}

impl Side for Graph {
    const FAR: bool = false;
    const LABEL: &str = "replace(name, 'label_', 'Label_')";

    fn habits(&self) -> String {
        format!("{:?}", self.world().habits)
    }

    fn set_now(&mut self, now: i64) {
        self.world().now = now;
        LATER.store((now - self.start).cast_unsigned(), Ordering::Relaxed);
    }

    fn wake(&mut self) {
        let path = {
            let mut world = self.world();
            (world.dead, world.fuse) = (false, None);
            world.books.clone()
        };
        let (news, world) = (self.news.clone(), self.world.clone());
        let ask = Box::new(move |request: Request, done: engine::worker::Done| {
            let reply = lock(&world).answer(&request);
            done(reply);
        });
        self.office = Some(Office::open(&path, Self::service(), Secret::Token(WORD.into()), wire::config(Box::new(|_, _| false)), Box::new(move || news.store(true, Ordering::Relaxed)), ask).unwrap());
    }

    fn fuse(&mut self, questions: u32) -> bool {
        self.world().fuse = Some(questions);
        true
    }

    fn is_dead(&self) -> bool {
        self.world().dead
    }

    fn die(&mut self) {
        let path = {
            let mut world = self.world();
            world.fuse = None;
            if !world.dead {
                world.fuse = Some(0);
                world.burn();
            }
            world.books.clone()
        };
        end(self.office.take());
        let _ = std::fs::remove_file(beside(&path, "-shm"));
        for end in ["", "-wal"] {
            let _ = std::fs::rename(beside(&path, &format!("-kept{end}")), beside(&path, end));
        }
    }

    fn call(&mut self, call: &Call, _: Option<usize>) -> Reply {
        let (send, reply) = channel();
        let Some(office) = &self.office else { return Reply::Unsent };
        let call = Call { number: call.number, method: call.method, path: call.path.clone(), body: call.body.clone(), raw: call.raw.clone() };
        office.call(call, false, Box::new(move |reply| drop(send.send(reply))));
        reply.recv_timeout(Duration::from_secs(20)).unwrap_or(Reply::Lost)
    }

    fn has_news(&self) -> bool {
        self.news.swap(false, Ordering::Relaxed)
    }

    fn calm(&mut self) {
        self.world().habits.trouble = 0;
    }

    fn show(&self) -> String {
        let world = self.world();
        let mut text = String::new();
        for folder in &world.folders {
            let mails: Vec<String> = world.letters.iter().filter(|letter| letter.folder == folder.id).map(|letter| format!("{}={:x}{} thread {:x}", letter.id, letter.number(), if letter.seen { "" } else { " unread" }, letter.thread)).collect();
            let _ = writeln!(text, "there {}: {}", folder.name, mails.join(", "));
        }
        let Ok(books) = rusqlite::Connection::open(&world.books) else { return text };
        let rows = books.prepare("SELECT name, low, (SELECT group_concat((SELECT id FROM names WHERE names.uid = places.uid) || '=' || printf('%x', m.id) || ' ' || flags || ' thread ' || printf('%x', m.thread), ', ') FROM places JOIN mails m ON m.n = mail WHERE folder = f.id) FROM folders f")
            .and_then(|mut all| all.query_map([], |row| Ok(format!("here {} low {}: {}", row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, Option<String>>(2)?.unwrap_or_default())))?.collect::<rusqlite::Result<Vec<_>>>());
        text + &rows.map_or_else(|error| error.to_string(), |rows| rows.join("\n"))
    }

    /// It no longer knows how far the program had read.
    fn forget(&mut self) {
        let mut world = self.world();
        world.log.push("it forgets what happened until now".into());
        world.oldest = world.changes + 1;
        world.changes += 1;
    }

    fn arrive(&mut self, labels: &[&str], thread: Option<u64>, date: i64) -> u64 {
        self.world().arrive(labels, thread, date, None)
    }

    fn all(&self) -> Vec<(u64, u64, Labels)> {
        let world = self.world();
        let mut all: BTreeMap<u64, (u64, Vec<(String, &Letter)>)> = BTreeMap::new();
        for letter in &world.letters {
            let label = world.label(&letter.folder);
            if label != "DRAFT" {
                all.entry(letter.number()).or_insert_with(|| (letter.thread, vec![])).1.push((label, letter));
            }
        }
        all.into_iter().map(|(id, (thread, mut there))| {
            // A copy that was thrown away says nothing about the one that was kept.
            let is_away = |label: &str| matches!(label, "TRASH" | "SPAM");
            if there.iter().any(|(label, _)| !is_away(label)) {
                there.retain(|(label, _)| !is_away(label));
            }
            let mut labels: Labels = there.iter().map(|(label, _)| label.clone()).filter(|label| !label.is_empty()).collect();
            if labels.contains("TRASH") {
                labels.remove("SPAM");
            }
            labels.extend(there.iter().any(|(_, letter)| !letter.seen).then(|| "UNREAD".to_string()));
            labels.extend(there.iter().any(|(_, letter)| letter.star).then(|| "STARRED".to_string()));
            (id, thread, labels)
        }).collect()
    }

    fn change(&mut self, wanted: u64, label: &str, on: bool) {
        let mut world = self.world();
        let ids: Vec<String> = world.letters.iter().filter(|letter| letter.number() == wanted).map(|letter| letter.id.clone()).collect();
        if let "UNREAD" | "STARRED" = label {
            for id in ids {
                let change = world.change();
                let letter = world.letters.iter_mut().find(|letter| letter.id == id).unwrap();
                letter.changed = change;
                if label == "UNREAD" { letter.seen = !on } else { letter.star = on }
            }
            return;
        }
        let Some((first, rest)) = ids.split_first() else { return };
        rest.iter().for_each(|id| world.erase(id));
        let to = world.folder(&if on { label } else { "" }.replace("Label_", "label_"));
        world.go(first, &to);
    }

    fn erase(&mut self, wanted: u64) {
        let mut world = self.world();
        let ids: Vec<String> = world.letters.iter().filter(|letter| letter.number() == wanted).map(|letter| letter.id.clone()).collect();
        ids.iter().for_each(|id| world.erase(id));
    }

    fn drops(&self) -> bool {
        false
    }

    fn is_steady(&self) -> bool {
        true
    }

    fn is_since(&self, wanted: u64, time: i64) -> bool {
        self.find(wanted, |letter| letter.came >= time).unwrap_or(true)
    }

    fn has_file(&self, wanted: u64) -> bool {
        self.find(wanted, |letter| !letter.all_files().is_empty()).unwrap_or(false)
    }

    fn drafts_of(&self, wanted: &str) -> Vec<String> {
        self.world().letters.iter().filter(|letter| letter.draft && letter.first == wanted).map(Letter::body).collect()
    }

    fn drafts(&self) -> Option<usize> {
        Some(self.world().letters.iter().filter(|letter| letter.draft).count())
    }

    fn sent(&self, marker: &str) -> (u32, String) {
        let world = self.world();
        (world.sent.get(marker).copied().unwrap_or(0), world.said.get(marker).cloned().unwrap_or_default())
    }

    fn letter(&mut self, marker: &str, words: &str, answers: Option<u64>) -> Vec<u8> {
        let mut world = self.world();
        if let Some(wanted) = answers {
            // It may be gone by now, and the window still knows to what this is an answer.
            let first = world.letters.iter().find(|letter| letter.thread == wanted).map(|letter| letter.first.clone());
            world.threads.insert(marker.into(), (wanted, first.unwrap_or_default()));
        }
        let answers = world.threads.get(marker).filter(|(_, first)| !first.is_empty()).map_or(String::new(), |(_, first)| format!("References: <{first}>\r\nIn-Reply-To: <{first}>\r\n"));
        format!("Message-ID: <{marker}>\r\nDate: {}\r\nFrom: a@mail.example\r\nTo: b@mail.example\r\nBcc: c@mail.example\r\nSubject: from me\r\n{answers}Content-Type: text/plain\r\n\r\n{words}\r\n", day(world.now, false)).into_bytes()
    }

    fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.world().log)
    }
}

impl Drop for Graph {
    fn drop(&mut self) {
        end(self.office.take());
        let books = self.world().books.clone();
        for end in ["", "-wal", "-shm", "-kept", "-kept-wal"] {
            let _ = std::fs::remove_file(beside(&books, end));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io::Write as _;
    use std::rc::Rc;

    use engine::imap::Pass;
    use engine::imap::find::{MICROSOFT, MICROSOFT_IMAP, Why};
    use engine::microsoft::Way;
    use engine::worker::{Event, Tell};

    use super::*;
    use crate::imap::tests::{App, news, settle};

    #[test]
    fn whatever_goes_wrong_the_mail_is_the_same_on_both_sides() {
        let dir = std::env::temp_dir().join(format!("graph-seeds-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // The ones that once went wrong, and some more.
        for seed in [86, 1002, 1017, 1217, 1245, 1313, 1319, 1479, 3063, 3147, 3957, 3076, 20209].into_iter().chain(1..12) {
            let bad = crate::run(seed, &dir, false, Graph::new).bad;
            assert!(bad.is_empty(), "seed {seed}: {}", bad.join("; "));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    struct Signed {
        app: App,
        world: Arc<Mutex<World>>,
        /// What was asked at the page that gives the keys.
        asked: Rc<RefCell<Vec<String>>>,
        /// Whether there is a mailbox, and what the page gives next.
        has: Rc<RefCell<bool>>,
        scope: Rc<RefCell<&'static str>>,
        kept: Rc<RefCell<engine::worker::Keys>>,
        dir: PathBuf,
    }

    const GRANTED: &str = "openid https://graph.microsoft.com/Mail.ReadWrite https://graph.microsoft.com/Mail.Send";

    fn signed(name: &str, kept: &[(&str, String)]) -> Signed {
        let dir = std::env::temp_dir().join(format!("graph-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let kept = Rc::new(RefCell::new(kept.iter().map(|(address, key)| (address.to_string(), key.clone())).collect::<engine::worker::Keys>()));
        let (world, asked) = (Graph::new(Random(5), engine::when::now() as i64 * 1000, &dir.join("side")).world.clone(), Rc::<RefCell<Vec<String>>>::default());
        {
            let mut world = lock(&world);
            world.habits = Habits { brief: true, page: 50, few: false, splits: true, renames: true, slow: false, trouble: 0 };
        }
        let (has, scope) = (Rc::new(RefCell::new(true)), Rc::new(RefCell::new(GRANTED)));
        let send = {
            let (world, asked, has, scope) = (world.clone(), asked.clone(), has.clone(), scope.clone());
            move |request: Request, done: engine::worker::Done| {
                if request.url == "https://login.example/token" {
                    asked.borrow_mut().push(plain(&String::from_utf8(request.body.unwrap()).unwrap()));
                    let who = BASE64_STANDARD.encode(r#"{"preferred_username":"a@mail.example","tid":"9188040d-6c67-4c5b-b112-36a304b66dad"}"#).replace('=', "");
                    let (n, scope) = (asked.borrow().len(), scope.borrow());
                    lock(&world).word = format!("hour {n}");
                    done(if scope.is_empty() {
                        Reply::Answer(400, br#"{"error":"invalid_grant"}"#.to_vec())
                    } else {
                        Reply::Answer(200, format!(r#"{{"access_token":"hour {n}","expires_in":3600,"refresh_token":"key {n}","id_token":"x.{who}.y","scope":"{scope}"}}"#).into())
                    });
                } else if !request.url.starts_with(API) && !request.url.starts_with("https://upload.example/") {
                    done(Reply::Unsent);
                } else if *has.borrow() {
                    let reply = lock(&world).answer(&request);
                    done(reply);
                } else {
                    done(Reply::Answer(404, br#"{"error":{"code":"MailboxNotEnabledForRESTAPI","message":"The mailbox is not there."}}"#.to_vec()));
                }
            }
        };
        let microsoft = microsoft();
        Signed { app: App::at(&dir, &kept, Some(microsoft), Box::new(send)), world, asked, has, scope, kept, dir }
    }

    fn microsoft() -> engine::microsoft::Microsoft {
        serde_json::from_str(&format!(r#"{{"client_id":"ours","page":"https://login.example","api":"{API}"}}"#)).unwrap()
    }

    impl Signed {
        fn sign_in(&self, way: Way) {
            // The browser comes back with the code.
            let door = microsoft().door(way, None, &[7; 48], |_| [7; 32]).unwrap();
            let page = plain(&door.page);
            let of = |name: &str| page.split(['?', '&']).find_map(|one| one.strip_prefix(name)?.strip_prefix('=')).unwrap().to_string();
            let (here, state) = (of("redirect_uri"), of("state"));
            let door = std::thread::spawn(move || door.wait());
            let mut browser = std::net::TcpStream::connect(here.strip_prefix("http://").unwrap()).unwrap();
            write!(browser, "GET /?code=once&state={state} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
            let from = browser.peer_addr().unwrap();
            let answer = std::io::read_to_string(browser).unwrap();
            assert!(answer.contains("Location: https://mailwoot.com/signed-in/"), "{here} at {from} said: {answer}");
            let code = door.join().unwrap().unwrap().unwrap();
            self.app.send(Event::Admit(microsoft(), way, code));
        }
    }

    #[test]
    fn whoever_signs_in_at_microsoft_has_their_mail_without_a_setting() {
        let mut here = signed("in", &[]);
        for n in 0..3 {
            lock(&here.world).arrive(&["INBOX"], None, 1_700_000_000_000 + n, None);
        }
        // Somebody with a name at Microsoft and no mailbox reads that.
        *here.has.borrow_mut() = false;
        here.sign_in(Way::Graph);
        here.app.until("the answer that there is no mailbox", 1, |tell| matches!(tell, Tell::NotJoined(_, Why::Homeless(_))).then_some(()));
        assert!(here.kept.borrow().is_empty());

        *here.has.borrow_mut() = true;
        here.sign_in(Way::Graph);
        here.app.until("the mail", 1, |tell| (!news(tell)?.changed.is_empty()).then_some(()));
        let pass = Pass::read(&here.kept.borrow()["a@mail.example"]).unwrap();
        assert!(pass.service.name == MICROSOFT && pass.service.graph == API && pass.word.is_empty() && pass.key == "key 2", "{:?}", pass.service);
        assert!(here.asked.borrow().iter().all(|asked| asked.starts_with("grant_type=authorization_code") && asked.contains("https://graph.microsoft.com/Mail.ReadWrite")), "{:?}", here.asked.borrow());

        // The hour is over: the next key comes before the service refuses this one.
        here.app.now += 3_600_000;
        lock(&here.world).arrive(&["INBOX"], None, here.app.now, None);
        here.app.until("mail in the second hour", 50, |tell| (!news(tell)?.changed.is_empty()).then_some(()));
        assert!(here.asked.borrow()[2].starts_with("grant_type=refresh_token&refresh_token=key 2&client_id=ours&scope="), "{:?}", here.asked.borrow());

        // The person took the approval back.
        *here.scope.borrow_mut() = "";
        lock(&here.world).word = "nothing".into();
        let address = here.app.until("the question to sign in", 100, |tell| if let Tell::SignIn(address) = tell { Some(address.clone()) } else { None });
        assert_eq!(address, "a@mail.example");
        std::fs::remove_dir_all(&here.dir).unwrap();
    }

    #[test]
    fn whoever_takes_less_than_the_mail_is_told_so() {
        let mut here = signed("less", &[]);
        *here.scope.borrow_mut() = "openid https://graph.microsoft.com/Mail.Send";
        here.sign_in(Way::Graph);
        here.app.until("the answer that it is not enough", 1, |tell| matches!(tell, Tell::NotSignedIn(why) if why.contains("accept")).then_some(()));
        assert!(here.kept.borrow().is_empty());
        std::fs::remove_dir_all(&here.dir).unwrap();
    }

    #[test]
    fn an_account_goes_from_imap_to_graph_when_the_person_signs_in_again() {
        let host = || engine::imap::Host { name: "127.0.0.1".into(), port: 9, guard: engine::imap::Guard::None };
        let old = Service { name: MICROSOFT_IMAP.into(), user: "a@mail.example".into(), incoming: host(), outgoing: host(), keeps: true, ..Service::default() };
        let mut here = signed("over", &[("a@mail.example", Pass { service: old, word: String::new(), key: "old".into() }.text())]);
        settle(&mut here.app);
        lock(&here.world).arrive(&["INBOX"], None, 1_700_000_000_000, None);
        here.sign_in(Way::Graph);
        here.app.until("the mail", 1, |tell| (!news(tell)?.changed.is_empty()).then_some(()));
        assert_eq!(Pass::read(&here.kept.borrow()["a@mail.example"]).unwrap().service.graph, API);
        let accounts = here.app.store.accounts().unwrap();
        assert!(accounts.len() == 1 && accounts[0].service == MICROSOFT, "{:?}", accounts.iter().map(|one| &one.service).collect::<Vec<_>>());
        std::fs::remove_dir_all(&here.dir).unwrap();
    }

    /// Larger than one question may be, so its files go apart from it.
    #[test]
    fn a_draft_with_large_files_arrives_whole() {
        let mut side = Graph::new(Random(5), 1_800_000_000_000, &std::env::temp_dir().join(format!("graph-large-{}", std::process::id())));
        side.calm();
        side.wake();
        let file = |name: &str, size: usize| {
            let text: String = (0..size).map(|n| char::from(b'a' + (n * 7 % 26) as u8)).collect();
            let lines: Vec<String> = BASE64_STANDARD.encode(&text).as_bytes().chunks(76).map(|line| String::from_utf8(line.to_vec()).unwrap()).collect();
            (format!("--cut\r\nContent-Type: application/pdf; name=\"{name}\"\r\nContent-Disposition: attachment; filename=\"{name}\"\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n", lines.join("\r\n")), text)
        };
        let ((small, small_text), (large, large_text)) = (file("small.pdf", 400_000), file("large.pdf", 7_500_000));
        let raw = format!("Message-ID: <big@mail.example>\r\nFrom: a@mail.example\r\nTo: b@mail.example\r\nBcc: c@mail.example\r\nSubject: large\r\nContent-Type: multipart/mixed; boundary=\"cut\"\r\n\r\n--cut\r\nContent-Type: text/plain\r\n\r\nHello\r\n{small}{large}--cut--\r\n");
        let call = Call { number: 1, method: Method::Post, path: "drafts".into(), body: Some("{}".into()), raw: Some(raw.into_bytes()) };
        assert!(matches!(side.call(&call, None), Reply::Answer(200, _)), "{}", side.log().join("\n"));
        let world = side.world();
        let [letter] = &world.letters[..] else { panic!("one draft and not {}", world.letters.len()) };
        let files: BTreeMap<String, Vec<u8>> = letter.all_files().into_iter().map(|(name, _, bytes)| (name, bytes)).collect();
        assert!(files.len() == 2 && files["small.pdf"] == small_text.into_bytes() && files["large.pdf"] == large_text.into_bytes(), "{:?}", files.iter().map(|(name, bytes)| (name, bytes.len())).collect::<Vec<_>>());
        assert_eq!(letter.body(), "Hello");
    }
}
