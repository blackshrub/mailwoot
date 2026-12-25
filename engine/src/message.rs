//! A mail as the Gmail API gives it, turned into what the store keeps.
use std::borrow::Cow;
use std::sync::LazyLock;

use base64::Engine;
use base64::engine::{DecodePaddingMode, GeneralPurposeConfig, Simd};
use encoding_rs::{Encoding, UTF_8, WINDOWS_1252};
use serde::Deserialize;

use crate::index::{FILES, Mail};
use crate::people::addresses;
use crate::invite;
use crate::store::{Head, New};
use crate::compose::{Letter, Origin};
use crate::text::from_html;

/// Gmail leaves the padding out, others put it in.
const PADDING: GeneralPurposeConfig = GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent);
static BASE64URL: LazyLock<Simd> = LazyLock::new(|| Simd::url_safe(PADDING));
static BASE64: LazyLock<Simd> = LazyLock::new(|| Simd::standard(PADDING));

/// How a mail begins, for its row in the list.
pub(crate) fn beginning(html: &str) -> String {
    from_html(html).split_whitespace().take(80).collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Message<'a> {
    pub id: String,
    pub thread_id: String,
    pub label_ids: Vec<String>,
    pub history_id: String,
    pub internal_date: String,
    snippet: String,
    #[serde(borrow)]
    payload: Part<'a>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Part<'a> {
    mime_type: String,
    filename: String,
    #[serde(borrow)]
    headers: Vec<Header<'a>>,
    body: Body<'a>,
    parts: Vec<Part<'a>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Header<'a> {
    #[serde(borrow)]
    name: Cow<'a, str>,
    #[serde(borrow)]
    value: Cow<'a, str>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Body<'a> {
    /// Stays where it is in Gmail's answer, because it is by far the largest part of it.
    #[serde(borrow)]
    data: Cow<'a, str>,
    attachment_id: String,
    size: u32,
}

/// A picture that came with a mail: its bytes, or the name under which Gmail keeps them.
pub enum Picture {
    Here(Vec<u8>),
    There(String),
}

/// The bytes in Gmail's answer about an attachment.
pub fn attached(answer: &[u8]) -> Option<Vec<u8>> {
    BASE64URL.decode(&*serde_json::from_slice::<Body>(answer).ok()?.data).ok()
}

/// Gmail writes the numbers of mails and conversations in base 16.
pub fn number(id: &str) -> Option<u64> {
    u64::from_str_radix(id, 16).ok()
}

/// What a mail begins with that is written further: its head, its marker and text, and its files.
pub type Begun = (Origin, (String, Letter), Vec<Attached>);

/// A mail that lies here as it would go over the net, in the form in which Gmail gives one. Its files are named by their places in it.
pub(crate) fn as_gmail(raw: &[u8], gmail: u64, thread: u64, date: i64) -> String {
    let payload = crate::mime::read(raw).gmail("");
    serde_json::json!({ "id": format!("{gmail:x}"), "threadId": format!("{thread:x}"), "internalDate": date.to_string(), "payload": payload }).to_string()
}

/// The same from a mail that lies here as it would go over the net, with the bytes of its files.
pub fn unpacked(raw: &[u8]) -> Option<Begun> {
    let whole = crate::mime::read(raw);
    let text = serde_json::json!({ "payload": whole.gmail("") }).to_string();
    let mail: Message = serde_json::from_str(&text).ok()?;
    let files = mail.files().into_iter().map(|mut file| {
        if let Some(bytes) = whole.find(&std::mem::take(&mut file.at)).and_then(|part| part.body.clone()) {
            file.here = bytes;
        }
        file
    }).collect();
    Some((mail.origin(), mail.letter(), files))
}

impl Part<'_> {
    fn header(&self, name: &str) -> &str {
        self.headers.iter().find(|h| h.name.eq_ignore_ascii_case(name)).map_or("", |h| &h.value)
    }

    fn all<'a>(&'a self, into: &mut Vec<&'a Self>) {
        into.push(self);
        self.parts.iter().for_each(|part| part.all(into));
    }

    fn is_file(&self) -> bool {
        !self.filename.is_empty() || self.header("Content-Disposition").trim_start().to_ascii_lowercase().starts_with("attachment")
    }

    fn text(&self) -> String {
        let bytes = BASE64URL.decode(&*self.body.data).unwrap_or_default();
        let kind = self.header("Content-Type");
        let named = kind.to_ascii_lowercase().find("charset=").map(|at| kind[at + 8..].trim_matches(['"', '\'', ' ']));
        decode(&bytes, named.and_then(|name| name.split([';', '"', ' ']).next()).unwrap_or_default())
    }
}

/// Reads UTF-8 where it is UTF-8, whatever the mail says, because much mail names the wrong letters.
fn decode(bytes: &[u8], named: &str) -> String {
    let named = Encoding::for_label(named.as_bytes()).unwrap_or(WINDOWS_1252);
    // Japanese mail can look like plain ASCII, so there the name counts.
    let escaped = !named.is_ascii_compatible() || bytes.contains(&0x1b);
    match std::str::from_utf8(bytes) {
        Ok(text) if !escaped => text.into(),
        _ => (if named == UTF_8 && !escaped { WINDOWS_1252 } else { named }).decode(bytes).0.into_owned(),
    }
}

/// `=?UTF-8?B?...?=` in a header. Text without such words stays as it is.
pub(crate) fn words(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    let mut after_word = false;
    while let Some(at) = rest.find("=?") {
        let before = &rest[..at];
        let mut parts = rest[at + 2..].splitn(4, '?');
        let word = (parts.next(), parts.next(), parts.next(), parts.next());
        let (Some(letters), Some(how), Some(text), Some(end)) = word else { break };
        let bytes = match how {
            "B" | "b" => BASE64.decode(text).ok(),
            "Q" | "q" => Some(quoted(text)),
            _ => None,
        };
        let (Some(bytes), Some(end)) = (bytes, end.strip_prefix('=')) else {
            out.push_str(&rest[..at + 2]);
            rest = &rest[at + 2..];
            after_word = false;
            continue;
        };
        // Space between two such words is not part of the text.
        if !after_word || !before.trim().is_empty() {
            out.push_str(before);
        }
        out.push_str(&decode(&bytes, letters.split('*').next().unwrap_or_default()));
        rest = end;
        after_word = true;
    }
    out.push_str(rest);
    // Signs that turn the order of the letters around make "invoice, reversed fdp.app" look like a PDF, and one sender like another.
    out.retain(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'));
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn quoted(text: &str) -> Vec<u8> {
    let mut out = vec![];
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        out.push(match byte {
            b'_' => b' ',
            b'=' => {
                let code = [bytes.next().unwrap_or(b'?'), bytes.next().unwrap_or(b'?')];
                std::str::from_utf8(&code).ok().and_then(|code| u8::from_str_radix(code, 16).ok()).unwrap_or(b'?')
            }
            other => other,
        });
    }
    out
}

/// Plain text as a web page shows it.
pub(crate) fn to_html(text: &str) -> String {
    let safe = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!("<div style=\"white-space:pre-wrap\">{safe}</div>")
}

/// The mail as it went over the net, from Gmail's answer to `format=raw`.
pub fn raw(answer: &[u8]) -> Option<Vec<u8>> {
    #[derive(Deserialize)]
    struct Raw<'a> {
        #[serde(borrow)]
        raw: Cow<'a, str>,
    }
    BASE64URL.decode(&*serde_json::from_slice::<Raw>(answer).ok()?.raw).ok()
}

/// A file that hangs on a mail or stands in its text.
#[derive(Clone, Debug, PartialEq)]
pub struct Attached {
    pub name: String,
    pub kind: String,
    pub size: u32,
    /// What the text calls it after `cid:`. Empty for a file that the person sees as an attachment.
    pub id: String,
    /// The name under which Gmail keeps it.
    pub at: String,
    /// The file itself, if it is small enough that Gmail sent it along.
    pub here: Vec<u8>,
}

impl Message<'_> {
    /// What an answer or a forwarded copy has to know about this mail.
    pub fn origin(&self) -> Origin {
        let line = |name: &str| words(self.payload.header(name));
        Origin {
            id: line("Message-ID"), references: line("References"), reply_to: line("Reply-To"), from: line("From"), to: line("To"), cc: line("Cc"), date: line("Date"), subject: line("Subject"),
        }
    }

    /// A mail that is still being written: its marker, and what was written so far, without its files.
    pub fn letter(&self) -> (String, Letter) {
        let line = |name: &str| words(self.payload.header(name));
        let answers = line("In-Reply-To");
        let origin = (!answers.is_empty()).then(|| Origin { id: answers, references: line("References"), ..Origin::default() });
        let letter = Letter { from: line("From"), to: line("To"), cc: line("Cc"), bcc: line("Bcc"), subject: line("Subject"), html: self.html(), files: vec![], origin, calendar: None };
        (line("Message-ID").trim_matches(['<', '>']).into(), letter)
    }

    /// The text of the mail. A plain one is made into HTML.
    pub fn html(&self) -> String {
        let mut parts = vec![];
        self.payload.all(&mut parts);
        let text = |kind: &str| parts.iter().find(|part| part.mime_type.eq_ignore_ascii_case(kind) && !part.is_file()).map(|part| part.text());
        text("text/html").or_else(|| text("text/plain").map(|text| to_html(&text))).unwrap_or_default()
    }

    pub fn files(&self) -> Vec<Attached> {
        let mut parts = vec![];
        self.payload.all(&mut parts);
        let files = parts.into_iter().filter(|part| !part.body.attachment_id.is_empty() || part.is_file());
        files.map(|part| {
            let beside = part.header("Content-Disposition").trim_start().to_ascii_lowercase().starts_with("attachment");
            let id = part.header("Content-ID").trim().trim_matches(['<', '>']);
            // Calendars often send an invitation without a name, and a copy that goes on needs one.
            let nameless = part.filename.is_empty() && part.mime_type.eq_ignore_ascii_case("text/calendar");
            Attached {
                name: if nameless { "invite.ics".into() } else { words(&part.filename) }, kind: part.mime_type.clone(), size: part.body.size,
                id: if beside { String::new() } else { id.into() }, at: part.body.attachment_id.clone(),
                here: if part.body.attachment_id.is_empty() { BASE64URL.decode(&*part.body.data).unwrap_or_default() } else { vec![] },
            }
        }).collect()
    }

    /// The kind and the content of the picture that the text calls `cid:` and this name.
    pub fn picture(&self, name: &str) -> Option<(String, Picture)> {
        let mut parts = vec![];
        self.payload.all(&mut parts);
        let part = parts.into_iter().find(|part| part.header("Content-ID").trim().trim_matches(['<', '>']) == name)?;
        let at = &part.body.attachment_id;
        let picture = if at.is_empty() { Picture::Here(BASE64URL.decode(&*part.body.data).ok()?) } else { Picture::There(at.clone()) };
        Some((part.mime_type.clone(), picture))
    }

    /// What the mail has for a calendar, or the name under which Gmail keeps that. Neither when it has none that says something.
    pub fn event(&self) -> (String, String) {
        let mut parts = vec![];
        self.payload.all(&mut parts);
        let Some(part) = ["text/calendar", "application/ics"].iter().find_map(|kind| parts.iter().find(|part| part.mime_type.eq_ignore_ascii_case(kind))) else { return Default::default() };
        // A whole calendar with the plans of a year is no invitation.
        if part.body.size > 200_000 {
            Default::default()
        } else if part.body.attachment_id.is_empty() {
            (Some(part.text()).filter(|text| invite::read(text).is_some()).unwrap_or_default(), String::new())
        } else {
            (String::new(), part.body.attachment_id.clone())
        }
    }

    /// `flags` and `labels` are what `label_ids` mean in this account.
    pub fn read(&self, account: u16, flags: u16, labels: Vec<u32>) -> Option<New> {
        let mut parts = vec![];
        self.payload.all(&mut parts);
        let body = self.html();
        // Pictures inside the text are not files to a person, and an invitation shows as one of its own.
        let (files, sizes): (Vec<String>, Vec<u32>) = parts.iter()
            .filter(|part| part.is_file() && !part.mime_type.eq_ignore_ascii_case("text/calendar"))
            .filter(|part| part.header("Content-ID").is_empty() || part.header("Content-Disposition").trim_start().to_ascii_lowercase().starts_with("attachment"))
            .map(|part| (words(&part.filename).replace('\n', " "), part.body.size))
            .filter(|(name, _)| !name.is_empty())
            .unzip();
        let line = |name: &str| words(self.payload.header(name));
        let answers = |line: &str| addresses(line).into_iter().map(|(_, address)| address).collect::<Vec<_>>();
        let reply = Some(line("Reply-To")).filter(|reply| !answers(reply).is_empty() && answers(reply) != answers(&line("From"))).unwrap_or_default();
        Some(New {
            gmail: number(&self.id)?,
            history: self.history_id.parse().unwrap_or(0),
            mail: Mail {
                id: 0, account, thread: number(&self.thread_id)?,
                date: (self.internal_date.parse::<u64>().unwrap_or(0) / 1000).try_into().unwrap_or(u32::MAX),
                flags: flags | if files.is_empty() { 0 } else { FILES }, labels,
            },
            head: Head { from: line("From"), to: crate::people::kept(["To", "Cc", "Bcc"].map(line)), subject: line("Subject"), preview: beginning(if self.snippet.is_empty() { &body } else { &self.snippet }), files: files.join("\n") },
            body: Some(body),
            leave: crate::leave::kept(self.payload.header("List-Unsubscribe"), self.payload.header("List-Unsubscribe-Post")),
            event: self.event(),
            reply,
            // The first of these headers is from the mail service itself. Whatever stands below it may have come with the mail.
            sizes,
            unproven: crate::doubt::failed(self.payload.header("Authentication-Results"), self.payload.header("List-Id")),
            unchecked: crate::doubt::unchecked(self.payload.header("Authentication-Results")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_pictures_in_a_mail() {
        let mail = r#"{"payload":{"mimeType":"multipart/related","parts":[
            {"mimeType":"image/png","headers":[{"name":"Content-Id","value":"<a@b>"}],"body":{"data":"AQI"}},
            {"mimeType":"image/jpeg","headers":[{"name":"Content-ID","value":"ii_1"}],"body":{"attachmentId":"X1"}}]}}"#;
        let mail: Message = serde_json::from_str(mail).unwrap();
        assert!(matches!(mail.picture("a@b"), Some((kind, Picture::Here(bytes))) if kind == "image/png" && bytes == [1, 2]));
        assert!(matches!(mail.picture("ii_1"), Some((_, Picture::There(at))) if at == "X1"));
        assert!(mail.picture("ii_2").is_none());
        assert_eq!(attached(br#"{"size":2,"data":"AQI"}"#), Some(vec![1, 2]));
    }

    #[test]
    fn reads_headers_of_every_kind() {
        for (from, want) in [
            ("Hello world", "Hello world"),
            ("=?UTF-8?B?UMOpbmF3YXJhbg==?= price", "Pénawaran price"),
            ("=?utf-8?Q?Stock_=E2=82=AC5?=\r\n =?utf-8?Q?_again?=", "Stock €5 again"),
            ("=?gb2312?B?xOO6ww==?= <a@mail.example>", "你好 <a@mail.example>"),
            ("=?iso-2022-jp?B?GyRCRnxLXBsoQg==?=", "日本"),
            ("1 =?2 =?x?y", "1 =?2 =?x?y"),
            ("=?UTF-8?Q?100=?=", "100?"),
        ] {
            assert_eq!(words(from), want, "{from}");
        }
    }

    #[test]
    fn reads_a_mail_with_files() {
        let part = |kind: &str, name: &str, headers: &str, text: &[u8]| {
            format!(r#"{{"mimeType":"{kind}","filename":"{name}","headers":[{headers}],"body":{{"size":1,"data":"{}"}}}}"#, BASE64URL.encode(text))
        };
        let json = format!(
            r#"{{"id":"18f","threadId":"18e","labelIds":["INBOX"],"historyId":"77","internalDate":"1797897600123","snippet":"Hello &amp; greetings","new":1,
            "payload":{{"mimeType":"multipart/mixed","headers":[{{"name":"SUBJECT","value":"Trial"}},{{"name":"From","value":"A <a@b.example>"}},{{"name":"to","value":"c@d.example"}},
            {{"name":"Cc","value":"e@f.example"}},{{"name":"Reply-To","value":"Team <team@b.example>"}},{{"name":"Authentication-Results","value":"mx.google.com; dmarc=fail (p=NONE)"}},{{"name":"Authentication-Results","value":"x; dmarc=pass"}}],"parts":[{{"mimeType":"multipart/alternative","parts":[{},{}]}},{},{},{}]}}}}"#,
            part("text/plain", "", "", b"polos"),
            part("text/html", "", r#"{"name":"Content-Type","value":"text/html; charset=\"windows-1252\"; x=1"}"#, b"<p>caf\xe9</p>"),
            part("image/png", "logo.png", r#"{"name":"Content-ID","value":"<x>"}"#, b""),
            part("application/pdf", "Price.pdf", "", b""),
            part("text/calendar", "invite.ics", "", b""),
        );
        let message: Message = serde_json::from_str(&json).unwrap();
        let new = message.read(3, 8, vec![5]).unwrap();
        assert!(new.unproven);
        assert_eq!((new.gmail, new.mail.thread, new.history, new.mail.date, new.mail.flags), (0x18f, 0x18e, 77, 1_797_897_600, 8 | FILES));
        assert_eq!(new.head, Head { from: "A <a@b.example>".into(), to: "c@d.example\ne@f.example\n".into(), subject: "Trial".into(), preview: "Hello & greetings".into(), files: "Price.pdf".into() });
        assert_eq!(new.reply, "Team <team@b.example>");
        assert_eq!(new.body.unwrap(), "<p>café</p>");
        assert!(serde_json::from_str::<Message>("{}").unwrap().read(0, 0, vec![]).is_none());
    }
}
