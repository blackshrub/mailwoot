//! An invented mail service that speaks IMAP and SMTP, with the habits that services have. It cuts connections, loses answers and numbers its
//! folders anew, and the program that talks to it can be killed between any two of its commands.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use engine::imap::books::{identity, mark};
use engine::imap::office::{LATER, Office};
use engine::imap::{Guard, Host, Secret, Service, wire};
use engine::sync::{Call, Reply};

use crate::Side;
use crate::gmail::{Labels, Random};

const SEEN: &str = "\\Seen";
const STAR: &str = "\\Flagged";
const GONE: &str = "\\Deleted";

/// What differs between services. Each trial draws its own.
#[derive(Debug)]
pub struct Habits {
    uidplus: bool,
    moves: bool,
    condstore: bool,
    special: bool,
    status: bool,
    esearch: bool,
    idle: bool,
    /// Its own folders lie inside of the Inbox, with dots between the names, as older servers have it.
    inside: bool,
    /// Has no folder for the archive, nor one for spam.
    few: bool,
    /// Puts a mail that goes out among the sent ones by itself.
    keeps: bool,
    /// Cannot say how a mail is made.
    plain: bool,
    /// Percent of commands that go wrong.
    trouble: u64,
}

#[derive(Clone)]
struct Mail {
    uid: u32,
    flags: BTreeSet<String>,
    came: i64,
    changed: u64,
    raw: Arc<Vec<u8>>,
}

struct Folder {
    name: String,
    like: &'static str,
    validity: u32,
    next: u32,
    mails: Vec<Mail>,
}

struct World {
    r: Random,
    now: i64,
    habits: Habits,
    folders: Vec<Folder>,
    changes: u64,
    sent: HashMap<String, u32>,
    said: HashMap<String, String>,
    arrived: u32,
    /// The conversation that each mail of the person answers.
    threads: HashMap<String, String>,
    /// The program is killed when so many more commands have come.
    fuse: Option<u32>,
    dead: bool,
    /// Every connection that was made before this one is over.
    era: u32,
    books: PathBuf,
    log: Vec<String>,
}

pub struct Imap {
    world: Arc<Mutex<World>>,
    office: Option<Office>,
    news: Arc<AtomicBool>,
    port: u16,
    door: u16,
    start: i64,
}

fn lock(world: &Mutex<World>) -> MutexGuard<'_, World> {
    world.lock().unwrap_or_else(PoisonError::into_inner)
}

fn head<'a>(raw: &'a str, name: &str) -> &'a str {
    raw.split("\r\n\r\n").next().unwrap_or_default().split("\r\n").filter_map(|line| line.split_once(": ")).find(|(own, _)| own.eq_ignore_ascii_case(name)).map_or("", |(_, value)| value)
}

fn text(mail: &Mail) -> &str {
    std::str::from_utf8(&mail.raw).unwrap_or_default()
}

fn marker(mail: &Mail) -> &str {
    head(text(mail), "Message-ID").trim_matches(['<', '>'])
}

/// The number by which the engine knows a mail.
fn id(mail: &Mail) -> u64 {
    let of = |name: &str| (name.to_string(), head(text(mail), name).to_string());
    identity(&[of("Message-ID"), of("Date"), of("From"), of("Subject")], "")
}

fn thread(mail: &Mail) -> u64 {
    let first = head(text(mail), "References").split_whitespace().next().unwrap_or_default();
    mark(if first.is_empty() { marker(mail) } else { first })
}

/// `Fri, 15 Jan 2027 08:00:00 +0000`, or with lines between, as IMAP has it.
fn day(ms: i64, imap: bool) -> String {
    let (days, rest) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000) / 1000);
    let (mut year, mut left) = (1970, days);
    let long = |year: i64| if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) { 366 } else { 365 };
    while left >= long(year) {
        left -= long(year);
        year += 1;
    }
    let mut month = 0;
    for length in [31, long(year) - 337, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if left < length {
            break;
        }
        left -= length;
        month += 1;
    }
    let name = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][month];
    let clock = format!("{:02}:{:02}:{:02} +0000", rest / 3600, rest / 60 % 60, rest % 60);
    if imap { format!("{:02}-{name}-{year} {clock}", left + 1) } else { format!("{} {name} {year} {clock}", left + 1) }
}

impl World {
    fn folder(&mut self, label: &str) -> usize {
        let (name, like) = match label {
            "INBOX" => ("INBOX", ""),
            "SENT" => ("Sent", "\\Sent"),
            "DRAFT" => ("Drafts", "\\Drafts"),
            "TRASH" => ("Trash", "\\Trash"),
            "SPAM" => ("Junk", "\\Junk"),
            "" => ("Archive", "\\Archive"),
            own => (own, ""),
        };
        let name = if self.habits.inside && label != "INBOX" { format!("INBOX.{name}") } else { name.into() };
        if let Some(n) = self.folders.iter().position(|folder| folder.name.eq_ignore_ascii_case(&name)) {
            return n;
        }
        self.make(&name, like);
        self.folders.len() - 1
    }

    fn make(&mut self, name: &str, like: &'static str) {
        let validity = 1 + self.r.below(1 << 30) as u32;
        self.folders.push(Folder { name: name.into(), like, validity, next: 1 + self.r.below(1000) as u32, mails: vec![] });
    }

    /// The label for a folder, as the engine gives it. The person's own ones go by their names.
    fn label(folder: &Folder) -> String {
        let name = folder.name.strip_prefix("INBOX.").unwrap_or(&folder.name);
        match name {
            "INBOX" => "INBOX", "Sent" => "SENT", "Drafts" => "DRAFT", "Trash" => "TRASH", "Junk" => "SPAM", "Archive" => "",
            own => return own.replace("label_", "Label_"),
        }.into()
    }

    fn put(&mut self, n: usize, mail: Mail) -> u32 {
        self.changes += 1;
        let changed = self.changes;
        let folder = &mut self.folders[n];
        let uid = folder.next;
        folder.next += 1;
        folder.mails.push(Mail { uid, changed, ..mail });
        uid
    }

    /// Where every mail lies, as folder and place in it.
    fn places(&self, wanted: u64) -> Vec<(usize, usize)> {
        self.folders.iter().enumerate().flat_map(|(n, folder)| folder.mails.iter().enumerate().filter(|(_, mail)| id(mail) == wanted).map(move |(k, _)| (n, k))).collect()
    }

    fn trouble(&mut self) -> bool {
        let trouble = self.habits.trouble;
        self.r.chance(trouble)
    }

    /// Counts a command. When the program dies here, its files are those of this very moment.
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

    fn deliver(&mut self, raw: &[u8]) {
        let text = String::from_utf8_lossy(raw).into_owned();
        let marker = head(&text, "Message-ID").trim_matches(['<', '>']).to_string();
        *self.sent.entry(marker.clone()).or_default() += 1;
        self.said.insert(marker, body(&text));
        if self.habits.keeps {
            let (n, came) = (self.folder("SENT"), self.now);
            self.put(n, Mail { uid: 0, flags: [SEEN.into()].into(), came, changed: 0, raw: Arc::new(raw.into()) });
        }
    }
}

/// Waits until the thread is gone, because its files change hands now.
fn end(office: Option<Office>) {
    if let Some(office) = office {
        office.end();
    }
}

fn body(raw: &str) -> String {
    raw.split_once("\r\n\r\n").map_or("", |(_, body)| body).trim_end().into()
}

fn beside(path: &Path, end: &str) -> PathBuf {
    format!("{}{end}", path.display()).into()
}

impl Imap {
    pub fn new(mut r: Random, now: i64, books: &Path) -> Self {
        let modern = r.chance(40);
        let mut may = |percent| modern || r.chance(percent);
        let (uidplus, moves, condstore, special, status, esearch, idle) = (may(60), may(40), may(40), may(40), may(40), may(40), may(60));
        let habits = Habits { uidplus, moves, condstore, special, status, esearch, idle, inside: r.chance(25), few: r.chance(30), keeps: r.chance(30), plain: r.chance(15), trouble: *r.of(&[0, 2, 5, 10]) };
        let few = habits.few;
        let mut world = World {
            r, now, habits, folders: vec![], changes: 10, sent: HashMap::new(), said: HashMap::new(), arrived: 0, threads: HashMap::new(), fuse: None, dead: false, era: 0, books: beside(books, "-books"), log: vec![],
        };
        for label in ["INBOX", "SENT", "DRAFT", "TRASH", "SPAM", "", "label_1", "label_2"] {
            if !few || !matches!(label, "SPAM" | "") {
                world.folder(label);
            }
        }
        let world = Arc::new(Mutex::new(world));
        let port = listen(&world, talk);
        let door = listen(&world, post);
        Self { world, office: None, news: Arc::default(), port, door, start: now }
    }

    fn world(&self) -> MutexGuard<'_, World> {
        lock(&self.world)
    }

    fn find<T>(&self, wanted: u64, what: impl FnOnce(&Mail) -> T) -> Option<T> {
        self.world().folders.iter().flat_map(|folder| &folder.mails).find(|mail| id(mail) == wanted).map(what)
    }
}

impl Side for Imap {
    const FAR: bool = false;
    const LABEL: &str = "replace(name, 'label_', 'Label_')";

    fn habits(&self) -> String {
        format!("{:?}", self.world().habits)
    }

    fn set_now(&mut self, now: i64) {
        self.world().now = now;
        LATER.store((now - self.start).cast_unsigned(), Ordering::Relaxed);
    }

    /// The program starts, and with it the one that talks to this service.
    fn wake(&mut self) {
        let (path, keeps) = {
            let mut world = self.world();
            (world.dead, world.fuse) = (false, None);
            world.era += 1;
            (world.books.clone(), world.habits.keeps)
        };
        let host = |port| Host { name: "127.0.0.1".into(), port, guard: Guard::None };
        let service = Service { name: "Invented".into(), user: "a@mail.example".into(), sender: String::new(), incoming: host(self.port), outgoing: host(self.door), keeps };
        let news = self.news.clone();
        self.office = Some(Office::open(&path, service, Secret::Word("a \"good\" key".into()), wire::config(Box::new(|_, _| false)), Box::new(move || news.store(true, Ordering::Relaxed))).unwrap());
    }

    /// The program is killed when the service has had so many more commands, unless it is dead before.
    fn fuse(&mut self, commands: u32) -> bool {
        self.world().fuse = Some(commands);
        true
    }

    fn is_dead(&self) -> bool {
        self.world().dead
    }

    /// As `kill -9` does it. What the service still does with commands that came is up to the service.
    fn die(&mut self) {
        let path = {
            let mut world = self.world();
            world.fuse = None;
            if !world.dead {
                world.fuse = Some(0);
                world.burn();
            }
            world.era += 1;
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

    /// Whether something came while nobody asked.
    fn has_news(&self) -> bool {
        self.news.swap(false, Ordering::Relaxed)
    }

    fn calm(&mut self) {
        self.world().habits.trouble = 0;
    }

    /// Every folder with its mails, at the service and in the books.
    fn show(&self) -> String {
        let world = self.world();
        let mut text = String::new();
        for folder in &world.folders {
            let mails: Vec<String> = folder.mails.iter().map(|mail| format!("{}={:x}{}{}", mail.uid, id(mail), if mail.flags.contains(SEEN) { "" } else { " unread" }, if mail.flags.contains(GONE) { " doomed" } else { "" })).collect();
            let _ = writeln!(text, "there {} next {} modseq {}: {}", folder.name, folder.next, folder.mails.iter().map(|mail| mail.changed).max().unwrap_or(0), mails.join(", "));
        }
        let Ok(books) = rusqlite::Connection::open(&world.books) else { return text };
        let rows = books.prepare("SELECT name, next, low, modseq, (SELECT group_concat(uid || '=' || printf('%x', m.id) || ' ' || flags, ', ') FROM places JOIN mails m ON m.n = mail WHERE folder = f.id) FROM folders f").and_then(|mut all| {
            all.query_map([], |row| Ok(format!("here {} next {} low {} modseq {}: {}", row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, i64>(2)?, row.get::<_, i64>(3)?, row.get::<_, Option<String>>(4)?.unwrap_or_default())))?.collect::<Result<Vec<_>, _>>()
        });
        text + &rows.map_or_else(|error| error.to_string(), |rows| rows.join("\n"))
    }

    /// The service was set up anew: every folder is numbered in another way.
    fn forget(&mut self) {
        let mut world = self.world();
        world.log.push("all folders are numbered anew".into());
        for n in 0..world.folders.len() {
            let more = 1 + world.r.below(1000) as u32;
            let folder = &mut world.folders[n];
            folder.validity += more;
            folder.next = 1;
            for mail in &mut folder.mails {
                mail.uid = folder.next;
                folder.next += 1;
            }
        }
        world.era += 1;
    }

    fn arrive(&mut self, labels: &[&str], thread_: Option<u64>, date: i64) -> u64 {
        let mut world = self.world();
        world.arrived += 1;
        let n = world.arrived;
        let before = thread_.and_then(|wanted| world.folders.iter().flat_map(|folder| &folder.mails).find(|mail| thread(mail) == wanted)).map(|mail| {
            let first = head(text(mail), "References").split_whitespace().next().unwrap_or_default().to_string();
            if first.is_empty() { format!("<{}>", marker(mail)) } else { first }
        });
        let answers = before.map_or(String::new(), |first| format!("References: {first}\r\nIn-Reply-To: {first}\r\n"));
        let top = format!("Received: from x by mx.mail.example\r\nMessage-ID: <in-{n}@mail.example>\r\nDate: {}\r\nFrom: Ratna <ratna@mail.example>\r\nTo: a@mail.example\r\nSubject: number {n} \"so\" {{3}}\r\n{answers}", day(date, false));
        let raw = if n.is_multiple_of(4) {
            format!("{top}Content-Type: multipart/mixed; boundary=\"cut\"\r\n\r\n--cut\r\nContent-Type: text/html\r\n\r\n<p>text {n}</p>\r\n--cut\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"offer.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\naGVsbG8=\r\n--cut--\r\n")
        } else {
            format!("{top}Content-Type: text/plain; charset=utf-8\r\n\r\ntext {n}, déjà vu\r\n")
        };
        let mut mail = Mail { uid: 0, flags: BTreeSet::new(), came: date, changed: 0, raw: Arc::new(raw.into_bytes()) };
        if !labels.contains(&"UNREAD") {
            mail.flags.insert(SEEN.into());
        }
        for label in labels.iter().filter(|label| **label != "UNREAD") {
            let at = world.folder(&label.to_lowercase().replace("inbox", "INBOX").replace("sent", "SENT").replace("trash", "TRASH").replace("spam", "SPAM"));
            world.put(at, mail.clone());
        }
        id(&mail)
    }

    /// The mails here, with the labels that the engine should give them. Drafts have numbers that only the engine knows, so they are left out.
    fn all(&self) -> Vec<(u64, u64, Labels)> {
        let world = self.world();
        let mut all: BTreeMap<u64, (u64, Vec<(String, &Mail)>)> = BTreeMap::new();
        for folder in &world.folders {
            for mail in folder.mails.iter().filter(|mail| !mail.flags.contains(GONE)) {
                let label = World::label(folder);
                if label != "DRAFT" {
                    all.entry(id(mail)).or_insert_with(|| (thread(mail), vec![])).1.push((label, mail));
                }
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
            labels.extend(there.iter().any(|(_, mail)| !mail.flags.contains(SEEN)).then(|| "UNREAD".to_string()));
            labels.extend(there.iter().any(|(_, mail)| mail.flags.contains(STAR)).then(|| "STARRED".to_string()));
            (id, thread, labels)
        }).collect()
    }

    /// As the person does it with another program.
    fn change(&mut self, wanted: u64, label: &str, on: bool) {
        let mut world = self.world();
        let places = world.places(wanted);
        let Some((n, k)) = places.first().copied() else { return };
        let mail = world.folders[n].mails[k].clone();
        if let "UNREAD" | "STARRED" = label {
            let (flag, set) = if label == "UNREAD" { (SEEN, !on) } else { (STAR, on) };
            for (n, k) in places {
                world.changes += 1;
                let changed = world.changes;
                let mail = &mut world.folders[n].mails[k];
                mail.changed = changed;
                if set { mail.flags.insert(flag.into()) } else { mail.flags.remove(flag) };
            }
            return;
        }
        // It goes into that folder, or out of it into the archive.
        world.folders.iter_mut().for_each(|folder| folder.mails.retain(|mail| id(mail) != wanted));
        let to = world.folder(if on { label } else { "" }.to_string().replace("Label_", "label_").as_str());
        world.put(to, mail);
    }

    fn erase(&mut self, wanted: u64) {
        self.world().folders.iter_mut().for_each(|folder| folder.mails.retain(|mail| id(mail) != wanted));
    }

    fn drops(&self) -> bool {
        false
    }

    fn is_steady(&self) -> bool {
        true
    }

    fn is_since(&self, wanted: u64, time: i64) -> bool {
        self.find(wanted, |mail| mail.came >= time).unwrap_or(true)
    }

    fn has_file(&self, wanted: u64) -> bool {
        self.find(wanted, |mail| text(mail).contains("filename=")).unwrap_or(false)
    }

    /// The texts of all drafts with this marker.
    fn drafts_of(&self, wanted: &str) -> Vec<String> {
        let world = self.world();
        world.folders.iter().filter(|folder| World::label(folder) == "DRAFT").flat_map(|folder| &folder.mails).filter(|mail| marker(mail) == wanted && !mail.flags.contains(GONE)).map(|mail| body(text(mail))).collect()
    }

    fn drafts(&self) -> Option<usize> {
        Some(self.world().folders.iter().filter(|folder| World::label(folder) == "DRAFT").flat_map(|folder| &folder.mails).filter(|mail| !mail.flags.contains(GONE)).count())
    }

    fn sent(&self, marker: &str) -> (u32, String) {
        let world = self.world();
        (world.sent.get(marker).copied().unwrap_or(0), world.said.get(marker).cloned().unwrap_or_default())
    }

    /// A mail as the person writes it, with these words.
    fn letter(&mut self, marker: &str, words: &str, answers: Option<u64>) -> Vec<u8> {
        let mut world = self.world();
        if let Some(wanted) = answers {
            let first = world.folders.iter().flat_map(|folder| &folder.mails).find(|mail| thread(mail) == wanted).map(|mail| head(text(mail), "References").split_whitespace().next().map_or_else(|| format!("<{}>", self::marker(mail)), String::from));
            if let Some(first) = first {
                world.threads.insert(marker.into(), first);
            }
        }
        let answers = world.threads.get(marker).map_or(String::new(), |first| format!("References: {first}\r\nIn-Reply-To: {first}\r\n"));
        format!("Message-ID: <{marker}>\r\nDate: {}\r\nFrom: a@mail.example\r\nTo: b@mail.example\r\nBcc: c@mail.example\r\nSubject: from me\r\n{answers}Content-Type: text/plain\r\n\r\n{words}\r\n", day(world.now, false)).into_bytes()
    }

    fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.world().log)
    }
}

impl Drop for Imap {
    fn drop(&mut self) {
        self.world().era = u32::MAX;
        end(self.office.take());
        let books = self.world().books.clone();
        for end in ["", "-wal", "-shm", "-kept", "-kept-wal"] {
            let _ = std::fs::remove_file(beside(&books, end));
        }
        // The two that wait for connections see that it is over.
        for port in [self.port, self.door] {
            let _ = TcpStream::connect(("127.0.0.1", port));
        }
    }
}

type Clerk = fn(&Arc<Mutex<World>>, Line) -> Option<()>;

fn listen(world: &Arc<Mutex<World>>, clerk: Clerk) -> u16 {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = socket.local_addr().unwrap().port();
    let world = world.clone();
    std::thread::Builder::new().stack_size(256 << 10).spawn(move || {
        for one in socket.incoming().flatten() {
            let (era, dead) = { let world = lock(&world); (world.era, world.dead) };
            if era == u32::MAX {
                return;
            }
            if dead {
                continue;
            }
            one.set_nodelay(true).unwrap();
            let world = world.clone();
            std::thread::Builder::new().stack_size(256 << 10).spawn(move || clerk(&world, Line { socket: one, came: vec![], era })).unwrap();
        }
    }).unwrap();
    port
}

/// One connection. Everything ends with `None` once it is cut.
struct Line {
    socket: TcpStream,
    came: Vec<u8>,
    era: u32,
}

impl Line {
    fn more(&mut self) -> Option<()> {
        let mut some = [0; 16 << 10];
        let count = self.socket.read(&mut some).ok().filter(|count| *count > 0)?;
        self.came.extend(&some[..count]);
        Some(())
    }

    fn line(&mut self) -> Option<Vec<u8>> {
        loop {
            if let Some(end) = self.came.windows(2).position(|two| two == b"\r\n") {
                let line = self.came[..end].to_vec();
                self.came.drain(..end + 2);
                return Some(line);
            }
            self.more()?;
        }
    }

    fn take(&mut self, count: usize) -> Option<Vec<u8>> {
        while self.came.len() < count {
            self.more()?;
        }
        Some(self.came.drain(..count).collect())
    }

    fn say(&mut self, words: &[u8]) -> Option<()> {
        self.socket.write_all(words).ok()
    }
}

/// A word of a command: as it is, or what stands in quotes or comes as a literal.
fn words(line: &mut Line, mut rest: Vec<u8>) -> Option<Vec<Vec<u8>>> {
    let (mut all, mut word, mut deep) = (vec![], vec![], 0);
    let mut at = 0;
    while at < rest.len() {
        match rest[at] {
            b' ' if deep == 0 => {
                all.push(std::mem::take(&mut word));
                at += 1;
            }
            b'"' if deep == 0 => {
                at += 1;
                while rest[at] != b'"' {
                    at += usize::from(rest[at] == b'\\');
                    word.push(rest[at]);
                    at += 1;
                }
                at += 1;
            }
            b'{' if deep == 0 && rest.ends_with(b"}") => {
                let count: usize = std::str::from_utf8(&rest[at + 1..rest.len() - 1]).ok()?.parse().ok()?;
                line.say(b"+ go on\r\n")?;
                word = line.take(count)?;
                rest = line.line()?;
                at = 0;
            }
            byte => {
                deep += i32::from(matches!(byte, b'(' | b'[')) - i32::from(matches!(byte, b')' | b']'));
                word.push(byte);
                at += 1;
            }
        }
    }
    all.push(word);
    Some(all)
}

fn runs(set: &str, last: u32) -> Vec<(u32, u32)> {
    let one = |text: &str| if text == "*" { last } else { text.parse().unwrap_or(0) };
    set.split(',').map(|run| {
        let (from, to) = run.split_once(':').map_or_else(|| (one(run), one(run)), |(from, to)| (one(from), one(to)));
        (from.min(to), from.max(to))
    }).collect()
}

fn set(uids: &[u32]) -> String {
    uids.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
}

/// The IMAP side of a connection.
fn talk(world: &Arc<Mutex<World>>, mut line: Line) -> Option<()> {
    line.say(b"* OK hello\r\n")?;
    // The folder that is open, how it is numbered, and the mails that the other side knows of.
    let mut open: Option<(String, u32, Vec<u32>)> = None;
    let mut condstore = false;
    loop {
        let first = line.line()?;
        let all = words(&mut line, first)?;
        let text: Vec<String> = all.iter().map(|word| String::from_utf8_lossy(word).into_owned()).collect();
        let (tag, mut verb) = (text[0].clone(), text.get(1)?.to_uppercase());
        let mut args = text.get(2..).unwrap_or_default().to_vec();
        let by_uid = verb == "UID";
        if by_uid {
            verb = args.remove(0).to_uppercase();
        }
        if verb == "IDLE" {
            idle(world, &mut line, &mut open, &tag)?;
            continue;
        }
        let mut w = lock(world);
        if w.era != line.era || w.dead {
            return None;
        }
        let (now, note) = (w.now, format!("{} {}", verb, args.join(" ")));
        w.log.push(format!("      {} imap {}", now - 1_800_000_000_000, note.chars().take(300).collect::<String>()));
        // Killed before or after it is carried out, or the connection is cut there.
        let late = w.r.chance(50);
        if !late {
            w.burn();
            if w.dead {
                return None;
            }
        }
        let is_talk = !matches!(&*verb, "CAPABILITY" | "LOGIN" | "ENABLE" | "NAMESPACE");
        let bad = if w.trouble() { w.r.below(if is_talk { 5 } else { 3 }) } else { 9 };
        if bad == 0 {
            w.log.push("         cut before".into());
            return None;
        }
        if bad == 4 && verb != "SELECT" {
            w.log.push("         not now".into());
            drop(w);
            line.say(format!("* BYE [UNAVAILABLE] the service is being repaired\r\n{tag} NO [UNAVAILABLE] not now\r\n").as_bytes())?;
            return None;
        }
        let mut out: Vec<u8> = vec![];
        let end = command(&mut w, &mut open, &mut condstore, &verb, &args, all.last()?, &mut out);
        w.log.push(format!("         -> {}", end.replace('\r', "")));
        // What else happened to the folder that is open.
        if verb != "FETCH" && verb != "STORE" && verb != "SEARCH" && end.starts_with("OK") {
            if let Some((name, validity, known)) = &mut open {
                let Some(folder) = w.folders.iter().find(|folder| folder.name == *name && folder.validity == *validity) else { return None };
                tell(folder, known, &mut out);
            }
        }
        if late {
            w.burn();
            if w.dead {
                return None;
            }
        }
        drop(w);
        let _ = write!(out, "{tag} {end}\r\n");
        match bad {
            1 => return None,
            2 => {
                let half = out.len() / 2;
                line.say(&out[..half])?;
                return None;
            }
            _ => line.say(&out)?,
        }
    }
}

/// Tells what has gone and what has come since the other side last heard of this folder.
fn tell(folder: &Folder, known: &mut Vec<u32>, out: &mut Vec<u8>) -> bool {
    let mut any = false;
    let mut n = 0;
    while n < known.len() {
        if folder.mails.iter().any(|mail| mail.uid == known[n]) {
            n += 1;
        } else {
            known.remove(n);
            let _ = write!(out, "* {} EXPUNGE\r\n", n + 1);
            any = true;
        }
    }
    if folder.mails.len() != known.len() {
        *known = folder.mails.iter().map(|mail| mail.uid).collect();
        let _ = write!(out, "* {} EXISTS\r\n", known.len());
        any = true;
    }
    any
}

fn idle(world: &Arc<Mutex<World>>, line: &mut Line, open: &mut Option<(String, u32, Vec<u32>)>, tag: &str) -> Option<()> {
    line.say(b"+ idling\r\n")?;
    line.socket.set_read_timeout(Some(Duration::from_millis(1))).ok()?;
    loop {
        let mut some = [0; 64];
        match line.socket.read(&mut some) {
            Ok(0) => return None,
            Ok(count) => line.came.extend(&some[..count]),
            Err(trouble) if matches!(trouble.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return None,
        }
        let mut out = vec![];
        {
            let world = lock(world);
            if world.era != line.era || world.dead {
                return None;
            }
            if let Some((name, validity, known)) = open {
                let folder = world.folders.iter().find(|folder| folder.name == *name && folder.validity == *validity)?;
                tell(folder, known, &mut out);
            }
        }
        line.say(&out)?;
        if line.came.starts_with(b"DONE\r\n") {
            line.came.drain(..6);
            line.socket.set_read_timeout(None).ok()?;
            return line.say(format!("{tag} OK slept\r\n").as_bytes());
        }
    }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn command(w: &mut World, open: &mut Option<(String, u32, Vec<u32>)>, condstore: &mut bool, verb: &str, args: &[String], last: &[u8], out: &mut Vec<u8>) -> String {
    let arg = |n: usize| args.get(n).map_or("", |arg| arg);
    let at = |w: &World, name: &str| w.folders.iter().position(|folder| folder.name == name || name.eq_ignore_ascii_case("INBOX") && folder.name == "INBOX");
    let status = |w: &World, n: usize| {
        let (folder, unseen) = (&w.folders[n], w.folders[n].mails.iter().filter(|mail| !mail.flags.contains(SEEN)).count());
        let modseq = if w.habits.condstore { format!(" HIGHESTMODSEQ {}", w.changes.max(1)) } else { String::new() };
        format!("* STATUS {} (MESSAGES {} UIDNEXT {} UIDVALIDITY {} UNSEEN {unseen}{modseq})\r\n", quoted(&folder.name), folder.mails.len(), folder.next, folder.validity)
    };
    let now_open = open.as_ref().and_then(|(name, ..)| at(w, name));
    let chosen = |w: &World, n: usize, set: &str| -> Vec<usize> {
        let mails = &w.folders[n].mails;
        let runs = runs(set, mails.last().map_or(0, |mail| mail.uid));
        (0..mails.len()).filter(|k| runs.iter().any(|(from, to)| (*from..=*to).contains(&mails[*k].uid))).collect()
    };
    match (verb, now_open) {
        ("CAPABILITY", _) => {
            let mut can = "* CAPABILITY IMAP4rev1".to_string();
            let h = &w.habits;
            for (on, name) in [(h.uidplus, "UIDPLUS"), (h.moves, "MOVE"), (h.condstore, "CONDSTORE ENABLE"), (h.special, "SPECIAL-USE LIST-EXTENDED"), (h.status, "LIST-STATUS"), (h.esearch, "ESEARCH"), (h.idle, "IDLE"), (h.inside, "NAMESPACE")] {
                if on {
                    let _ = write!(can, " {name}");
                }
            }
            out.extend(format!("{can}\r\n").as_bytes());
            "OK done".into()
        }
        ("LOGIN", _) => if arg(1) == "a \"good\" key" { "OK welcome" } else { "NO [AUTHENTICATIONFAILED] wrong key" }.into(),
        ("ENABLE", _) => {
            *condstore = true;
            "OK done".into()
        }
        ("NAMESPACE", _) => {
            out.extend(b"* NAMESPACE ((\"INBOX.\" \".\")) NIL ((\"shared.\" \".\"))\r\n");
            "OK done".into()
        }
        ("LIST", _) => {
            for n in 0..w.folders.len() {
                let folder = &w.folders[n];
                let like = if w.habits.special { folder.like } else { "\\HasNoChildren" };
                out.extend(format!("* LIST ({like}) \"{}\" {}\r\n", if w.habits.inside { "." } else { "/" }, quoted(&folder.name)).as_bytes());
                if args.join(" ").contains("STATUS (") {
                    out.extend(status(w, n).as_bytes());
                }
            }
            "OK done".into()
        }
        ("STATUS", _) => match at(w, arg(0)) {
            Some(n) => {
                out.extend(status(w, n).as_bytes());
                "OK done".into()
            }
            None => "NO no such folder".into(),
        },
        ("SELECT", _) => {
            *open = None;
            let Some(n) = at(w, arg(0)) else { return "NO no such folder".into() };
            let folder = &w.folders[n];
            *open = Some((folder.name.clone(), folder.validity, folder.mails.iter().map(|mail| mail.uid).collect()));
            out.extend(format!("* FLAGS (\\Seen)\r\n* {} EXISTS\r\n* 0 RECENT\r\n* OK [UIDVALIDITY {}] so\r\n* OK [UIDNEXT {}] so\r\n", folder.mails.len(), folder.validity, folder.next).as_bytes());
            if w.habits.condstore {
                out.extend(format!("* OK [HIGHESTMODSEQ {}] so\r\n", w.changes.max(1)).as_bytes());
            }
            "OK [READ-WRITE] open".into()
        }
        ("CREATE", _) => {
            if at(w, arg(0)).is_some() {
                return "NO [ALREADYEXISTS] it is there".into();
            }
            let like = match arg(0).trim_start_matches("INBOX.") { "Junk" => "\\Junk", "Archive" => "\\Archive", _ => "" };
            w.make(arg(0), like);
            "OK made".into()
        }
        ("SUBSCRIBE" | "UNSUBSCRIBE" | "NOOP" | "ID", _) => "OK done".into(),
        ("APPEND", _) => {
            let Some(n) = at(w, arg(0)) else { return "NO [TRYCREATE] no such folder".into() };
            let flags = arg(1).trim_matches(['(', ')']).split(' ').filter(|flag| !flag.is_empty()).map(String::from).collect();
            let came = w.now;
            let uid = w.put(n, Mail { uid: 0, flags, came, changed: 0, raw: Arc::new(last.to_vec()) });
            if w.habits.uidplus { format!("OK [APPENDUID {} {uid}] kept", w.folders[n].validity) } else { "OK kept".into() }
        }
        ("SEARCH", Some(n)) => {
            let mut keys = args.join(" ");
            let short = keys.starts_with("RETURN (ALL) ");
            keys = keys.trim_start_matches("RETURN (ALL) ").into();
            let found: Vec<u32> = if keys == "ALL" {
                w.folders[n].mails.iter().map(|mail| mail.uid).collect()
            } else if let Some(set) = keys.strip_prefix("UID ") {
                chosen(w, n, set).into_iter().map(|k| w.folders[n].mails[k].uid).collect()
            } else if let Some(word) = keys.strip_prefix("TEXT ") {
                w.folders[n].mails.iter().filter(|mail| text(mail).contains(word)).map(|mail| mail.uid).collect()
            } else {
                return format!("BAD what is {keys}");
            };
            out.extend(if short { if found.is_empty() { "* ESEARCH (TAG \"x\") UID\r\n".into() } else { format!("* ESEARCH (TAG \"x\") UID ALL {}\r\n", set(&found)) } } else { format!("* SEARCH {}\r\n", set(&found).replace(',', " ")) }.as_bytes());
            "OK done".into()
        }
        ("FETCH", Some(n)) => {
            let what = args[1..].join(" ");
            if what.contains("BODYSTRUCTURE") && w.habits.plain {
                return "NO this mail is broken".into();
            }
            let since: Option<u64> = what.split_once("CHANGEDSINCE ").and_then(|(_, rest)| rest.trim_end_matches(')').parse().ok());
            for k in chosen(w, n, arg(0)) {
                let mail = &w.folders[n].mails[k];
                if since.is_none_or(|since| mail.changed > since) {
                    out.extend(format!("* {} FETCH (UID {}", k + 1, mail.uid).as_bytes());
                    fetch(mail, &what, *condstore, out);
                    out.extend(b")\r\n");
                }
            }
            "OK done".into()
        }
        ("STORE", Some(n)) => {
            let (on, flags): (bool, Vec<String>) = (arg(1).starts_with('+'), arg(2).trim_matches(['(', ')']).split(' ').map(String::from).collect());
            for k in chosen(w, n, arg(0)) {
                w.changes += 1;
                let changed = w.changes;
                let mail = &mut w.folders[n].mails[k];
                mail.changed = changed;
                for flag in &flags {
                    if on { mail.flags.insert(flag.clone()) } else { mail.flags.remove(flag) };
                }
            }
            "OK done".into()
        }
        ("EXPUNGE", Some(n)) if w.habits.uidplus => {
            for k in chosen(w, n, arg(0)).into_iter().rev() {
                if w.folders[n].mails[k].flags.contains(GONE) {
                    w.folders[n].mails.remove(k);
                }
            }
            w.changes += 1;
            "OK done".into()
        }
        ("COPY" | "MOVE", Some(n)) if verb == "COPY" || w.habits.moves => {
            let Some(to) = at(w, arg(1)) else { return "NO [TRYCREATE] no such folder".into() };
            let (mut old, mut new) = (vec![], vec![]);
            let all = chosen(w, n, arg(0));
            for k in &all {
                let mail = w.folders[n].mails[*k].clone();
                old.push(mail.uid);
                new.push(w.put(to, mail));
            }
            if verb == "MOVE" {
                all.iter().rev().for_each(|k| _ = w.folders[n].mails.remove(*k));
            }
            let note = format!("[COPYUID {} {} {}]", w.folders[to].validity, set(&old), set(&new));
            match (w.habits.uidplus && !old.is_empty(), verb) {
                (true, "MOVE") => {
                    out.extend(format!("* OK {note} moved\r\n").as_bytes());
                    "OK done".into()
                }
                (true, _) => format!("OK {note} copied"),
                _ => "OK done".into(),
            }
        }
        _ => format!("BAD {verb} is not known here"),
    }
}

fn fetch(mail: &Mail, what: &str, condstore: bool, out: &mut Vec<u8>) {
    let raw = &mail.raw[..];
    let cut = raw.windows(4).position(|four| four == b"\r\n\r\n").map_or(raw.len(), |at| at + 4);
    let flags = |out: &mut Vec<u8>| out.extend(format!(" FLAGS ({})", mail.flags.iter().cloned().collect::<Vec<_>>().join(" ")).as_bytes());
    if what.contains("FLAGS") {
        flags(out);
    }
    if condstore {
        out.extend(format!(" MODSEQ ({})", mail.changed).as_bytes());
    }
    if what.contains("INTERNALDATE") {
        out.extend(format!(" INTERNALDATE \"{}\"", day(mail.came, true)).as_bytes());
    }
    if what.contains("RFC822.SIZE") {
        out.extend(format!(" RFC822.SIZE {}", raw.len()).as_bytes());
    }
    if what.contains("BODYSTRUCTURE") {
        out.extend(b" BODYSTRUCTURE ");
        out.extend(structure(&String::from_utf8_lossy(raw)).as_bytes());
    }
    for section in what.split("BODY.PEEK[").skip(1) {
        let (name, rest) = section.split_once(']').unwrap_or((section, ""));
        let most = rest.strip_prefix("<0.").and_then(|rest| rest.split('>').next()?.parse::<usize>().ok());
        let part = match name {
            "" => raw.to_vec(),
            "HEADER" => raw[..cut].to_vec(),
            "TEXT" => raw[cut..].to_vec(),
            name if name.starts_with("HEADER.FIELDS (") => {
                let wanted: Vec<&str> = name[15..].trim_end_matches(')').split(' ').collect();
                let head = String::from_utf8_lossy(&raw[..cut]).into_owned();
                let lines: String = head.split("\r\n").filter(|line| line.split(':').next().is_some_and(|name| wanted.iter().any(|one| one.eq_ignore_ascii_case(name)))).map(|line| format!("{line}\r\n")).collect();
                format!("{lines}\r\n").into_bytes()
            }
            other => panic!("the trial does not know the part {other}"),
        };
        let part = &part[..most.unwrap_or(part.len()).min(part.len())];
        out.extend(format!(" BODY[{name}]{} {{{}}}\r\n", if most.is_some() { "<0>" } else { "" }, part.len()).as_bytes());
        out.extend(part);
    }
}

fn structure(raw: &str) -> String {
    let (top, body) = raw.split_once("\r\n\r\n").unwrap_or((raw, ""));
    let kind = top.split("\r\n").find_map(|line| line.strip_prefix("Content-Type: ")).unwrap_or("text/plain");
    if let Some(cut) = kind.split_once("boundary=\"").and_then(|(_, rest)| rest.split('"').next()) {
        let parts: String = body.split(&format!("--{cut}\r\n")).skip(1).map(|part| structure(part.split(&format!("\r\n--{cut}--")).next().unwrap_or_default())).collect();
        return format!("({parts} \"mixed\" (\"boundary\" \"{cut}\") NIL NIL)");
    }
    let (kind, sub) = kind.split(';').next().unwrap_or_default().split_once('/').unwrap_or(("text", "plain"));
    let how = top.split("\r\n").find_map(|line| line.strip_prefix("Content-Transfer-Encoding: ")).unwrap_or("7bit");
    let file = top.split_once("filename=\"").and_then(|(_, rest)| rest.split('"').next());
    let beside = file.map_or("NIL".into(), |name| format!("(\"attachment\" (\"filename\" \"{name}\"))"));
    let lines = if kind == "text" { format!(" {}", body.matches("\r\n").count()) } else { String::new() };
    format!("(\"{kind}\" \"{sub}\" NIL NIL NIL \"{how}\" {}{lines} NIL {beside} NIL)", body.len())
}

/// The SMTP side.
fn post(world: &Arc<Mutex<World>>, mut line: Line) -> Option<()> {
    line.say(b"220 hello\r\n")?;
    let mut to = 0;
    loop {
        let text = String::from_utf8_lossy(&line.line()?).into_owned();
        let verb = text.split(' ').next().unwrap_or_default().to_uppercase();
        let bad = {
            let mut w = lock(world);
            if w.era != line.era || w.dead {
                return None;
            }
            w.log.push(format!("         smtp {text}"));
            w.burn();
            if w.dead {
                return None;
            }
            if w.trouble() { w.r.below(3) } else { 9 }
        };
        if bad == 0 {
            return None;
        }
        if bad == 1 && verb != "QUIT" {
            line.say(b"451 not now\r\n")?;
            continue;
        }
        match &*verb {
            "EHLO" => line.say(b"250-hello\r\n250-SIZE 1000000\r\n250-8BITMIME\r\n250 AUTH PLAIN LOGIN\r\n")?,
            "AUTH" => line.say(b"235 welcome\r\n")?,
            "MAIL" => line.say(b"250 yes\r\n")?,
            "RCPT" => {
                to += 1;
                line.say(b"250 yes\r\n")?;
            }
            "DATA" => {
                line.say(b"354 go on\r\n")?;
                let mut mail = vec![];
                loop {
                    let one = line.line()?;
                    if one == b"." {
                        break;
                    }
                    mail.extend(one.strip_prefix(b".").unwrap_or(&one));
                    mail.extend(b"\r\n");
                }
                let mut w = lock(world);
                if w.era != line.era || w.dead {
                    return None;
                }
                assert!(to == 2 && !String::from_utf8_lossy(&mail).contains("Bcc"), "both get it, and nobody reads who got it in secret");
                // It is cut or killed before the mail is taken, after it, or not at all.
                let bad = if w.trouble() { w.r.below(3) } else { 9 };
                if bad == 0 {
                    w.log.push("         the mail is lost with the connection".into());
                    return None;
                }
                w.deliver(&mail);
                w.log.push("         the mail is out".into());
                w.burn();
                if bad == 1 || w.dead {
                    w.log.push("         and nobody hears of it".into());
                    return None;
                }
                drop(w);
                line.say(b"250 it is on its way\r\n")?;
            }
            "QUIT" => return line.say(b"221 bye\r\n"),
            _ => line.say(b"502 what\r\n")?,
        }
    }
}
