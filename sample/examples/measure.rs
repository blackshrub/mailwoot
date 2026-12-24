//! How long each thing takes with much mail. usage: measure <mails> <empty folder>
use std::path::Path;
use std::time::Instant;

use engine::doubt::Known;
use engine::index::{Filter, INBOX, UNREAD};
use engine::line::line;
use engine::people::addresses;
use engine::place::Folder;
use engine::query::{Context, Sure, search};
use engine::store::{Account, Store};
use engine::words::Words;
use sample::corpus;

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

fn spread(name: &str, mut times: Vec<f64>) {
    times.sort_by(f64::total_cmp);
    let at = |p: f64| times[((times.len() as f64 * p) as usize).min(times.len() - 1)];
    println!("{name:44} median {:8.3}  p95 {:8.3}  worst {:8.3} ms", at(0.5), at(0.95), at(1.0));
}

fn five<T>(mut run: impl FnMut() -> T) -> Vec<f64> {
    (0..9).map(|_| { let t = Instant::now(); std::hint::black_box(run()); ms(t) }).collect()
}

fn memory() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let mb = |key: &str| status.lines().find_map(|l| l.strip_prefix(key)).and_then(|l| l.trim().split(' ').next()?.parse::<f64>().ok()).unwrap_or(0.0) / 1024.0;
    format!("{:.0} MB of its own + {:.0} MB mapped from files", mb("RssAnon:"), mb("RssFile:"))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let count: usize = args[1].parse().expect("a number of mails");
    let dir = Path::new(&args[2]);
    let words_list = corpus::Words::new(300_000);
    let mut store = Store::open(&dir.join("mail.db")).unwrap();
    let words = Words::open(&dir.join("words")).unwrap();
    let now = 1_797_897_600;
    for id in 0..21 {
        store.add_account(&Account { id, name: String::new(), address: id.to_string(), color: 0, service: String::new() }).unwrap();
    }

    let (mut adding, mut feeding, mut after) = (0.0, 0.0, 0);
    for from in (0..count).step_by(2000) {
        let mut mails: Vec<_> = (from..(from + 2000).min(count)).map(|n| sample::mail(&words_list, n, now)).collect();
        let t = Instant::now();
        store.add(&mut mails).unwrap();
        adding += ms(t);
        let t = Instant::now();
        while store.feed(&words, &mut after, 2000).unwrap() > 0 {}
        if words.is_full() {
            store.fed(&words.flush().unwrap()).unwrap();
        }
        feeding += ms(t);
    }
    let t = Instant::now();
    store.fed(&words.flush().unwrap()).unwrap();
    println!("{count} mails stored in {:.1} s, their words indexed in {:.1} s", adding / 1000.0, (feeding + ms(t)) / 1000.0);
    drop((store, words));
    let size = |path: &Path| -> u64 { if path.is_dir() { path.read_dir().unwrap().map(|e| e.unwrap().metadata().unwrap().len()).sum() } else { path.metadata().unwrap().len() } };
    println!("on disk: mails {} MB, word index {} MB", size(&dir.join("mail.db")) >> 20, size(&dir.join("words")) >> 20);

    let t = Instant::now();
    let mut store = Store::open(&dir.join("mail.db")).unwrap();
    let words = Words::open(&dir.join("words")).unwrap();
    println!("open the files {:.1} ms", ms(t));
    spread("load the list of all mails", five(|| store.load(false).unwrap()));
    spread("load the people", five(|| store.people().unwrap()));
    let known = Known::new(&store.friends().unwrap(), &[]);
    spread("learn who is who", five(|| Known::new(&store.friends().unwrap(), &[])));
    let senders = ["Ana Reyes <ana@studio.example>", "PayPal <x@paypa1.example>", "Shop <no-reply@shop.example>"].map(|line| addresses(line).remove(0));
    spread("judge 1,000 senders", five(|| (0..1000).filter(|n| known.doubt(&senders[n % 3].0, &senders[n % 3].1, false).is_some()).count()));
    let mut index = store.load(false).unwrap();
    let people = store.people().unwrap();
    println!("memory after loading: {}", memory());

    let inbox = Filter { all: INBOX, ..Filter::default() };
    index.place(&inbox);
    spread("All Inboxes", five(|| index.place(&inbox)));
    spread("Inbox of one account", five(|| index.place(&Filter { account: Some(3), ..inbox })));
    spread("Unread of all accounts", five(|| index.place(&Folder::Unread.filter(None, now))));
    spread("numbers in the sidebar", five(|| index.unread()));
    spread("one label", five(|| index.place(&Filter { label: Some(7), ..Filter::default() })));
    let rows = index.place(&inbox);
    let accounts = store.accounts().unwrap();
    println!("   All Inboxes has {} conversations", rows.len());
    spread("14 visible rows with their conversations", (0..300).map(|k| { let t = Instant::now(); for r in &rows[k * 97 % (rows.len() - 14)..][..14] { std::hint::black_box(line(*r, &store.conversation(r.mail).unwrap(), &accounts)); } ms(t) }).collect());
    spread("body of one mail", (0..300).map(|k| { let t = Instant::now(); std::hint::black_box(store.body(rows[k * 641 % rows.len()].mail).unwrap()); ms(t) }).collect());

    let l = &words_list.list;
    let whole = [l[3].clone(), l[40].clone(), l[400].clone(), l[5000].clone(), l[60000].clone(), l[150].clone(), "81".into(), format!("{} {}", l[10], l[900]), format!("{} {}", l[700], l[701]),
        format!("{} {} {}", l[2], l[30], l[300]), format!("from:hannah {}", l[9]), "invoice december".into(), format!("is:unread {}", l[25])];
    let place = |_: &str| None;
    let context = Context { now, offset: &|_| 25_200, account: None, place: &place };
    let read = |mail, body| store.read(mail, body).unwrap_or_default();
    let (mut times, mut worst) = (vec![], (0.0, String::new(), 0));
    for typed in whole.iter().flat_map(|w| (1..=w.len()).map(move |n| &w[..n])) {
        let mut found = 0;
        let mut t: Vec<f64> = (0..5).map(|_| { let t = Instant::now(); found = search(typed, &mut index, &words, &context, &mut Sure::default(), &read, std::time::Duration::from_millis(4)).map_or(0, |r| r.rows.len()); ms(t) }).collect();
        t.sort_by(f64::total_cmp);
        if t[2] > worst.0 { worst = (t[2], typed.to_string(), found); }
        times.push(t[2]);
    }
    spread("search, each key until the list is ready", times);
    println!("   slowest '{}', {} conversations", worst.1, worst.2);
    let names = ["hannah", "marcus", "mail", "customer"];
    spread("suggested recipients, each key", names.iter().flat_map(|w| (1..=w.len()).map(|n| { let t = Instant::now(); std::hint::black_box(people.suggest(&w[..n], now, &[], 8)); ms(t) })).collect());

    spread("one new mail: store, index, new list", (0..50).map(|n| {
        let mut new = [sample::mail(&words_list, count + n, now)];
        (new[0].mail.date, new[0].mail.flags, new[0].mail.thread) = (now + 1 + n as u32, INBOX | UNREAD, (count * 9 + n) as u64);
        let t = Instant::now();
        store.add(&mut new).unwrap();
        index.put(&new[0].mail);
        store.feed(&words, &mut after, 10).unwrap();
        assert_eq!(index.place(&inbox)[0].mail, new[0].mail.id);
        ms(t)
    }).collect());
    println!("memory at the end: {}", memory());
}
