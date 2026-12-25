//! A mail as it goes over the net, taken apart. Other services than Gmail give it in this form only. `gmail` writes it the way the Gmail
//! API does, so the rest of the engine knows one form.
use std::borrow::Cow;

use base64::Engine;
use base64::prelude::{BASE64_STANDARD_NO_PAD, BASE64_URL_SAFE_NO_PAD};
use encoding_rs::{Encoding, WINDOWS_1252};
use serde_json::{Value, json};

use crate::message::words;

/// Parts inside parts go only so deep, and a mail has only so many of them. Beyond that somebody wants to do harm.
const DEEP: usize = 20;
const MANY: usize = 500;
/// A larger file stays at the service until somebody wants it.
pub const SMALL: usize = 8 << 10;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    /// Such as `text/html`, in small letters.
    pub kind: String,
    /// Folded lines are one again, and nothing else is changed.
    pub headers: Vec<(String, String)>,
    /// The number of this part as IMAP counts: `1`, `2.1` and so on.
    pub at: String,
    /// What it holds, or nothing when that is still at the service.
    pub body: Option<Vec<u8>>,
    pub size: usize,
    pub parts: Vec<Self>,
}

impl Part {
    pub fn header(&self, name: &str) -> &str {
        header(&self.headers, name)
    }

    /// The name that the sender gave the file.
    pub fn name(&self) -> String {
        let named = param(self.header("Content-Disposition"), "filename").or_else(|| param(self.header("Content-Type"), "name")).unwrap_or_default();
        if named.is_empty() && self.kind == "message/rfc822" { "message.eml".into() } else { named }
    }

    fn is_beside(&self) -> bool {
        self.header("Content-Disposition").trim_start().to_ascii_lowercase().starts_with("attachment")
    }

    /// Text that belongs to the mail itself, or a calendar, which is read at once.
    pub fn is_text(&self) -> bool {
        matches!(&*self.kind, "text/html" | "text/plain") && self.name().is_empty() && !self.is_beside() || self.kind == "text/calendar" && self.size <= 200_000
    }

    /// The part with this number.
    pub fn find(&self, at: &str) -> Option<&Self> {
        if self.at == at && self.parts.is_empty() { Some(self) } else { self.parts.iter().find_map(|part| part.find(at)) }
    }

    pub fn each(&mut self, work: &mut dyn FnMut(&mut Self)) {
        work(self);
        self.parts.iter_mut().for_each(|part| part.each(work));
    }

    /// As `payload` of the Gmail API has it. `mark` goes before the numbers of the files that stay where they are.
    pub fn gmail(&self, mark: &str) -> Value {
        let headers: Vec<Value> = self.headers.iter().map(|(name, value)| json!({ "name": name, "value": value })).collect();
        let mut body = json!({ "size": self.size });
        match &self.body {
            Some(bytes) if self.is_text() || self.size <= SMALL => body["data"] = BASE64_URL_SAFE_NO_PAD.encode(bytes).into(),
            _ if self.parts.is_empty() => body["attachmentId"] = format!("{mark}{}", self.at).into(),
            _ => {}
        }
        let parts: Vec<Value> = self.parts.iter().map(|part| part.gmail(mark)).collect();
        json!({ "mimeType": self.kind, "filename": self.name(), "headers": headers, "body": body, "parts": parts })
    }
}

pub fn header<'a>(headers: &'a [(String, String)], name: &str) -> &'a str {
    headers.iter().find(|(own, _)| own.eq_ignore_ascii_case(name)).map_or("", |(_, value)| value)
}

/// Letters that the mail does not name are UTF-8, or those of old Windows.
fn letters(bytes: &[u8]) -> Cow<'_, str> {
    std::str::from_utf8(bytes).map_or_else(|_| WINDOWS_1252.decode(bytes).0, Cow::Borrowed)
}

/// The headers, and where the text after them begins.
pub fn headers(raw: &[u8]) -> (Vec<(String, String)>, usize) {
    let (mut all, mut at): (Vec<(String, Vec<u8>)>, usize) = (vec![], 0);
    while at < raw.len() {
        let end = memchr::memchr(b'\n', &raw[at..]).map_or(raw.len(), |n| at + n + 1);
        let line = raw[at..end].trim_ascii_end();
        if line.is_empty() {
            at = end;
            break;
        }
        if raw[at] == b' ' || raw[at] == b'\t' {
            if let Some((_, value)) = all.last_mut() {
                value.push(b' ');
                value.extend(line.trim_ascii_start());
            }
        } else if let Some(n) = line.iter().position(|b| *b == b':').filter(|n| *n > 0 && !line[..*n].contains(&b' ')) {
            all.push((letters(&line[..n]).into_owned(), line[n + 1..].trim_ascii_start().to_vec()));
        } else if !line.starts_with(b"From ") && !line.starts_with(b">From ") {
            // No header, so the text has begun without an empty line.
            break;
        }
        at = end;
    }
    (all.into_iter().map(|(name, value)| (name, letters(&value).into_owned())).collect(), at)
}

/// What a header says after its first word under this name, such as the `boundary` of a kind. Long names come in pieces, and some in other
/// letters.
pub fn param(value: &str, name: &str) -> Option<String> {
    let mut pieces: Vec<(u32, bool, String)> = vec![];
    let mut rest = value.split_once(';')?.1;
    loop {
        rest = rest.trim_start_matches([' ', '\t', ';']);
        let Some((key, after)) = rest.split_once('=') else { break };
        let after = after.trim_start();
        let (text, left) = if let Some(quoted) = after.strip_prefix('"') {
            let (mut text, mut end, mut escaped) = (String::new(), quoted.len(), false);
            for (n, letter) in quoted.char_indices() {
                match letter {
                    '\\' if !escaped => {
                        escaped = true;
                        continue;
                    }
                    '"' if !escaped => {
                        end = n + 1;
                        break;
                    }
                    letter => text.push(letter),
                }
                escaped = false;
            }
            (text, &quoted[end..])
        } else {
            let end = after.find(';').unwrap_or(after.len());
            (after[..end].trim_end().into(), &after[end..])
        };
        rest = left;
        let key = key.trim().to_ascii_lowercase();
        let Some(more) = key.strip_prefix(name) else { continue };
        let coded = more.ends_with('*');
        match more.trim_end_matches('*').strip_prefix('*') {
            Some(n) if let Ok(n) = n.parse() => pieces.push((n, coded, text)),
            None if more.trim_end_matches('*').is_empty() => pieces.push((0, coded, text)),
            _ => {}
        }
    }
    // Where a mail has the name twice, the coded one is the right one.
    if pieces.iter().filter(|piece| piece.0 == 0).count() > 1 {
        pieces.retain(|piece| piece.1 || piece.0 > 0);
    }
    pieces.sort_by_key(|piece| piece.0);
    let first = pieces.first()?;
    if !first.1 {
        return Some(words(&pieces.iter().map(|piece| &*piece.2).collect::<String>()));
    }
    let mut charset = "utf-8".to_string();
    let mut bytes = vec![];
    for (n, coded, text) in &pieces {
        let mut text = &**text;
        if *n == 0 && let Some((named, rest)) = text.split_once('\'') {
            (charset, text) = (named.into(), rest.split_once('\'').map_or(rest, |(_, rest)| rest));
        }
        if *coded { bytes.extend(percent(text)) } else { bytes.extend(text.as_bytes()) }
    }
    Some(Encoding::for_label(charset.as_bytes()).unwrap_or(encoding_rs::UTF_8).decode(&bytes).0.into_owned())
}

fn percent(text: &str) -> Vec<u8> {
    let (bytes, mut out, mut at) = (text.as_bytes(), vec![], 0);
    while at < bytes.len() {
        let code = (bytes[at] == b'%').then(|| bytes.get(at + 1..at + 3)).flatten().and_then(|two| u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok());
        out.push(code.unwrap_or(bytes[at]));
        at += if code.is_some() { 3 } else { 1 };
    }
    out
}

/// Undoes how the bytes were packed for the way.
pub fn unpack(bytes: &[u8], how: &str) -> Vec<u8> {
    match &*how.trim().to_ascii_lowercase() {
        "base64" => {
            let mut plain: Vec<u8> = Vec::with_capacity(bytes.len());
            // What follows a padding in the middle is one more piece, because some programs join packed files.
            let mut out = vec![];
            let mut give = |plain: &mut Vec<u8>| {
                // A single letter left over holds no whole byte.
                if plain.len() % 4 == 1 {
                    plain.pop();
                }
                out.extend(LAX.decode(&*plain).unwrap_or_default());
                plain.clear();
            };
            for byte in bytes {
                match byte {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'+' | b'/' => plain.push(*byte),
                    b'=' => give(&mut plain),
                    _ => {}
                }
            }
            give(&mut plain);
            out
        }
        "quoted-printable" => {
            let mut out = Vec::with_capacity(bytes.len());
            for line in bytes.split_inclusive(|b| *b == b'\n') {
                let ended = line.ends_with(b"\n");
                let text = line.trim_ascii_end();
                let (text, soft) = text.strip_suffix(b"=").map_or((text, false), |text| (text, true));
                let mut at = 0;
                while at < text.len() {
                    let code = (text[at] == b'=').then(|| text.get(at + 1..at + 3)).flatten().and_then(|two| u8::from_str_radix(std::str::from_utf8(two).ok()?, 16).ok());
                    out.push(code.unwrap_or(text[at]));
                    at += if code.is_some() { 3 } else { 1 };
                }
                if ended && !soft {
                    out.extend(b"\r\n");
                }
            }
            out
        }
        _ => bytes.to_vec(),
    }
}

const LAX: base64::engine::GeneralPurpose = base64::engine::GeneralPurpose::new(
    &base64::alphabet::STANDARD, base64::engine::GeneralPurposeConfig::new().with_decode_allow_trailing_bits(true).with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent),
);

/// Takes a whole mail apart.
pub fn read(raw: &[u8]) -> Part {
    let mut left = MANY;
    part(raw, "", 0, "text/plain", &mut left)
}

fn part(raw: &[u8], at: &str, deep: usize, usual: &str, left: &mut usize) -> Part {
    let (headers, start) = headers(raw);
    let body = &raw[start..];
    let full = header(&headers, "Content-Type");
    let mut kind = full.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    if !kind.contains('/') {
        kind = usual.into();
    }
    let mark = param(full, "boundary").filter(|mark| kind.starts_with("multipart/") && !mark.is_empty() && deep < DEEP);
    if let Some(mark) = mark {
        let usual = if kind == "multipart/digest" { "message/rfc822" } else { "text/plain" };
        let mut parts = vec![];
        for (n, piece) in pieces(body, mark.as_bytes()).into_iter().enumerate() {
            if *left == 0 {
                break;
            }
            *left -= 1;
            let at = if at.is_empty() { format!("{}", n + 1) } else { format!("{at}.{}", n + 1) };
            parts.push(part(piece, &at, deep + 1, usual, left));
        }
        if !parts.is_empty() {
            return Part { kind, headers, at: at.into(), body: None, size: 0, parts };
        }
        // It says that it has parts, and there are none. So it is shown as the text that it is.
        kind = "text/plain".into();
    }
    let bytes = unpack(body, header(&headers, "Content-Transfer-Encoding"));
    Part { size: bytes.len(), kind, headers, at: if at.is_empty() { "1".into() } else { at.into() }, body: Some(bytes), parts: vec![] }
}

/// What stands between the lines with the mark. The line break before a mark belongs to the mark.
fn pieces<'a>(body: &'a [u8], mark: &[u8]) -> Vec<&'a [u8]> {
    let (mut all, mut open, mut at) = (vec![], None, 0);
    while at < body.len() {
        let end = memchr::memchr(b'\n', &body[at..]).map_or(body.len(), |n| at + n + 1);
        if let Some(rest) = body[at..end].strip_prefix(b"--").and_then(|line| line.strip_prefix(mark))
            && (rest.trim_ascii().is_empty() || rest.starts_with(b"--"))
        {
            if let Some(start) = open {
                let piece: &[u8] = &body[start..at.max(start)];
                let piece = piece.strip_suffix(b"\n").unwrap_or(piece);
                all.push(piece.strip_suffix(b"\r").unwrap_or(piece));
            }
            open = Some(end);
            if rest.starts_with(b"--") {
                return all;
            }
        }
        at = end;
    }
    // Cut off on the way: what came is shown.
    all.extend(open.filter(|start| *start < body.len()).map(|start| &body[start..]));
    all
}

/// The same mail without the parts of these numbers. Everything else stays as it is.
pub fn without(raw: &[u8], away: &dyn Fn(&str) -> bool) -> Vec<u8> {
    fn cut(raw: &[u8], at: &str, away: &dyn Fn(&str) -> bool) -> Vec<u8> {
        let (headers, start) = headers(raw);
        let full = header(&headers, "Content-Type");
        let Some(mark) = param(full, "boundary").filter(|mark| full.trim_start().to_ascii_lowercase().starts_with("multipart/") && !mark.is_empty()) else { return raw.to_vec() };
        let mut out = raw[..start].to_vec();
        for (n, piece) in pieces(&raw[start..], mark.as_bytes()).into_iter().enumerate() {
            let at = if at.is_empty() { format!("{}", n + 1) } else { format!("{at}.{}", n + 1) };
            if !away(&at) {
                out.extend([format!("--{mark}\r\n").as_bytes(), &cut(piece, &at, away), b"\r\n"].concat());
            }
        }
        out.extend(format!("--{mark}--\r\n").into_bytes());
        out
    }
    cut(raw, "", away)
}

/// Packs bytes for a line of SMTP or IMAP.
pub fn pack(bytes: &[u8]) -> String {
    let mut text = BASE64_STANDARD_NO_PAD.encode(bytes);
    while !text.len().is_multiple_of(4) {
        text.push('=');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::Message;

    const MAIL: &str = "Received: by a\r\nSubject: =?utf-8?B?SGFsbG8=?=\r\n =?utf-8?Q?_du?=\r\nFrom: A <a@x.example>\r\nMessage-ID: <1@x>\r\nMIME-Version: 1.0\r\n\
        Content-Type: multipart/mixed; boundary=\"a b\"\r\n\r\nnot shown\r\n--a b\r\nContent-Type: multipart/alternative;\r\n\tboundary=in\r\n\r\n\
        --in\r\nContent-Type: text/plain; charset=iso-8859-1\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nGr=FC=DFe =\r\nan alle\r\n--in\r\n\
        Content-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\nPGI+R3LDvMOf\r\nZTwvYj4=\r\n--in--\r\n--a b\r\n\
        Content-Type: application/pdf; name=\"x.pdf\"\r\nContent-Disposition: attachment;\r\n filename*0*=utf-8''R%C3%A9;\r\n filename*1=\"sum\\\"e.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC\r\n\
        --a b\r\nContent-Type: message/rfc822\r\n\r\nSubject: inner\r\n\r\ninside\r\n--a b--\r\nafter\r\n";

    #[test]
    fn takes_a_mail_apart() {
        let mail = read(MAIL.as_bytes());
        assert_eq!((&*mail.kind, mail.parts.len(), mail.parts[0].parts.len()), ("multipart/mixed", 3, 2));
        assert_eq!(mail.parts[0].parts[0].body.as_deref(), Some(&b"Gr\xfc\xdfe an alle"[..]));
        assert_eq!((&*mail.parts[0].parts[1].at, mail.find("1.2").unwrap().body.as_deref()), ("1.2", Some("<b>Grüße</b>".as_bytes())));
        assert_eq!((mail.parts[1].name(), mail.parts[1].body.as_deref()), ("Résum\"e.pdf".into(), Some(&[0u8, 1, 2][..])));
        assert_eq!((mail.parts[2].name(), &*mail.parts[2].at), ("message.eml".into(), "3"));

        let whole = serde_json::json!({ "id": "a", "threadId": "b", "labelIds": ["INBOX"], "internalDate": "1000", "payload": mail.gmail("w") }).to_string();
        let mail: Message = serde_json::from_str(&whole).unwrap();
        let new = mail.read(1, 0, vec![]).unwrap();
        assert_eq!((&*new.head.subject, &*new.head.from, &*new.head.files, new.body.as_deref()), ("Hallo du", "A <a@x.example>", "Résum\"e.pdf\nmessage.eml", Some("<b>Grüße</b>")));
    }

    #[test]
    fn a_large_file_stays_there() {
        let mail = format!("Content-Type: multipart/mixed; boundary=m\n\n--m\n\nhi\n--m\nContent-Type: image/png\nContent-Disposition: attachment; filename=a.png\n\n{}\n--m--", "x".repeat(SMALL + 1));
        let gmail = read(mail.as_bytes()).gmail("w");
        assert_eq!((&gmail["parts"][1]["body"]["attachmentId"], &gmail["parts"][1]["body"]["data"]), (&json!("w2"), &Value::Null));
        assert_eq!(gmail["parts"][0]["body"]["data"], json!("aGk"));
    }

    #[test]
    fn broken_mail_is_still_shown() {
        assert_eq!(read(b"").body.as_deref(), Some(&b""[..]));
        assert_eq!(read(b"no header at all\r\nsecond").body.as_deref(), Some(&b"no header at all\r\nsecond"[..]));
        assert_eq!(read(b"Content-Type: multipart/mixed; boundary=z\r\n\r\nonly text").body.as_deref(), Some(&b"only text"[..]));
        let cut = read(b"Content-Type: multipart/mixed; boundary=z\r\n\r\n--z\r\n\r\nhalf");
        assert_eq!(cut.parts[0].body.as_deref(), Some(&b"half"[..]));
        assert_eq!(unpack(b"QUJ\r\nD!RA", "base64"), b"ABCD");
        assert_eq!(unpack(b"QQ==QQ==", "Base64"), b"AA");
        assert_eq!(unpack(b"a=ZZ=4", "quoted-printable"), b"a=ZZ=4");
        // Parts in parts without an end.
        let deep = (0..100).fold(String::new(), |all, n| format!("{all}Content-Type: multipart/mixed; boundary=b{n}\r\n\r\n--b{n}\r\n"));
        read(deep.as_bytes());
        let mut random = 7u64;
        for _ in 0..2_000 {
            let mut mail = MAIL.as_bytes().to_vec();
            for _ in 0..8 {
                random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                let at = (random >> 33) as usize % mail.len();
                mail[at] = (random >> 20) as u8;
            }
            mail.truncate((random >> 40) as usize % mail.len());
            read(&mail).gmail("w");
        }
    }
}
