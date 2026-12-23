//! How a mail says that its reader can leave the list it was sent to: the headers of RFC 2369 and RFC 8058.
use crate::compose::{Letter, mailto};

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

/// The ways that these headers offer. The one that leaves the least to the person comes first, and the next one is for when it fails.
pub fn ways(kept: &str) -> Vec<Leave> {
    let Some((one, list)) = kept.split_at_checked(1) else { return vec![] };
    let named: Vec<&str> = list.split('<').filter_map(|way| Some(way.split_once('>')?.0)).collect();
    let web = |starts: &[&str]| named.iter().find(|way| starts.iter().any(|start| way.get(..start.len()).is_some_and(|own| own.eq_ignore_ascii_case(start)))).copied();
    let mut ways = vec![];
    if one == "1" {
        ways.extend(web(&["https://"]).map(|url| Leave::Call(url.into())));
    }
    if let Some(url) = web(&["mailto:"]) {
        let (Letter { to, subject, .. }, text) = mailto(url);
        if crate::compose::is_address(&to) {
            let or = |text: String| if text.is_empty() { "unsubscribe".into() } else { text };
            ways.push(Leave::Mail { to, subject: or(subject), text: or(text) });
        }
    }
    ways.extend(web(&["https://", "http://"]).map(|url| Leave::Page(url.into())));
    ways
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
        let page = |url: &str| Leave::Page(url.into());
        let mail = Leave::Mail { to: "out@list.example".into(), subject: "Leave me".into(), text: "a&b".into() };
        // A sender whose server refuses the call still gets the mail, and after that the person gets the page.
        assert_eq!(ways(&kept(both, "List-Unsubscribe=One-Click")), [Leave::Call("https://list.example/u?a=1".into()), mail.clone(), page("https://list.example/u?a=1")]);
        assert_eq!(ways(&kept(both, "")), [mail, page("https://list.example/u?a=1")]);
        // Without a safe line one call is not allowed.
        assert_eq!(ways(&kept("<http://list.example/u>", "List-Unsubscribe=One-Click")), [page("http://list.example/u")]);
        for none in ["", "nothing", "<javascript:alert(1)>", "<mailto:>", "<mailto:a@b.example,c@d.example>"] {
            assert_eq!(ways(&kept(none, "")), [], "{none}");
        }
    }
}
