//! What 21 accounts cost while nothing happens. usage: tools/test.sh run -q --release -p trial --example idle
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::Instant;

use engine::google::Google;
use engine::store::Store;
use engine::sync::Reply;
use engine::words::Words;
use engine::worker::{Around, Event, Keys, Worker};

fn main() {
    let dir = std::env::temp_dir().join(format!("idle-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("google.json"), r#"{"installed":{"client_id":"a","client_secret":"b","auth_uri":"","token_uri":"token"}}"#).unwrap();
    let requests = Rc::new(Cell::new(0));
    let count = requests.clone();
    let mut together = String::new();
    for n in 0..21 {
        together += &format!("--x\r\nContent-ID: <response-{n}>\r\n\r\nHTTP/1.1 200 OK\r\n\r\n{{\"historyId\":\"5000\"}}\r\n");
    }
    let around = Around {
        send: Box::new(move |request, done| {
            count.set(count.get() + 1);
            done(Reply::Answer(200, match request.url.as_str() {
                "token" => br#"{"access_token":"a","expires_in":3599}"#.to_vec(),
                url if url.ends_with("/batch/gmail/v1") => together.clone().into_bytes(),
                _ => br#"{"historyId":"5000"}"#.to_vec(),
            }));
        }),
        tell: Box::new(|_| {}),
        keep: Box::new(|_| true),
        trust: |_, _| false,
        microsoft: None,
        dir: dir.clone(),
        read: Some(|bytes, kind, give| give(engine::inside::read(&bytes, kind))),
    };
    let (back, events) = channel();
    let keys: Keys = (0..21).map(|n| (format!("user{n}@mail.example"), "key".into())).collect();
    let words = Arc::new(Words::open(&dir.join("words")).unwrap());
    let mut worker = Worker::new(Store::open(&dir.join("mail.db")).unwrap(), words, Google::read(&dir.join("google.json")), keys, around, back.clone()).unwrap();
    let mut now = 1_800_000_000_000;
    // The first ten minutes settle everything, the next ten count, and the ten after that with the window out of sight.
    for (name, front, counts) in [("", true, false), ("looking", true, true), ("", false, false), ("not looking", false, true)] {
        back.send(Event::Front(front)).unwrap();
        requests.set(0);
        let (end, since, mut wakes) = (now + 600_000, Instant::now(), 0);
        while now < end {
            wakes += 1;
            for event in events.try_iter() {
                worker.take(event, now).unwrap();
            }
            let wake = worker.round(now).unwrap();
            let answers: Vec<Event> = events.try_iter().collect();
            // An answer takes a fifth of a second.
            now = if answers.is_empty() { wake.clamp(now + 1, end) } else { now + 200 };
            answers.into_iter().for_each(|answer| back.send(answer).unwrap());
        }
        if counts {
            println!("ten idle minutes, 21 accounts, {name}: {} requests, {wakes} wake-ups, {:.4}% of a core", requests.get(), since.elapsed().as_secs_f64() / 6.0);
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
