//! The invented Gmail behind the addresses that Google has, for several accounts at once. `trial serve` offers it over HTTP, so that the
//! app on the Mac can be tried with its real network code and without a mail account.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use engine::sync::{Call, Method, Reply};
use serde_json::json;

use crate::gmail::{Gmail, Random};

pub struct Server {
    pub accounts: Vec<Account>,
    pub requests: u32,
    /// Whole mails that were fetched, with the time.
    fetched: Vec<(String, i64)>,
}

pub struct Account {
    pub gmail: Gmail,
    /// The access token that is good now ends in this number.
    pub token: u32,
    /// The person took the permission back.
    pub revoked: bool,
    /// The program may not use the Gmail API.
    pub closed: bool,
}

impl Server {
    pub fn new(accounts: u64, mails: u32, now: i64) -> Self {
        let accounts = (0..accounts).map(|n| {
            let mut gmail = Gmail::honest(Random(n + 1), now, &format!("user{n}@mail.example"));
            for mail in 0..mails {
                gmail.now = now - i64::from(mails - mail) * 3_600_000;
                gmail.arrive(if mail % 3 == 0 { &["INBOX", "UNREAD"] } else { &["INBOX"] }, &format!("mail{mail}"), None);
            }
            gmail.now = now;
            Account { gmail, token: 0, revoked: false, closed: false }
        });
        Self { accounts: accounts.collect(), requests: 0, fetched: vec![] }
    }

    /// Answers a request as Google does. `token` is what follows `Bearer`.
    pub fn answer(&mut self, method: Method, path: &str, kind: &str, token: &str, body: &[u8]) -> (u16, Vec<u8>) {
        self.requests += 1;
        let text = String::from_utf8_lossy(body);
        if path == "/token" {
            let of = |name: &str| text.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('=')?.rsplit('-').next()?.parse::<usize>().ok());
            let Some(n) = of("refresh_token").or(of("code")).filter(|n| !self.accounts[*n].revoked) else { return (400, br#"{"error":"invalid_grant"}"#.to_vec()) };
            self.accounts[n].token += 1;
            let mut answer = json!({ "access_token": format!("access-{n}-{}", self.accounts[n].token), "expires_in": 3599, "scope": "https://mail.google.com/", "token_type": "Bearer" });
            if of("code").is_some() {
                answer["refresh_token"] = format!("key-{n}").into();
            }
            return (200, answer.to_string().into_bytes());
        }
        let mark = kind.split_once("boundary=").map(|(_, mark)| format!("--{mark}")).unwrap_or_default();
        if let Some(path) = path.strip_prefix("/upload").and_then(|path| path.strip_suffix("?uploadType=multipart")) {
            let parts: Vec<&str> = text.split(&format!("{mark}\r\n")).skip(1).map(|part| part.split_once("\r\n\r\n").expect("a complete part").1).collect();
            let raw = parts[1].strip_suffix(&format!("\r\n{mark}--\r\n")).expect("the last mark");
            return self.one(method, path, token, Some(parts[0].trim_end().into()), Some(raw.into()));
        }
        if path != "/batch/gmail/v1" {
            return self.one(method, path, token, (!body.is_empty()).then(|| text.into_owned()), None);
        }
        let mut out = String::new();
        for part in text.split(&mark).filter(|part| part.contains("GET ")) {
            let of = |from: &str, to: &str| part.split_once(from).and_then(|(_, rest)| rest.split_once(to)).expect("a complete part").0;
            let (code, json) = self.one(Method::Get, of("GET ", " HTTP/1.1\r\n"), of("Authorization: Bearer ", "\r\n"), None, None);
            let json = String::from_utf8(json).unwrap();
            out += &format!("\r\n--batch_x\r\nContent-Type: application/http\r\nContent-ID: <response-{}>\r\n\r\nHTTP/1.1 {code} X\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{json}\r\n", of("Content-ID: <", ">"));
        }
        // The first mark comes after an empty line and there is none between the parts, as in a real answer.
        (200, (out.replace("\r\n\r\n--batch_x", "\r\n--batch_x") + "--batch_x--\r\n").into_bytes())
    }

    fn one(&mut self, method: Method, path: &str, token: &str, body: Option<String>, raw: Option<Vec<u8>>) -> (u16, Vec<u8>) {
        let account = self.accounts.iter_mut().enumerate().find(|(n, account)| token == format!("access-{n}-{}", account.token));
        let Some((_, account)) = account.filter(|(_, account)| !account.revoked) else { return (401, br#"{"error":{"code":401,"message":"Invalid Credentials"}}"#.to_vec()) };
        if account.closed {
            return (403, br#"{"error":{"code":403,"message":"Gmail API has not been used in project 1 before or it is disabled."}}"#.to_vec());
        }
        let path = path.strip_prefix("/gmail/v1/users/me/").expect("an address of the Gmail API").to_string();
        if let Some(id) = path.strip_prefix("messages/").and_then(|rest| rest.strip_suffix("?format=full")) {
            self.fetched.push((id.into(), account.gmail.now));
        }
        match account.gmail.call(&Call { number: 0, method, path, body, raw }, None) {
            Reply::Answer(code, body) => (code, body),
            _ => (503, vec![]),
        }
    }
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as i64
}

/// Offers the server on this computer until the program is killed. A new mail comes every ten seconds, and every minute there is a report.
pub fn run(port: u16, accounts: u64, mails: u32) {
    let server = Arc::new(Mutex::new(Server::new(accounts, mails, now())));
    let listener = TcpListener::bind(("127.0.0.1", port)).expect("the port is free");
    println!("ready");
    let world = server.clone();
    std::thread::spawn(move || {
        let mut came: Vec<(String, i64)> = vec![];
        for tenth in 1.. {
            std::thread::sleep(Duration::from_secs(10));
            let mut server = world.lock().unwrap();
            let n = tenth % server.accounts.len();
            let gmail = &mut server.accounts[n].gmail;
            gmail.now = now();
            came.push((format!("{:x}", gmail.arrive(&["INBOX", "UNREAD"], "new", None)), now()));
            if tenth % 6 == 0 {
                let waits: Vec<i64> = came.iter().filter_map(|(id, at)| Some(server.fetched.iter().find(|(own, _)| own == id)?.1 - at)).collect();
                println!("{} requests this minute, {} mails fetched so far, new mail after {waits:?} ms", std::mem::take(&mut server.requests), server.fetched.len());
                came.clear();
            }
        }
    });
    for stream in listener.incoming().flatten() {
        let server = server.clone();
        std::thread::spawn(move || while serve(&stream, &server).is_some() {});
    }
}

/// One request on a connection that stays open.
fn serve(mut stream: &TcpStream, server: &Mutex<Server>) -> Option<()> {
    let mut reader = BufReader::new(stream);
    let mut lines = vec![];
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok().filter(|count| *count > 0)?;
        if line == "\r\n" {
            break;
        }
        lines.push(line);
    }
    let of = |name: &str| lines.iter().find_map(|line| line.split_once(": ").filter(|(own, _)| own.eq_ignore_ascii_case(name))).map_or("", |(_, value)| value.trim());
    let mut first = lines[0].split(' ');
    let method = match first.next()? {
        "GET" => Method::Get,
        "POST" => Method::Post,
        "PUT" => Method::Put,
        "PATCH" => Method::Patch,
        _ => Method::Delete,
    };
    let mut body = vec![0; of("Content-Length").parse().unwrap_or(0)];
    reader.read_exact(&mut body).ok()?;
    let (code, answer) = {
        let mut server = server.lock().unwrap();
        server.accounts.iter_mut().for_each(|account| account.gmail.now = now());
        server.answer(method, first.next()?, of("Content-Type"), of("Authorization").trim_start_matches("Bearer "), &body)
    };
    stream.write_all(&[format!("HTTP/1.1 {code} X\r\nContent-Length: {}\r\n\r\n", answer.len()).as_bytes(), &answer].concat()).ok()
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::sync::mpsc::{Receiver, channel};

    use engine::bits::Bits;
    use engine::google::Google;
    use engine::changes::Action;
    use engine::index::{BACK, INBOX, SNOOZED, UNREAD};
    use engine::store::Store;
    use engine::words::{ANYWHERE, Words};
    use engine::worker::{Around, Done, Event, Keys, Paper, Request, Tell, Worker};

    use super::*;

    const START: i64 = 1_800_000_000_000;

    struct World {
        worker: Worker,
        server: Server,
        sent: Rc<RefCell<Vec<(Request, Done)>>>,
        told: Rc<RefCell<Vec<Tell>>>,
        events: Receiver<Event>,
        now: i64,
        /// Mails that the person hears about.
        new: Cell<usize>,
    }

    impl World {
        /// Lets time pass. Every request is answered at once. Says how many there were.
        fn pass(&mut self, time: i64) -> u32 {
            let (end, before) = (self.now + time, self.server.requests);
            loop {
                for event in self.events.try_iter() {
                    self.worker.take(event, self.now).unwrap();
                }
                let wake = self.worker.round(self.now).unwrap();
                let sent = self.sent.take();
                if sent.is_empty() {
                    if wake >= end {
                        self.now = end;
                        return self.server.requests - before;
                    }
                    self.now = self.now.max(wake);
                }
                for (request, done) in sent {
                    self.server.accounts.iter_mut().for_each(|account| account.gmail.now = self.now);
                    let path = request.url.strip_prefix("http://google").unwrap();
                    let (code, body) = self.server.answer(request.method, path, request.kind, &request.token, &request.body.unwrap_or_default());
                    done(Reply::Answer(code, body));
                }
            }
        }

        fn told(&self) -> (usize, Vec<String>) {
            let (mut mails, mut rest) = (0, vec![]);
            self.new.set(0);
            for tell in self.told.take() {
                match tell {
                    Tell::News(news) => {
                        mails += news.changed.len();
                        self.new.set(self.new.get() + news.new.len());
                    }
                    Tell::Acted(changed, _) | Tell::Back(changed) => mails += changed.len(),
                    Tell::Labels => {}
                    Tell::Sent(marker) => rest.push(format!("sent {marker}")),
                    Tell::Unsent(marker, why) => rest.push(format!("unsent {marker}: {why}")),
                    Tell::Late(marker) => rest.push(format!("late {marker}")),
                    Tell::Accounts(accounts) => rest.push(format!("{} accounts", accounts.len())),
                    Tell::SignIn(address) => rest.push(format!("sign in {address}")),
                    Tell::Trouble(text) | Tell::Disk(text) => rest.push(text),
                }
            }
            (mails, rest)
        }
    }

    #[test]
    fn many_accounts_cost_one_request() {
        let dir = std::env::temp_dir().join(format!("worker-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = r#"{"installed":{"client_id":"a","client_secret":"b","auth_uri":"http://google/auth","token_uri":"http://google/token","api_uri":"http://google"}}"#;
        std::fs::write(dir.join("google.json"), file).unwrap();
        let google = Google::read(&dir.join("google.json"));
        let (sent, told, kept) = <(Rc<RefCell<Vec<(Request, Done)>>>, Rc<RefCell<Vec<Tell>>>, Rc<RefCell<Keys>>)>::default();
        let (back, events) = channel();
        let around = Around {
            send: Box::new({ let sent = sent.clone(); move |request, done| sent.borrow_mut().push((request, done)) }),
            tell: Box::new({ let told = told.clone(); move |tell| told.borrow_mut().push(tell) }),
            keep: Box::new({ let kept = kept.clone(); move |keys| { *kept.borrow_mut() = keys.clone(); true } }),
        };
        let words = Arc::new(Words::open(&dir.join("words")).unwrap());
        // Twenty accounts are known from before, one signs in now.
        let keys: Keys = (0..20).map(|n| (format!("user{n}@mail.example"), format!("key-{n}"))).collect();
        let worker = Worker::new(Store::open(&dir.join("mail.db")).unwrap(), words.clone(), google, keys, around, back.clone()).unwrap();
        let mut world = World { worker, server: Server::new(22, 30, START), sent, told, events, now: START, new: Cell::new(0) };
        assert_eq!(world.told().1.last().unwrap(), "20 accounts");
        let token = format!(r#"{{"access_token":"access-20-1","expires_in":3599,"refresh_token":"key-20","scope":"https://mail.google.com/"}}"#);
        world.server.accounts[20].token = 1;
        back.send(Event::Exchanged(Reply::Answer(200, token.into_bytes()))).unwrap();
        world.pass(300_000);
        let (mails, rest) = world.told();
        assert_eq!((mails, rest, kept.borrow().len()), (21 * 30, vec!["21 accounts".to_string()], 21));
        assert_eq!(world.new.get(), 0, "old mail is no news");

        // Nothing happens for ten minutes: one request every five seconds, and one in fifteen while nobody looks.
        assert_eq!(world.pass(600_000), 120);
        back.send(Event::Front(false)).unwrap();
        world.pass(60_000);
        assert_eq!(world.pass(600_000), 40);
        assert_eq!(world.told().0, 0);

        // Looking at the window again asks at once, and the new mail is there and can be found.
        world.server.accounts[7].gmail.arrive(&["INBOX", "UNREAD"], "istimewa", None);
        back.send(Event::Front(true)).unwrap();
        assert_eq!(world.pass(100), 2);
        assert_eq!((world.told().0, world.new.get()), (1, 1));
        let mut found = Bits::new(1000);
        words.find("mail", false, ANYWHERE, &mut found);
        assert_eq!(found.count(), 21 * 30 + 1);

        // Reading a mail, putting it away and taking that back all reach Gmail. A picture that the mail does not have is none.
        let gmail = world.server.accounts[7].gmail.arrive(&["INBOX", "UNREAD"], "klik", None);
        world.pass(6_000);
        let store = Store::open(&dir.join("mail.db")).unwrap();
        let mail = (1..1000).find(|mail| store.gmail(*mail).is_ok_and(|(_, number)| number == gmail)).unwrap();
        for (event, labels) in [(Event::Act(vec![mail], Action::Read), "INBOX"), (Event::Act(vec![mail], Action::Archive), ""), (Event::Undo, "INBOX"), (Event::Undo, "INBOX")] {
            back.send(event).unwrap();
            world.pass(8_000);
            let at_gmail: Vec<String> = world.server.accounts[7].gmail.labels(gmail).unwrap().iter().map(|label| label.to_string()).collect();
            assert_eq!(at_gmail.join(" "), labels);
        }
        let (give, got) = channel();
        back.send(Event::Whole(mail, Box::new(move |mail| give.send(mail.is_some_and(|mail| mail.picture("x@y").is_none())).unwrap()))).unwrap();
        world.pass(100);
        assert!(got.try_recv().unwrap());
        world.told();

        // Labels are made, named again and taken away, and the mails that had them lose them. A name that is taken is told.
        let seven = store.gmail(mail).unwrap().0;
        let names = || store.labels(seven).unwrap().into_iter().map(|(_, id, name)| format!("{id} {name}")).collect::<Vec<_>>();
        assert_eq!(names().len(), 2);
        for (id, name, want) in [(None, Some("Bills"), "Label_3 Bills"), (Some("Label_3"), Some("Paid"), "Label_3 Paid")] {
            back.send(Event::Label(seven, id.map(str::to_string), name.map(str::to_string))).unwrap();
            world.pass(6_000);
            assert!(names().contains(&want.to_string()), "{:?}", names());
        }
        let label = store.labels(seven).unwrap().into_iter().find(|label| label.2 == "Paid").unwrap().0;
        back.send(Event::Act(vec![mail], Action::Move(label, None))).unwrap();
        world.pass(8_000);
        assert_eq!((world.server.accounts[7].gmail.labels(gmail).unwrap().iter().cloned().collect::<Vec<_>>(), store.labels_of(mail).unwrap()), (vec!["Label_3".to_string()], vec![label]));
        back.send(Event::Label(seven, Some("Label_3".into()), None)).unwrap();
        world.pass(6_000);
        assert_eq!((names().len(), store.labels_of(mail).unwrap()), (2, vec![]));
        world.told();
        back.send(Event::Label(seven, None, Some("label_1".into()))).unwrap();
        world.pass(6_000);
        assert_eq!(world.told().1, ["Gmail did not change the label. Label name exists or conflicts"]);

        // Put off for a minute: out of the Inbox at once, and back in it as unread mail when the time is over.
        back.send(Event::Act(vec![mail], Action::Inbox)).unwrap();
        let until = (world.now / 1000) as u32 + 60;
        back.send(Event::Act(vec![mail], Action::Snooze(until))).unwrap();
        world.pass(50_000);
        assert_eq!((world.server.accounts[7].gmail.labels(gmail).unwrap().len(), store.mail(mail).unwrap().flags), (0, SNOOZED));
        world.pass(20_000);
        assert_eq!((world.server.accounts[7].gmail.labels(gmail).unwrap().len(), store.mail(mail).unwrap().flags), (2, INBOX | UNREAD | BACK));

        // Mail from someone who is blocked goes to Trash without a word, and older mail stays.
        back.send(Event::Blocked(vec![("@example".into(), u32::MAX), ("@mail.example".into(), (world.now / 1000) as u32)])).unwrap();
        world.pass(1_000);
        world.told();
        let blocked = world.server.accounts[7].gmail.arrive(&["INBOX", "UNREAD"], "", None);
        world.pass(20_000);
        assert!(world.server.accounts[7].gmail.labels(blocked).unwrap().contains("TRASH"));
        assert_eq!((world.told().1, world.new.get()), (vec![], 0));
        back.send(Event::Blocked(vec![])).unwrap();
        world.told();

        // A mail that is written: a draft that follows every change, a send that is taken back in time, and one that is not.
        let nine = store.accounts().unwrap().iter().find(|account| account.address == "user9@mail.example").unwrap().id;
        let paper = |marker: &str, text: &str| Paper { account: nine, marker: marker.into(), raw: format!("{marker}#{text}").into(), thread: None, old: false };
        let ours = |marker: &str| (nine, marker.to_string());
        let drafts = |world: &World, marker: &str| world.server.accounts[9].gmail.drafts_of(marker).join(" ");
        back.send(Event::Write(paper("one", "a"), None)).unwrap();
        world.pass(1_000);
        assert_eq!(drafts(&world, "one"), "one#a");
        back.send(Event::Write(paper("one", "b"), None)).unwrap();
        world.pass(5_000);
        assert_eq!(drafts(&world, "one"), "one#b");
        back.send(Event::Write(paper("one", "c"), Some(world.now + 5_000))).unwrap();
        world.pass(3_000);
        let (account, marker) = ours("one");
        back.send(Event::Hold(account, marker)).unwrap();
        world.pass(20_000);
        assert_eq!((drafts(&world, "one"), world.server.accounts[9].gmail.sent.len()), ("one#c".into(), 0));
        assert_eq!(world.told().1, Vec::<String>::new());
        back.send(Event::Write(paper("one", "d"), Some(world.now + 5_000))).unwrap();
        world.pass(4_000);
        assert!(world.server.accounts[9].gmail.sent.is_empty());
        world.pass(4_000);
        assert_eq!((world.server.accounts[9].gmail.sent["one"], &*world.server.accounts[9].gmail.said["one"], drafts(&world, "one")), (1, "one#d", String::new()));
        assert_eq!(world.told().1, ["sent one"]);
        // Too late for all of these. A draft that is thrown away is gone at Gmail too.
        let (account, marker) = ours("one");
        back.send(Event::Hold(account, marker)).unwrap();
        back.send(Event::Write(paper("one", "e"), Some(0))).unwrap();
        back.send(Event::Write(paper("two", "a"), None)).unwrap();
        world.pass(2_000);
        assert_eq!((world.told().1, drafts(&world, "two")), (vec!["late one".to_string(); 2], "two#a".into()));
        let (account, marker) = ours("two");
        back.send(Event::Away(account, marker)).unwrap();
        back.send(Event::Write(paper("two", "b"), None)).unwrap();
        world.pass(600_000);
        assert_eq!((drafts(&world, "two"), world.server.accounts[9].gmail.sent["one"], world.server.accounts[9].gmail.sent.len()), (String::new(), 1, 1));
        assert_eq!(world.told().1, ["late two"]);

        // Google forgets a token early. A second later all is well again.
        world.server.accounts[3].token += 1;
        world.server.accounts[3].gmail.arrive(&["INBOX"], "other", None);
        world.pass(12_000);
        assert_eq!((world.told(), world.new.get()), ((1, vec![]), 0), "it was read elsewhere already");

        // One account takes the permission back and one may not use the API. Both are told once, and the others go on.
        world.server.accounts[4].revoked = true;
        world.server.accounts[5].closed = true;
        world.pass(60_000);
        world.server.accounts[6].gmail.arrive(&["INBOX"], "terus", None);
        let asked = world.pass(600_000);
        let (mails, rest) = world.told();
        assert_eq!((mails, rest.len()), (1, 2), "{rest:?}");
        assert!(rest[0].contains("user4@") || rest[1].contains("user4@"), "{rest:?}");
        assert!(asked < 150, "{asked}");

        // Without a network nothing is tried. With it again everything is asked at once.
        back.send(Event::Online(false)).unwrap();
        world.pass(1);
        assert_eq!(world.pass(3_600_000), 0);
        world.server.accounts[8].gmail.arrive(&["INBOX"], "tadi", None);
        back.send(Event::Online(true)).unwrap();
        world.pass(2_000);
        assert_eq!(world.told().0, 1);

        // A new account has more mail than Gmail hands out in ten minutes. What a search finds comes first, however old it is.
        let old = world.server.accounts[21].gmail.arrive(&["INBOX"], "langka", None);
        for _ in 0..900 {
            world.server.accounts[21].gmail.arrive(&["INBOX"], "banyak", None);
        }
        world.server.accounts[21].token = 1;
        let token = r#"{"access_token":"access-21-1","expires_in":3599,"refresh_token":"key-21","scope":"https://mail.google.com/"}"#;
        back.send(Event::Exchanged(Reply::Answer(200, token.into()))).unwrap();
        world.pass(60_000);
        let here = |id| (1..3000).any(|mail| store.gmail(mail).is_ok_and(|(_, number)| number == id));
        assert!(!here(old));
        back.send(Event::Search("langka".into(), None)).unwrap();
        world.pass(3_000);
        assert!(here(old));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
