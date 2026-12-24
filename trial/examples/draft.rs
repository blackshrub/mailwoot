//! Lets the model write answers to invented mails: `draft <folder> <mails.json> [first] [step]`. The folder is where the app keeps the model.
//! Each mail has `what`, `me`, `from`, `mail` and `notes`.
use engine::draft;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn main() {
    let of: Vec<String> = std::env::args().skip(1).collect();
    let mails: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(&of[1]).expect("the mails")).expect("JSON");
    let number = |n: usize, usual: usize| of.get(n).and_then(|text| text.parse().ok()).unwrap_or(usual);
    for (n, mail) in mails.iter().enumerate().skip(number(2, 0)).step_by(number(3, 1)) {
        let text = |name: &str| mail[name].as_str().unwrap_or_default();
        let (start, first) = (Instant::now(), std::cell::Cell::new(None));
        let ask = draft::ask(text("me"), text("from"), text("mail"), text("notes"));
        let answer = draft::write(Path::new(&of[0]), &draft::LARGE, &ask, &AtomicBool::new(false), &|_| first.set(first.get().or(Some(start.elapsed()))));
        println!("#{n} {} | first word {:.1} s, all {:.1} s\n{}\n", text("what"), first.get().unwrap_or_default().as_secs_f32(), start.elapsed().as_secs_f32(), answer.unwrap_or_else(str::to_string));
    }
}
