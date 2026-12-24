//! Races the word index and the list index of Mailwoot against FTS5, Tantivy and SQLite. usage: search <own|sentences|fts5|tantivy|lists|mails> <mails> <folder>
use sample::corpus;
use engine::bits::Bits;
use engine::index::{Filter, INBOX, Index, Mail, UNREAD};
use engine::words::{Words, split};
use std::path::Path;
use std::time::Instant;

fn ms(t: Instant) -> f64 { t.elapsed().as_secs_f64() * 1000.0 }
fn disk(p: &str) -> f64 { let m = std::fs::metadata(p).unwrap(); if m.is_dir() { std::fs::read_dir(p).unwrap().map(|e| e.unwrap().metadata().unwrap().len()).sum::<u64>() as f64 / 1e6 } else { m.len() as f64 / 1e6 } }

/// What a person types, key by key.
fn typed(words: &corpus::Words) -> Vec<String> {
    let l = &words.list;
    let whole = [l[3].clone(), l[40].clone(), l[400].clone(), l[5000].clone(), l[60000].clone(), l[150].clone(), "81".into(), format!("{} {}", l[10], l[900]), format!("{} {}", l[700], l[701]), format!("{} {} {}", l[2], l[30], l[300])];
    whole.iter().flat_map(|w| (1..=w.len()).filter(|&n| !w[..n].ends_with(' ')).map(|n| w[..n].to_string())).collect()
}

fn report(name: &str, queries: &[String], build: f64, size: f64, mut run: impl FnMut(&str) -> usize) {
    let mut times: Vec<(f64, &str, usize)> = queries.iter().map(|q| {
        let mut best = vec![]; let mut found = 0;
        for _ in 0..5 { let t = Instant::now(); found = run(q); best.push(ms(t)); }
        best.sort_by(f64::total_cmp); (best[2], q.as_str(), found)
    }).collect();
    let sum: usize = times.iter().map(|t| t.2).sum();
    times.iter().for_each(|(ms, q, _)| eprintln!("{name}\t{q}\t{ms:.4}"));
    times.sort_by(|a, b| a.0.total_cmp(&b.0));
    let at = |p: f64| times[((times.len() as f64 * p) as usize).min(times.len() - 1)].0;
    println!("{name:22} built in {build:7.0} ms  disk {size:6.1} MB  per key: median {:7.3}  p95 {:7.3}  worst {:7.3} ms ('{}', {} found)  found in all {sum}", at(0.5), at(0.95), times.last().unwrap().0, times.last().unwrap().1, times.last().unwrap().2);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (engine, count, dir) = (args[1].as_str(), args[2].parse::<usize>().unwrap(), args[3].as_str());
    std::fs::create_dir_all(dir).unwrap();
    if engine == "lists" { return lists(count, dir); }
    let t = Instant::now();
    let mut words = corpus::Words::new(300_000);
    if engine == "sentences" {
        // Real words in places far apart, so that some are in many mails and some in few.
        let real: Vec<&str> = include_str!("../../../engine/src/meaning.txt").lines().filter_map(|l| l.split(' ').next()).collect();
        (0..real.len()).for_each(|n| words.list[n * 7] = real[n * 7919 % real.len()].into());
    }
    let mails: Vec<corpus::Mail> = std::thread::scope(|s| { let w = &words; let per = count.div_ceil(12); (0..12).map(|k| s.spawn(move || (k * per..((k + 1) * per).min(count)).map(|n| corpus::mail(w, n)).collect::<Vec<_>>())).collect::<Vec<_>>().into_iter().flat_map(|h| h.join().unwrap()).collect() });
    if engine == "own" { println!("{count} mails, {:.0} MB of text, made in {:.0} ms, {} different inputs", mails.iter().map(|m| m.body.len() + m.subject.len()).sum::<usize>() as f64 / 1e6, ms(t), typed(&words).len()); }
    let queries = typed(&words);
    match engine {
        "own" => own_index(&mails, &queries, dir),
        "sentences" => sentences(&mails, dir),
        "phrases" => phrases(&mails, dir),
        "fts5" => for (name, detail, prefix) in [("FTS5", "none", ""), ("FTS5 with prefixes", "none", "1 2 3")] { fts5(name, detail, prefix, &mails, &queries, dir) },
        "tantivy" => tantivy(&mails, &queries, dir),
        // For the race in C++, one mail a line.
        "mails" => {
            let lines: Vec<String> = mails.iter().map(|m| format!("{} {} {} {}", m.from, m.to, m.subject, m.body)).collect();
            std::fs::write(format!("{dir}/mails.txt"), lines.join("\n") + "\n").unwrap();
            std::fs::write(format!("{dir}/typed.txt"), queries.join("\n") + "\n").unwrap();
        }
        _ => panic!(),
    }
}

fn own_index(mails: &[corpus::Mail], queries: &[String], dir: &str) {
    let path = Path::new(dir).join("words");
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    let t = Instant::now();
    let index = Words::open(&path).unwrap();
    let mut left = mails.iter().enumerate();
    index.fill(|_| Ok::<_, std::io::Error>(left.by_ref().take(1000).map(|(n, m)| index.add(n as u32, &[(1, &m.from), (2, &m.to), (4, &m.subject), (8, &m.body)])).count() > 0)).unwrap();
    index.flush().unwrap();
    let build = ms(t);
    report("Mailwoot", queries, build, disk(path.to_str().unwrap()), |q| {
        let mut all: Option<Bits> = None;
        split(q, |w| { let mut b = Bits::new(mails.len()); index.find(w, false, 15, &mut b); match &mut all { Some(a) => a.and(&b), None => all = Some(b) } });
        all.map_or(0, |b| b.count())
    });
}

/// Everything that the app does for a search while a person types sentences, key by key: the mails with the words and the ones that mean the same.
fn sentences(mails: &[corpus::Mail], dir: &str) {
    use engine::query::{Context, Sure, search};
    let long = std::time::Duration::MAX;
    let read = |mail: u32, body: bool| {
        let m = &mails[mail as usize];
        if body { vec![(8, m.body.clone())] } else { vec![(1, m.from.clone()), (2, m.to.clone()), (4, m.subject.clone())] }
    };
    let path = Path::new(dir).join("sentences");
    let _ = std::fs::remove_dir_all(&path);
    let words = Words::open(&path).unwrap();
    let mut index = Index::default();
    let now = 1_797_897_600;
    let mut left = mails.iter().enumerate();
    words.fill(|_| Ok::<_, std::io::Error>(left.by_ref().take(1000).map(|(n, m)| {
        index.put(&Mail { id: n as u32, account: (n % 21) as u16, thread: (n / 3) as u64, date: now - (mails.len() - n) as u32 * 600, flags: INBOX, labels: vec![] });
        words.add(n as u32, &[(1, &m.from), (2, &m.to), (4, &m.subject), (8, &m.body)]);
    }).count() > 0)).unwrap();
    words.flush().unwrap();
    let typed = ["kuitansi hotel bali tahun lalu", "invoice for the flight in march", "tagihan listrik bulan lalu", "salary contract 2025", "the meeting schedule of last week", "garansi mobil", "money and travel insurance"];
    let queries: Vec<String> = typed.iter().flat_map(|w| (1..=w.len()).filter(|&n| !w[..n].ends_with(' ')).map(|n| w[..n].to_string())).collect();
    let context = Context { now, offset: &|_| 7 * 3600, account: None, place: &|_| None };
    report("sentences", &queries, 0.0, disk(path.to_str().unwrap()), |q| search(q, &mut index, &words, &context, &mut Sure::default(), &read, long).map_or(0, |hits| hits.rows.len()));
    let plain: Vec<String> = queries.iter().map(|q| format!("({q})")).collect();
    report("only the words", &plain, 0.0, disk(path.to_str().unwrap()), |q| search(q, &mut index, &words, &context, &mut Sure::default(), &read, long).map_or(0, |hits| hits.rows.len()));
    for sentence in typed {
        let hits = search(sentence, &mut index, &words, &context, &mut Sure::default(), &read, long).unwrap();
        println!("{sentence}: {} with the words, then {:?}", hits.alike.as_ref().map_or(hits.rows.len(), |a| a.0), hits.alike.map(|(from, said)| (hits.rows.len() - from, said)));
    }
}

/// Two words between quotes that stand together in some mail, typed key by key, over a store of the app that has the text of every mail: until the
/// list shows what is sure, and until all mails with these words were compared.
fn phrases(mails: &[corpus::Mail], dir: &str) {
    use engine::{query::{Context, Sure, search}, store::Store};
    use std::time::Duration;
    let path = Path::new(dir).join("phrases");
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    let (words, file) = (Words::open(&path.join("words")).unwrap(), path.join("mail.db"));
    let store = Store::open(&file).unwrap();
    let mut index = Index::default();
    let now = 1_797_897_600;
    let mut db = rusqlite::Connection::open(&file).unwrap();
    // As newsletters are made: far more code than words.
    let letter = |text: &str| text.split_whitespace().collect::<Vec<_>>().chunks(12).map(|line| format!(
        "<tr><td style=\"font-family:Arial,sans-serif;font-size:14px;line-height:20px;color:#333333;padding:0 24px\"><p style=\"margin:0 0 12px\">{}</p></td></tr>\n", line.join(" "),
    )).collect::<String>();
    let all = db.transaction().unwrap();
    for (n, m) in mails.iter().enumerate() {
        let date = now - (mails.len() - n) as u32 * 600;
        index.put(&Mail { id: n as u32, account: (n % 21) as u16, thread: (n / 3) as u64, date, flags: INBOX, labels: vec![] });
        all.prepare_cached("INSERT INTO mails (id, account, gmail, thread, date, flags, labels) VALUES (?1, ?2, ?1, ?3, ?4, ?5, x'')").unwrap().execute((n as i64, (n % 21) as i64, (n / 3) as i64, date, INBOX)).unwrap();
        all.prepare_cached("INSERT INTO heads VALUES (?, ?, ?, ?, '', '')").unwrap().execute((n as i64, &m.from, &m.to, &m.subject)).unwrap();
        all.prepare_cached("INSERT INTO bodies VALUES (?, ?)").unwrap().execute((n as i64, engine::store::pack(&letter(&m.body)))).unwrap();
        all.prepare_cached("INSERT INTO unread_words VALUES (?)").unwrap().execute([n as i64]).unwrap();
    }
    all.commit().unwrap();
    let (mut after, t) = (0, Instant::now());
    words.fill(|_| store.feed(&words, &mut after, 1000).map(|count| count > 0)).unwrap();
    words.flush().unwrap();
    println!("the words of {} mails read from the store in {:.0} ms", mails.len(), ms(t));
    let pairs: Vec<String> = (0..12).filter_map(|n| {
        let mut two = mails[mails.len() * (n + 1) / 14].body.split_whitespace().skip(20 + n * 3).filter(|word| word.chars().all(char::is_alphanumeric));
        Some(format!("\"{} {}\"", two.next()?, two.next()?))
    }).collect();
    let keys: Vec<String> = pairs.iter().flat_map(|w| (2..=w.len()).filter(|&n| w.is_char_boundary(n) && !w[..n].ends_with(' ')).map(|n| w[..n].to_string())).collect();
    let context = Context { now, offset: &|_| 7 * 3600, account: None, place: &|_| None };
    let read = |mail, body| store.read(mail, body).unwrap();
    let bare: Vec<String> = keys.iter().map(|q| q.replace('"', "")).collect();
    let first = Duration::from_millis(4);
    report("the words, any order", &bare, 0.0, disk(path.to_str().unwrap()), |q| search(q, &mut index, &words, &context, &mut Sure::default(), &read, first).map_or(0, |hits| hits.rows.len()));
    report("phrase, first answer", &keys, 0.0, disk(path.to_str().unwrap()), |q| search(q, &mut index, &words, &context, &mut Sure::default(), &read, first).map_or(0, |hits| hits.rows.len()));
    // From the last key on, as the app does it: the answers after the first come by themselves.
    let looked = std::cell::Cell::new(0);
    let read = |mail, body: bool| { looked.set(looked.get() + usize::from(body)); store.read(mail, body).unwrap() };
    for pair in &pairs {
        let (mut sure, t, mut parts, mut shown) = (Sure::default(), Instant::now(), 0, 0.0);
        looked.set(0);
        let found = loop {
            let hits = search(pair, &mut index, &words, &context, &mut sure, &read, if parts == 0 { first } else { Duration::from_millis(25) }).unwrap();
            parts += 1;
            if shown == 0.0 && !hits.rows.is_empty() { shown = ms(t); }
            if !hits.is_left { break hits.rows.len(); }
        };
        println!("{pair}: {found} conversations, the newest after {shown:.1} ms, all after {:.0} ms, {} texts read", ms(t), looked.get());
    }
}

/// The list of a mailbox: one line for each conversation, newest first, and the unread conversations of each account. SQLite gets an index that
/// holds everything the question needs, so it never opens the table.
fn lists(count: usize, dir: &str) {
    let mut seed = 7u64;
    let mut next = |below: u64| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed % below };
    let mails: Vec<Mail> = (0..count as u32).map(|id| {
        let account = next(21) as u16;
        let flags = if next(10) < 4 { INBOX } else { 0 } | if next(10) == 0 { UNREAD } else { 0 };
        Mail { id, account, thread: u64::from(account) << 32 | next(count as u64 / 42), date: 1_600_000_000 + id * 600 + next(600) as u32, flags, labels: vec![] }
    }).collect();
    let mut index = Index::default();
    mails.iter().for_each(|m| index.put(m));

    let path = format!("{dir}/lists.db");
    let _ = std::fs::remove_file(&path);
    let mut db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("pragma journal_mode=wal; pragma cache_size=-262144; pragma mmap_size=2000000000; create table mail(id integer primary key, account int, thread int, date int, inbox int, unread int)").unwrap();
    let all = db.transaction().unwrap();
    for m in &mails {
        all.execute("insert into mail values(?,?,?,?,?,?)", (m.id, m.account, m.thread as i64, m.date, m.flags & INBOX != 0, m.flags & UNREAD != 0)).unwrap();
    }
    all.commit().unwrap();
    db.execute_batch("create index threads on mail(thread, date, inbox, unread, account, id); analyze; pragma wal_checkpoint(truncate)").unwrap();

    let inbox = Filter { all: INBOX, ..Filter::default() };
    let middle = |f: &mut dyn FnMut() -> usize| { let mut t: Vec<f64> = (0..21).map(|_| { let t = Instant::now(); std::hint::black_box(f()); ms(t) }).collect(); t.sort_by(f64::total_cmp); (f(), t[10]) };
    let ours = middle(&mut || index.place(&inbox).len());
    let mut ask = db.prepare("select id, max(date) as newest, count(*), max(unread) from mail indexed by threads group by thread having max(inbox) = 1 order by newest desc").unwrap();
    let theirs = middle(&mut || { let mut rows = ask.query([]).unwrap(); let mut n = 0; while let Some(r) = rows.next().unwrap() { std::hint::black_box(r.get::<_, i64>(0).unwrap()); n += 1; } n });
    assert_eq!(ours.0, theirs.0);
    println!("inbox of {count} mails, {} conversations: Mailwoot {:.2} ms, SQLite {:.2} ms", ours.0, ours.1, theirs.1);

    let ours = middle(&mut || index.unread().iter().sum::<u32>() as usize);
    let mut ask = db.prepare("select sum(n) from (select account, count(*) as n from (select account from mail indexed by threads group by thread having max(inbox) = 1 and max(unread) = 1) group by account)").unwrap();
    let theirs = middle(&mut || ask.query_row([], |r| r.get::<_, i64>(0)).unwrap() as usize);
    assert_eq!(ours.0, theirs.0);
    println!("unread conversations of 21 accounts, {}: Mailwoot {:.2} ms, SQLite {:.2} ms", ours.0, ours.1, theirs.1);
}

fn fts5(name: &str, detail: &str, prefix: &str, mails: &[corpus::Mail], queries: &[String], dir: &str) {
    let path = format!("{dir}/{}.db", name.replace(' ', "-")); let _ = std::fs::remove_file(&path);
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(&format!("pragma journal_mode=wal; pragma synchronous=normal; pragma cache_size=-65536; pragma mmap_size=2000000000; create virtual table f using fts5(a,b,c,d, content='', contentless_delete=1, columnsize=0, detail={detail}, prefix='{prefix}', tokenize='unicode61 remove_diacritics 2')").replace("contentless_delete=1, columnsize=0", "columnsize=0")).unwrap();
    let t = Instant::now();
    for (k, chunk) in mails.chunks(5000).enumerate() {
        db.execute_batch("begin").unwrap();
        { let mut s = db.prepare_cached("insert into f(rowid,a,b,c,d) values(?,?,?,?,?)").unwrap(); for (n, m) in chunk.iter().enumerate() { s.execute(((k * 5000 + n) as i64, &m.from, &m.to, &m.subject, &m.body)).unwrap(); } }
        db.execute_batch("commit").unwrap();
    }
    db.execute_batch("insert into f(f) values('optimize'); pragma wal_checkpoint(truncate)").unwrap();
    let build = ms(t);
    let text = |q: &str| q.split(' ').map(|w| format!("\"{w}\"*")).collect::<Vec<_>>().join(" ");
    let mut all = db.prepare("select rowid from f where f match ?").unwrap();
    report(&format!("{name}, all"), queries, build, disk(&path), |q| { let mut b = Bits::new(mails.len()); let mut r = all.query([text(q)]).unwrap(); while let Some(x) = r.next().unwrap() { b.set(x.get::<_, i64>(0).unwrap() as u32); } b.count() });
    let mut top = db.prepare("select rowid from f where f match ? order by rowid desc limit 50").unwrap();
    report(&format!("{name}, newest 50"), queries, build, disk(&path), |q| { let mut c = 0; let mut r = top.query([text(q)]).unwrap(); while r.next().unwrap().is_some() { c += 1; } c });
}

fn tantivy(mails: &[corpus::Mail], queries: &[String], dir: &str) {
    use tantivy::{collector::{Collector, SegmentCollector}, query::{BooleanQuery, Occur, Query, RegexQuery}, schema::*, Index, SegmentReader};
    let path = format!("{dir}/tantivy"); let _ = std::fs::remove_dir_all(&path); std::fs::create_dir_all(&path).unwrap();
    let mut b = Schema::builder();
    let o = TextOptions::default().set_indexing_options(TextFieldIndexing::default().set_tokenizer("default").set_index_option(IndexRecordOption::Basic).set_fieldnorms(false));
    let f: Vec<Field> = ["a", "b", "c", "d"].iter().map(|n| b.add_text_field(n, o.clone())).collect();
    let id = b.add_u64_field("id", FAST);
    let index = Index::create_in_dir(&path, b.build()).unwrap();
    let t = Instant::now();
    // As many threads as our own index takes at most, and the memory for each that made one thread the fastest.
    let mut w = index.writer_with_num_threads(8, 8 * 48_000_000).unwrap();
    for (n, m) in mails.iter().enumerate() { let mut d = TantivyDocument::default(); for (f, s) in f.iter().zip([&m.from, &m.to, &m.subject, &m.body]) { d.add_text(*f, s); } d.add_u64(id, n as u64); w.add_document(d).unwrap(); }
    w.commit().unwrap(); w.wait_merging_threads().unwrap();
    let build = ms(t);
    struct Ids(usize); struct Part { col: tantivy::columnar::Column<u64>, bits: Bits }
    impl Collector for Ids { type Fruit = Bits; type Child = Part;
        fn for_segment(&self, _: u32, r: &SegmentReader) -> tantivy::Result<Part> { Ok(Part { col: r.fast_fields().u64("id")?, bits: Bits::new(self.0) }) }
        fn requires_scoring(&self) -> bool { false }
        fn merge_fruits(&self, v: Vec<Bits>) -> tantivy::Result<Bits> { let mut a = Bits::new(self.0); for b in v { a.or(&b); } Ok(a) } }
    impl SegmentCollector for Part { type Fruit = Bits; fn collect(&mut self, d: u32, _: f32) { if let Some(n) = self.col.first(d) { self.bits.set(n as u32); } } fn harvest(self) -> Bits { self.bits } }
    let s = index.reader().unwrap().searcher();
    report(&format!("Tantivy, {} parts", s.segment_readers().len()), queries, build, disk(&path), |q| {
        let all: Vec<(Occur, Box<dyn Query>)> = q.split(' ').map(|w| (Occur::Must, Box::new(BooleanQuery::union(f.iter().map(|f| Box::new(RegexQuery::from_pattern(&format!("{w}.*"), *f).unwrap()) as Box<dyn Query>).collect())) as Box<dyn Query>)).collect();
        s.search(&BooleanQuery::new(all), &Ids(mails.len())).unwrap().count()
    });
}
