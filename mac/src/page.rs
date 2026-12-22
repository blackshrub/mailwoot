//! What the web view gets for one mail: its head, in our own page, and its text, in a frame of its own.
use serde_json::to_string;

use crate::sample;

/// The call that lays out mail `n` without showing it.
pub fn prepare(n: usize) -> String {
    let m = sample::mail(n);
    let head = format!(
        "<h1>{}</h1><span class=label>Inbox \u{00d7}</span><header><div class=disc style=\"background:linear-gradient(#{:06x},#{:06x})\">{}</div>\
         <div class=who><b>{}</b><span>To: Me</span></div><div class=when>{}</div><i class=\"tool reply\"></i><i class=\"tool more\"></i></header><main></main>\
         <footer><button class=reply>Reply</button><button class=forward>Forward</button></footer>",
        m.subject, m.disc.0, m.disc.1, &m.from[..1], m.from, if m.time.len() == 5 { format!("Today, {}", m.time) } else { m.time }
    );
    let body = format!("<!doctype html><style>body{{margin:0;font:14px -apple-system}}</style>{}", sample::body(n));
    let json = |s: &str| to_string(s).expect("text always fits in JSON");
    format!("prepare({n},{},{});", json(&head), json(&body))
}
