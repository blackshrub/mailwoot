//! Finds the mails under an answer that it answers. Everybody in the conversation has them already, so they can be left out until somebody asks.
use super::html::{Dom, Tag, parse};
use crate::rich::hands_on;

/// No mail without one of these has older mail that can be told from its own words.
const SIGNS: [&str; 8] = ["_quote", "_quoted", "\"cite", "'cite", "divRplyFwdMsg", "appendonsend", "moz-cite", "border-top:solid #"];

enum Is {
    /// The older mail stands in this element.
    Inside,
    /// It begins here and goes on to the end.
    Onward,
}

fn sign(dom: &Dom, n: usize) -> Option<Is> {
    let has = |name: &str, words: &[&str]| dom.attr(n as u32, name).is_some_and(|value| value.split_ascii_whitespace().any(|one| words.contains(&one)));
    match dom.nodes[n].tag {
        Tag::Text => None,
        Tag::Blockquote if has("type", &["cite"]) || has("class", &["gmail_quote", "protonmail_quote"]) => Some(Is::Inside),
        _ if has("class", &["gmail_quote", "gmail_quote_container", "yahoo_quoted", "protonmail_quote", "moz-cite-prefix"]) => Some(Is::Inside),
        _ if has("id", &["divRplyFwdMsg", "appendonsend"]) => Some(Is::Onward),
        // Outlook for Windows gives the head of the older mail nothing but this line.
        Tag::Div if dom.attr(n as u32, "style").is_some_and(|style| style.contains("border-top:solid #E1E1E1") || style.contains("border-top:solid #B5C4DF")) => Some(Is::Onward),
        _ => None,
    }
}

/// Whether this can be seen.
fn shows(dom: &Dom, n: usize) -> bool {
    let node = &dom.nodes[n];
    match node.tag {
        Tag::Text => {
            let up = node.parent as usize;
            let hidden = dom.nodes.get(up).is_some_and(|up| matches!(up.tag, Tag::Style | Tag::Script | Tag::Title | Tag::Head));
            !hidden && !node.text.replace("&nbsp;", " ").trim().is_empty()
        }
        Tag::Img => true,
        _ => false,
    }
}

/// Where in this mail the older ones begin. `None` where there are none, where somebody answers between their lines, and where they are the point of
/// the mail because it hands them on.
pub fn older(html: &str) -> Option<usize> {
    if !SIGNS.iter().any(|sign| html.contains(sign)) {
        return None;
    }
    let dom = parse(html);
    let at = |part: &str| (part.as_ptr() as usize).checked_sub(html.as_ptr() as usize).filter(|at| *at < html.len());
    let (mut own, mut last) = (false, "");
    let mut found = None;
    for n in 0..dom.nodes.len() {
        if let Some(is) = sign(&dom, n) {
            found = Some((n, is));
            break;
        }
        if shows(&dom, n) {
            (own, last) = (true, dom.nodes[n].text);
        }
    }
    let (first, is) = found.filter(|_| own)?;
    if matches!(is, Is::Inside) {
        let mut n = first;
        while n < dom.nodes.len() {
            if sign(&dom, n).is_some() {
                // Everything in it belongs to it.
                while dom.nodes[n].last != super::html::NONE {
                    n = dom.nodes[n].last as usize;
                }
            } else if shows(&dom, n) {
                return None;
            }
            n += 1;
        }
    }
    let mut start = html[..at(dom.attrs[dom.nodes[first].attrs.0 as usize].0)?].rfind('<')?;
    let said = last.trim();
    if said.to_ascii_lowercase().contains("forwarded message") || hands_on(&html[start..]) {
        return None;
    }
    // "On Tuesday Ana wrote:" stands over the older mail.
    if said.starts_with("On ") && said.ends_with("wrote:") {
        start = at(last)?;
    }
    // The gap and the line between both go too.
    loop {
        let above = html[..start].trim_end();
        let tag = above.rfind('<').filter(|tag| {
            let tag = above[*tag..].to_ascii_lowercase();
            tag.ends_with('>') && (tag.starts_with("<br") || tag.starts_with("<hr"))
        });
        let Some(tag) = tag else { break };
        start = tag;
    }
    Some(start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_mail_is_left_out_and_nothing_else() {
        let kept = |html: &str| older(html).map(|at| html[..at].to_string());
        let old = "<div>On Monday Ana wrote:<br></div><blockquote class=\"gmail_quote\"><p>Old</p></blockquote>";
        assert_eq!(kept(&format!("<div>New</div><br><div class=\"gmail_quote\">{old}</div>")).as_deref(), Some("<div>New</div>"));
        assert_eq!(kept(&format!("<div>New</div><br><div class=\"gmail_quote gmail_quote_container\">{old}</div>&nbsp;<br>")).as_deref(), Some("<div>New</div>"));
        // Apple Mail, Thunderbird and both kinds of Outlook.
        assert_eq!(kept("<body>New<div><br><blockquote type=\"cite\"><div>On Monday Ana wrote:</div>Old</blockquote></div></body>").as_deref(), Some("<body>New<div>"));
        assert_eq!(kept("<p>New</p><div class=\"moz-cite-prefix\">On Monday Ana wrote:</div><blockquote type=cite cite=\"mid:1\">Old</blockquote>").as_deref(), Some("<p>New</p>"));
        assert_eq!(kept("<div>New</div><hr style=\"width:98%\"><div id=\"divRplyFwdMsg\">From: Ana</div><div>Old</div>").as_deref(), Some("<div>New</div>"));
        assert_eq!(kept("<p>New</p><div><div style='border:none;border-top:solid #E1E1E1 1.0pt'><p>From: Ana</p></div></div><p>Old</p>").as_deref(), Some("<p>New</p><div>"));
        assert_eq!(kept("<p>New</p>On 1 May 2026, Ana wrote:<br><blockquote type=\"cite\">Old</blockquote>").as_deref(), Some("<p>New</p>"));
        // An answer between the lines, a mail that is handed on, one with nothing else in it, and one without older mail.
        assert_eq!(kept("New<blockquote type=\"cite\">Old</blockquote>Yes<blockquote type=\"cite\">Older</blockquote>"), None);
        assert_eq!(kept("<p>See</p><div class=\"gmail_quote\">---------- Forwarded message ---------<br>From: Ana</div>"), None);
        assert_eq!(kept("<p>See</p><div>Begin forwarded message:</div><blockquote type=\"cite\">Old</blockquote>"), None);
        assert_eq!(kept(&format!("<div class=\"gmail_quote\">{old}</div>")), None);
        assert_eq!(kept("<p>\"cite\" is a word</p>"), None);
    }
}
