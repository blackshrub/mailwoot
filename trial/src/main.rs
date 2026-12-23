//! usage: tools/trial.sh <runs> [first seed]   or   trial trace <seed>
//! Each run is a person who sorts and sends mail while the connection breaks and the program is killed. At the end the mails on this side, the
//! mails at Gmail and what the person did must agree, and every mail must have gone out exactly once.
mod fuzz;
mod gmail;
mod mime;
mod serve;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use engine::changes::{Action, Undo};
use engine::index::{Filter, INBOX, Index, SPAM, TRASH, UNREAD};
use engine::outbox::{Post, Written};
use engine::store::{Account, Store, stop_after};
use engine::sync::{Call, Reply, Sync};

use crate::gmail::{Gmail, Labels, OWN, Random};

#[derive(Default)]
struct Report {
    bad: Vec<String>,
    kills: u32,
    lost: u32,
    clicks: u32,
    posts: u32,
}

enum Event {
    /// Gmail carries out the call. The answer, if there is one, comes back after so many milliseconds.
    Run { life: u32, call: Call, part: Option<usize>, back: Option<i64>, answer: Option<Reply> },
    Back { life: u32, number: u64, reply: Reply },
}

struct App {
    store: Store,
    sync: Sync,
    index: Index,
}

fn open(path: &Path) -> rusqlite::Result<App> {
    let store = Store::open(path)?;
    let index = store.load()?;
    Ok(App { store, sync: Sync::new(1), index })
}

impl App {
    fn news(&mut self) -> (Vec<Post>, usize) {
        let news = std::mem::take(&mut self.sync.news);
        news.changed.iter().for_each(|mail| self.index.put(mail));
        news.gone.iter().for_each(|mail| self.index.remove(*mail));
        (news.posts, news.told.len())
    }
}

/// As `kill -9` does it: the files stay as they are this moment, while a store that is closed first tidies them up.
fn die(app: &mut Option<App>, path: &Path) {
    let file = |end: &str| PathBuf::from(format!("{}{end}", path.display()));
    std::fs::copy(path, file("-kept")).unwrap();
    std::fs::copy(file("-wal"), file("-kept-wal")).unwrap();
    *app = None;
    let _ = std::fs::remove_file(file("-shm"));
    std::fs::rename(file("-kept"), path).unwrap();
    std::fs::rename(file("-kept-wal"), file("-wal")).unwrap();
}

/// What the store has: number at Gmail, conversation and labels.
fn kept(path: &Path) -> BTreeMap<u64, (u64, Labels)> {
    let db = rusqlite::Connection::open(path).unwrap();
    let names: HashMap<u32, String> = db.prepare("SELECT id, gmail FROM labels").unwrap().query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().map(Result::unwrap).collect();
    let mut all = db.prepare("SELECT gmail, thread, flags, labels FROM mails").unwrap();
    let all = all.query_map([], |row| {
        let flags: u16 = row.get(2)?;
        let bits = [("INBOX", INBOX), ("UNREAD", UNREAD), ("STARRED", 2), ("SENT", 16), ("DRAFT", 32), ("TRASH", TRASH), ("SPAM", SPAM)];
        let mut labels: Labels = bits.iter().filter(|(_, bit)| flags & bit != 0).map(|(name, _)| (*name).into()).collect();
        labels.extend(row.get::<_, Vec<u8>>(3)?.as_chunks().0.iter().map(|n| names[&u32::from_le_bytes(*n)].clone()));
        Ok((row.get::<_, i64>(0)?.cast_unsigned(), (row.get::<_, i64>(1)?.cast_unsigned(), labels)))
    });
    all.unwrap().map(Result::unwrap).collect()
}

/// What the person expects to see after a click.
fn expected(labels: &mut Labels, action: Action, label: &str) {
    let mut set = |name: &str, on: bool| _ = if on { labels.insert(name.into()) } else { labels.remove(name) };
    match action {
        Action::Archive | Action::Inbox | Action::Trash | Action::Spam => {
            set("INBOX", action == Action::Inbox);
            set("TRASH", action == Action::Trash);
            set("SPAM", action == Action::Spam);
        }
        Action::Read | Action::Unread => set("UNREAD", action == Action::Unread),
        Action::Flag | Action::Unflag => set("STARRED", action == Action::Flag),
        Action::Label(_) => set(label, true),
        Action::Unlabel(_) => set(label, false),
        Action::Move(..) => {
            ["INBOX", "TRASH", "SPAM"].iter().for_each(|place| set(place, false));
            set(label, true);
        }
        // Gmail hears nothing of the pin. Mail that is put off for good is as good as archived.
        Action::Pin | Action::Unpin => {}
        Action::Snooze(_) => set("INBOX", false),
        Action::Remind(_) | Action::Unremind => {}
    }
}

/// What the person wants with a mail.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fate {
    Sent,
    Kept,
    Away,
}

fn run(seed: u64, dir: &Path, trace: bool) -> Report {
    let mut r = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    for _ in 0..8 {
        r.below(2);
    }
    let mut now: i64 = 1_800_000_000_000;
    let mut gmail = Gmail::new(Random(r.below(u64::MAX) | 1), now);
    let mut report = Report::default();
    let path = dir.join(format!("{seed}.db"));
    let clean = || ["", "-wal", "-shm"].iter().for_each(|end| _ = std::fs::remove_file(format!("{}{end}", path.display())));
    clean();
    // Half of the runs have a second device that changes mail as well.
    let phone = r.chance(50);
    let log = |now: i64, text: &str| if trace { println!("{:9.1} {text}", (now - 1_800_000_000_000) as f64 / 1000.0) };
    for _ in 0..r.below(12) {
        let place = *r.of(&["INBOX", "INBOX", "SENT", "TRASH", "SPAM", "Label_1"]);
        let labels = if r.chance(30) { vec![place, "UNREAD"] } else { vec![place] };
        // Some of them are long conversations, which come in one answer.
        let talk = if r.chance(60) { gmail.all().last().map(|(_, thread, _)| *thread) } else { None };
        let id = gmail.arrive(&labels, "", talk);
        // Of the old ones only the head is kept here.
        gmail.date(id, now - r.below(200) as i64 * 86_400_000);
        if phone && r.chance(5) {
            gmail.habits.fixed = id;
        }
    }
    log(now, &format!("{:?} phone {phone}", gmail.habits));

    stop_after(u32::MAX);
    let mut app = Some({
        let app = open(&path).unwrap();
        app.store.add_account(&Account { id: 1, name: "a".into(), address: "a@mail.example".into(), color: 0 }).unwrap();
        app
    });
    let mut events: Vec<(i64, Event)> = vec![];
    let (mut life, mut awake_at) = (0, 0);
    let mut expect: BTreeMap<u64, Labels> = BTreeMap::new();
    // Gmail itself may have dropped the person's labels of these.
    let mut dropped: BTreeSet<u64> = BTreeSet::new();
    let mut undo: Option<(Undo, Vec<(u64, Option<Labels>)>)> = None;
    let mut posts: BTreeMap<String, (i64, Fate, u32)> = BTreeMap::new();
    let (mut stuck, mut told) = (0, 0);
    let mut left = 4 + r.below(26);
    let mut trouble = true;
    let mut calm_since = None;
    let numbers = |path: &Path| -> BTreeMap<u64, u32> {
        let db = rusqlite::Connection::open(path).unwrap();
        db.prepare("SELECT gmail, id FROM mails").unwrap().query_map([], |row| Ok((row.get::<_, i64>(0)?.cast_unsigned(), row.get(1)?))).unwrap().map(Result::unwrap).collect()
    };

    for turn in 0.. {
        if turn > 200_000 {
            report.bad.push("never comes to rest".into());
            break;
        }
        now += *r.of(&[0, 5, 40, 200, 900]);
        if !trouble {
            now += 400;
        }
        gmail.now = now;
        // The network and Gmail.
        while let Some(n) = events.iter().enumerate().filter(|(_, (at, _))| *at <= now).min_by_key(|(_, (at, _))| *at).map(|(n, _)| n) {
            match events.remove(n).1 {
                Event::Run { life, call, part, back, answer } => {
                    let reply = gmail.call(&call, part);
                    log(now, &format!("   gmail {:?} {} {} -> {}", call.method, call.path, call.body.as_deref().unwrap_or(""), match &reply { Reply::Answer(code, body) => format!("{code} {}", String::from_utf8_lossy(body)), other => format!("{other:?}") }));
                    if let Some(back) = back {
                        events.push((now + back, Event::Back { life, number: call.number, reply: answer.unwrap_or(reply) }));
                    }
                }
                Event::Back { life: of, number, reply } if of == life && app.is_some() => {
                    let a = app.as_mut().unwrap();
                    if a.sync.answer(&mut a.store, number, &reply, now).is_err() {
                        die(&mut app, &path);
                    }
                }
                Event::Back { .. } => {}
            }
        }
        // The program makes its calls.
        while let Some(a) = &mut app {
            let call = match a.sync.next(&mut a.store, now) {
                Ok(Some(call)) => call,
                Ok(None) => break,
                Err(_) => {
                    die(&mut app, &path);
                    break;
                }
            };
            log(now, &format!("call {} {:?} {} {}", call.number, call.method, call.path, call.body.as_deref().unwrap_or("")));
            let (go, back) = (1 + r.below(150) as i64, 1 + r.below(150) as i64);
            let number = call.number;
            let bad = if trouble { r.below(100) } else { 99 };
            report.lost += u32::from(bad < 8);
            let lost = |back| Event::Back { life, number, reply: back };
            match bad {
                // Never sent, sent and not carried out, refused for now.
                0 => events.push((now + go, lost(Reply::Unsent))),
                1 => events.push((now + go, lost(Reply::Lost))),
                2 => events.push((now + go, lost(Reply::Answer(*r.of(&[401, 429, 500, 503]), vec![])))),
                // Carried out, wholly or half, without an answer or with a wrong one.
                3 | 4 => events.push((now + go, Event::Run { life, call, part: Some(r.below(3) as usize), back: Some(back), answer: Some(if bad == 3 { Reply::Lost } else { Reply::Answer(502, vec![]) }) })),
                // Carried out long after the program gave up on it.
                5..8 => {
                    events.push((now + go, lost(Reply::Lost)));
                    events.push((now + go + r.below(68_000) as i64, Event::Run { life, call, part: None, back: None, answer: None }));
                }
                _ => events.push((now + go, Event::Run { life, call, part: None, back: Some(back), answer: None })),
            }
        }
        if let Some(a) = &mut app {
            let (news, failed) = a.news();
            told += failed;
            stuck += news.iter().filter(|post| matches!(post, Post::Stuck(..))).count();
        }
        // It is killed, now or after the next few steps that it writes.
        if trouble && app.is_some() && r.below(400) == 0 {
            if r.chance(50) { die(&mut app, &path) } else { stop_after(r.below(12) as u32) }
        }
        if app.is_none() {
            if awake_at == 0 {
                log(now, "killed");
                (report.kills, life) = (report.kills + 1, life + 1);
                stop_after(u32::MAX);
                undo = None;
                awake_at = now + *r.of(&[0, 1_000, 30_000, 200_000]);
                if r.chance(15) {
                    gmail.forget();
                }
            }
            if now >= awake_at {
                awake_at = 0;
                app = Some(open(&path).unwrap());
            }
        }
        // The person.
        if left > 0 && r.below(12) == 0
            && let Some(a) = &mut app
        {
            left -= 1;
            // A click counts once it is on disk, so for these the program is not killed.
            stop_after(u32::MAX);
            let seen = kept(&path);
            for (id, (_, labels)) in &seen {
                expect.entry(*id).or_insert_with(|| labels.clone());
            }
            if phone {
                expect = seen.iter().map(|(id, (_, labels))| (*id, labels.clone())).collect();
            }
            // A draft that was replaced can still be in an old answer of Gmail. It is a draft for the person, whatever the store says until it is gone.
            let ids: Vec<u64> = seen.keys().copied().filter(|id| !seen[id].1.contains("DRAFT") && !expect[id].contains("DRAFT")).collect();
            match r.below(10) {
                0 => {
                    let marker = format!("mail-{}@mail.example", posts.len());
                    let thread = if ids.is_empty() || r.chance(50) { None } else { Some(seen[r.of(&ids)].0) };
                    let send = r.chance(50);
                    let text = format!("{marker}#0");
                    let written = Written { account: 1, raw: text.as_bytes(), marker: &marker, thread, old: false, remind: 0 };
                    let id = a.store.write(&written, send.then_some(now + *r.of(&[5_000, 5_000, 200_000]))).unwrap().expect("a new marker is free");
                    log(now, &format!("write {text} {thread:?}, send {send}"));
                    posts.insert(marker, (id, if send { Fate::Sent } else { Fate::Kept }, 0));
                    report.posts += 1;
                }
                1 | 2 if !posts.is_empty() => {
                    let marker = r.of(&posts.keys().cloned().collect::<Vec<_>>()).clone();
                    let (id, fate, version) = posts[&marker];
                    match fate {
                        Fate::Sent => if a.store.take_back(id).unwrap() {
                            log(now, &format!("take back {marker}"));
                            posts.insert(marker, (id, Fate::Kept, version));
                        },
                        Fate::Kept if r.chance(20) => {
                            log(now, &format!("throw away {marker}"));
                            a.store.throw_away(id).unwrap();
                            posts.insert(marker, (id, Fate::Away, version));
                        }
                        Fate::Kept => {
                            // The program forgets a draft after a day, and a draft may come from another program.
                            let forget = "DELETE FROM outbox WHERE marker = ? AND step = 2 AND wish = 1 AND known = version AND untidy = 0 AND at < ?";
                            let old = rusqlite::Connection::open(&path).unwrap().execute(forget, rusqlite::params![marker, now - 100_000]).unwrap() > 0;
                            let send = r.chance(40);
                            let text = format!("{marker}#{}", version + 1);
                            log(now, &format!("change {text}, old {old}, send {send}"));
                            let id = a.store.write(&Written { account: 1, raw: text.as_bytes(), marker: &marker, thread: None, old, remind: 0 }, send.then_some(now + *r.of(&[5_000, 5_000, 200_000]))).unwrap().expect("a draft can be changed");
                            posts.insert(marker, (id, if send { Fate::Sent } else { Fate::Kept }, version + 1));
                        }
                        Fate::Away => {}
                    }
                }
                3 | 4 if undo.is_some() => {
                    let (back, before) = undo.take().unwrap();
                    log(now, &format!("undo {back:?}"));
                    a.store.undo(&back).unwrap().iter().for_each(|mail| a.index.put(mail));
                    for (id, labels) in before {
                        let labels = labels.unwrap();
                        if gmail.habits.drops && (labels.contains("TRASH") || labels.contains("SPAM")) {
                            dropped.insert(id);
                        }
                        expect.insert(id, labels);
                    }
                }
                _ if !ids.is_empty() => {
                    let mut chosen: Vec<u64> = (0..1 + r.below(4)).map(|_| *r.of(&ids)).collect();
                    chosen.sort_unstable();
                    chosen.dedup();
                    let own = *r.of(&OWN);
                    let label = rusqlite::Connection::open(&path).unwrap().query_row("SELECT id FROM labels WHERE gmail = ?", [own], |row| row.get(0));
                    let mut actions = vec![Action::Archive, Action::Archive, Action::Trash, Action::Trash, Action::Inbox, Action::Inbox, Action::Spam, Action::Read, Action::Unread, Action::Flag, Action::Unflag, Action::Pin, Action::Unpin, Action::Snooze(u32::MAX)];
                    if let Ok(label) = label {
                        actions.extend([Action::Label(label), Action::Label(label), Action::Unlabel(label), Action::Move(label, None), Action::Move(label, Some(label))]);
                    }
                    let action = *r.of(&actions);
                    log(now, &format!("click {action:?} {chosen:x?}"));
                    let of = numbers(&path);
                    let mails: Vec<u32> = chosen.iter().map(|id| of[id]).collect();
                    let (changed, back) = a.store.act(&mails, action).unwrap();
                    changed.iter().for_each(|mail| a.index.put(mail));
                    let before: Vec<_> = chosen.iter().map(|id| (*id, expect.get(id).cloned())).collect();
                    for id in &chosen {
                        let labels = expect.get_mut(id).unwrap();
                        if gmail.habits.drops && matches!(action, Action::Trash | Action::Spam) {
                            dropped.insert(*id);
                        }
                        expected(labels, action, own);
                    }
                    undo = Some((back, before));
                    report.clicks += 1;
                    // The list shows the click at once.
                    let shown = kept(&path);
                    if !phone && chosen.iter().any(|id| shown[id].1.iter().filter(|l| !l.starts_with("Label_")).ne(expect[id].iter().filter(|l| !l.starts_with("Label_")))) {
                        let off: Vec<_> = chosen.iter().map(|id| format!("{id:x} is {:?}, was {:?}, not {:?}", shown[id].1, seen[id].1, expect[id])).collect();
                        report.bad.push(format!("a click does not show at {:.1}: {action:?} {}", (now - 1_800_000_000_000) as f64 / 1000.0, off.join("; ")));
                    }
                }
                _ => {}
            }
        }
        // New mail, and the other device.
        if left > 0 && r.below(150) == 0 {
            let id = gmail.arrive(&["INBOX", "UNREAD"], "", None);
            log(now, &format!("new mail {id:x}"));
        }
        if left > 0 && phone && r.below(60) == 0 {
            let all: Vec<(u64, Labels)> = gmail.all().into_iter().filter(|(_, _, labels)| !labels.contains("DRAFT")).map(|(id, _, labels)| (id, labels.clone())).collect();
            if !all.is_empty() {
                let (id, labels) = r.of(&all).clone();
                let label: String = (*r.of(&["INBOX", "INBOX", "UNREAD", "STARRED", "TRASH", "Label_1"])).into();
                log(now, &format!("phone {id:x} {label}"));
                if labels.contains("TRASH") && r.chance(30) { gmail.erase(id) } else if labels.contains(&label) { gmail.change(id, &[], &[label]) } else { gmail.change(id, &[label], &[]) }
            }
        }
        if left == 0 && trouble && r.below(100) == 0 {
            log(now, "the trouble ends");
            trouble = false;
            stop_after(u32::MAX);
            gmail.calm();
        }
        // What the person did stays on the screen, whatever comes in late. This is so when nobody else changes anything.
        if !phone && !gmail.habits.drops && gmail.habits.lies == 0 && turn % 16 == 0 && report.bad.is_empty() {
            for (id, (_, labels)) in kept(&path) {
                if expect.get(&id).is_some_and(|want| *want != labels && !want.contains("DRAFT")) {
                    report.bad.push(format!("{id:x} shows {labels:?} for a while and the person wants {:?}", expect[&id]));
                }
            }
        }
        // Everything has come to rest: nothing is waiting, and it has been so for a while.
        if !trouble && app.is_some() && turn % 16 == 0 {
            let db = rusqlite::Connection::open(&path).unwrap();
            let busy: i64 = db.query_row("SELECT (SELECT count(*) FROM changes) + (SELECT count(*) FROM outbox WHERE step != 4 AND NOT (step = 2 AND wish = 1 AND known = version AND untidy = 0)) + (SELECT count(*) FROM unfetched)
                + (SELECT count(*) FROM accounts WHERE history = 0 OR listing IS NOT NULL)", [], |row| row.get(0)).unwrap();
            match calm_since {
                _ if busy > 0 => calm_since = None,
                None => calm_since = Some(now),
                Some(since) if now - since > 200_000 => break,
                Some(_) => {}
            }
        }
    }

    // The judgement.
    let here = kept(&path);
    let there: BTreeMap<u64, (u64, Labels)> = gmail.all().into_iter().map(|(id, thread, labels)| (id, (thread, labels.clone()))).collect();
    let mut bad = std::mem::take(&mut report.bad);
    for id in there.keys().chain(here.keys()).collect::<BTreeSet<_>>() {
        if here.get(id) != there.get(id) {
            bad.push(format!("{id:x} is {:?} here and {:?} at Gmail", here.get(id), there.get(id)));
        }
    }
    // The text of recent mail is here and that of old mail is not, and each tells of its files.
    let db = rusqlite::Connection::open(&path).unwrap();
    let mut texts = db.prepare("SELECT gmail, flags & 32 != 0, EXISTS (SELECT 1 FROM bodies WHERE mail = id), (SELECT files FROM heads WHERE mail = id), (SELECT preview FROM heads WHERE mail = id) FROM mails").unwrap();
    let texts = texts.query_map([], |row| Ok((row.get::<_, i64>(0)?.cast_unsigned(), row.get::<_, bool>(1)?, row.get::<_, bool>(2)?, row.get::<_, String>(3)?, row.get::<_, String>(4)?))).unwrap();
    for (id, draft, text, files, begins) in texts.map(Result::unwrap).filter(|one| there.contains_key(&one.0)) {
        let (young, sure) = (gmail.is_since(id, now - 90 * 86_400_000), gmail.is_since(id, now - 89 * 86_400_000) == gmail.is_since(id, now - 91 * 86_400_000));
        if sure && !draft && text != young || gmail.has_file(id) == files.is_empty() {
            bad.push(format!("{id:x} is young: {young}, has its text: {text}, files: {files:?}"));
        }
        if begins.is_empty() && !draft {
            bad.push(format!("the row of {id:x} does not say how the mail begins"));
        }
    }
    if !phone {
        for (id, want) in &expect {
            let strict = |labels: &Labels| labels.iter().filter(|label| !dropped.contains(id) || !label.starts_with("Label_")).cloned().collect::<Labels>();
            match there.get(id) {
                _ if want.contains("DRAFT") => {}
                None => bad.push(format!("{id:x} is lost")),
                Some((_, labels)) if strict(labels) != strict(want) => bad.push(format!("{id:x} has {labels:?} and the person wants {want:?}")),
                Some(_) => {}
            }
        }
        if told + stuck > 0 {
            bad.push(format!("told of {told} changes and {stuck} mails that failed, for no reason"));
        }
    }
    for (marker, (_, fate, version)) in &posts {
        let (sent, last) = (gmail.sent.get(marker).copied().unwrap_or(0), format!("{marker}#{version}"));
        if sent != u32::from(*fate == Fate::Sent) {
            bad.push(format!("{marker} went out {sent} times, wanted {fate:?}"));
        }
        if sent > 0 && gmail.said[marker] != last {
            bad.push(format!("{} went out and the person wrote {last}", gmail.said[marker]));
        }
        let drafts = gmail.drafts_of(marker);
        if if *fate == Fate::Kept { drafts != [&last] } else { !drafts.is_empty() } {
            bad.push(format!("the drafts are {drafts:?} and the person wrote {last}, wanted {fate:?}"));
        }
    }
    // The lists in memory are those of a fresh start.
    if let Some(a) = &mut app {
        let mut fresh = a.store.load().unwrap();
        for filter in [Filter { all: INBOX, ..Filter::default() }, Filter::default(), Filter { all: TRASH, none: SPAM, ..Filter::default() }] {
            let rows = |index: &mut Index| index.place(&filter).iter().map(|row| (row.mail, row.count, row.flags)).collect::<Vec<_>>();
            if rows(&mut a.index) != rows(&mut fresh) {
                bad.push(format!("the list in memory is not the one on disk: {filter:?}"));
            }
        }
    }
    report.bad = bad;
    drop(app);
    clean();
    report
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "serve") {
        let number = |n: usize| args[n].parse::<u32>().expect("usage: trial serve <port> <accounts> <mails in each> [shown]");
        return serve::run(number(1) as u16, number(2).into(), number(3), args.get(4).is_some_and(|a| a == "shown"));
    }
    if args.first().is_some_and(|a| a == "fuzz") {
        let number = |n: usize| args.get(n).and_then(|a| a.parse().ok()).unwrap_or(1);
        return fuzz::run(number(1), number(2), args.get(3));
    }
    if args.first().is_some_and(|a| a == "door") {
        return fuzz::door(&args[1..]);
    }
    if args.first().is_some_and(|a| a == "tame") {
        return fuzz::tame(&args[1]);
    }
    if args.first().is_some_and(|a| a == "leaks") {
        return fuzz::leaks(&args[1..]);
    }
    let dir: PathBuf = std::env::temp_dir().join(format!("trial-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    if args.first().is_some_and(|a| a == "trace") {
        let report = run(args[1].parse().unwrap(), &dir, true);
        return report.bad.iter().for_each(|line| println!("BAD {line}"));
    }
    let runs: u64 = args.first().map_or(1000, |n| n.parse().unwrap());
    let first: u64 = args.get(1).map_or(1, |n| n.parse().unwrap());
    let reports: Vec<(u64, Report)> = (first..first + runs).map(|seed| (seed, run(seed, &dir, false))).collect();
    let sum = |f: fn(&Report) -> u32| reports.iter().map(|(_, r)| u64::from(f(r))).sum::<u64>();
    println!("{runs} runs: {} clicks, {} mails sent, {} answers lost, {} times killed", sum(|r| r.clicks), sum(|r| r.posts), sum(|r| r.lost), sum(|r| r.kills));
    let bad: Vec<_> = reports.iter().filter(|(_, r)| !r.bad.is_empty()).collect();
    for (seed, report) in bad.iter().take(12) {
        println!("seed {seed}: {}", report.bad.join("; "));
    }
    println!("{} runs are bad", bad.len());
    std::process::exit(i32::from(!bad.is_empty()));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How long an account takes until every mail is here, in milliseconds, and the calls that it took.
    fn fetch(mails: u32, long: u32) -> (i64, Vec<String>) {
        let path = std::env::temp_dir().join(format!("talks-{}-{long}.db", std::process::id()));
        let clean = || ["", "-wal", "-shm"].iter().for_each(|end| _ = std::fs::remove_file(format!("{}{end}", path.display())));
        clean();
        let mut now = 1_800_000_000_000;
        let mut gmail = Gmail::honest(Random(7), now, "a@mail.example");
        let mut talk = 0;
        for n in 0..mails {
            let id = gmail.arrive(&["INBOX"], "", (n % long != 0).then_some(talk));
            if n % long == 0 {
                talk = id;
            }
        }
        let mut store = Store::open(&path).unwrap();
        store.add_account(&Account { id: 1, name: "a".into(), address: "a@mail.example".into(), color: 0 }).unwrap();
        let (mut sync, start, mut calls) = (Sync::new(1), now, vec![]);
        let here = |store: &Store| store.gmails(1).unwrap().values().filter(|mail| store.has_text(**mail)).count();
        while here(&store) < mails as usize {
            while let Some(call) = sync.next(&mut store, now).unwrap() {
                calls.push(call.path.clone());
                gmail.now = now;
                let reply = gmail.metered(&call);
                sync.answer(&mut store, call.number, &reply, now).unwrap();
            }
            now += 200;
            assert!(now - start < 86_400_000, "{:?} of {mails}", here(&store));
        }
        drop(store);
        clean();
        (now - start, calls)
    }

    #[test]
    fn a_long_conversation_comes_in_one_answer() {
        let ((apart, _), (two, calls), (ten, long)) = (fetch(600, 1), fetch(600, 2), fetch(600, 10));
        println!("600 mails take {} s one by one, {} s in pairs and {} s in conversations of ten", apart / 1000, two / 1000, ten / 1000);
        assert!(!calls.iter().any(|path| path.starts_with("threads/")), "two mails cost the same alone");
        assert_eq!(long.iter().filter(|path| path.starts_with("threads/")).count(), 2 * 60, "once for the heads and once for the texts");
        assert!(!long.iter().any(|path| path.starts_with("messages/")));
        assert!(ten * 4 < apart, "{ten} and {apart} ms");
    }

    /// Somebody adds an account with mail of many months, of which one in twelve lies in the Inbox. Gives when so many of the newest mails of the
    /// Inbox were here, when their texts were, how many mails were here after three minutes, and how often Gmail refused.
    #[derive(Debug, Default)]
    struct Arrival {
        first: i64,
        screen: i64,
        hundred: i64,
        texts: i64,
        /// The rows of the first screen say how their mails begin.
        begins: i64,
        three_minutes: (u64, u64),
        everything: i64,
        refused: u32,
    }

    fn arrival(mails: u32, minutes: i64, terse: bool) -> Arrival {
        const DAY: i64 = 86_400_000;
        let path = std::env::temp_dir().join(format!("arrival-{}-{mails}-{terse}.db", std::process::id()));
        let clean = || ["", "-wal", "-shm"].iter().for_each(|end| _ = std::fs::remove_file(format!("{}{end}", path.display())));
        clean();
        let start = 1_800_000_000_000;
        let mut gmail = Gmail::honest(Random(7), start, "a@mail.example");
        gmail.habits.terse = terse;
        let mut inbox = vec![];
        for n in 0..mails {
            // Fifty mails a day.
            gmail.now = start - i64::from(mails - n) * DAY / 50;
            let id = gmail.arrive(if n % 12 == 0 { &["INBOX"] } else { &[] }, "", None);
            if n % 12 == 0 {
                inbox.insert(0, id);
            }
        }
        let mut store = Store::open(&path).unwrap();
        store.add_account(&Account { id: 1, name: "a".into(), address: "a@mail.example".into(), color: 0 }).unwrap();
        let (mut sync, mut now, mut answers, mut out) = (Sync::new(1), start, BTreeMap::new(), Arrival::default());
        while now < start + minutes * 60_000 && out.everything == 0 {
            while let Some(call) = sync.next(&mut store, now).unwrap() {
                gmail.now = now;
                let reply = gmail.metered(&call);
                out.refused += u32::from(matches!(reply, Reply::Answer(403, _)));
                answers.insert((now + if call.path.contains("format=metadata") { 150 } else { 250 }, call.number), reply);
            }
            // Nothing happens while the minute is used up.
            now += if answers.is_empty() { 1_000 } else { 50 };
            while let Some(((at, number), reply)) = answers.pop_first() {
                if at > now {
                    answers.insert((at, number), reply);
                    break;
                }
                sync.answer(&mut store, number, &reply, now).unwrap();
            }
            if now > start + 10_000 && !answers.is_empty() {
                continue;
            }
            let known = store.gmails(1).unwrap();
            let here = |count: usize| inbox.iter().take(count).all(|id| known.contains_key(id));
            let begins = |id: &u64| known.get(id).is_some_and(|mail| !store.head(*mail).unwrap().preview.is_empty());
            for (time, is_so) in [(&mut out.begins, inbox[..15].iter().all(begins)), (&mut out.first, here(1)), (&mut out.screen, here(15)), (&mut out.hundred, here(100)), (&mut out.texts, inbox[..15].iter().all(|id| known.get(id).is_some_and(|mail| store.has_text(*mail))))] {
                if *time == 0 && is_so {
                    *time = now - start;
                }
            }
            if out.three_minutes.1 == 0 && now >= start + 180_000 {
                out.three_minutes = (inbox.iter().filter(|id| known.contains_key(id)).count() as u64, store.progress().unwrap().1);
            }
            if known.len() == mails as usize {
                out.everything = now - start;
            }
        }
        drop(store);
        clean();
        out
    }

    #[test]
    fn the_inbox_of_a_new_account_comes_first() {
        for terse in [false, true] {
            let new = arrival(4_000, 90, terse);
            println!("terse: {terse}, {new:#?}");
            assert_eq!(new.refused, 0);
            assert!(new.screen < 2_000 && new.hundred < 5_000 && new.texts < 8_000, "the first minute is for what is looked at");
            assert!(new.begins > 0 && new.begins <= if terse { new.texts } else { new.screen }, "a row says how its mail begins");
            assert_eq!(new.three_minutes.0, 334);
        }
    }

    /// Gmail has a mail that it cannot give, whether it is asked for alone or with its conversation, and one that it cannot change.
    #[test]
    fn one_mail_that_fails_holds_up_nothing_else() {
        let path = std::env::temp_dir().join(format!("one-fails-{}.db", std::process::id()));
        let clean = || ["", "-wal", "-shm"].iter().for_each(|end| _ = std::fs::remove_file(format!("{}{end}", path.display())));
        clean();
        let start = 1_800_000_000_000;
        let mut gmail = Gmail::honest(Random(7), start - 3_600_000, "a@mail.example");
        let first = gmail.arrive(&["INBOX"], "", None);
        let bad = gmail.arrive(&["INBOX"], "", Some(first));
        let mut all: Vec<u64> = (0..2).map(|_| gmail.arrive(&["INBOX"], "", Some(first))).chain([first]).collect();
        all.extend((0..20).map(|_| gmail.arrive(&["INBOX"], "", None)));
        let mut store = Store::open(&path).unwrap();
        store.add_account(&Account { id: 1, name: "a".into(), address: "a@mail.example".into(), color: 0 }).unwrap();
        let (mut sync, mut now, mut answers) = (Sync::new(1), start, BTreeMap::new());
        let (mut failed, mut fixed, mut clicks, mut waits) = (0, 0, vec![], vec![]);
        let mut new: Option<(u64, i64)> = None;
        while now < start + 600_000 {
            while let Some(call) = sync.next(&mut store, now).unwrap() {
                gmail.now = now;
                let whole_bad = call.path.contains("format=full") && (call.path.starts_with(&format!("messages/{bad:x}?")) || call.path.starts_with(&format!("threads/{first:x}?")));
                let change = call.path.contains("odify") && (call.path.contains(&format!("{:x}", all[5])) || call.body.as_ref().is_some_and(|body| body.contains(&format!("{:x}", all[5]))));
                failed += u32::from(whole_bad);
                fixed += u32::from(change);
                let reply = if whole_bad || change { Reply::Answer(500, vec![]) } else { gmail.metered(&call) };
                answers.insert((now + 150, call.number), reply);
            }
            now += 50;
            while let Some(((at, number), reply)) = answers.pop_first() {
                if at > now {
                    answers.insert((at, number), reply);
                    break;
                }
                sync.answer(&mut store, number, &reply, now).unwrap();
            }
            let known = store.gmails(1).unwrap();
            // Every minute the person flags a mail, and one that Gmail never changes, and somebody writes.
            if (now - start) % 60_000 == 30_000 {
                let n = 6 + clicks.len();
                let mails = [known[&all[n]], known[&all[5]]];
                store.act(&mails[..], Action::Flag).unwrap();
                clicks.push((all[n], now));
                gmail.now = now;
                new = Some((gmail.arrive(&["INBOX", "UNREAD"], "", None), now));
            }
            if let Some((id, at)) = new && known.contains_key(&id) {
                waits.push(now - at);
                new = None;
            }
            clicks.iter().filter(|(_, at)| now == at + 3_500).for_each(|(id, _)| assert!(gmail.labels(*id).is_some_and(|labels| labels.contains("STARRED")), "a click reaches Gmail soon, also beside one that fails"));
        }
        assert!(all.iter().all(|id| store.has_text(store.gmails(1).unwrap()[id])), "the others of the conversation are here");
        println!("asked {failed} times for the bad mail, changed the other one {fixed} times, new mail after {waits:?} ms");
        assert!((3..30).contains(&failed) && (3..60).contains(&fixed) && waits.len() == 10 && waits.iter().all(|wait| *wait <= 6_000));
        drop(store);
        clean();
    }
}
