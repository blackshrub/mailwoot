//! How a mail says that its reader can leave the list it was sent to: the headers of RFC 2369 and RFC 8058.
use crate::compose::Letter;

#[derive(Clone, Debug, PartialEq)]
pub enum Leave {
    /// The sender takes one call to this address as the wish to leave, without a page to look at.
    Call(String),
    /// A mail to this address, with this subject and this text.
    Mail { to: String, subject: String, text: String },
    /// A page where the person has to do the rest.
    Page(String),
}

/// What is kept of the two headers. Empty when the mail has none.
pub fn kept(list: &str, post: &str) -> String {
    let list: String = list.split_whitespace().collect();
    if list.is_empty() { list } else { format!("{}{list}", if post.to_ascii_lowercase().replace(' ', "").contains("list-unsubscribe=one-click") { "1" } else { "0" }) }
}

/// The best way that these headers offer. The one that leaves the least to the person comes first.
pub fn best(kept: &str) -> Option<Leave> {
    let (one, list) = kept.split_at_checked(1)?;
    let ways: Vec<&str> = list.split('<').filter_map(|way| Some(way.split_once('>')?.0)).collect();
    let web = |starts: &[&str]| ways.iter().find(|way| starts.iter().any(|start| way.get(..start.len()).is_some_and(|own| own.eq_ignore_ascii_case(start)))).copied();
    if one == "1" && let Some(url) = web(&["https://"]) {
        return Some(Leave::Call(url.into()));
    }
    if let Some(url) = web(&["mailto:"]) {
        let (to, rest) = url[7..].split_once('?').unwrap_or((&url[7..], ""));
        let field = |name: &str| rest.split('&').find_map(|pair| pair.split_once('=').filter(|(own, _)| own.eq_ignore_ascii_case(name))).map(|(_, value)| plain(value));
        let to = plain(to);
        if crate::compose::is_address(&to) {
            return Some(Leave::Mail { to, subject: field("subject").unwrap_or_else(|| "unsubscribe".into()), text: field("body").unwrap_or_else(|| "unsubscribe".into()) });
        }
    }
    web(&["https://", "http://"]).map(|url| Leave::Page(url.into()))
}

/// `%20` and its like as what they stand for.
fn plain(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut at) = (vec![], 0);
    while at < bytes.len() {
        let code = (bytes[at] == b'%').then(|| text.get(at + 1..at + 3).and_then(|hex| u8::from_str_radix(hex, 16).ok())).flatten();
        out.push(code.unwrap_or(bytes[at]));
        at += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The mail that asks to be taken off the list.
pub fn letter(from: String, to: String, subject: String, text: &str) -> Letter {
    Letter { from, to, subject, html: crate::message::to_html(text), ..Letter::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_best_way_out() {
        let both = "<mailto:out@list.example?subject=Leave%20me&body=a%26b>,\r\n <https://list.example/u?a=1>";
        assert_eq!(best(&kept(both, "List-Unsubscribe=One-Click")), Some(Leave::Call("https://list.example/u?a=1".into())));
        assert_eq!(best(&kept(both, "")), Some(Leave::Mail { to: "out@list.example".into(), subject: "Leave me".into(), text: "a&b".into() }));
        // Without a safe line one call is not allowed.
        assert_eq!(best(&kept("<http://list.example/u>", "List-Unsubscribe=One-Click")), Some(Leave::Page("http://list.example/u".into())));
        for none in ["", "nothing", "<javascript:alert(1)>", "<mailto:>", "<mailto:a@b.example,c@d.example>"] {
            assert_eq!(best(&kept(none, "")), None, "{none}");
        }
    }
}
