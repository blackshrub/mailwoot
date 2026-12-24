//! Breaks mails and documents at random and hands them to every reader of the engine. A reader may understand nothing, but it must always come to an end.
//!
//! usage: trial fuzz <seconds> <seed> [folder with more mails and documents]   or   trial leaks <page>...
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use engine::page::layout::Sizes;
use engine::page::scene::Scene;
use engine::page::style::MOST;
use engine::page::text::{Face, Fonts, Line, Shape};
use engine::inside::{self, Kind};
use engine::{invite, mime, people, query};
use sample::corpus::Rng;

/// Letters that are all half as wide as they are high.
struct Plain;

impl Shape for Plain {
    fn face(&mut self, _: Face) -> Line {
        Line { upem: 1000.0, up: 800.0, down: 200.0, gap: 0.0, x: 500.0 }
    }
    fn clear(&mut self) {}
    fn outline(&mut self, _: usize, _: char, put: &mut dyn FnMut([f32; 4])) {
        put([100.0, 700.0, 400.0, -200.0]);
    }
    fn width(&mut self, _: usize, text: &str) -> f32 {
        text.chars().count() as f32 * 500.0
    }
}

const MAIL: &str = "From: =?utf-8?Q?Ren=C3=A9?= <a@x.example>\r\nTo: \"B, C\" <b@x.example>, c@x.example\r\nDate: Tue, 1 Jul 2003 10:52:37 +0200\r\nMessage-ID: <1@x.example>\r\nSubject: =?iso-8859-1?B?SGVsbG8=?=\r\nContent-Type: multipart/mixed; boundary=\"a\"\r\n\r\n\
--a\r\nContent-Type: multipart/alternative; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nHello =E2=82=AC=\r\n there\r\n--b\r\nContent-Type: text/html\r\n\r\n\
<html><head><style>@media (max-width:600px){.a{width:100%!important}} .b{display:flex;gap:4px;background:linear-gradient(90deg,#fff 0%,red 50%)}</style></head><body><table width=600 cellpadding=8 border=1><tr><td rowspan=2 colspan=3 class=a style=\"padding:4px 10%;margin:-3px;font:bold 14px/1.5 Arial\">Hi<img src=cid:1 width=20><td class=b><div style=\"float:left;width:calc(50% - 4px)\">x</div></table></body></html>\r\n--b--\r\n\
--a\r\nContent-Type: text/calendar; method=REQUEST\r\n\r\nBEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VTIMEZONE\r\nTZID:X\r\nBEGIN:STANDARD\r\nDTSTART:16011104T020000\r\nRRULE:FREQ=YEARLY;BYDAY=1SU;BYMONTH=11\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:1\r\nDTSTART;TZID=X:20270105T090000\r\nDURATION:PT1H\r\nRRULE:FREQ=WEEKLY;COUNT=5\r\nATTENDEE;CN=B;RSVP=TRUE:mailto:b@x.example\r\nORGANIZER:mailto:a@x.example\r\nSUMMARY:Lunch\\, late\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n\
--a\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename*0*=utf-8''a%20; filename*1=b.pdf\r\nContent-Transfer-Encoding: base64\r\n\r\nJVBERi0xLjQK\r\n--a--\r\n";

/// Pieces that readers stumble over more often than over chance.
const NASTY: [&str; 34] = ["\0", "\r\n\r\n", "--a", "--a--", "\u{202e}", "\u{feff}", "=?utf-8?B?", "?=", "%", "%%0", "=", "=\r\n", "99999999999999999999", "-1", "1e39", "NaN", "calc(", "calc(1px/0)", "((((((((", "<table>", "<td colspan=99999 rowspan=99999>",
    "</", "<!--", "<style>", "&#x110000;", "&#0;", "{", "}", "@media", "\"", "\\", "boundary=", "BEGIN:VEVENT\r\n", ";INTERVAL=0;"];

fn broken(rng: &mut Rng, all: &[Vec<u8>]) -> Vec<u8> {
    let mut mail = all[rng.below(all.len())].clone();
    for _ in 0..1 + rng.below(12) {
        let at = rng.below(mail.len() + 1);
        let most = 1 << rng.below(9);
        let end = (at + rng.below(1 + most)).min(mail.len());
        match rng.below(7) {
            0 => drop(mail.drain(at..end)),
            1 => mail[at..end].iter_mut().for_each(|byte| *byte = rng.number() as u8),
            2 => if at < mail.len() { mail[at] ^= 1 << rng.below(8) },
            3 | 4 => drop(mail.splice(at..at, NASTY[rng.below(NASTY.len())].bytes().collect::<Vec<_>>())),
            5 => {
                let piece = mail[at..end].to_vec();
                let times = 1 + rng.below(40);
                drop(mail.splice(at..at, piece.repeat(times)));
            }
            _ => {
                let other = &all[rng.below(all.len())];
                let from = rng.below(other.len() + 1);
                let piece = other[from..(from + rng.below(600)).min(other.len())].to_vec();
                drop(mail.splice(at..at, piece));
            }
        }
        mail.truncate(200_000);
    }
    mail
}

/// Everything that happens to a mail from the moment it comes.
fn read(mail: &[u8]) -> usize {
    let part = mime::read(mail);
    let mut told = serde_json::json!({ "id": "1", "threadId": "1", "labelIds": ["INBOX"], "historyId": "1", "internalDate": "1797897600123" });
    told["payload"] = part.gmail("w");
    let json = told.to_string();
    let message: engine::message::Message = serde_json::from_str(&json).expect("our own JSON");
    let html = message.html();
    let mut size = message.files().len() + message.letter().0.len();
    let _ = (message.origin(), message.event(), message.read(1, 0, vec![]));
    for name in ["From", "To", "Subject"] {
        size += people::addresses(part.header(name)).len();
    }
    let context = query::Context { now: 1_797_897_600, offset: &|_| 0, account: None, place: &|_| None };
    let text = String::from_utf8_lossy(mail);
    let _ = query::parse(&text[..text.floor_char_boundary(300)], &context);
    if let Some(at) = text.find("BEGIN:VCALENDAR") {
        size += invite::read(&text[at..]).is_some() as usize;
    }
    let html = if html.is_empty() { text.into_owned() } else { html };
    size += engine::page::tame(&html).len();
    size += engine::page::older::older(&html).map_or(0, |at| html[..at].len());
    for width in [320.0, 700.0] {
        let scene = Scene::new(&html, width, &mut Fonts::new(Box::new(Plain)), &Sizes::default());
        assert!((0.0..=MOST).contains(&scene.height), "a page {} high", scene.height);
        for area in scene.items.iter().map(|item| item.area).chain(scene.links.iter().map(|link| link.0)) {
            assert!([area.x, area.y, area.w, area.h].iter().all(|side| side.is_finite()), "a box without an end");
        }
        size += scene.grounds().len() + scene.shades.iter().map(|shade| shade.dots.len()).sum::<usize>();
        size += scene.items.len() + scene.runs.len();
    }
    // The same bytes as a file that came with a mail.
    for kind in [Kind::Packed, Kind::Rtf, Kind::Html, Kind::Plain] {
        let words = inside::read(mail, kind).map_or(0, |words| words.len());
        assert!(words <= inside::MOST_TEXT, "a file that says {words} bytes");
        size += words;
    }
    size
}

pub fn run(seconds: u64, seed: u64, more: Option<&String>) {
    let mut all = vec![MAIL.as_bytes().to_vec()];
    let mut folders: Vec<PathBuf> = more.map(PathBuf::from).into_iter().collect();
    while let Some(folder) = folders.pop() {
        for path in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()) {
            if path.is_dir() { folders.push(path) } else { all.extend(std::fs::read(&path).ok().filter(|mail| !mail.is_empty() && mail.len() < 200_000)) }
        }
    }
    all.sort();
    let (mut rng, start) = (Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1), Instant::now());
    let told = std::sync::Mutex::new(std::collections::HashSet::new());
    std::panic::set_hook(Box::new(move |panic| {
        let place = panic.location().map(ToString::to_string).unwrap_or_default();
        if told.lock().is_ok_and(|mut told| told.insert(place.clone())) {
            println!("panic at {place}: {}", panic.payload_as_str().unwrap_or("?"));
        }
    }));
    let (mut count, mut bytes, mut bad, mut slowest) = (0_u64, 0_u64, 0, Duration::ZERO);
    while start.elapsed().as_secs() < seconds {
        let mail = broken(&mut rng, &all);
        let began = Instant::now();
        let fine = catch_unwind(AssertUnwindSafe(|| read(&mail))).is_ok();
        let time = began.elapsed();
        slowest = slowest.max(time);
        (count, bytes) = (count + 1, bytes + mail.len() as u64);
        if !fine || time > Duration::from_secs(1) {
            bad += 1;
            if bad <= 3 {
                let file = std::env::temp_dir().join(format!("broken-{seed}-{bad}.eml"));
                std::fs::write(&file, &mail).expect("a place for the mail");
                println!("bad {} {} ms {}", if fine { "slow" } else { "panic" }, time.as_millis(), file.display());
            }
        }
    }
    println!("fuzz {count} mails, {bytes} bytes, {bad} bad, slowest {} ms", slowest.as_millis());
}

/// A page as our web view hands it to WebKit.
pub fn tame(file: &str) {
    print!("{}", engine::page::tame(&String::from_utf8_lossy(&std::fs::read(file).expect("a page"))));
}

/// What the app would fetch from the internet to show a page: the only addresses that ever leave the page engine are those of pictures.
pub fn leaks(files: &[String]) {
    for file in files {
        let html = String::from_utf8_lossy(&std::fs::read(Path::new(file)).expect("a page")).into_owned();
        let mut all = std::collections::BTreeSet::new();
        for width in [320.0, 700.0, 1400.0] {
            let scene = Scene::new(&html, width, &mut Fonts::new(Box::new(Plain)), &Sizes::default());
            all.extend(scene.pictures);
        }
        println!("{file}: {} addresses", all.len());
        all.iter().for_each(|one| println!("  {}", one.chars().take(120).collect::<String>()));
    }
}

/// Knocks at a server that lies before the connection is private, with a password that must never be heard there.
pub fn door(args: &[String]) {
    use engine::imap::{Guard, Host, Secret, smtp, talk::Talk, wire};
    let host = Host { name: args[1].clone(), port: args[2].parse().expect("a port"), guard: if args.get(3).is_some_and(|how| how == "open") { Guard::None } else { Guard::Start } };
    let (secret, trust) = (Secret::Word("open-sesame".into()), wire::config(Box::new(|_, _| true)));
    let end = if args[0] == "smtp" {
        smtp::knock(&host, "ali", &secret, &trust).map(|()| "inside, in private".to_string())
    } else {
        Talk::open(&host, "ali", &secret, &trust).map(|mut talk| format!("inside, {}", if talk.wire().is_private() { "in private" } else { "IN THE OPEN" }))
    };
    println!("{}", end.unwrap_or_else(|trouble| format!("outside, {trouble:?}")));
}
