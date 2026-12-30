//! An invented Gmail: the few calls that the engine makes, with the habits that Gmail has or may have.
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use base64::Engine;
use engine::sync::{Call, Method, Reply};
use serde_json::{Value, json};

use crate::mime;

pub struct Random(pub u64);

impl Random {
    pub fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % n.max(1)
    }

    pub fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    pub fn of<'a, T>(&mut self, list: &'a [T]) -> &'a T {
        &list[self.below(list.len() as u64) as usize]
    }
}

pub type Labels = BTreeSet<String>;

/// How a mail is from the time `seen` on, for everyone who asks. `None` when it was deleted for good.
struct State {
    seen: i64,
    history: u64,
    labels: Option<Labels>,
}

struct Mail {
    thread: u64,
    date: i64,
    marker: String,
    /// What the person wrote, for mails of the outbox.
    text: String,
    states: Vec<State>,
}

enum What {
    Added,
    Deleted,
    Labels(Vec<String>, Vec<String>),
}

struct Record {
    id: u64,
    seen: i64,
    mail: u64,
    what: What,
}

/// What nobody knows about Gmail for sure, or what differs between accounts. Each trial draws its own.
#[derive(Debug)]
pub struct Habits {
    /// Changes show up for readers after up to so many milliseconds, our own too.
    lag: u64,
    /// The newest history number is given out before the changes up to it can be read.
    early: bool,
    /// Mail that goes to Trash or Spam leaves the Inbox by itself, and loses the person's labels.
    pub drops: bool,
    /// Adding and taking off in one call makes two records.
    two: bool,
    /// A page holds so many.
    page: usize,
    /// One unknown mail makes Gmail refuse the whole batch.
    strict: bool,
    /// Percent of changes that get an OK and are not made.
    pub lies: u64,
    /// The list of mails forgets its page numbers.
    forgets: bool,
    /// The head of a mail comes without its first words, which Gmail's description of `format=metadata` does not promise.
    pub terse: bool,
    /// Gmail never lets a call change the labels of this mail.
    pub fixed: u64,
}

pub struct Gmail {
    pub r: Random,
    pub now: i64,
    address: String,
    pub habits: Habits,
    mails: BTreeMap<u64, Mail>,
    records: Vec<Record>,
    drafts: BTreeMap<String, u64>,
    /// The person's own labels: Gmail's name and theirs.
    pub own: BTreeMap<String, String>,
    /// How often each mail went out to its recipients.
    pub sent: HashMap<String, u32>,
    /// The texts of the drafts and of the sent mails, by their markers.
    pub said: HashMap<String, String>,
    next: u64,
    history: u64,
    /// Older records are gone.
    oldest: u64,
    /// How often in a row, for each label of each mail.
    lied: HashMap<(u64, String), u32>,
    /// What was asked in the last minute, in Gmail's units.
    asked: VecDeque<(i64, u32)>,
}

/// What Gmail allows an account in a minute.
const MINUTE: u32 = 6_000;

/// What a call costs: https://developers.google.com/workspace/gmail/api/reference/quota
fn price(call: &Call) -> u32 {
    let (path, query) = call.path.split_once('?').unwrap_or((&call.path, ""));
    let whole = !query.contains("format=metadata") && !query.contains("format=minimal");
    match (call.method, &path.split('/').collect::<Vec<_>>()[..]) {
        (_, ["profile" | "labels", ..]) => 1,
        (_, ["history"]) => 2,
        (Method::Get, ["messages"]) => 5,
        (Method::Get, ["messages", _]) => if whole { 60 } else { 20 },
        (Method::Get, ["threads", _]) => if whole { 120 } else { 40 },
        (_, ["messages", "batchModify"]) => 50,
        (_, ["messages", _, "modify"]) => 5,
        (_, ["messages", _, "attachments", _]) => 5,
        _ => 25,
    }
}

pub const OWN: [&str; 2] = ["Label_1", "Label_2"];

fn set(names: &[&str]) -> Labels {
    names.iter().map(|name| (*name).into()).collect()
}

impl Gmail {
    pub fn new(mut r: Random, now: i64) -> Self {
        let habits = Habits {
            lag: *r.of(&[0, 0, 300, 5_000, 20_000]), early: r.chance(50), drops: r.chance(50), two: r.chance(50), page: *r.of(&[1, 2, 3, 100]), strict: r.chance(50),
            lies: *r.of(&[0, 0, 20]), forgets: r.chance(20), terse: r.chance(50), fixed: 0,
        };
        Self { r, now, address: String::new(), habits, mails: BTreeMap::new(), records: vec![], drafts: BTreeMap::new(), own: OWN.map(|id| (id.into(), id.to_lowercase())).into(), sent: HashMap::new(), said: HashMap::new(), next: 0x18f0_0000_0000, history: 1000, oldest: 0, lied: HashMap::new(), asked: VecDeque::new() }
    }

    /// Without surprises, for trials of what is around the engine.
    pub fn honest(r: Random, now: i64, address: &str) -> Self {
        let habits = Habits { lag: 0, early: false, drops: true, two: false, page: 500, strict: false, lies: 0, forgets: false, terse: false, fixed: 0 };
        Self { habits, address: address.into(), ..Self::new(r, now) }
    }

    /// As `call`, for an account that may not ask for more in a minute than Gmail allows.
    pub fn metered(&mut self, call: &Call) -> Reply {
        while self.asked.front().is_some_and(|(at, _)| *at <= self.now - 60_000) {
            self.asked.pop_front();
        }
        let price = price(call);
        if self.asked.iter().map(|(_, units)| units).sum::<u32>() + price > MINUTE {
            return Reply::Answer(403, br#"{"error":{"code":403,"errors":[{"reason":"rateLimitExceeded"}],"message":"Quota exceeded for quota metric 'Queries'"}}"#.to_vec());
        }
        self.asked.push_back((self.now, price));
        self.call(call, None)
    }

    pub fn calm(&mut self) {
        (self.habits.lies, self.habits.forgets) = (0, false);
    }

    /// The Mac was off for so long that Gmail dropped its records.
    pub fn forget(&mut self) {
        self.oldest = self.history;
    }

    pub fn arrive(&mut self, labels: &[&str], marker: &str, thread: Option<u64>) -> u64 {
        self.next += 1 + self.r.below(1 << 20);
        self.history += 1 + self.r.below(3);
        let (id, seen) = (self.next, self.now + self.r.below(self.habits.lag + 1) as i64);
        self.records.push(Record { id: self.history, seen, mail: id, what: What::Added });
        let state = State { seen, history: self.history, labels: Some(set(labels)) };
        let own = mime::header(marker, "Message-ID");
        let own = if own.is_empty() { marker.split('#').next().unwrap_or_default() } else { own.trim_matches(['<', '>']) };
        self.mails.insert(id, Mail { thread: thread.unwrap_or(id), date: self.now, marker: own.into(), text: marker.into(), states: vec![state] });
        id
    }

    /// The conversation of the newest mail with this subject.
    pub fn thread_of(&self, subject: &str) -> Option<u64> {
        self.mails.iter().filter(|(_, mail)| mime::header(&mail.text, "Subject") == subject).max_by_key(|(id, _)| **id).map(|(_, mail)| mail.thread)
    }

    /// Every mail that is there, for a look from outside: its number, its labels and its subject.
    pub fn told(&self) -> Value {
        let mails: Vec<Value> = self.all().into_iter().map(|(id, _, labels)| {
            let text = &self.mails[&id].text;
            json!({ "id": format!("{id:x}"), "labels": labels, "subject": mime::header(text, "Subject"), "to": mime::header(text, "To"), "from": mime::header(text, "From") })
        }).collect();
        json!({ "address": self.address, "labels": self.own, "mails": mails, "sent": self.sent.values().sum::<u32>() })
    }

    /// Makes a mail that has arrived one of the drafts.
    pub fn keep_draft(&mut self, id: u64) {
        self.drafts.insert(format!("r{id}"), id);
    }

    /// Another program of the person leaves a draft.
    pub fn keep_new_draft(&mut self, raw: &str) {
        let id = self.arrive(&["DRAFT"], raw, None);
        self.keep_draft(id);
    }

    /// Gmail's guide: "You can't apply labels to draft messages."
    fn is_draft(&self, id: u64) -> bool {
        self.drafts.values().any(|draft| *draft == id)
    }

    pub fn labels(&self, id: u64) -> Option<&Labels> {
        self.mails.get(&id)?.states.last()?.labels.as_ref()
    }

    pub fn all(&self) -> Vec<(u64, u64, &Labels)> {
        self.mails.iter().filter_map(|(id, mail)| Some((*id, mail.thread, mail.states.last()?.labels.as_ref()?))).collect()
    }

    /// Whether Gmail refuses to send this mail: by its marker, or because its text says so.
    fn never_leaves(&self, id: u64) -> bool {
        let mail = &self.mails[&id];
        mail.marker.starts_with("refused") || engine::message::unpacked(mail.text.as_bytes()).is_some_and(|(_, (_, letter), _)| letter.html.contains("refused.example"))
    }

    /// The texts of all drafts with this marker.
    pub fn drafts_of(&self, marker: &str) -> Vec<&str> {
        self.drafts.values().map(|id| &self.mails[id]).filter(|mail| mail.marker == marker).map(|mail| &*mail.text).collect()
    }

    fn state(&mut self, id: u64, labels: Option<Labels>) {
        self.history += 1 + self.r.below(3);
        let lag = self.r.below(self.habits.lag + 1) as i64;
        let (history, now) = (self.history, self.now);
        let states = &mut self.mails.get_mut(&id).expect("a known mail").states;
        // What happens to one mail is seen in the order in which it happened.
        let seen = (now + lag).max(states.last().map_or(0, |state| state.seen));
        states.push(State { seen, history, labels });
    }

    /// Changes labels as the person would on another device, or as a call does.
    pub fn change(&mut self, id: u64, add: &[String], remove: &[String]) {
        let Some(old) = self.labels(id).cloned() else { return };
        let mut new: Labels = old.iter().filter(|label| !remove.contains(label)).cloned().collect();
        new.extend(add.iter().cloned());
        let away = |labels: &Labels| labels.contains("TRASH") || labels.contains("SPAM");
        if self.habits.drops && away(&new) && !away(&old) {
            new.retain(|label| label != "INBOX" && !label.starts_with("Label_"));
        }
        let (added, removed): (Vec<_>, Vec<_>) = (new.difference(&old).cloned().collect(), old.difference(&new).cloned().collect());
        if added.is_empty() && removed.is_empty() {
            return;
        }
        let steps = if self.habits.two && !added.is_empty() && !removed.is_empty() {
            vec![(old.union(&new).cloned().collect(), added, vec![]), (new, vec![], removed)]
        } else {
            vec![(new, added, removed)]
        };
        for (labels, added, removed) in steps {
            self.state(id, Some(labels));
            let state = self.mails[&id].states.last().expect("just added");
            self.records.push(Record { id: state.history, seen: state.seen, mail: id, what: What::Labels(added, removed) });
        }
    }

    pub fn erase(&mut self, id: u64) {
        self.drafts.retain(|_, mail| *mail != id);
        self.state(id, None);
        let state = self.mails[&id].states.last().expect("just added");
        self.records.push(Record { id: state.history, seen: state.seen, mail: id, what: What::Deleted });
    }

    /// What a reader sees now.
    fn view(&self, id: u64) -> Option<(&Mail, &State)> {
        let mail = self.mails.get(&id)?;
        let state = mail.states.iter().rfind(|state| state.seen <= self.now)?;
        state.labels.is_some().then_some((mail, state))
    }

    /// Some of the plain mails that arrive have a file. What the program wrote is as it wrote it.
    pub fn has_file(&self, id: u64) -> bool {
        let text = &self.mails[&id].text;
        if mime::header(text, "Message-ID").is_empty() { id.is_multiple_of(4) && !text.contains("@mail.example#") } else { !mime::read(text).1.is_empty() }
    }

    /// Gmail does not give the text of this one.
    pub fn is_refused(&self, id: u64) -> bool {
        self.mails.get(&id).is_some_and(|mail| !mime::header(&mail.text, "X-Refused").is_empty())
    }

    pub fn is_since(&self, id: u64, time: i64) -> bool {
        self.mails[&id].date >= time
    }

    /// The mail came at another time than its place in the list says.
    pub fn date(&mut self, id: u64, date: i64) {
        self.mails.get_mut(&id).expect("a mail").date = date;
    }

    /// Without `whole` it is what `format=metadata` gives.
    fn json(&self, id: u64, whole: bool) -> Value {
        let mut mail = self.all_of(id);
        if !whole && let Some(payload) = mail["payload"].as_object_mut() {
            payload.retain(|name, _| ["mimeType", "headers"].contains(&name.as_str()));
            if self.habits.terse && let Some(mail) = mail.as_object_mut() {
                mail.remove("snippet");
            }
        }
        mail
    }

    fn all_of(&self, id: u64) -> Value {
        let Some((mail, state)) = self.view(id) else { return Value::Null };
        if !mime::header(&mail.text, "Message-ID").is_empty() {
            return json!({
                "id": format!("{id:x}"), "threadId": format!("{:x}", mail.thread), "labelIds": state.labels, "historyId": state.history.to_string(), "internalDate": mail.date.to_string(),
                "payload": mime::read(&mail.text).0,
            });
        }
        let text = base64::engine::general_purpose::URL_SAFE.encode(format!("<p>text {id}</p>"));
        let mut parts = vec![json!({ "mimeType": "text/html", "body": { "data": text } })];
        if self.has_file(id) {
            parts.push(json!({ "mimeType": "application/pdf", "filename": "offer.pdf", "body": { "attachmentId": "file0", "size": 5 } }));
        }
        json!({
            "id": format!("{id:x}"), "threadId": format!("{:x}", mail.thread), "labelIds": state.labels, "historyId": state.history.to_string(), "internalDate": mail.date.to_string(),
            "snippet": "text", "payload": { "mimeType": "multipart/mixed", "headers": [{ "name": "From", "value": "Ratna <ratna@mail.example>" }, { "name": "Subject", "value": format!("number {id}") }], "parts": parts },
        })
    }

    /// Carries out a call. `part` is how many mails of a batch are done before Gmail stumbles.
    pub fn call(&mut self, call: &Call, part: Option<usize>) -> Reply {
        let (path, query) = call.path.split_once('?').unwrap_or((&call.path, ""));
        let ask = |name: &str| query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='));
        let body: Value = call.body.as_ref().map_or(Value::Null, |body| serde_json::from_str(body).expect("the engine writes JSON"));
        let raw = call.raw.as_ref().map(|raw| std::str::from_utf8(raw).expect("the trial writes text"));
        let names = |name: &str| -> Vec<String> { body[name].as_array().map_or(vec![], |list| list.iter().map(|label| label.as_str().unwrap().into()).collect()) };
        let ok = |value: Value| Reply::Answer(200, value.to_string().into_bytes());
        let no = |code: u16| Reply::Answer(code, format!(r#"{{"error":{{"code":{code}}}}}"#).into_bytes());
        let parts: Vec<&str> = path.split('/').collect();
        let hex = |text: &str| u64::from_str_radix(text, 16).unwrap_or(0);
        match (call.method, &parts[..]) {
            (Method::Get, ["profile"]) => ok(json!({ "emailAddress": self.address, "historyId": self.top().to_string() })),
            (Method::Get, ["labels"]) => {
                let all = ["INBOX", "SENT"].iter().map(|id| (*id, *id)).chain(self.own.iter().map(|(id, name)| (id.as_str(), name.as_str())));
                ok(json!({ "labels": all.map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>() }))
            }
            (Method::Post, ["labels"]) => {
                let (id, name) = (format!("Label_{}", self.own.len() + 1), body["name"].as_str().unwrap().to_string());
                if self.own.values().any(|own| *own == name) {
                    return Reply::Answer(409, br#"{"error":{"message":"Label name exists or conflicts"}}"#.to_vec());
                }
                self.own.insert(id.clone(), name);
                ok(json!({ "id": id, "name": body["name"] }))
            }
            (Method::Patch, ["labels", id]) => {
                self.own.insert((*id).into(), body["name"].as_str().unwrap().into());
                ok(json!({ "id": id }))
            }
            // Its mails lose it without a record of that, which is the worse of the two things that Gmail may do.
            (Method::Delete, ["labels", id]) => {
                self.own.remove(*id);
                self.mails.values_mut().flat_map(|mail| &mut mail.states).filter_map(|state| state.labels.as_mut()).for_each(|labels| _ = labels.remove(*id));
                Reply::Answer(204, vec![])
            }
            (Method::Get, ["messages"]) => {
                if ask("pageToken").is_some() && self.habits.forgets && self.r.chance(10) {
                    return no(400);
                }
                let below = ask("pageToken").map_or(u64::MAX, hex);
                let label = ask("labelIds");
                let text = ask("q");
                // Enough of the language of searches for one word, or for a choice of words in brackets.
                let named = |text: &str, marker: &str| text.trim_start_matches("rfc822msgid:").replace("%28", " ").replace("%29", " ").replace("%20", " ").split(' ').any(|word| word == marker);
                let old = text.and_then(|text| text.strip_prefix("has:attachment%20before:")).map(|before| before.parse::<i64>().expect("a time") * 1000);
                let fits = |id: &u64| old.is_none_or(|before| self.has_file(*id) && !self.is_since(*id, before)) && text.is_none_or(|text| old.is_some() || named(text, &self.mails[id].marker)) && self.view(*id).is_some_and(|(_, state)| label.is_none_or(|label| state.labels.as_ref().unwrap().contains(label)));
                let found: Vec<u64> = self.mails.keys().rev().copied().filter(|id| *id < below && fits(id)).take(self.habits.page + 1).collect();
                let page = &found[..found.len().min(self.habits.page)];
                let more = (found.len() > page.len()).then(|| format!("{:x}", page[page.len() - 1]));
                ok(json!({ "messages": page.iter().map(|id| json!({ "id": format!("{id:x}"), "threadId": format!("{:x}", self.mails[id].thread) })).collect::<Vec<_>>(), "nextPageToken": more }))
            }
            // A mail of another program, which nobody sends.
            (Method::Post, ["messages"]) => {
                assert_eq!(ask("internalDateSource"), Some("dateHeader"));
                let labels = names("labelIds");
                assert!(labels.iter().all(|label| label == "STARRED" || self.own.contains_key(label)), "{labels:?}");
                let id = self.arrive(&labels.iter().map(String::as_str).collect::<Vec<_>>(), raw.expect("the mail itself"), None);
                ok(json!({ "id": format!("{id:x}") }))
            }
            (Method::Get, ["messages", id]) if ask("format") == Some("raw") => match self.view(hex(id)) {
                Some((mail, _)) => ok(json!({ "raw": base64::engine::general_purpose::URL_SAFE.encode(&mail.text) })),
                None => no(404),
            },
            (Method::Get, ["messages", id, "attachments", name]) => {
                let files = self.view(hex(id)).map(|(mail, _)| mime::read(&mail.text).1).unwrap_or_default();
                match name.strip_prefix("file").and_then(|n| files.get(n.parse::<usize>().ok()?)) {
                    Some(file) => ok(json!({ "size": file.len(), "data": base64::engine::general_purpose::URL_SAFE.encode(file) })),
                    None => no(404),
                }
            }
            (Method::Get, ["messages", id]) => match self.view(hex(id)) {
                Some(_) => ok(self.json(hex(id), ask("format") != Some("metadata"))),
                None => no(404),
            },
            (Method::Post, ["messages", "batchModify"]) => {
                let ids: Vec<u64> = names("ids").iter().map(|id| hex(id)).collect();
                if ids.contains(&self.habits.fixed) || ids.iter().any(|id| self.is_draft(*id)) || self.habits.strict && ids.iter().any(|id| self.labels(*id).is_none()) {
                    return no(400);
                }
                if self.lies(&ids, &[names("addLabelIds"), names("removeLabelIds")].concat()) {
                    return Reply::Answer(204, vec![]);
                }
                for id in &ids[..part.unwrap_or(ids.len()).min(ids.len())] {
                    self.change(*id, &names("addLabelIds"), &names("removeLabelIds"));
                }
                Reply::Answer(204, vec![])
            }
            (Method::Post, ["messages", id, "modify"]) => {
                let id = hex(id);
                if self.labels(id).is_none() {
                    return no(404);
                }
                if id == self.habits.fixed || self.is_draft(id) {
                    return no(400);
                }
                if !self.lies(&[id], &[names("addLabelIds"), names("removeLabelIds")].concat()) {
                    self.change(id, &names("addLabelIds"), &names("removeLabelIds"));
                }
                ok(json!({ "id": format!("{id:x}") }))
            }
            (Method::Get, ["history"]) => {
                let start: u64 = ask("startHistoryId").and_then(|start| start.parse().ok()).expect("a start");
                if start < self.oldest {
                    return no(404);
                }
                let after = ask("pageToken").map_or(start, |page| page.parse().expect("our own page"));
                let mut seen: Vec<&Record> = self.records.iter().filter(|record| record.id > after && record.seen <= self.now).collect();
                seen.sort_by_key(|record| record.id);
                let more = seen.len() > self.habits.page;
                seen.truncate(self.habits.page);
                let list: Vec<Value> = seen.iter().map(|record| {
                    let message = json!({ "id": format!("{:x}", record.mail), "threadId": "1" });
                    let mut entry = json!({ "id": record.id.to_string(), "messages": [message] });
                    match &record.what {
                        What::Added => entry["messagesAdded"] = json!([{ "message": message }]),
                        What::Deleted => entry["messagesDeleted"] = json!([{ "message": message }]),
                        What::Labels(added, removed) => {
                            for (name, labels) in [("labelsAdded", added), ("labelsRemoved", removed)] {
                                if !labels.is_empty() {
                                    entry[name] = json!([{ "message": message, "labelIds": labels }]);
                                }
                            }
                        }
                    }
                    entry
                }).collect();
                ok(json!({ "history": list, "historyId": self.top().to_string(), "nextPageToken": more.then(|| seen[seen.len() - 1].id.to_string()) }))
            }
            (Method::Post, ["drafts"]) => {
                // A conversation that is gone takes no more mail.
                if body["message"]["threadId"].as_str().map(hex).is_some_and(|thread| !self.mails.iter().any(|(id, mail)| mail.thread == thread && self.labels(*id).is_some())) {
                    return no(404);
                }
                let id = self.arrive(&["DRAFT"], raw.expect("a mail for the draft"), body["message"]["threadId"].as_str().map(hex));
                let draft = format!("r{id}");
                self.drafts.insert(draft.clone(), id);
                ok(json!({ "id": draft, "message": { "id": format!("{id:x}"), "threadId": format!("{:x}", self.mails[&id].thread) } }))
            }
            (Method::Put, ["drafts", draft]) => match self.drafts.get(*draft).copied() {
                Some(old) => {
                    let thread = self.mails[&old].thread;
                    self.erase(old);
                    let id = self.arrive(&["DRAFT"], raw.expect("a mail for the draft"), Some(thread));
                    self.drafts.insert((*draft).into(), id);
                    ok(json!({ "id": draft, "message": { "id": format!("{id:x}"), "threadId": format!("{thread:x}") } }))
                }
                None => no(404),
            },
            // A mail that Gmail will never send.
            (Method::Post, ["drafts", "send"]) if self.drafts.get(body["id"].as_str().unwrap()).is_some_and(|id| self.never_leaves(*id)) => {
                Reply::Answer(400, json!({ "error": { "code": 400, "message": "Invalid To header" } }).to_string().into_bytes())
            }
            (Method::Post, ["drafts", "send"]) => match self.drafts.remove(body["id"].as_str().unwrap()) {
                Some(id) => {
                    let (marker, thread) = (self.mails[&id].marker.clone(), self.mails[&id].thread);
                    *self.sent.entry(marker.clone()).or_default() += 1;
                    let text = raw.map_or_else(|| self.mails[&id].text.clone(), String::from);
                    self.said.insert(marker, text.clone());
                    self.erase(id);
                    let sent = self.arrive(&["SENT"], &text, Some(thread));
                    ok(json!({ "id": format!("{sent:x}"), "threadId": format!("{thread:x}") }))
                }
                None => no(404),
            },
            (Method::Get, ["drafts"]) => {
                let marker = ask("q").map(|q| q.strip_prefix("rfc822msgid:").expect("a search for one mail"));
                let found: Vec<Value> = self.drafts.iter().filter(|(_, id)| marker.is_none_or(|marker| self.mails[id].marker == marker) && self.view(**id).is_some())
                    .map(|(draft, id)| json!({ "id": draft, "message": { "id": format!("{id:x}"), "threadId": format!("{:x}", self.mails[id].thread) } })).collect();
                // Two on each page, so that the next one is asked for too.
                let from: usize = ask("pageToken").and_then(|page| page.parse().ok()).unwrap_or(0);
                let to = if marker.is_some() { found.len() } else { found.len().min(from + 2) };
                let mut answer = json!({ "drafts": found[from.min(to)..to] });
                if to < found.len() {
                    answer["nextPageToken"] = to.to_string().into();
                }
                ok(answer)
            }
            (Method::Get, ["drafts", id]) => if self.drafts.contains_key(*id) { ok(json!({ "id": id })) } else { no(404) },
            (Method::Delete, ["drafts", id]) => match self.drafts.get(*id).copied() {
                Some(mail) => {
                    self.erase(mail);
                    Reply::Answer(204, vec![])
                }
                None => no(404),
            },
            (Method::Get, ["threads", thread]) => {
                let messages: Vec<Value> = self.mails.iter().filter(|(_, mail)| mail.thread == hex(thread)).map(|(id, _)| self.json(*id, ask("format") != Some("metadata"))).filter(|m| !m.is_null()).collect();
                if messages.is_empty() { no(404) } else { ok(json!({ "messages": messages })) }
            }
            other => panic!("unknown call {other:?}"),
        }
    }

    fn lies(&mut self, mails: &[u64], labels: &[String]) -> bool {
        let about: Vec<(u64, String)> = mails.iter().flat_map(|mail| labels.iter().map(|label| (*mail, label.clone()))).collect();
        // Not for ever: after two in a row about the same label of a mail the next one is honest.
        let lies = self.r.chance(self.habits.lies) && about.iter().all(|one| self.lied.get(one).is_none_or(|lied| *lied < 2));
        for one in about {
            let lied = self.lied.entry(one).or_default();
            *lied = if lies { *lied + 1 } else { 0 };
        }
        lies
    }

    fn top(&self) -> u64 {
        if self.habits.early { self.history } else { self.records.iter().filter(|r| r.seen <= self.now).map(|r| r.id).max().unwrap_or(1000) }
    }
}
