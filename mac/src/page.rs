//! What the web view gets for one mail: its head, in our own page, and its text, in a frame of its own.
use serde_json::to_string;

/// The call that lays out a mail without showing it.
pub fn prepare(mail: u32) -> String {
    let mut call = String::new();
    crate::with_mails(|mails| {
        let m = mails.mail(mail);
        let initial = m.from.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase();
        let head = format!(
            "<h1>{}</h1><span class=label>Inbox \u{00d7}</span><header><div class=disc style=\"background:linear-gradient(#{:06x},#{:06x})\">{initial}</div>\
             <div class=who><b>{}</b><span>To: Me</span></div><div class=when>{}</div><i class=\"tool reply\"></i><i class=\"tool more\"></i></header><main></main>\
             <footer><button class=reply>Reply</button><button class=forward>Forward</button></footer>",
            plain(&m.subject), m.disc.0, m.disc.1, plain(&m.from), m.time
        );
        let body = format!("<!doctype html><style>body{{margin:0;font:14px -apple-system}}</style>{}", m.body);
        let json = |s: &str| to_string(s).expect("text always fits in JSON");
        call = format!("prepare({mail},{},{});", json(&head), json(&body));
    });
    call
}

/// A sender can write anything into a name or a subject. It goes into our own page, so no sign of HTML may pass.
fn plain(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
