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

/// Nothing that a person types may start another header.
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
        let _ = write!(out, "Content-Type: text/html; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}--{text}--\r\n", base64(self.html.as_bytes()));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_go_to_the_right_people() {
        let mail = Origin { from: "Ratna <r@contoh.example>".into(), to: "Saya <aku@contoh.example>, \"Budi, S.\" <b@contoh.example>".into(), cc: "c@contoh.example, R@contoh.example".into(), ..Origin::default() };
        let mine = ["aku@contoh.example"];
        assert_eq!(mail.answer(&mine, false), ("Ratna <r@contoh.example>".into(), String::new()));
        assert_eq!(mail.answer(&mine, true), ("Ratna <r@contoh.example>".into(), "\"Budi, S.\" <b@contoh.example>, c@contoh.example".into()));
        let own = Origin { from: "aku@contoh.example".into(), ..mail.clone() };
        assert_eq!(own.answer(&["AKU@contoh.example"], false).0, "Saya <aku@contoh.example>, \"Budi, S.\" <b@contoh.example>");
        let list = Origin { reply_to: "grup@contoh.example".into(), ..mail };
        assert_eq!(list.answer(&mine, false), ("grup@contoh.example".into(), String::new()));
        assert!(list.answer(&mine, true).1.ends_with("r@contoh.example"));
        assert_eq!((prefixed("re: a", "Re:"), prefixed("a", "Fwd:")), ("re: a".into(), "Fwd: a".into()));
    }

    #[test]
    fn a_letter_is_what_the_person_wrote() {
        let origin = Origin { id: "<1@x>".into(), references: "<0@x>\r\n <1@x>".into(), ..Origin::default() };
        let letter = Letter {
            from: "Tés <a@contoh.example>".into(), to: "Budi <b@contoh.example>\r\nBcc: jahat@contoh.example, c@contoh.example".into(), subject: "Harga €5\r\nX: y".into(),
            html: "<p>Satu</p><div>Dua<br>Tiga &amp; empat</div>".into(), origin: Some(origin),
            files: vec![
                File { name: "gambar.png".into(), kind: "image/png".into(), id: "g1".into(), bytes: vec![1] },
                File { name: "daftar harga.pdf".into(), kind: "application/pdf".into(), id: String::new(), bytes: vec![0; 200] },
            ],
            ..Letter::default()
        };
        let raw = String::from_utf8(letter.raw("m1@contoh.example", 1_797_933_047)).unwrap();
        let (head, body) = raw.split_once("\r\n\r\n").unwrap();
        let names: Vec<&str> = head.lines().filter(|line| !line.starts_with(' ')).map(|line| line.split(':').next().unwrap()).collect();
        assert_eq!(names, ["From", "To", "Subject", "Date", "Message-ID", "In-Reply-To", "References", "MIME-Version", "Content-Type"], "{head}");
        assert!(head.contains("References: <0@x>\r\n <1@x>\r\n") && head.contains("multipart/mixed"), "{head}");
        assert!(raw.lines().all(|line| line.len() < 100 && line.is_ascii()));
        assert!(body.contains("filename*=UTF-8''daftar%20harga.pdf") && body.contains("Content-ID: <g1>") && body.trim_end().ends_with("--"));
        assert_eq!(plain(&letter.html), "Satu\r\nDua\r\nTiga & empat\r\n");
        assert_eq!(date(1_797_933_047, 25_200), "Tue, 22 Dec 2026 16:50:47 +0700");
        assert_eq!(date(1_709_164_800, -19_800), "Wed, 28 Feb 2024 18:30:00 -0530");
        assert_eq!(word(&"é".repeat(60)).split("\r\n ").count(), 3);
    }
}
