//! A mail that the person writes: whom a reply goes to, and the raw form in which it leaves.
use std::fmt::Write;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::people::addresses;
use crate::text::from_html;
use crate::when;

/// The mail that is answered or forwarded, as its headers say it.
#[derive(Clone, Debug, Default)]
pub struct Origin {
    /// Its Message-ID, with the brackets.
    pub id: String,
    pub references: String,
    pub reply_to: String,
    pub from: String,
    pub to: String,
    pub cc: String,
    pub date: String,
    pub subject: String,
}

#[derive(Clone)]
pub struct File {
    pub name: String,
    pub kind: String,
    /// The name that the text uses for it after `cid:`, for a picture inside the text.
    pub id: String,
    pub bytes: Vec<u8>,
}

#[derive(Default)]
pub struct Letter {
    /// Lines of addresses, as in a header.
    pub from: String,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub html: String,
    pub files: Vec<File>,
    pub origin: Option<Origin>,
    /// An answer to an invitation, for the organizer's calendar.
    pub calendar: Option<String>,
}

impl Origin {
    /// Who an answer goes to, as lines for To and Cc. From Edison's `participantsForReply` and `participantsForReplyAll`.
    pub fn answer(&self, mine: &[&str], all: bool) -> (String, String) {
        let is_mine = |address: &str| mine.iter().any(|one| one.eq_ignore_ascii_case(address));
        let (from, first) = (addresses(&self.from), addresses(&self.reply_to));
        // An answer to an own mail goes to the same people again.
        let own = from.first().is_some_and(|(_, address)| is_mine(address));
        let to = if !first.is_empty() { first.clone() } else if own { addresses(&self.to) } else { from.clone() };
        let mut cc = vec![];
        if all {
            let others = if own && first.is_empty() { addresses(&self.cc) } else { [addresses(&self.to), addresses(&self.cc)].concat() };
            cc.extend(others);
            if !first.is_empty() && !own {
                cc.extend(from);
            }
        }
        let mut seen: Vec<String> = vec![];
        let mut line = |list: Vec<(String, String)>, is_to: bool| {
            let fresh = list.into_iter().filter(|(_, address)| {
                let ok = (is_to || !is_mine(address)) && !seen.contains(address);
                seen.push(address.clone());
                ok
            });
            fresh.map(|(name, address)| person(&name, &address)).collect::<Vec<_>>().join(", ")
        };
        (line(to, true), line(cc, false))
    }
}

/// A name and an address the way people read and type them.
pub fn person(name: &str, address: &str) -> String {
    match name {
        "" => address.into(),
        _ if name.chars().all(|c| c.is_alphanumeric() || " .'-".contains(c)) => format!("{name} <{address}>"),
        _ => format!("\"{}\" <{address}>", name.replace(['"', '\\'], "")),
    }
}

/// `Re: ` or `Fwd: ` in front, unless it is there already.
pub fn prefixed(subject: &str, prefix: &str) -> String {
    let start = subject.trim_start().get(..prefix.len()).unwrap_or_default();
    if start.eq_ignore_ascii_case(prefix) { subject.into() } else { format!("{prefix} {subject}") }
}

/// The subject without `Re:`, `Fwd:` and the like in front.
pub fn bare(subject: &str) -> &str {
    let mut rest = subject.trim();
    while let Some((start, after)) = rest.split_once(':')
        && ["re", "fw", "fwd"].iter().any(|one| start.eq_ignore_ascii_case(one))
    {
        rest = after.trim_start();
    }
    rest
}

/// Whether something that stands for one person can be written to.
pub fn is_address(text: &str) -> bool {
    let all = addresses(text);
    all.len() == 1 && all[0].1.split_once('@').is_some_and(|(name, place)| {
        !name.is_empty() && place.contains('.') && !place.starts_with('.') && !place.ends_with('.') && !all[0].1.contains(|c: char| c.is_whitespace() || "<>,;\"()".contains(c)) && !place.contains('@')
    })
}

/// What a person types as the goal of a link, as an address that a browser takes. Empty when nothing may be opened by it.
pub fn address_of(typed: &str) -> String {
    let typed = typed.trim();
    let small = typed.to_ascii_lowercase();
    if typed.is_empty() || ["javascript:", "data:", "file:", "vbscript:"].iter().any(|bad| small.starts_with(bad)) {
        String::new()
    } else if ["http://", "https://", "mailto:", "tel:"].iter().any(|good| small.starts_with(good)) {
        typed.into()
    } else if is_address(typed) {
        format!("mailto:{typed}")
    } else {
        format!("https://{typed}")
    }
}

/// How large a file is, as the Finder says it.
pub fn size(bytes: usize) -> String {
    match bytes {
        1 => "1 byte".into(),
        0..1_000 => format!("{bytes} bytes"),
        // The bounds lie where the rounded figure would be 1000.
        1_000..999_500 => format!("{} KB", (bytes as f64 / 1e3).round()),
        999_500..999_950_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

/// The kind of a file by its name.
pub fn kind_of(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, end)| end.to_ascii_lowercase()).as_deref().unwrap_or_default() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "svg" => "image/svg+xml",
        "txt" | "log" | "md" => "text/plain",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "ics" => "text/calendar",
        "zip" => "application/zip",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        _ => "application/octet-stream",
    }
}

/// Nothing that a person types may start another header.
/// The name of a file from a mail, as a name that macOS takes. It may try to lead out of the folder, to turn its letters around, or be too long.
pub fn file_name(name: &str) -> String {
    /// macOS takes 255 bytes, and a number may still come behind the name.
    const MOST: usize = 240;
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{61c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let name: String = name.chars().filter(|c| !turns(*c)).map(|c| if c == '/' || c == ':' || c.is_control() { '-' } else { c }).collect();
    let name = name.trim_start_matches(|c: char| c == '.' || c.is_whitespace()).trim_end();
    if name.is_empty() {
        return "File".into();
    }
    // What says the kind of the file stays.
    let end = name.rfind('.').map_or("", |at| &name[at..]);
    let end = if end.len() < 20 { end } else { "" };
    let stem = &name[..name.len() - end.len()];
    format!("{}{end}", &stem[..stem.floor_char_boundary(MOST - end.len())])
}

fn one_line(text: &str) -> String {
    text.split(|c: char| c.is_control()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Text in a header. Whatever is not plain ASCII goes into words of at most 75 signs, and a letter is never cut in two.
fn word(text: &str) -> String {
    let text = one_line(text);
    if text.is_ascii() && !text.contains("=?") && text.len() < 900 {
        return text;
    }
    let (mut words, mut part) = (vec![], String::new());
    for c in text.chars() {
        if part.len() + c.len_utf8() > 45 {
            words.push(std::mem::take(&mut part));
        }
        part.push(c);
    }
    words.push(part);
    words.iter().map(|part| format!("=?UTF-8?B?{}?=", STANDARD.encode(part))).collect::<Vec<_>>().join("\r\n ")
}

fn people(line: &str) -> String {
    let all = addresses(&one_line(line)).into_iter().map(|(name, address)| {
        // Only what can stand in an address, so that nobody is written to by accident.
        let address: String = address.chars().filter(|c| !c.is_whitespace() && !"<>,;\"".contains(*c)).collect();
        match name.as_str() {
            "" => address,
            _ if name.is_ascii() => format!("\"{}\" <{address}>", name.replace(['"', '\\'], "")),
            _ => format!("{} <{address}>", word(&name)),
        }
    });
    all.collect::<Vec<_>>().join(",\r\n ")
}

fn base64(bytes: &[u8]) -> String {
    let all = STANDARD.encode(bytes);
    let mut out = String::with_capacity(all.len() + all.len() / 38);
    for line in all.as_bytes().chunks(76) {
        out.push_str(std::str::from_utf8(line).expect("base64 is ASCII"));
        out.push_str("\r\n");
    }
    out
}

/// The text of a mail for programs that show no HTML. Lines stay lines.
pub fn plain(html: &str) -> String {
    const LINE: char = '\u{e000}';
    let mut marked = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        marked.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.find('>').map_or(rest.len(), |end| end + 1);
        let tag = rest[..end].to_ascii_lowercase();
        let is = |names: &[&str]| names.iter().any(|name| tag.strip_prefix(name).is_some_and(|after| !after.starts_with(|c: char| c.is_alphanumeric())));
        if is(&["<br", "</p", "</div", "</li", "</tr", "</h1", "</h2", "</h3", "</blockquote", "</ul", "</ol"]) {
            marked.push(LINE);
        }
        marked.push_str(&rest[..end]);
        rest = &rest[end..];
    }
    marked.push_str(rest);
    let text = from_html(&marked);
    let lines: Vec<String> = text.split(LINE).map(|line| line.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    let mut out = String::new();
    let mut empty = 0;
    for line in lines {
        empty = if line.is_empty() { empty + 1 } else { 0 };
        if empty < 2 {
            out.push_str(&line);
            out.push_str("\r\n");
        }
    }
    out.trim_matches(['\r', '\n']).to_string() + "\r\n"
}

/// As in a header: `Tue, 22 Dec 2026 17:04:05 +0700`.
fn date(time: u32, offset: i32) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let local = i64::from(time) + i64::from(offset);
    let (day, second) = (local.div_euclid(86_400), local.rem_euclid(86_400));
    // Days since 1 March 0000, so that the day that some years have more is the last one.
    let shifted = day + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let (date, month) = (of_year - (153 * month + 2) / 5 + 1, (month + 2) % 12);
    let year = year + era * 400 + i64::from(month < 2);
    let away = offset.abs() / 60;
    format!(
        "{}, {date} {} {year} {:02}:{:02}:{:02} {}{:02}{:02}",
        DAYS[day.rem_euclid(7) as usize], MONTHS[month as usize], second / 3600, second / 60 % 60, second % 60, if offset < 0 { '-' } else { '+' }, away / 60, away % 60,
    )
}

impl Letter {
    /// The people it goes to, each once.
    pub fn reaches(&self) -> usize {
        let mut all: Vec<String> = [&self.to, &self.cc, &self.bcc].iter().flat_map(|line| addresses(line)).map(|(_, address)| address).collect();
        all.sort();
        all.dedup();
        all.len()
    }

    /// `marker` is the Message-ID without the brackets, and is not used for any other mail.
    pub fn raw(&self, marker: &str, now: u32) -> Vec<u8> {
        let mut out = String::new();
        let mut head = |name: &str, value: &str| {
            if !value.is_empty() {
                let _ = write!(out, "{name}: {value}\r\n");
            }
        };
        head("From", &people(&self.from));
        head("To", &people(&self.to));
        head("Cc", &people(&self.cc));
        head("Bcc", &people(&self.bcc));
        head("Subject", &word(&self.subject));
        head("Date", &date(now, when::offset(now)));
        head("Message-ID", &format!("<{marker}>"));
        if let Some(origin) = self.origin.as_ref().filter(|origin| !origin.id.is_empty()) {
            let id = one_line(&origin.id);
            head("In-Reply-To", &id);
            // Long conversations keep the first and the last ones, as the standard advises.
            let known = one_line(&origin.references);
            let mut ids: Vec<&str> = known.split_whitespace().filter(|one| *one != id).collect();
            if ids.len() > 20 {
                ids.drain(1..ids.len() - 19);
            }
            ids.push(&id);
            head("References", &ids.join("\r\n "));
        }
        out.push_str("MIME-Version: 1.0\r\n");
        // No line of base64 starts like this, so a boundary cannot stand in a part.
        let mark = |kind: &str| format!("={kind}=_{}", marker.split('@').next().unwrap_or_default());
        let (all, near, text) = (mark("all"), mark("near"), mark("text"));
        let (inside, beside): (Vec<_>, Vec<_>) = self.files.iter().partition(|file| !file.id.is_empty());
        let mut ends = vec![];
        for (kind, mark, wanted) in [("mixed", &all, !beside.is_empty()), ("related", &near, !inside.is_empty()), ("alternative", &text, true)] {
            if wanted {
                let _ = write!(out, "Content-Type: multipart/{kind}; boundary=\"{mark}\"\r\n\r\n--{mark}\r\n");
                ends.push(mark);
            }
        }
        let _ = write!(out, "Content-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}--{text}\r\n", base64(plain(&self.html).as_bytes()));
        let _ = write!(out, "Content-Type: text/html; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}--{text}", base64(self.html.as_bytes()));
        if let Some(calendar) = &self.calendar {
            let _ = write!(out, "\r\nContent-Type: text/calendar; charset=UTF-8; method=REPLY\r\nContent-Transfer-Encoding: base64\r\n\r\n{}--{text}", base64(calendar.as_bytes()));
        }
        out.push_str("--\r\n");
        for (files, mark) in [(&inside, &near), (&beside, &all)] {
            for file in files {
                let kind = if file.kind.contains('/') { one_line(&file.kind) } else { "application/octet-stream".into() };
                let how = if file.id.is_empty() { "attachment" } else { "inline" };
                let name: String = file.name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect();
                let _ = write!(out, "--{mark}\r\nContent-Type: {kind}\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: {how};\r\n filename*=UTF-8''{name}\r\n");
                if !file.id.is_empty() {
                    let _ = write!(out, "Content-ID: <{}>\r\n", one_line(&file.id));
                }
                let _ = write!(out, "\r\n{}", base64(&file.bytes));
            }
            if !files.is_empty() {
                let _ = write!(out, "--{mark}--\r\n");
            }
        }
        out.into_bytes()
    }
}

/// The HTML with its pictures beside it: one that it holds in its own address, as signatures do, becomes a file with a name from `name`.
pub fn unpacked(html: &str, name: impl Fn() -> String) -> (String, Vec<File>) {
    let (mut out, mut files, mut rest) = (String::with_capacity(html.len()), vec![], html);
    while let Some(at) = rest.find("\"data:image/") {
        let start = at + 1;
        let Some(end) = rest[start..].find('"').map(|end| start + end) else { break };
        out.push_str(&rest[..start]);
        match crate::page::inside(&rest[start..end]) {
            Some(bytes) => {
                let kind = rest[start + 5..end].split(';').next().unwrap_or_default();
                let id = name();
                out.push_str(&format!("cid:{id}"));
                files.push(File { name: format!("picture.{}", kind[6..].split('+').next().unwrap_or_default()), kind: kind.into(), id, bytes });
            }
            None => out.push_str(&rest[start..end]),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    (out, files)
}

/// A picture as an address that holds it.
pub fn packed(kind: &str, bytes: &[u8]) -> String {
    format!("data:{kind};base64,{}", STANDARD.encode(bytes))
}

/// `%20` and its like as what they stand for.
fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut at) = (vec![], 0);
    while at < bytes.len() {
        let code = (bytes[at] == b'%').then(|| text.get(at + 1..at + 3).and_then(|hex| u8::from_str_radix(hex, 16).ok())).flatten();
        out.push(code.unwrap_or(bytes[at]));
        at += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The mail that a `mailto:` link asks for, and its text as it was given. A link can come from anybody, so what belongs on one line stays there.
pub fn mailto(link: &str) -> (Letter, String) {
    let link = link.get(7..).unwrap_or_default();
    let (to, rest) = link.split_once('?').unwrap_or((link, ""));
    let field = |name: &str| rest.split('&').find_map(|pair| pair.split_once('=').filter(|(own, _)| own.eq_ignore_ascii_case(name))).map(|(_, value)| decoded(value)).unwrap_or_default();
    let line = |text: String| text.split(char::is_control).collect::<Vec<_>>().join(" ").trim().to_string();
    let text = field("body");
    let html = if text.is_empty() { String::new() } else { crate::message::to_html(&text) };
    (Letter { to: line(decoded(to)), cc: line(field("cc")), bcc: line(field("bcc")), subject: line(field("subject")), html, ..Letter::default() }, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_keeps_a_name_that_macos_takes() {
        assert_eq!(file_name("../../a/b:c.pdf"), "-..-a-b-c.pdf");
        assert_eq!(file_name("invoice\u{202e}fdp.app"), "invoicefdp.app");
        assert_eq!([file_name(""), file_name(" .. "), file_name(".hidden")], ["File", "File", "hidden"]);
        let long = file_name(&format!("{}.pdf", "\u{8acb}".repeat(200)));
        assert!(long.len() <= 240 && long.ends_with("\u{8acb}.pdf"), "{}", long.len());
        assert_eq!(file_name(&format!("a.{}", "b".repeat(300))).len(), 240);
    }

    #[test]
    fn pictures_in_a_signature_go_beside_the_text() {
        let picture = packed("image/png", b"bytes");
        let html = format!("<p>a</p><img src=\"{picture}\"><img src=\"cid:x\"><img src=\"data:image/png;base64,***\">");
        let (out, files) = unpacked(&html, || "n@mailwoot".into());
        assert_eq!(out, "<p>a</p><img src=\"cid:n@mailwoot\"><img src=\"cid:x\"><img src=\"data:image/png;base64,***\">");
        assert_eq!((files.len(), &*files[0].name, &*files[0].kind, &*files[0].id, &files[0].bytes[..]), (1, "picture.png", "image/png", "n@mailwoot", &b"bytes"[..]));
    }

    #[test]
    fn a_link_that_wants_a_mail_fills_it_in() {
        let (letter, text) = mailto("mailto:a@b.example,c%40d.example?subject=Good%20day%0D%0ABcc:%20x@y.example&CC=e@f.example&body=One%0ATwo%20%26");
        assert_eq!((&*letter.to, &*letter.cc, &*letter.bcc, &*letter.subject), ("a@b.example,c@d.example", "e@f.example", "", "Good day  Bcc: x@y.example"));
        assert_eq!(text, "One\nTwo &");
        assert!(letter.html.contains("Two &amp;"));
        assert_eq!(mailto("mail").0.to, "");
    }

    #[test]
    fn answers_go_to_the_right_people() {
        let mail = Origin { from: "Ratna <r@mail.example>".into(), to: "Mine <me@mail.example>, \"Budi, S.\" <b@mail.example>".into(), cc: "c@mail.example, R@mail.example".into(), ..Origin::default() };
        let mine = ["me@mail.example"];
        assert_eq!(mail.answer(&mine, false), ("Ratna <r@mail.example>".into(), String::new()));
        assert_eq!(mail.answer(&mine, true), ("Ratna <r@mail.example>".into(), "\"Budi, S.\" <b@mail.example>, c@mail.example".into()));
        let own = Origin { from: "me@mail.example".into(), ..mail.clone() };
        assert_eq!(own.answer(&["ME@mail.example"], false).0, "Mine <me@mail.example>, \"Budi, S.\" <b@mail.example>");
        let list = Origin { reply_to: "group@mail.example".into(), ..mail };
        assert_eq!(list.answer(&mine, false), ("group@mail.example".into(), String::new()));
        assert!(list.answer(&mine, true).1.ends_with("r@mail.example"));
        assert_eq!((bare(" Re: FW: Plan: B "), bare("Report: a"), bare("Re:")), ("Plan: B", "Report: a", ""));
        assert_eq!((prefixed("re: a", "Re:"), prefixed("a", "Fwd:")), ("re: a".into(), "Fwd: a".into()));
    }

    #[test]
    fn knows_addresses_links_and_files() {
        for (text, good) in [("a@b.example", true), ("Ana <a@b.example>", true), ("Ana", false), ("a@b", false), ("a@b.example, c@d.example", false), ("a b@c.example", false), ("a@.example", false), ("a@@b.example", false)] {
            assert_eq!(is_address(text), good, "{text}");
        }
        for (typed, want) in [("a.example/x", "https://a.example/x"), (" HTTPS://a.example", "HTTPS://a.example"), ("a@b.example", "mailto:a@b.example"), ("JavaScript:alert(1)", ""), ("", "")] {
            assert_eq!(address_of(typed), want, "{typed}");
        }
        assert_eq!((size(12), size(2_400), size(3_250_000)), ("12 bytes".into(), "2 KB".into(), "3.2 MB".into()));
        assert_eq!((size(0), size(1), size(999_499), size(999_500), size(999_950_000)), ("0 bytes".into(), "1 byte".into(), "999 KB".into(), "1.0 MB".into(), "1.0 GB".into()));
        assert_eq!((kind_of("A.PDF"), kind_of("a"), kind_of("a.jpeg")), ("application/pdf", "application/octet-stream", "image/jpeg"));
    }

    #[test]
    fn a_letter_is_what_the_person_wrote() {
        let origin = Origin { id: "<1@x>".into(), references: "<0@x>\r\n <1@x>".into(), ..Origin::default() };
        let letter = Letter {
            from: "Tés <a@mail.example>".into(), to: "Budi <b@mail.example>\r\nBcc: evil@mail.example, c@mail.example".into(), subject: "Price €5\r\nX: y".into(),
            html: "<p>One</p><div>Two<br>Three &amp; four</div>".into(), origin: Some(origin),
            files: vec![
                File { name: "picture.png".into(), kind: "image/png".into(), id: "g1".into(), bytes: vec![1] },
                File { name: "daftar price.pdf".into(), kind: "application/pdf".into(), id: String::new(), bytes: vec![0; 200] },
            ],
            ..Letter::default()
        };
        let raw = String::from_utf8(letter.raw("m1@mail.example", 1_797_933_047)).unwrap();
        let (head, body) = raw.split_once("\r\n\r\n").unwrap();
        let names: Vec<&str> = head.lines().filter(|line| !line.starts_with(' ')).map(|line| line.split(':').next().unwrap()).collect();
        assert_eq!(names, ["From", "To", "Subject", "Date", "Message-ID", "In-Reply-To", "References", "MIME-Version", "Content-Type"], "{head}");
        assert!(head.contains("References: <0@x>\r\n <1@x>\r\n") && head.contains("multipart/mixed"), "{head}");
        assert!(raw.lines().all(|line| line.len() < 100 && line.is_ascii()));
        assert!(body.contains("filename*=UTF-8''daftar%20price.pdf") && body.contains("Content-ID: <g1>") && body.trim_end().ends_with("--"));
        assert_eq!(plain(&letter.html), "One\r\nTwo\r\nThree & four\r\n");
        assert_eq!(date(1_797_933_047, 25_200), "Tue, 22 Dec 2026 16:50:47 +0700");
        assert_eq!(date(1_709_164_800, -19_800), "Wed, 28 Feb 2024 18:30:00 -0530");
        assert_eq!(word(&"é".repeat(60)).split("\r\n ").count(), 3);
    }
}
