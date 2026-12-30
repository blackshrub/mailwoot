//! The invented Gmail behind the addresses that Google has, for several accounts at once. `trial serve` offers it over HTTP, so that the
//! app on the Mac can be tried with its real network code and without a mail account.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use engine::compose::{File, Letter, kind_of};
use engine::index::{DRAFT, FLAGGED, GONE, INBOX, SENT, SPAM, TRASH, UNREAD};
use engine::invite::in_greenwich;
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

/// Where the invented senders keep their pages, on the port that `tools/mac/tour.sh` opens.
/// A square that goes from left to right in four pictures.
const MOVES: &str = "R0lGODlheAAkAIEAAPrw3Nx4KAAAAAAAACH/C05FVFNDQVBFMi4wAwEAAAAh+QQAFAAAACwAAAAAeAAkAAAIlgABCBxIsKDBgwgTKlzIsKHDhxAjSpxIsaLFixgzatzIsaPHjyBDihxJsqTJkyhTqlzJsqXLlzBBBphJs6bNmTFzErzJs6bOnz2D/tQZtOfQnEV5Ho2Z9OZSmE1tPn0Z1efUllVpXsWaNcBWll29flUZdizZrmZTlk17ci3bkm7fjowrt67du3jz6t3Lt6/fv4ADC/YbEAAh+QQBFAACACwIAAoAKwARAIH68NwoWqAAAAAAAAAIaQABCBxIsKBAAQgTJgzAsKHDhwwNSiSosCLEiw4naqyoEKNHjRM5LvR4EaREkQhJljRZEKUAlRBZtkQJ86FMijRrNrw50KXOnTwB+PwZIKjQnD+NDk0adKlOpUifNo1aE6pIokWnXiUaEAAh+QQBFAACACwiAAoAKwARAIH68NzceCgAAAAAAAAIaQABCBxIsKBAAQgTJgzAsKHDhwwNSiSosCLEiw4naqyoEKNHjRM5LvR4EaREkQhJljRZEKUAlRBZtkQJ86FMijRrNrw50KXOnTwB+PwZIKjQnD+NDk0adKlOpUifNo1aE6pIokWnXiUaEAAh+QQBFAACACw8AAoAKwARAIH68NwoWqAAAAAAAAAIaQABCBxIsKBAAQgTJgzAsKHDhwwNSiSosCLEiw4naqyoEKNHjRM5LvR4EaREkQhJljRZEKUAlRBZtkQJ86FMijRrNrw50KXOnTwB+PwZIKjQnD+NDk0adKlOpUifNo1aE6pIokWnXiUaEAA7";

pub const PAGES: &str = "http://127.0.0.1:48123/leave";

/// An invented photo of a plate on a table, standing or lying, as the simplest file that has dots: a bitmap.
fn plate(n: usize) -> Vec<u8> {
    let (wide, high) = if n % 3 == 1 { (144_i32, 192_i32) } else { (192, 144) };
    let (wood, food) = ([[58, 92, 140], [70, 74, 82], [120, 150, 176]][n % 3], [[60, 170, 90], [40, 90, 220], [50, 190, 240], [150, 80, 170]][n % 4]);
    let mut out = b"BM".to_vec();
    out.extend((54 + wide * high * 3).to_le_bytes());
    out.extend([0_u32, 54, 40].iter().flat_map(|number| number.to_le_bytes()));
    out.extend([wide, high].iter().flat_map(|number| number.to_le_bytes()));
    out.extend([1, 0, 24, 0]);
    out.extend([0; 24]);
    for y in 0..high {
        for x in 0..wide {
            let far = f64::from((x - wide / 2).pow(2) + (y - high / 2).pow(2)).sqrt();
            let light = 0.75 + 0.35 * f64::from(y) / f64::from(high);
            let color = if far < 30.0 + 4.0 * f64::from((x * 7 + y * 5) % 11) / 11.0 { food } else if far < 52.0 { [240, 244, 246] } else if far < 55.0 { [200, 206, 210] } else { wood };
            out.extend(color.map(|part| (f64::from(part) * light).min(255.0) as u8));
        }
    }
    out
}

impl Server {
    pub fn of(accounts: Vec<Account>) -> Self {
        Self { accounts, requests: 0, fetched: vec![] }
    }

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
        Self::of(accounts.collect())
    }

    /// Accounts with mail to look at: the invented mail of `sample`, with files, labels, drafts and lists that can be left.
    pub fn shown(accounts: u64, mails: u32, now: i64) -> Self {
        let words = sample::corpus::Words::new(25_000);
        let accounts = (0..accounts).map(|n| {
            let address = format!("user{n}@mail.example");
            let mut gmail = Gmail::honest(Random(n + 1), now, &address);
            gmail.own = [("Label_1", "Clients"), ("Label_2", "Invoices"), ("Label_3", "Family")].map(|(id, name)| (id.into(), name.into())).into();
            let mut threads = std::collections::HashMap::new();
            for mail in (0..mails as usize).rev() {
                let new = sample::mail(&words, mail * 7 + n as usize, (now / 1000) as u32);
                let flags = new.mail.flags;
                let mine = flags & (SENT | DRAFT) != 0;
                let other = if mine { &new.head.to } else { &new.head.from };
                let files = new.head.files.lines().map(|name| {
                    let picture = kind_of(name).starts_with("image/");
                    let bytes = if picture { include_bytes!("../../docs/images/icon.png").to_vec() } else { format!("This is {name}, an invented file.\n").into_bytes() };
                    let name = if picture { "Label design.png" } else { name };
                    File { name: name.into(), kind: kind_of(name).into(), id: String::new(), bytes }
                });
                let letter = Letter {
                    from: if mine { address.clone() } else { other.clone() }, to: if mine { other.clone() } else { address.clone() },
                    subject: new.head.subject, html: new.body.unwrap_or_default(), files: files.collect(), ..Letter::default()
                };
                let mut raw = String::from_utf8(letter.raw(&format!("mail{mail}.{address}"), new.mail.date)).expect("the engine writes text");
                if !new.leave.is_empty() {
                    raw.insert_str(0, "List-Unsubscribe: <mailto:leave@list.example?subject=unsubscribe>\r\n");
                }
                let mut labels: Vec<&str> = [(INBOX, "INBOX"), (UNREAD, "UNREAD"), (FLAGGED, "STARRED"), (SENT, "SENT"), (DRAFT, "DRAFT"), (SPAM, "SPAM"), (TRASH, "TRASH")]
                    .into_iter().filter(|(flag, _)| flags & flag != 0).map(|(_, name)| name).collect();
                if flags & INBOX != 0 {
                    labels.extend([(3, "Label_1"), (5, "Label_2"), (7, "IMPORTANT")].into_iter().filter(|(every, _)| mail % every == 0).map(|(_, name)| name));
                }
                gmail.now = i64::from(new.mail.date) * 1000;
                let thread = threads.get(&new.mail.thread).copied();
                let id = gmail.arrive(&labels, &raw, thread);
                threads.entry(new.mail.thread).or_insert(id);
                if flags & DRAFT != 0 {
                    gmail.keep_draft(id);
                }
            }
            // Old mail whose text is only at Gmail. Of the second one Gmail does not give it.
            for (at, days, subject) in [(0, 200, "Lease for the summer house"), (1, 210, "Keys for the boat shed")].into_iter().filter(|_| n == 0) {
                let html = format!("<p>Hello,</p><p>The papers for this summer are ready to sign. {subject} was the first thing on our list, and it is done now.</p><p>Best regards,<br>Marta Lind</p>");
                let files = if at == 0 { vec![File { name: "Lease.pdf".into(), kind: "application/pdf".into(), id: String::new(), bytes: b"This is Lease.pdf, an invented file.\n".to_vec() }] } else { vec![] };
                gmail.now = now - days * 86_400_000;
                let letter = Letter { from: "Marta Lind <marta@else.example>".into(), to: address.clone(), subject: subject.into(), html, files, ..Letter::default() };
                let mut raw = String::from_utf8(letter.raw(&format!("mail-old{at}.{address}"), (gmail.now / 1000) as u32)).expect("the engine writes text");
                if at == 1 {
                    raw.insert_str(0, "X-Refused: yes\r\n");
                }
                gmail.arrive(&["INBOX"], &raw, None);
                gmail.now = now;
            }
            // Words that stand only in files: in a document, on a scanned page and on a photo.
            if n == 0 {
                let files = [("Berth contract.pdf", &include_bytes!("../files/contract.pdf")[..]), ("Receipt 118.pdf", include_bytes!("../files/receipt.pdf")), ("Trips.png", include_bytes!("../files/board.png"))];
                let files = files.map(|(name, bytes)| File { name: name.into(), kind: kind_of(name).into(), id: String::new(), bytes: bytes.to_vec() }).into();
                gmail.now = now - 5 * 3_600_000;
                let letter = Letter { from: "Marta Lind <marta@else.example>".into(), to: address.clone(), subject: "Papers for the marina".into(), html: "<p>Hello,</p><p>Here is all that you asked for.</p><p>Marta</p>".into(), files, ..Letter::default() };
                gmail.arrive(&["INBOX"], &String::from_utf8(letter.raw(&format!("mail-files.{address}"), (gmail.now / 1000) as u32)).expect("the engine writes text"), None);
                gmail.now = now;
            }
            // Two senders who are not who they say they are, among the honest ones.
            let false_ones = [
                ("PayPal Support <help@paypa1.example>", "Your account is limited", "Please confirm your account within a day.", "pass"),
                ("Harbor Goods <orders@harborgoods.example>", "New bank details for invoice 0231", "From today on, please pay to the new account below.", "fail"),
            ];
            for (at, (from, subject, text, found)) in false_ones.into_iter().enumerate().filter(|_| n == 0) {
                let html = format!("<p>Hello,</p><p>{text}</p><p><a href=\"https://login.elsewhere.example/\">Open your account</a></p>");
                let letter = Letter { from: from.into(), to: address.clone(), subject: subject.into(), html, ..Letter::default() };
                gmail.now = now - (30 + at as i64) * 3_600_000;
                let mut raw = String::from_utf8(letter.raw(&format!("mail-false{at}.{address}"), (gmail.now / 1000) as u32)).expect("the engine writes text");
                raw.insert_str(0, &format!("Authentication-Results: mx.google.com; dmarc={found} (p=NONE sp=NONE dis=NONE) header.from=mail.example\r\nList-Unsubscribe: <mailto:yes@paypa1.example>\r\n"));
                gmail.arrive(&["INBOX"], &raw, None);
            }
            // Lists that are left on a page: one where a press is enough, one that wants a password, and one whose server is gone.
            let lists = [("Garden Letter <news@garden-letter.example>", format!("<{PAGES}/easy>")), ("Cinema Club <club@cinema.example>", format!("<{PAGES}/closed>")), ("Ticket Office <tickets@gone.example>", "<https://gone.invalid/leave>".into())];
            for (at, (from, way)) in lists.into_iter().enumerate().filter(|_| n == 0) {
                for week in 0..3 {
                    let letter = Letter { from: from.into(), to: address.clone(), subject: format!("News of week {}", 40 + week), html: "<p>Hello,</p><p>Here is what happened this week.</p>".into(), ..Letter::default() };
                    gmail.now = now - (200 + week * 168 + at as i64) * 3_600_000;
                    let mut raw = String::from_utf8(letter.raw(&format!("mail-list{at}{week}.{address}"), (gmail.now / 1000) as u32)).expect("the engine writes text");
                    raw.insert_str(0, &format!("List-Unsubscribe: {way}\r\nList-Unsubscribe-Post: List-Unsubscribe=One-Click\r\n"));
                    gmail.arrive(&["INBOX"], &raw, None);
                }
            }
            // A shop that writes with its logo, and somebody who took it.
            for (at, from) in ["Harbor Goods <orders@office.example>", "Harbor Goods <orders@office.example>", "Delivery Desk <desk@parcel-help.example>"].into_iter().enumerate().filter(|_| n == 0) {
                let html = format!("<p><img width=\"240\" height=\"80\" src=\"data:image/png;base64,{}\"></p><p>Hello,</p><p>Your delivery note is ready.</p>", sample::logo());
                let letter = Letter { from: from.into(), to: address.clone(), subject: format!("Delivery note {}", at + 1), html, ..Letter::default() };
                gmail.now = now - (50 - at as i64) * 3_600_000;
                gmail.arrive(&["INBOX"], &String::from_utf8(letter.raw(&format!("mail-logo{at}.{address}"), (gmail.now / 1000) as u32)).expect("the engine writes text"), None);
            }
            // A meeting in three days, and one that does not take place.
            for (at, (subject, how, title)) in [("Invitation: Spring catalog review", "REQUEST", "Spring catalog review"), ("Canceled: Warehouse walk-through", "CANCEL", "Warehouse walk-through")].into_iter().enumerate().filter(|_| n == 0) {
                let start = engine::when::midnight((now / 1000) as u32, -3 - at as i32) + 14 * 3600;
                let calendar = format!(
                    "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:{how}\r\nBEGIN:VEVENT\r\nUID:meeting-{at}@office.example\r\nSEQUENCE:0\r\nDTSTART:{}\r\nDTEND:{}\r\nSUMMARY:{title}\r\n\
                     LOCATION:Studio 2\\, second floor\r\nORGANIZER;CN=Hannah Whitlock:mailto:hannah.whitlock@office.example\r\nATTENDEE;CN={address};PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:{address}\r\n\
                     ATTENDEE;CN=Tomas Lindqvist;PARTSTAT=ACCEPTED:mailto:tomas@office.example\r\nATTENDEE;CN=Priya Raghunathan;PARTSTAT=NEEDS-ACTION:mailto:priya@office.example\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
                    in_greenwich(start), in_greenwich(start + 3600));
                let html = if at == 0 { "<p>Hello,</p><p>We go through the new catalog page by page. Please bring the label samples.</p><p>Hannah</p>" } else { "<p>Hello,</p><p>The hall is closed that day, so we do not meet.</p><p>Hannah</p>" };
                let letter = Letter { from: "Hannah Whitlock <hannah.whitlock@office.example>".into(), to: address.clone(), subject: subject.into(), html: html.into(), calendar: Some(calendar), ..Letter::default() };
                gmail.now = now - (22 + at as i64) * 3_600_000;
                gmail.arrive(&["INBOX"], &String::from_utf8(letter.raw(&format!("mail-meeting{at}.{address}"), (gmail.now / 1000) as u32)).expect("the engine writes text"), None);
            }
            if n == 0 {
                // So many files that they do not all stand over the text at once.
                let files = (1..=14).map(|at| format!("Table {at:02}.jpg")).enumerate().map(|(at, name)| File { bytes: plate(at), name, kind: "image/jpeg".into(), id: String::new() }).collect();
                let letter = Letter { from: "Nora Fields <nora@photo-studio.example>".into(), to: address.clone(), subject: "Photos for the winter menu".into(), html: "<p>Hello,</p><p>Here are the fourteen photos. Numbers four and nine are my own choice for the cover.</p><p>Nora</p>".into(), files, ..Letter::default() };
                gmail.now = now - 21 * 3_600_000;
                gmail.arrive(&["INBOX"], &String::from_utf8(letter.raw(&format!("mail-photos.{address}"), (gmail.now / 1000) as u32)).expect("the engine writes text"), None);
                // An answer with the older mail under it, a picture that moves, and one that would tell when it is opened.
                let html = format!(
                    "<div>Hello,</div><div>The blue one it is. The painter comes on Thursday.</div><div><img src=\"data:image/gif;base64,{MOVES}\"></div>\
                     <img src=\"https://post.mail.example/open?id=7\" width=\"1\" height=\"1\"><br><div class=\"gmail_quote\"><div class=\"gmail_attr\">On Monday Ana wrote:<br></div>\
                     <blockquote class=\"gmail_quote\" style=\"margin:0 0 0 1ex;border-left:1px solid #ccc;padding-left:1ex\"><div>Which colour do you like for the front door?</div></blockquote></div>");
                let cc = ["Hannah Whitlock", "Tomas Lindqvist", "Nora Fields", "Marta Lind", "Jonas Weber", "Aiko Tanaka", "Samuel Okoro", "Lucia Romano", "Peter Novak", "Ines Duarte", "Farah Haddad", "Bram de Wit"]
                    .map(|name| format!("{name} <{}@office.example>", name.to_lowercase().replace(' ', "."))).join(", ");
                let letter = Letter { from: "Olaf Berg <olaf@painters.example>".into(), to: format!("{address}, Priya Raghunathan <priya@office.example>"), cc, subject: "Re: Paint for the front door".into(), html, ..Letter::default() };
                gmail.now = now - 23 * 3_600_000;
                gmail.arrive(&["INBOX"], &String::from_utf8(letter.raw(&format!("mail-door.{address}"), (gmail.now / 1000) as u32)).expect("the engine writes text"), None);
                let letter = Letter { from: "Harbor Bank <hello@harborbank.example>".into(), to: address.clone(), subject: "Sign in to Harbor Bank".into(), html: "<p>Hello,</p><p>Your verification code is:</p><h1>482 913</h1><p>It is valid for ten minutes.</p>".into(), ..Letter::default() };
                gmail.now = now - 20 * 3_600_000;
                gmail.arrive(&["INBOX"], &String::from_utf8(letter.raw(&format!("mail-code.{address}"), (gmail.now / 1000) as u32)).expect("the engine writes text"), None);
            }
            gmail.now = now;
            Account { gmail, token: 0, revoked: false, closed: false }
        });
        Self::of(accounts.collect())
    }

    /// Answers a request as Google does. `token` is what follows `Bearer`.
    pub fn answer(&mut self, method: Method, path: &str, kind: &str, token: &str, body: &[u8]) -> (u16, Vec<u8>) {
        self.requests += 1;
        let text = String::from_utf8_lossy(body);
        // Not Google's: what a trial with a window looks at, to know that a click has reached Gmail.
        if let Some(page) = path.strip_prefix("/leave/") {
            let inside = match page {
                "easy" => "<h1>Sorry to see you go</h1><p>If you unsubscribe, you will no longer receive our news.</p><form method=post action=/leave/done><button>Unsubscribe</button></form>",
                "closed" => "<h1>Sign in to change what you get</h1><form><input name=user> <input type=password name=word> <button>Continue</button></form>",
                _ => "<h1>Done</h1><p>You have been unsubscribed.</p>",
            };
            return (200, format!("<!doctype html><title>Garden Letter</title>{inside}").into_bytes());
        }
        if path == "/told" {
            return (200, json!(self.accounts.iter().map(|account| { let mut told = account.gmail.told(); told["revoked"] = account.revoked.into(); told }).collect::<Vec<_>>()).to_string().into_bytes());
        }
        // Not Google's either: a mail that comes while somebody looks, as `/arrive/<account>/<subject>`. With `/web` after that it is one that only a web view
        // can show, and with `/again` it goes on with the conversation of that subject.
        if let Some((n, rest)) = path.strip_prefix("/arrive/").and_then(|rest| rest.split_once('/')) {
            let Some(account) = n.parse::<usize>().ok().and_then(|n| self.accounts.get_mut(n)) else { return (404, vec![]) };
            let (subject, how) = rest.split_once('/').unwrap_or((rest, ""));
            let subject = subject.replace('-', " ");
            let thread = if how == "again" { account.gmail.thread_of(&subject) } else { None };
            let (kind, text) = if how == "web" { ("html", "<div style=\"padding:40px;background:radial-gradient(#fff4d6, #ffd0a8)\"><h1>Lanterns for the garden</h1><p>This one came a moment ago.</p></div>") } else { ("plain", "This one came a moment ago.") };
            account.gmail.arrive(&["INBOX", "UNREAD"], &format!("From: Nadia Winter <nadia@winterstudio.example>\r\nTo: a@mail.example\r\nSubject: {subject}\r\nMessage-ID: <came-{}@winterstudio.example>\r\nContent-Type: text/{kind}\r\n\r\n{text}", self.requests), thread);
            return (200, b"{}".to_vec());
        }
        if path == "/revoke" {
            let known = text.strip_prefix("token=key-").and_then(|n| n.parse::<usize>().ok()).and_then(|n| self.accounts.get_mut(n)).filter(|account| !account.revoked);
            return known.map_or_else(|| (400, br#"{"error":"invalid_token"}"#.to_vec()), |account| { account.revoked = true; (200, b"{}".to_vec()) });
        }
        if path == "/token" {
            let of = |name: &str| text.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('=')?.rsplit('-').next()?.parse::<usize>().ok());
            let Some(n) = of("refresh_token").or(of("code")).filter(|n| !self.accounts[*n].revoked) else { return (400, br#"{"error":"invalid_grant"}"#.to_vec()) };
            self.accounts[n].token += 1;
            let mut answer = json!({ "access_token": format!("access-{n}-{}", self.accounts[n].token), "expires_in": 3599, "scope": "https://www.googleapis.com/auth/gmail.modify https://www.googleapis.com/auth/userinfo.profile", "token_type": "Bearer" });
            if of("code").is_some() {
                answer["refresh_token"] = format!("key-{n}").into();
            }
            return (200, answer.to_string().into_bytes());
        }
        if path.starts_with("/oauth2/v2/userinfo") {
            return (200, br#"{"picture":"https://photos.example/a"}"#.to_vec());
        }
        let mark = kind.split_once("boundary=").map(|(_, mark)| format!("--{mark}")).unwrap_or_default();
        if let Some(path) = path.strip_prefix("/upload").and_then(|path| path.strip_suffix("uploadType=multipart")).map(|path| path.trim_end_matches(|c| c == '?' || c == '&')) {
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
            // The first time the engine learns that it is old.
            if u64::from_str_radix(id, 16).is_ok_and(|id| account.gmail.is_refused(id)) && self.fetched.iter().any(|one| one.0 == id) {
                return (500, vec![]);
            }
            self.fetched.push((id.into(), account.gmail.now));
        }
        if let Some((id, _)) = path.strip_prefix("messages/").and_then(|rest| rest.split_once("?format=metadata")) && u64::from_str_radix(id, 16).is_ok_and(|id| account.gmail.is_refused(id)) {
            self.fetched.push((id.into(), account.gmail.now));
        }
        if let Some(talk) = path.strip_prefix("threads/").and_then(|rest| rest.strip_suffix("?format=full")).and_then(|talk| u64::from_str_radix(talk, 16).ok()) {
            self.fetched.extend(account.gmail.all().into_iter().filter(|(_, thread, _)| *thread == talk).map(|(id, ..)| (format!("{id:x}"), account.gmail.now)));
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
/// With `shown` or `album` the mails are ones to look at, and none comes by itself.
pub fn run(port: u16, accounts: u64, mails: u32, kind: &str) {
    let shown = !kind.is_empty();
    let server = Arc::new(Mutex::new(match kind {
        "album" => crate::album::server(now()),
        "shown" => Server::shown(accounts, mails, now()),
        _ => Server::new(accounts, mails, now()),
    }));
    let listener = TcpListener::bind(("127.0.0.1", port)).expect("the port is free");
    println!("ready");
    let world = server.clone();
    std::thread::spawn(move || {
        let mut came: Vec<(String, i64)> = vec![];
        for tenth in if shown { 1..1 } else { 1..usize::MAX } {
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
    let path = first.next()?;
    let (code, answer) = {
        let mut server = server.lock().unwrap();
        server.accounts.iter_mut().for_each(|account| account.gmail.now = now());
        server.answer(method, path, of("Content-Type"), of("Authorization").trim_start_matches("Bearer "), &body)
    };
    // What changes something at Gmail is noted, for a tour in which a step fails.
    if method != Method::Get && !path.starts_with("/batch") && path != "/token" {
        println!("{} {path} {code} {}", now(), String::from_utf8_lossy(&body[..body.len().min(300)]).replace(['\r', '\n'], " "));
    }
    stream.write_all(&[format!("HTTP/1.1 {code} X\r\nContent-Length: {}\r\n\r\n", answer.len()).as_bytes(), &answer].concat()).ok()
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::path::PathBuf;
    use std::sync::mpsc::{Receiver, Sender, channel};

    use engine::bits::Bits;
    use engine::google::Google;
    use engine::changes::Action;
    use engine::index::{BACK, FILES, SNOOZED, WAITS};
    use engine::invite::{Said, Wants};
    use engine::rule::Rule;
    use engine::store::Store;
    use engine::words::{ANYWHERE, Words};
    use engine::worker::{Around, Done, Event, Keys, Paper, Request, Tell, Worker};

    use super::*;

    const START: i64 = 1_800_000_000_000;

    struct World {
        worker: Worker,
        words: Arc<Words>,
        server: Server,
        sent: Rc<RefCell<Vec<(Request, Done)>>>,
        told: Rc<RefCell<Vec<Tell>>>,
        events: Receiver<Event>,
        now: i64,
        /// Mails that the person hears about.
        new: Cell<usize>,
        /// After so many mails of other programs the answer to one is lost.
        lose: u32,
        /// Files cannot be had for now.
        busy: bool,
        /// So often a file was asked for.
        files: u32,
        /// The requests of this account do not arrive.
        away: Option<usize>,
        /// When a file of this account is asked for next, it is taken out of the app before the answer is there.
        leaves: Option<(Sender<Event>, usize, u16)>,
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
                    self.files += u32::from(path.contains("/attachments/"));
                    let is_of = |n: usize| request.token.starts_with(&format!("access-{n}-"));
                    if path.contains("/attachments/") && let Some((back, _, account)) = self.leaves.take_if(|leaves| is_of(leaves.1)) {
                        back.send(Event::Forget(account)).unwrap();
                    }
                    if self.away.is_some_and(is_of) {
                        done(Reply::Unsent);
                        continue;
                    }
                    if self.busy && path.contains("/attachments/") {
                        done(Reply::Answer(503, vec![]));
                        continue;
                    }
                    let (code, body) = self.server.answer(request.method, path, request.kind, &request.token, &request.body.unwrap_or_default());
                    let ups = path.contains("internalDateSource") && self.lose > 0;
                    self.lose -= u32::from(ups);
                    done(if ups && self.lose == 0 { Reply::Lost } else { Reply::Answer(code, body) });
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
                    Tell::Unkept(marker, why) => rest.push(format!("not kept {marker}: {why}")),
                    Tell::Brought(brought) => rest.push(format!("brought {}", brought.all)),
                    Tell::Late(marker) => rest.push(format!("late {marker}")),
                    Tell::Accounts(accounts) => rest.push(format!("{} accounts", accounts.len())),
                    Tell::SignIn(address) => rest.push(format!("sign in {address}")),
                    Tell::Trouble(text) | Tell::Disk(text) => rest.push(text),
                    Tell::NotSignedIn(why) => rest.push(format!("not signed in: {why}")),
                    Tell::NotJoined(address, why) => rest.push(format!("not joined {address}: {why:?}")),
                    Tell::SignedIn(_) | Tell::Doing(_) | Tell::Face(..) | Tell::Fits { .. } => {}
                }
            }
            (mails, rest)
        }
    }

    fn world(name: &str, server: Server, count: usize) -> (World, Store, Sender<Event>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = r#"{"installed":{"client_id":"a","client_secret":"b","auth_uri":"http://google/auth","token_uri":"http://google/token","api_uri":"http://google"}}"#;
        std::fs::write(dir.join("google.json"), file).unwrap();
        let google = Google::read(&dir.join("google.json"));
        let (sent, told) = <(Rc<RefCell<Vec<(Request, Done)>>>, Rc<RefCell<Vec<Tell>>>)>::default();
        let (back, events) = channel();
        let around = Around {
            send: Box::new({ let sent = sent.clone(); move |request, done| sent.borrow_mut().push((request, done)) }),
            tell: Box::new({ let told = told.clone(); move |tell| told.borrow_mut().push(tell) }),
            keep: Box::new(|_| true),
            trust: |_, _| false,
            microsoft: None,
            dir: dir.clone(),
            read: Some(|bytes, kind, give| give(engine::inside::read(&bytes, kind))),
        };
        let words = Arc::new(Words::open(&dir.join("words")).unwrap());
        let keys: Keys = (0..count).map(|n| (format!("user{n}@mail.example"), format!("key-{n}"))).collect();
        let worker = Worker::new(Store::open(&dir.join("mail.db")).unwrap(), words.clone(), google, keys, around, back.clone()).unwrap();
        let store = Store::open(&dir.join("mail.db")).unwrap();
        (World { worker, words, server, sent, told, events, now: START, new: Cell::new(0), lose: 0, busy: false, files: 0, away: None, leaves: None }, store, back, dir)
    }

    /// A Mac that is still locked gives the keys later. Then all mail comes as after any other start, and what was done meanwhile reaches Gmail.
    #[test]
    fn keys_that_come_later_open_every_account() {
        let (mut world, store, back, dir) = world("locked", Server::shown(3, 60, START), 3);
        world.pass(60_000);
        let mail = (1..300).find(|id| store.mail(*id).is_ok_and(|mail| mail.account == 2 && mail.flags & engine::index::UNREAD != 0)).unwrap();
        let (_, number) = store.gmail(mail).unwrap();
        let count = || (1..400).filter(|id| store.mail(*id).is_ok()).count();
        let before = count();
        let file = Google::read(&dir.join("google.json"));
        let (sent, told) = (world.sent.clone(), world.told.clone());
        let around = Around {
            send: Box::new(move |request, done| sent.borrow_mut().push((request, done))),
            tell: Box::new(move |tell| told.borrow_mut().push(tell)),
            keep: Box::new(|_| true),
            trust: |_, _| false,
            microsoft: None,
            dir: dir.clone(),
            read: None,
        };
        world.told();
        world.worker = Worker::new(Store::open(&dir.join("mail.db")).unwrap(), world.words.clone(), file, Keys::new(), around, back.clone()).unwrap();
        assert_eq!(world.told().1.iter().filter(|word| word.starts_with("sign in")).count(), 3);
        back.send(Event::Act(vec![mail], Action::Read)).unwrap();
        assert_eq!(world.pass(60_000), 0, "without a key nothing goes out");

        world.server.accounts[0].gmail.now = world.now;
        world.server.accounts[0].gmail.arrive(&["INBOX", "UNREAD"], "terkunci", None);
        assert_eq!(world.pass(300_000), 0);
        world.server.accounts[0].gmail.now = world.now;
        world.server.accounts[0].gmail.arrive(&["INBOX", "UNREAD"], "baru saja", None);
        world.pass(30_000);
        back.send(Event::Unlocked((0..3).map(|n| (format!("user{n}@mail.example"), format!("key-{n}"))).collect())).unwrap();
        assert!(world.pass(60_000) > 0);
        let rest = world.told().1;
        assert!(rest.contains(&"3 accounts".into()) && !rest.iter().any(|word| word.starts_with("sign in")), "{rest:?}");
        // What came long before is no news, as after any start. What came a moment ago is, because the program starts itself again now and then.
        assert_eq!(world.new.get(), 1);
        world.server.accounts[2].gmail.arrive(&["INBOX", "UNREAD"], "terbuka", None);
        world.pass(20_000);
        world.told();
        assert_eq!(world.new.get(), 1);
        assert_eq!(count(), before + 3);
        assert!(!world.server.accounts[1].gmail.labels(number).unwrap().iter().any(|label| **label == *"UNREAD"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Whoever opens many mails in one minute still hears at once whether there is new mail.
    #[test]
    fn new_mail_is_asked_for_in_a_busy_minute() {
        let (mut world, store, back, dir) = world("busy", Server::shown(3, 60, START), 3);
        world.pass(10_000);
        let mails: Vec<u32> = (1..300).filter(|id| store.mail(*id).is_ok_and(|mail| mail.account == 1)).take(16).collect();
        let mut late = vec![];
        for opened in 0..16 {
            back.send(Event::Whole(mails[opened], Box::new(|_| ()))).unwrap();
            world.pass(200);
            world.told.take();
            back.send(Event::Check).unwrap();
            world.pass(500);
            let checking = world.told.take().iter().filter_map(|tell| if let Tell::Doing(doing) = tell { Some(doing.checking) } else { None }).next_back();
            if checking != Some(false) {
                late.push(opened);
            }
        }
        assert!(late.is_empty(), "{late:?}");
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Files, originals and drafts make the whole way: written by the engine, kept by Gmail, and read by the engine again.
    #[test]
    fn what_is_written_comes_back_the_same() {
        let (mut world, store, back, dir) = world("shown", Server::shown(2, 60, START), 2);
        world.pass(120_000);
        let all: Vec<(u32, engine::index::Mail)> = (1..200).filter_map(|id| Some((id, store.mail(id).ok()?))).collect();
        // Sixty in each account, the ones that are there to be tried, one with words in its files, and nine of lists that are left on a page. One of the two false ones did not come from the place that it names.
        assert_eq!(all.len(), 142);
        let unproven: Vec<u32> = all.iter().map(|(id, _)| *id).filter(|id| store.is_unproven(*id)).collect();
        assert!(unproven.len() == 1 && store.head(unproven[0]).unwrap().from.contains("harborgoods"));
        assert!(all.iter().any(|(id, _)| store.leave(*id).unwrap().contains("leave@list.example")));
        assert!(store.labels(all[0].1.account).unwrap().iter().any(|label| label.2 == "Invoices"));

        // Every file that the list names can be fetched, and is what it was.
        let files = |world: &mut World, mail: u32| {
            let (give, got) = channel();
            back.send(Event::Whole(mail, Box::new(move |whole| give.send(whole.map(|whole| (whole.files(), whole.letter()))).unwrap()))).unwrap();
            world.pass(100);
            got.try_recv().unwrap().unwrap()
        };
        let with: Vec<u32> = all.iter().filter(|(_, mail)| mail.flags & FILES != 0).map(|(id, _)| *id).collect();
        assert!(with.len() > 10, "{}", with.len());
        for mail in with {
            let (found, _) = files(&mut world, mail);
            assert_eq!(found.iter().map(|file| file.name.clone()).collect::<Vec<_>>().join("\n"), store.head(mail).unwrap().files);
            for file in found {
                let (give, got) = channel();
                back.send(Event::Bytes(mail, file.at, Box::new(move |bytes| give.send(bytes).unwrap()))).unwrap();
                world.pass(100);
                let bytes = got.try_recv().unwrap().unwrap();
                assert_eq!(bytes.len(), file.size as usize);
                assert!(match file.name.as_str() {
                    name if name.ends_with(".png") => bytes.starts_with(b"\x89PNG"),
                    name if name.starts_with("Table ") => bytes.starts_with(b"BM"),
                    "Berth contract.pdf" | "Receipt 118.pdf" => bytes.starts_with(b"%PDF") && bytes.ends_with(b"%%EOF\n"),
                    name => bytes == format!("This is {name}, an invented file.\n").as_bytes(),
                }, "{}", file.name);
            }
        }
        let (give, got) = channel();
        back.send(Event::Raw(all[0].0, Box::new(move |raw| give.send(raw).unwrap()))).unwrap();
        world.pass(100);
        assert!(String::from_utf8(got.try_recv().unwrap().unwrap()).unwrap().contains("Message-ID: <mail"));

        // A draft with a picture in its text and a file beside it is kept, comes back as mail of this account, and is sent.
        let account = store.accounts().unwrap()[1].id;
        let file = |name: &str, id: &str| File { name: name.into(), kind: kind_of(name).into(), id: id.into(), bytes: name.as_bytes().to_vec() };
        let letter = Letter {
            from: "Ratna \u{e9} <user1@mail.example>".into(), to: "Budi <budi@mail.example>".into(), subject: "Harga \u{2013} ongkos".into(),
            html: "<p>Halo <b>Budi</b> <img src=\"cid:g1\"></p>".into(), files: vec![file("daftar harga.pdf", ""), file("foto.png", "g1")], ..Letter::default()
        };
        let paper = || Paper { account, marker: "ours@mail.example".into(), raw: letter.raw("ours@mail.example", (START / 1000) as u32), thread: None, old: false, from: None, remind: 0 };
        back.send(Event::Write(paper(), None)).unwrap();
        world.pass(20_000);
        let draft = (1..300).find(|id| store.mail(*id).is_ok_and(|mail| mail.flags & DRAFT != 0 && mail.account == account) && store.head(*id).unwrap().subject == letter.subject).unwrap();
        let (found, (marker, read)) = files(&mut world, draft);
        assert_eq!((marker.as_str(), &read.subject, &read.html, read.to.replace('"', "")), ("ours@mail.example", &letter.subject, &letter.html, letter.to.clone()));
        assert_eq!(found.iter().map(|file| (file.name.as_str(), file.id.as_str())).collect::<Vec<_>>(), [("foto.png", "g1"), ("daftar harga.pdf", "")]);
        back.send(Event::Write(paper(), Some(world.now + 5_000))).unwrap();
        world.pass(30_000);
        assert_eq!((world.told().1.last().unwrap().as_str(), world.server.accounts[1].gmail.sent["ours@mail.example"]), ("sent ours@mail.example", 1));
        let sent = (1..300).find(|id| store.mail(*id).is_ok_and(|mail| mail.flags & SENT != 0) && store.head(*id).unwrap().subject == letter.subject).unwrap();
        assert_eq!(store.head(sent).unwrap().files, "daftar harga.pdf");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The disk is full when the person presses Send, and closes another window with a draft. Both are written once there is room, and what the person did in the
    /// meantime comes after them.
    #[test]
    fn what_a_full_disk_refuses_is_written_later() {
        let (mut world, store, back, dir) = world("full", Server::shown(1, 20, START), 1);
        world.pass(60_000);
        world.told();
        let account = store.accounts().unwrap()[0].id;
        let paper = |marker: &str| Paper { account, marker: marker.into(), raw: format!("{marker}#text").into(), thread: None, old: false, from: None, remind: 0 };
        let db = rusqlite::Connection::open(dir.join("mail.db")).unwrap();
        db.execute_batch("CREATE TRIGGER full BEFORE INSERT ON outbox BEGIN SELECT RAISE(FAIL, 'database or disk is full'); END").unwrap();
        for (marker, after) in [("send@mail.example", Some(world.now)), ("draft@mail.example", None), ("undone@mail.example", Some(world.now))] {
            assert!(world.worker.take(Event::Write(paper(marker), after), world.now).is_err());
        }
        back.send(Event::Hold(account, "undone@mail.example".into())).unwrap();
        assert!(world.worker.again(&world.events, world.now).is_err(), "it is still full");
        db.execute_batch("DROP TRIGGER full").unwrap();
        world.now += 10_000;
        world.worker.again(&world.events, world.now).unwrap();
        world.pass(30_000);
        let gmail = &world.server.accounts[0].gmail;
        assert_eq!(gmail.sent.iter().map(|(marker, times)| (marker.as_str(), *times)).collect::<Vec<_>>(), [("send@mail.example", 1)]);
        assert_eq!((gmail.drafts_of("draft@mail.example").len(), gmail.drafts_of("undone@mail.example").len()), (1, 1));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A draft is in the lists as soon as it is written, also without a network. Gmail gives it a number later, and nobody sees that. What was sent takes its
    /// place with the answer of Gmail.
    #[test]
    fn a_draft_shows_before_gmail_knows_it() {
        let (mut world, store, back, dir) = world("at-once", Server::shown(2, 60, START), 2);
        world.pass(120_000);
        let account = store.accounts().unwrap()[1].id;
        let paper = |marker: &str, subject: &str, thread, from| {
            let letter = Letter { from: "user1@mail.example".into(), to: "Budi <budi@mail.example>".into(), subject: subject.into(), html: "<p>a</p>".into(), files: vec![File { name: "a.txt".into(), kind: "text/plain".into(), id: String::new(), bytes: vec![65; 20_000] }], ..Letter::default() };
            Paper { account, marker: marker.into(), raw: letter.raw(marker, (START / 1000) as u32), thread, old: false, from, remind: 0 }
        };
        let all = |store: &Store, flag: u16, subject: &str| (1..400).filter(|id| store.mail(*id).is_ok_and(|mail| mail.account == account && mail.flags & (flag | GONE) == flag) && store.head(*id).is_ok_and(|head| head.subject.starts_with(subject))).collect::<Vec<u32>>();
        let at_gmail = |world: &World, marker: &str| world.server.accounts[1].gmail.drafts_of(marker).len();
        let answered = (1..400).find(|id| store.mail(*id).is_ok_and(|mail| mail.account == account && mail.flags & INBOX != 0)).unwrap();
        let thread = store.mail(answered).unwrap().thread;

        // An answer without a network: it is in its conversation at once, and its text and its file are there.
        world.server.accounts[1].gmail.now = world.now;
        back.send(Event::Online(false)).unwrap();
        world.told.take();
        back.send(Event::Write(paper("reply@mail.example", "Reply one", Some(thread), None), None)).unwrap();
        world.pass(1);
        let first = all(&store, DRAFT, "Reply");
        assert_eq!((first.len(), at_gmail(&world, "reply@mail.example")), (1, 0));
        assert!(world.told.take().iter().any(|tell| matches!(tell, Tell::Acted(mails, false) if mails.iter().any(|mail| mail.id == first[0]))));
        assert!(store.conversation(answered).unwrap().iter().any(|(mail, _)| mail.id == first[0]));
        assert_eq!(store.marker_of(first[0]).unwrap().unwrap(), "reply@mail.example");
        let (give, got) = channel();
        back.send(Event::Whole(first[0], Box::new(move |whole| give.send(whole.unwrap().files()).unwrap()))).unwrap();
        world.pass(1);
        let file = got.try_recv().unwrap().remove(0);
        let (give, got) = channel();
        back.send(Event::Bytes(first[0], file.at, Box::new(move |bytes| give.send(bytes).unwrap()))).unwrap();
        world.pass(1);
        assert_eq!((&*file.name, got.try_recv().unwrap().unwrap().len()), ("a.txt", 20_000));
        // The person writes on. There is one draft, with the last words.
        back.send(Event::Write(paper("reply@mail.example", "Reply two", Some(thread), None), None)).unwrap();
        world.pass(1);
        assert_eq!((all(&store, DRAFT, "Reply one").len(), all(&store, DRAFT, "Reply two").len()), (0, 1));

        // With the network it goes to Gmail and stays the same mail here, however the changes there and the answers follow each other.
        let two = all(&store, DRAFT, "Reply");
        back.send(Event::Online(true)).unwrap();
        world.pass(60_000);
        assert_eq!((all(&store, DRAFT, "Reply"), at_gmail(&world, "reply@mail.example")), (two, 1));
        for n in 3..9 {
            back.send(Event::Write(paper("reply@mail.example", &format!("Reply {n}"), Some(thread), None), None)).unwrap();
            for _ in 0..30 {
                world.pass(700);
                let now = all(&store, DRAFT, "Reply");
                assert_eq!((now.len(), store.head(now[0]).unwrap().subject), (1, format!("Reply {n}")));
            }
        }
        world.pass(60_000);
        assert_eq!((all(&store, DRAFT, "Reply").len(), at_gmail(&world, "reply@mail.example")), (1, 1));

        // What was sent stands there as soon as Gmail has taken it, and its draft does not.
        back.send(Event::Write(paper("reply@mail.example", "Reply sent", Some(thread), None), Some(world.now + 5_000))).unwrap();
        while world.server.accounts[1].gmail.sent.get("reply@mail.example").is_none() {
            world.pass(100);
        }
        world.pass(400);
        assert_eq!((all(&store, DRAFT, "Reply").len(), all(&store, SENT, "Reply sent").len()), (0, 1));
        world.pass(60_000);
        assert_eq!((all(&store, DRAFT, "Reply").len(), all(&store, SENT, "Reply sent").len()), (0, 1));

        // One that another program made, opened from the list and changed here, takes the place of the old one.
        let text = String::from_utf8(paper("old@else.example", "Else one", None, None).raw).unwrap();
        world.server.accounts[1].gmail.keep_new_draft(&text);
        world.pass(30_000);
        let old = all(&store, DRAFT, "Else");
        back.send(Event::Write(Paper { old: true, ..paper("old@else.example", "Else two", None, Some(old[0])) }, None)).unwrap();
        world.pass(1);
        assert_eq!((old.len(), all(&store, DRAFT, "Else one").len(), all(&store, DRAFT, "Else two").len()), (1, 0, 1));
        world.pass(60_000);
        assert_eq!((all(&store, DRAFT, "Else").len(), at_gmail(&world, "old@else.example")), (1, 1));

        // A new mail that leaves tomorrow says so in its row, before and after Gmail has given it a number.
        let tomorrow = world.now + 86_400_000;
        back.send(Event::Write(paper("later@mail.example", "Later", None, None), Some(tomorrow))).unwrap();
        world.pass(1);
        let leaves = |world: &World| { let later = all(&store, DRAFT, "Later"); assert_eq!(later.len(), 1); store.leaves(account, store.mail(later[0]).unwrap().thread, world.now).unwrap() };
        assert_eq!(leaves(&world), Some((tomorrow / 1000) as u32));
        world.pass(30_000);
        assert_eq!((leaves(&world), at_gmail(&world, "later@mail.example")), (Some((tomorrow / 1000) as u32), 1));

        // Thrown away before Gmail has heard of it, nothing is left of it anywhere.
        world.server.accounts[1].gmail.now = world.now;
        back.send(Event::Online(false)).unwrap();
        back.send(Event::Write(paper("never@mail.example", "Never", None, None), None)).unwrap();
        world.pass(1);
        let never = all(&store, DRAFT, "Never");
        back.send(Event::Away(account, "never@mail.example".into(), None)).unwrap();
        world.pass(1);
        assert_eq!((never.len(), all(&store, DRAFT, "Never").len()), (1, 0));
        world.pass(30_000);
        back.send(Event::Online(true)).unwrap();
        world.pass(60_000);
        assert_eq!((store.mail(never[0]).is_ok(), at_gmail(&world, "never@mail.example")), (false, 0));

        // A mail that Gmail refuses because of what stands in it, as the program for the pictures writes one.
        let letter = Letter { from: "user1@mail.example".into(), to: "Budi <budi@mail.example>".into(), subject: "No".into(), html: "<p>Everything stands on refused.example.</p>".into(), ..Letter::default() };
        world.told.take();
        back.send(Event::Write(Paper { account, marker: "words@mail.example".into(), raw: letter.raw("words@mail.example", (START / 1000) as u32), thread: None, old: false, from: None, remind: 0 }, Some(world.now))).unwrap();
        world.pass(30_000);
        assert!(world.told().1.iter().any(|told| told.starts_with("unsent words@mail.example")));

        // A new mail that was written and sent before Gmail had a number for it, and is refused, says so in its row until the person changes it.
        back.send(Event::Online(false)).unwrap();
        back.send(Event::Write(paper("refused@mail.example", "Refused", None, None), None)).unwrap();
        world.pass(1_000);
        let hangs = |store: &Store| { let refused = all(store, DRAFT, "Refused"); assert_eq!(refused.len(), 1); store.hangs(account, store.mail(refused[0]).unwrap().thread).unwrap() };
        assert!(!hangs(&store));
        back.send(Event::Write(paper("refused@mail.example", "Refused", None, None), Some(world.now))).unwrap();
        world.pass(1_000);
        back.send(Event::Online(true)).unwrap();
        world.pass(60_000);
        assert!(hangs(&store));
        back.send(Event::Write(paper("refused@mail.example", "Refused", None, None), None)).unwrap();
        world.pass(30_000);
        assert!(!hangs(&store));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A draft that the person deletes is out of sight at once and gone at Gmail a little later, whoever wrote it and however long ago that was.
    #[test]
    fn a_draft_that_is_deleted_stays_deleted() {
        let (mut world, store, back, dir) = world("drafts", Server::shown(2, 60, START), 2);
        world.pass(120_000);
        let account = store.accounts().unwrap()[1].id;
        let raw = |marker: &str, subject: &str| Letter { from: "user1@mail.example".into(), to: "Budi <budi@mail.example>".into(), subject: subject.into(), html: "<p>a</p>".into(), ..Letter::default() }.raw(marker, (START / 1000) as u32);
        let paper = |marker: &str, subject: &str| Paper { account, marker: marker.into(), raw: raw(marker, subject), thread: None, old: false, from: None, remind: 0 };
        let away = |marker: &str, mail| Event::Away(account, marker.into(), mail);
        let find = |store: &Store, subject: &str| (1..400).find(|id| store.mail(*id).is_ok_and(|mail| mail.account == account && mail.flags & (DRAFT | GONE) == DRAFT) && store.head(*id).is_ok_and(|head| head.subject == subject));
        let at_gmail = |world: &World, marker: &str| world.server.accounts[1].gmail.drafts_of(marker).len();
        for n in 0..5 {
            world.server.accounts[1].gmail.keep_new_draft(&String::from_utf8(raw(&format!("old{n}@else.example"), &format!("Old {n}"))).unwrap());
        }
        world.pass(30_000);

        // From the list, one that another program made. Undo brings it back, and later it is deleted for good without a label on it.
        let old = find(&store, "Old 3").unwrap();
        back.send(Event::Act(vec![old], Action::Trash)).unwrap();
        world.pass(1_000);
        assert_eq!((find(&store, "Old 3"), at_gmail(&world, "old3@else.example"), store.conversation(old).unwrap().len()), (None, 1, 0));
        back.send(Event::Undo).unwrap();
        world.pass(60_000);
        assert_eq!((find(&store, "Old 3"), at_gmail(&world, "old3@else.example")), (Some(old), 1));
        back.send(Event::Act(vec![old], Action::Trash)).unwrap();
        world.pass(60_000);
        assert_eq!((find(&store, "Old 3"), at_gmail(&world, "old3@else.example"), store.mail(old).is_ok()), (None, 0, false));
        // Too late for that one, and the person hears it.
        world.told.take();
        back.send(Event::Undo).unwrap();
        world.pass(100);
        assert!(world.told.take().iter().any(|tell| matches!(tell, Tell::Trouble(text) if text.contains("cannot be brought back"))));

        // From its window, one that this program did not write either.
        let old = find(&store, "Old 1").unwrap();
        back.send(away("old1@else.example", Some(old))).unwrap();
        world.pass(100);
        assert_eq!(find(&store, "Old 1"), None);
        back.send(Event::Keep(account, "old1@else.example".into())).unwrap();
        world.pass(60_000);
        assert_eq!((find(&store, "Old 1"), at_gmail(&world, "old1@else.example")), (Some(old), 1));
        back.send(away("old1@else.example", Some(old))).unwrap();
        world.pass(60_000);
        assert_eq!((find(&store, "Old 1"), at_gmail(&world, "old1@else.example")), (None, 0));

        // One of our own, before Gmail has given its number, and one whose list still shows it.
        back.send(Event::Write(paper("ours@mail.example", "Ours"), None)).unwrap();
        world.pass(1);
        back.send(away("ours@mail.example", None)).unwrap();
        world.pass(60_000);
        assert_eq!((find(&store, "Ours"), at_gmail(&world, "ours@mail.example")), (None, 0));
        back.send(Event::Write(paper("two@mail.example", "Two"), None)).unwrap();
        world.pass(30_000);
        let two = find(&store, "Two").unwrap();
        assert_eq!(store.marker_of(two).unwrap().unwrap(), "two@mail.example");
        back.send(Event::Act(vec![two], Action::Trash)).unwrap();
        world.pass(100);
        // Its window is still open, and the person goes on writing in it.
        back.send(Event::Write(paper("two@mail.example", "Two more"), None)).unwrap();
        world.pass(60_000);
        assert_eq!((find(&store, "Two"), find(&store, "Two more").is_some(), at_gmail(&world, "two@mail.example")), (None, true, 1));

        // The conversation that an answer belongs to is gone by the time it leaves. It goes out all the same.
        world.told.take();
        back.send(Event::Write(Paper { thread: Some(0xdead_beef), ..paper("late@mail.example", "Late") }, Some(world.now))).unwrap();
        world.pass(30_000);
        assert_eq!(world.told().1, ["sent late@mail.example"]);

        // Without a network a mail stays where the person can see it, and it leaves by itself later.
        world.server.accounts[1].gmail.now = world.now;
        back.send(Event::Online(false)).unwrap();
        back.send(Event::Write(paper("wait@mail.example", "Wait"), Some(world.now))).unwrap();
        world.pass(10_000);
        assert!(store.unsent(world.now).unwrap().is_empty());
        world.pass(10_000);
        let waits = store.unsent(world.now).unwrap();
        assert_eq!((waits.len(), &*waits[0].subject, &*waits[0].to, waits[0].stuck), (1, "Wait", "Budi", false));
        assert_eq!(store.outgoing_text(waits[0].id).unwrap().unwrap(), raw("wait@mail.example", "Wait"));
        back.send(Event::Online(true)).unwrap();
        world.pass(30_000);
        assert!(store.unsent(world.now).unwrap().is_empty());
        assert_eq!(world.server.accounts[1].gmail.sent["wait@mail.example"], 1);

        // Gmail refuses one for good. It is there after a new start too, with what Gmail said, until the person has done something with it.
        world.told.take();
        back.send(Event::Write(paper("refused@mail.example", "Refused"), Some(world.now))).unwrap();
        world.pass(30_000);
        assert!(world.told().1[0].starts_with("unsent refused@mail.example"));
        let stuck = Store::open(&dir.join("mail.db")).unwrap().unsent(world.now).unwrap();
        assert_eq!((stuck.len(), stuck[0].stuck, stuck[0].draft, &*stuck[0].why), (1, true, false, "Invalid To header"));
        back.send(away("refused@mail.example", None)).unwrap();
        world.pass(60_000);
        assert!(store.unsent(world.now).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A file is read soon after its mail came, one at a time, and its mail is found by what the file says.
    #[test]
    fn files_are_found_by_what_they_say() {
        let (mut world, store, back, dir) = world("inside", Server::shown(1, 5, START), 1);
        world.pass(30_000);
        let file = |name: &str, id: &str, bytes: &[u8]| File { name: name.into(), kind: kind_of(name).into(), id: id.into(), bytes: bytes.to_vec() };
        let letter = |subject: &str, files| Letter {
            from: "Budi <budi@mail.example>".into(), to: "user0@mail.example".into(), subject: subject.into(), html: "<p>Terlampir.</p>".into(), files, ..Letter::default()
        };
        let mut came = |world: &mut World, subject: &str, ago: i64, files| {
            let raw = letter(subject, files).raw(&format!("{}@mail.example", subject.to_lowercase()), ((START - ago) / 1000) as u32);
            world.server.accounts[0].gmail.arrive(&["INBOX"], &String::from_utf8(raw).unwrap(), None)
        };
        let found = |world: &World, word: &str| {
            let mut found = Bits::new(1000);
            world.words.find(word, true, ANYWHERE, &mut found);
            found.count()
        };
        // On a phone that costs money by the byte nothing is fetched that nobody asked for.
        back.send(Event::Dear(true)).unwrap();
        let files = vec![file("catatan.txt", "", b"Nomor kontrak ZX4471"), file("harga.csv", "", "gelas;1200\0kendi;900".as_bytes()), file("film.zip", "", b"PK rahasia"), file("logo.png", "g1", b"\x89PNG")];
        came(&mut world, "Dokumen", 0, files);
        came(&mut world, "Rusak", 0, vec![file("rusak.docx", "", b"PK\x03\x04 nothing of a document")]);
        came(&mut world, "Arsip", 0, vec![file("arsip.zip", "", b"PK\x03\x04 rahasia")]);
        world.pass(600_000);
        let of = |subject: &str| (1..200).find(|id| store.head(*id).is_ok_and(|head| head.subject == subject)).unwrap();
        let mail = of("Dokumen");
        assert_eq!((found(&world, "zx4471"), found(&world, "terlampir"), store.words_of_files(mail).unwrap().len()), (0, 3, 0));

        // Somewhere else it is. The mail stays one that is found by its own words.
        back.send(Event::Dear(false)).unwrap();
        world.told.take();
        world.pass(120_000);
        let says = [("catatan.txt", "Nomor kontrak ZX4471"), ("harga.csv", "gelas;1200kendi;900")].map(|(name, words)| (name.to_string(), words.to_string()));
        assert_eq!(store.words_of_files(mail).unwrap(), says);
        assert_eq!((found(&world, "zx4471"), found(&world, "kontrak"), found(&world, "rahasia"), found(&world, "terlampir")), (1, 1, 0, 3));
        // The window hears of it, so that a search that is open shows the mail.
        assert!(world.told.take().iter().any(|tell| matches!(tell, Tell::News(news) if news.filled == [mail])));
        // What cannot be read is not fetched again and again.
        let asked = world.files;
        world.pass(3_600_000);
        assert_eq!(world.files, asked);

        // Gmail does not answer for a while. Then the file comes later.
        world.busy = true;
        came(&mut world, "Kedua", 0, vec![file("kedua.txt", "", b"kwitansi perahu")]);
        world.pass(100_000);
        assert_eq!(found(&world, "perahu"), 0);
        world.busy = false;
        world.pass(200_000);
        assert_eq!(found(&world, "perahu"), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An account that cannot be reached does not keep the files of the others from being read, and neither does one that leaves the app.
    #[test]
    fn one_account_away_does_not_stop_the_files_of_another() {
        let (mut world, store, back, dir) = world("inside-away", Server::shown(2, 5, START), 2);
        world.pass(30_000);
        for (n, ago) in [(0, 3_600), (1, 0)] {
            let files = vec![File { name: "daftar.txt".into(), kind: "text/plain".into(), id: String::new(), bytes: format!("mercusuar{n}").into_bytes() }];
            let letter = Letter { from: "Budi <budi@mail.example>".into(), to: format!("user{n}@mail.example"), subject: "Daftar".into(), html: "<p>Terlampir.</p>".into(), files, ..Letter::default() };
            world.server.accounts[n].gmail.arrive(&["INBOX"], &String::from_utf8(letter.raw(&format!("daftar{n}@mail.example"), (START / 1000 - ago) as u32)).unwrap(), None);
        }
        world.pass(20_000);
        world.away = Some(1);
        world.pass(900_000);
        let found = |world: &World, word: &str| {
            let mut found = Bits::new(1000);
            world.words.find(word, true, ANYWHERE, &mut found);
            found.count()
        };
        assert_eq!((found(&world, "mercusuar0"), found(&world, "mercusuar1")), (1, 0));
        // Back in the net it goes on at once.
        world.away = None;
        back.send(Event::Online(true)).unwrap();
        world.pass(300_000);
        assert_eq!(found(&world, "mercusuar1"), 1);

        // This one leaves between two files of a mail.
        let account = |n: usize| store.accounts().unwrap().iter().find(|own| own.address == format!("user{n}@mail.example")).unwrap().id;
        let mut came = |world: &mut World, n: usize, ago: i64, word: &str| {
            let files = ["satu", "dua"].map(|name| File { name: format!("{name}.txt"), kind: "text/plain".into(), id: String::new(), bytes: format!("{word} {name}").into_bytes() }).into();
            let letter = Letter { from: "Budi <budi@mail.example>".into(), to: format!("user{n}@mail.example"), subject: word.into(), html: "<p>Terlampir.</p>".into(), files, ..Letter::default() };
            world.server.accounts[n].gmail.arrive(&["INBOX"], &String::from_utf8(letter.raw(&format!("{word}@mail.example"), (world.now / 1000 - ago) as u32)).unwrap(), None);
        };
        came(&mut world, 1, 0, "pertama");
        came(&mut world, 0, 60, "kedua");
        world.leaves = Some((back.clone(), 1, account(1)));
        world.pass(300_000);
        assert!(world.leaves.is_none() && store.accounts().unwrap().len() == 1);
        assert_eq!((found(&world, "pertama"), found(&world, "kedua")), (0, 1));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Gmail keeps the calendar of an invitation apart. It is there before anybody looks, and the answer reaches the organizer.
    #[test]
    fn an_invitation_is_answered() {
        let (mut world, store, back, dir) = world("invited", Server::shown(1, 5, START), 1);
        world.pass(120_000);
        let mail = (1..50).find(|id| store.head(*id).is_ok_and(|head| head.subject.starts_with("Invitation:"))).unwrap();
        let (calendar, said) = store.event(mail).unwrap();
        let invite = engine::invite::read(&calendar).unwrap();
        assert_eq!((invite.wants, invite.title.as_str(), invite.guests.len(), said), (Wants::Answer, "Spring catalog review", 3, Said::Nothing));
        // The two mails with a calendar are the only ones that have something to show.
        assert_eq!((1..50).filter(|id| store.event(*id).is_some_and(|event| !event.0.is_empty())).count(), 2);

        // The person says yes and takes it back in time, and then says maybe.
        let account = store.mail(mail).unwrap().account;
        let mut answer = |said, marker: &str, back_again: bool| {
            let letter = invite.letter(("Ratna", "user0@mail.example"), said, (world.now / 1000) as u32);
            back.send(Event::Said(mail, said)).unwrap();
            back.send(Event::Write(Paper { account, marker: marker.into(), raw: letter.raw(marker, (world.now / 1000) as u32), thread: None, old: false, from: None, remind: 0 }, Some(world.now + 5_000))).unwrap();
            world.pass(1_000);
            if back_again {
                back.send(Event::Away(account, marker.into(), None)).unwrap();
                back.send(Event::Said(mail, Said::Nothing)).unwrap();
            }
            world.pass(30_000);
            (store.event(mail).unwrap().1, world.server.accounts[0].gmail.sent.contains_key(marker))
        };
        assert_eq!(answer(Said::Yes, "yes@mail.example", true), (Said::Nothing, false));
        assert_eq!(answer(Said::Maybe, "maybe@mail.example", false), (Said::Maybe, true));

        // It is a mail like others, and what is in it is an answer to this meeting.
        let sent = (1..60).find(|id| store.head(*id).is_ok_and(|head| head.subject == "Tentative: Spring catalog review")).unwrap();
        assert_eq!(store.head(sent).unwrap().to.trim_end().replace('"', ""), "Hannah Whitlock <hannah.whitlock@office.example>");
        world.pass(10_000);
        let report = engine::invite::read(&store.event(sent).unwrap().0).unwrap();
        assert!(report.wants == Wants::Report && report.is_same(&invite) && report.start == invite.start);
        assert_eq!((report.guests[0].address.as_str(), report.guests[0].said), ("user0@mail.example", Said::Maybe));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Every mail is listed here, and the text of old ones is at Gmail until somebody opens them.
    #[test]
    fn old_mail_comes_when_it_is_opened() {
        const DAY: i64 = 86_400_000;
        let mut server = Server::new(1, 0, START);
        for n in (0..60).rev() {
            server.accounts[0].gmail.now = START - n * 5 * DAY - 3_600_000;
            server.accounts[0].gmail.arrive(&["INBOX"], "", None);
        }
        server.accounts[0].gmail.now = START;
        let (mut world, store, back, dir) = world("old", server, 1);
        world.pass(120_000);
        let all: Vec<engine::index::Mail> = (1..=60).map(|id| store.mail(id).unwrap()).collect();
        let is_old = |mail: &engine::index::Mail| i64::from(mail.date) * 1000 + 90 * DAY <= START;
        assert_eq!(all.iter().filter(|mail| is_old(mail)).count(), 42);
        assert!(all.iter().all(|mail| store.has_text(mail.id) != is_old(mail)));
        // One of them tells of its file, the other has none.
        for with_file in [true, false] {
            let mail = all.iter().find(|mail| is_old(mail) && (mail.flags & FILES != 0) == with_file).unwrap();
            assert_eq!(store.head(mail.id).unwrap().files, if with_file { "offer.pdf" } else { "" });
            world.told();
            let (give, got) = channel();
            back.send(Event::Whole(mail.id, Box::new(move |whole| give.send(whole.is_some()).unwrap()))).unwrap();
            world.pass(100);
            assert!(got.try_recv().unwrap() && store.body(mail.id).unwrap().unwrap().contains("<p>text "));
            assert!(world.told().0 > 0);
            assert_eq!(store.mail(mail.id).unwrap().flags & FILES != 0, with_file);
        }
        // The next round of the day takes them away again, and later what has grown old by then.
        let clear = |world: &mut World| {
            let next = world.worker.clear(world.now).unwrap();
            world.now = next.max(world.now);
            while world.worker.clear(world.now).unwrap() < world.now + 1_000 {}
        };
        clear(&mut world);
        assert!(all.iter().all(|mail| store.has_text(mail.id) != is_old(mail)));
        world.now += 10 * DAY;
        clear(&mut world);
        assert_eq!(all.iter().filter(|mail| store.has_text(mail.id)).count(), 16);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What a mailbox of many years takes on the disk, before and after the text of old mail leaves it.
    #[test]
    #[ignore = "a measurement"]
    fn how_much_old_mail_takes() {
        let (dir, count) = (std::env::temp_dir().join(format!("old-{}", std::process::id())), std::env::var("MAILS").map_or(100_000, |n| n.parse().unwrap()));
        sample::fill(&dir, count, 1_800_000_000).unwrap();
        let mut store = engine::store::Store::open(&dir.join("mail.db")).unwrap();
        store.fed(&(1..=count as u32).collect::<Vec<_>>()).unwrap();
        // The mails of `fill` are some minutes apart, and a person gets as many as this in years.
        let newest = i64::from((1..=count as u32).map(|id| store.mail(id).unwrap().date).max().unwrap());
        let oldest = i64::from((1..=count as u32).map(|id| store.mail(id).unwrap().date).min().unwrap());
        let size = || ["mail.db", "mail.db-wal"].iter().map(|name| std::fs::metadata(dir.join(name)).map_or(0, |file| file.len())).sum::<u64>() >> 20;
        let before = size();
        // One mail in ten is recent.
        let now = (newest - (newest - oldest) / 10 + i64::from(engine::store::RECENT)) * 1000;
        let (start, mut after, mut longest) = (std::time::Instant::now(), 0, std::time::Duration::ZERO);
        loop {
            let one = std::time::Instant::now();
            let more = store.trim(now, &mut after, 200).unwrap();
            longest = longest.max(one.elapsed());
            if !more { break }
        }
        let trimmed = start.elapsed();
        store.shrink(false).unwrap();
        let shrunk = start.elapsed() - trimmed;
        println!("{count} mails: {before} MB, then {} MB; {trimmed:.0?} in steps of at most {longest:.0?}, and {shrunk:.0?} to give the room back", size());
        // The same for a store of an older version, which has to be written anew.
        let db = rusqlite::Connection::open(dir.join("mail.db")).unwrap();
        db.execute_batch("PRAGMA auto_vacuum = NONE; VACUUM; CREATE TABLE old (a); INSERT INTO old SELECT randomblob(90000) FROM mails LIMIT 10000; DROP TABLE old; PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
        drop(db);
        let (before, start) = (size(), std::time::Instant::now());
        store.shrink(true).unwrap();
        println!("an older store of {before} MB: {} MB after {:.0?}", size(), start.elapsed());
        std::fs::remove_dir_all(&dir).unwrap();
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
            trust: |_, _| false,
            microsoft: None,
            dir: dir.clone(),
            read: Some(|bytes, kind, give| give(engine::inside::read(&bytes, kind))),
        };
        let words = Arc::new(Words::open(&dir.join("words")).unwrap());
        // Twenty accounts are known from before, one signs in now.
        let keys: Keys = (0..20).map(|n| (format!("user{n}@mail.example"), format!("key-{n}"))).collect();
        let worker = Worker::new(Store::open(&dir.join("mail.db")).unwrap(), words.clone(), google, keys, around, back.clone()).unwrap();
        let mut world = World { worker, words: words.clone(), server: Server::new(22, 30, START), sent, told, events, now: START, new: Cell::new(0), lose: 0, busy: false, files: 0, away: None, leaves: None };
        assert_eq!(world.told().1.last().unwrap(), "20 accounts");
        let token = format!(r#"{{"access_token":"access-20-1","expires_in":3599,"refresh_token":"key-20","scope":"https://mail.google.com/"}}"#);
        world.server.accounts[20].token = 1;
        back.send(Event::Exchanged(Reply::Answer(200, token.into_bytes()))).unwrap();
        world.pass(300_000);
        let (mails, rest) = world.told();
        // Each one shows with its head and again with its text.
        assert_eq!((mails, rest, kept.borrow().len()), (2 * 21 * 30, vec!["21 accounts".to_string()], 21));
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

        // What an account sends to itself, as a server or a printer does with the address of its owner, is new mail in the Inbox like any other. What
        // it sends to others is not.
        world.server.accounts[7].gmail.arrive(&["INBOX", "UNREAD", "SENT"], "", None);
        world.server.accounts[7].gmail.arrive(&["SENT"], "", None);
        world.pass(6_000);
        assert_eq!((world.told().1, world.new.get()), (vec![], 1));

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

        // A mail that waits for an answer stays where it is and comes back when nobody wrote. The Mac may sleep while the time runs out: then it looks
        // for an answer first.
        let sent = world.server.accounts[7].gmail.arrive(&["SENT"], "", None);
        world.pass(20_000);
        let ours = (1..).find(|id| store.mail(*id).is_ok_and(|mail| mail.account == seven && mail.flags == SENT && store.gmail(*id).unwrap().1 == sent)).unwrap();
        let until = (world.now / 1000) as u32 + 60;
        back.send(Event::Act(vec![ours], Action::Remind(until))).unwrap();
        world.pass(5_000);
        assert_eq!((store.mail(ours).unwrap().flags, store.waits(ours)), (SENT | WAITS, Some(until)));
        world.pass(70_000);
        assert_eq!((store.mail(ours).unwrap().flags, store.waits(ours)), (SENT | INBOX | BACK, None));
        assert!(world.server.accounts[7].gmail.labels(sent).unwrap().contains("INBOX"));
        back.send(Event::Act(vec![ours], Action::Remind((world.now / 1000) as u32 + 60))).unwrap();
        world.pass(5_000);
        back.send(Event::Online(false)).unwrap();
        world.pass(5_000);
        world.server.accounts[7].gmail.arrive(&["INBOX", "UNREAD"], "", Some(sent));
        world.pass(90_000);
        assert_eq!(store.mail(ours).unwrap().flags & (WAITS | BACK), WAITS);
        back.send(Event::Online(true)).unwrap();
        world.pass(20_000);
        assert_eq!((store.mail(ours).unwrap().flags & (WAITS | BACK), store.waits(ours)), (0, None));

        // Mail from someone who is blocked goes to Trash without a word, and older mail stays.
        back.send(Event::Blocked(vec![("@example".into(), u32::MAX), ("@mail.example".into(), (world.now / 1000) as u32)])).unwrap();
        world.pass(1_000);
        world.told();
        world.server.accounts[7].gmail.now = world.now;
        let blocked = world.server.accounts[7].gmail.arrive(&["INBOX", "UNREAD"], "", None);
        world.pass(20_000);
        assert!(world.server.accounts[7].gmail.labels(blocked).unwrap().contains("TRASH"));
        assert_eq!((world.told().1, world.new.get()), (vec![], 0));
        back.send(Event::Blocked(vec![])).unwrap();
        world.told();

        // Mail of a list whose sender is on Auto-Read lies in the Inbox as read, here and at Gmail, and nobody is told. Other mail from the
        // same address stays unread.
        back.send(Event::Quiet(vec!["news@shop.example".into()])).unwrap();
        world.pass(1_000);
        let from = |id: u8| format!("Message-ID: <{id}@shop.example>\r\nFrom: Shop <News@shop.example>\r\nSubject: Offer\r\n");
        let listed = world.server.accounts[7].gmail.arrive(&["INBOX", "UNREAD"], &format!("{}List-Unsubscribe: <mailto:leave@shop.example>\r\n\r\nx", from(1)), None);
        let single = world.server.accounts[7].gmail.arrive(&["INBOX", "UNREAD"], &format!("{}\r\nYour code is 1234", from(2)), None);
        world.pass(20_000);
        let labels = |world: &World, mail| { let mut all: Vec<String> = world.server.accounts[7].gmail.labels(mail).unwrap().iter().map(|label| label.to_string()).collect(); all.sort(); all };
        assert_eq!((labels(&world, listed), labels(&world, single)), (vec!["INBOX".to_string()], vec!["INBOX".to_string(), "UNREAD".into()]));
        assert_eq!((world.told().1, world.new.get()), (vec![], 1));
        back.send(Event::Quiet(vec![])).unwrap();
        world.told();

        // A rule of the person: what fits gets a label and is read and archived, here and at Gmail, and nobody is told. Whatever came before
        // the rule stays as it is until the person asks for it, and that can be taken back in one go.
        let text = engine::rule::text("@shop.example", "", "", "code");
        let rule = |since| Rule { text: text.clone(), account: String::new(), since, actions: vec![Action::Read, Action::Archive], label: "LABEL_1".into() };
        back.send(Event::Rules(vec![rule((world.now / 1000) as u32)])).unwrap();
        world.pass(1_000);
        let ruled = world.server.accounts[7].gmail.arrive(&["INBOX", "UNREAD"], &format!("{}Content-Type: text/plain\r\n\r\nYour code is 5678", from(3)), None);
        let other = world.server.accounts[7].gmail.arrive(&["INBOX", "UNREAD"], &format!("{}Content-Type: text/plain\r\n\r\nNothing to see", from(4)), None);
        world.pass(20_000);
        assert_eq!((labels(&world, ruled), labels(&world, other)), (vec!["Label_1".to_string()], vec!["INBOX".to_string(), "UNREAD".into()]));
        assert_eq!((labels(&world, single), world.told().1, world.new.get()), (vec!["INBOX".to_string(), "UNREAD".into()], vec![], 1));
        let seven = store.accounts().unwrap().iter().find(|account| account.address == "user7@mail.example").unwrap().id;
        let older = (1..5000).find(|id| store.mail(*id).is_ok_and(|mail| mail.account == seven && mail.flags & UNREAD != 0) && store.gmail(*id).is_ok_and(|mail| mail.1 == single)).unwrap();
        back.send(Event::Rule(vec![older], rule(0))).unwrap();
        world.pass(20_000);
        assert_eq!(labels(&world, single), ["Label_1"]);
        back.send(Event::Undo).unwrap();
        world.pass(20_000);
        assert_eq!(labels(&world, single), ["INBOX", "UNREAD"]);
        // What a toast tells about is taken back by its button, also when something else was done since. The key for Undo takes back the newer one, once.
        for event in [Event::Name(1), Event::Act(vec![older], Action::Archive), Event::Act(vec![older], Action::Flag), Event::TakeBack(1)] {
            back.send(event).unwrap();
        }
        world.pass(20_000);
        assert_eq!(labels(&world, single), ["INBOX", "STARRED", "UNREAD"]);
        for event in [Event::TakeBack(1), Event::Undo, Event::Undo] {
            back.send(event).unwrap();
        }
        world.pass(20_000);
        assert_eq!(labels(&world, single), ["INBOX", "UNREAD"]);
        back.send(Event::Rules(vec![])).unwrap();
        world.told();

        // Mail of another program comes in with its labels, as read and outside the Inbox. What Gmail has already does not come again, and
        // neither does a mail whose answer was lost, or anything when the person does it all once more.
        let folder = dir.join("Old Mail");
        std::fs::create_dir_all(&folder).unwrap();
        let old = |n: u32, more: &str| format!("From x\nMessage-ID: <old{n}@else.example>\n{more}From: Else <else@else.example>\nSubject: Old {n}\nContent-Type: text/plain\n\nold {n}\n\n");
        std::fs::write(folder.join("Trips"), (0..30).map(|n| old(n, if n == 3 { "X-Status: F\n" } else { "" })).collect::<String>() + &old(99, "").replace("old99@else", "1@shop")).unwrap();
        let bring = || engine::bring::look(std::slice::from_ref(&folder), &mut |_| true).mails;
        let (before, ended) = (world.server.accounts[7].gmail.all().len(), |world: &World| world.told.take().into_iter().find_map(|tell| if let Tell::Brought(brought) = tell { Some(brought) } else { None }));
        assert_eq!(bring().len(), 31);
        back.send(Event::Bring(seven, bring())).unwrap();
        world.lose = 5;
        world.pass(600_000);
        assert_eq!(ended(&world), Some(engine::bring::Brought { came: 29, there: 2, failed: 0, all: 31 }));
        assert_eq!(world.server.accounts[7].gmail.all().len(), before + 30);
        let trips = store.labels(seven).unwrap().into_iter().find(|label| label.2 == "Imported/Old Mail/Trips").unwrap();
        let came: Vec<u32> = (1..5000).filter(|id| store.labels_of(*id).is_ok_and(|labels| labels.contains(&trips.0))).collect();
        assert_eq!((came.len(), came.iter().filter(|id| store.mail(**id).unwrap().flags & FLAGGED != 0).count()), (30, 1));
        assert!(came.iter().all(|id| store.mail(*id).unwrap().flags & (INBOX | UNREAD) == 0));
        back.send(Event::Bring(seven, bring())).unwrap();
        world.pass(60_000);
        assert_eq!((ended(&world), world.server.accounts[7].gmail.all().len()), (Some(engine::bring::Brought { came: 0, there: 31, failed: 0, all: 31 }), before + 30));
        world.told();

        // A mail that is written: a draft that follows every change, a send that is taken back in time, and one that is not.
        let nine = store.accounts().unwrap().iter().find(|account| account.address == "user9@mail.example").unwrap().id;
        let paper = |marker: &str, text: &str| Paper { account: nine, marker: marker.into(), raw: format!("{marker}#{text}").into(), thread: None, old: false, from: None, remind: 0 };
        let ours = |marker: &str| (nine, marker.to_string());
        let drafts = |world: &World, marker: &str| world.server.accounts[9].gmail.drafts_of(marker).join(" ");
        // The window of an account that is gone is told, and nothing waits here for good.
        for after in [None, Some(world.now)] {
            back.send(Event::Write(Paper { account: 999, ..paper("lost", "a") }, after)).unwrap();
        }
        world.pass(1_000);
        assert_eq!(world.told().1, ["not kept lost: no account", "unsent lost: no account"]);
        assert!(store.is_settled().unwrap());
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
        // One that goes out with the wish to hear when nobody answers.
        let until = (world.now / 1000) as u32 + 9_000;
        back.send(Event::Write(Paper { remind: until, ..paper("three", "a") }, Some(world.now))).unwrap();
        world.pass(30_000);
        assert_eq!(world.told().1, ["sent three"]);
        assert_eq!((1..9_000).filter_map(|id| store.waits(id)).collect::<Vec<_>>(), [until]);
        // Too late for all of these. A draft that is thrown away is gone at Gmail too.
        let (account, marker) = ours("one");
        back.send(Event::Hold(account, marker)).unwrap();
        back.send(Event::Write(paper("one", "e"), Some(0))).unwrap();
        back.send(Event::Write(paper("two", "a"), None)).unwrap();
        world.pass(2_000);
        assert_eq!((world.told().1, drafts(&world, "two")), (vec!["late one".to_string(); 2], "two#a".into()));
        let (account, marker) = ours("two");
        back.send(Event::Away(account, marker, None)).unwrap();
        back.send(Event::Write(paper("two", "b"), None)).unwrap();
        world.pass(600_000);
        assert_eq!((drafts(&world, "two"), world.server.accounts[9].gmail.sent["one"], world.server.accounts[9].gmail.sent.len()), (String::new(), 1, 2));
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
        let alike = world.server.accounts[21].gmail.arrive(&["INBOX"], "receipt", None);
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
        assert!(here(old) && !here(alike));
        // The window hears which mails fit, because the text of an old one is not here.
        let told = world.told.clone();
        let fits = |typed: &str, id, by_meaning| told.borrow().iter().any(|tell| matches!(tell, Tell::Fits { text, mails, means, .. } if text == typed && mails.contains(&id) && *means == by_meaning));
        assert!(fits("langka", old, false));
        // One that means the same is looked for after the word itself.
        back.send(Event::Search("kuitansi".into(), None)).unwrap();
        world.pass(3_000);
        assert!(here(alike) && fits("kuitansi", alike, true));

        // An account that is removed loses its permission at Google too, without a word when that worked.
        let number = |n: usize| store.accounts().unwrap().iter().find(|own| own.address.starts_with(&format!("user{n}@"))).map(|own| own.id);
        world.told();
        back.send(Event::Forget(number(10).unwrap())).unwrap();
        world.pass(60_000);
        assert_eq!((world.told().1, number(10), kept.borrow()["user10@mail.example"].is_empty(), world.server.accounts[10].revoked), (vec!["21 accounts".to_string()], None, true, true));
        // One that Google no longer knows needs no word either.
        back.send(Event::Forget(number(4).unwrap())).unwrap();
        world.pass(60_000);
        assert!(number(4).is_none() && world.told().1.iter().all(|word| word.ends_with(" accounts")));
        // Without the internet it goes from here, and the person hears what is left to do.
        back.send(Event::Online(false)).unwrap();
        back.send(Event::Forget(number(11).unwrap())).unwrap();
        world.pass(1);
        assert!(!world.server.accounts[11].revoked && number(11).is_none());
        assert!(world.told().1.iter().any(|word| word.contains("user11@mail.example") && word.contains("myaccount.google.com/connections")));
        // All of them at once: whoever waits hears it when the last answer is here, and nobody is asked to sign in again.
        back.send(Event::Online(true)).unwrap();
        world.pass(1);
        let (give, left) = channel();
        back.send(Event::ForgetAll(Box::new(move |all| give.send(all).unwrap()))).unwrap();
        world.told();
        world.pass(600_000);
        assert_eq!(left.try_recv().unwrap(), Vec::<String>::new());
        assert!(world.server.accounts.iter().enumerate().all(|(n, account)| account.revoked == (n != 11)) && world.told().1.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
