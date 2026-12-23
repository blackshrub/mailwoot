//! Reads the mails that the engine writes, and gives them back as the Gmail API does: headers, parts, and files kept apart under names of
//! their own.
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use serde_json::{Value, json};

/// The mail as `payload`, and its files in the order of their names `file0`, `file1` and so on.
pub fn read(raw: &str) -> (Value, Vec<Vec<u8>>) {
    let mut files = vec![];
    (part(raw, &mut files), files)
}

/// What stands behind the name of a header, or nothing.
pub fn header(raw: &str, name: &str) -> String {
    let head = raw.split("\r\n\r\n").next().unwrap_or_default().replace("\r\n ", " ");
    head.split("\r\n").filter_map(|line| line.split_once(": ")).find(|(own, _)| own.eq_ignore_ascii_case(name)).map_or(String::new(), |(_, value)| value.into())
}

fn part(raw: &str, files: &mut Vec<Vec<u8>>) -> Value {
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((raw, ""));
    let full = header(raw, "Content-Type");
    let kind = full.split(';').next().unwrap_or_default();
    let headers: Vec<Value> = head.replace("\r\n ", " ").split("\r\n").filter_map(|line| line.split_once(": ")).map(|(name, value)| json!({ "name": name, "value": value })).collect();
    if let Some(mark) = full.split_once("boundary=\"").and_then(|(_, rest)| rest.split('"').next()) {
        let parts: Vec<Value> = body.split(&format!("--{mark}")).skip(1).take_while(|part| !part.starts_with("--")).map(|one| part(one.trim_start_matches("\r\n"), files)).collect();
        return json!({ "mimeType": kind, "headers": headers, "parts": parts });
    }
    let bytes = STANDARD.decode(body.split_whitespace().collect::<String>()).unwrap_or_else(|_| body.into());
    let how = header(raw, "Content-Disposition");
    // Gmail keeps a calendar apart, also one without a name.
    let named = how.split_once("filename*=UTF-8''").or((kind == "text/calendar").then_some(("", "")));
    let Some((_, name)) = named else {
        return json!({ "mimeType": kind, "headers": headers, "body": { "size": bytes.len(), "data": URL_SAFE.encode(bytes) } });
    };
    let mut letters = vec![];
    let mut rest = name.bytes();
    while let Some(letter) = rest.next() {
        let two = if letter == b'%' { [rest.next(), rest.next()].map(|one| char::from(one.unwrap_or(b'0')).to_digit(16).unwrap_or(0) as u8) } else { [0, 0] };
        letters.push(if letter == b'%' { two[0] * 16 + two[1] } else { letter });
    }
    files.push(bytes);
    let last = files.len() - 1;
    json!({ "mimeType": kind, "filename": String::from_utf8_lossy(&letters), "headers": headers, "body": { "attachmentId": format!("file{last}"), "size": files[last].len() } })
}
