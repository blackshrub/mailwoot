//! The words a person sees in an HTML mail, for search and for the preview in the list.

const HIDDEN: [&str; 4] = ["style", "script", "title", "template"];
/// These stand inside a word without ending it.
const INLINE: [&str; 12] = ["a", "abbr", "b", "em", "font", "i", "mark", "s", "small", "span", "strong", "u"];

pub fn from_html(html: &str) -> String {
    let mut text = String::with_capacity(html.len() / 4);
    let mut rest = html;
    while let Some(at) = rest.find(['<', '&']) {
        text.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with('&') {
            let (sign, after) = entity(rest);
            text.extend(sign);
            rest = after;
        } else if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.split_once("-->").map_or("", |(_, after)| after);
        } else if rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || "/!?".contains(c)) {
            let name = rest[1..].trim_start_matches('/');
            let name = name[..name.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(name.len())].to_ascii_lowercase();
            let opens = !rest.starts_with("</");
            rest = rest.split_once('>').map_or("", |(_, after)| after);
            if opens && HIDDEN.contains(&name.as_str()) {
                rest = after_end(rest, &name);
            } else if !INLINE.contains(&name.as_str()) {
                text.push(' ');
            }
        } else {
            text.push('<');
            rest = &rest[1..];
        }
    }
    text.push_str(rest);
    text
}

/// What follows `</name>`. Without an end the rest of the mail is hidden, as in a browser.
fn after_end<'a>(rest: &'a str, name: &str) -> &'a str {
    let mut from = 0;
    while let Some(at) = rest[from..].find("</") {
        let start = from + at + 2;
        if rest.as_bytes()[start..].get(..name.len()).is_some_and(|n| n.eq_ignore_ascii_case(name.as_bytes())) {
            return rest[start..].split_once('>').map_or("", |(_, after)| after);
        }
        from = start;
    }
    ""
}

fn entity(rest: &str) -> (Option<char>, &str) {
    let end = rest.bytes().take(12).position(|b| b == b';');
    let sign = end.and_then(|end| {
        let name = &rest[1..end];
        match name.strip_prefix('#') {
            Some(number) => {
                let code = match number.strip_prefix(['x', 'X']) { Some(hex) => u32::from_str_radix(hex, 16), None => number.parse() };
                code.ok().and_then(char::from_u32)
            }
            None => Some(match name {
                "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" | "rsquo" | "lsquo" => '\'', "nbsp" => ' ', "ndash" | "mdash" => '-',
                "eacute" => 'é', "egrave" => 'è', "agrave" => 'à', "uuml" => 'ü', "ouml" => 'ö', "auml" => 'ä', "szlig" => 'ß', "ccedil" => 'ç',
                "zwnj" | "zwj" | "shy" => '\u{200b}',
                _ => return None,
            }),
        }
    });
    match (sign, end) {
        (Some(sign), Some(end)) => (Some(sign).filter(|c| *c != '\u{200b}'), &rest[end + 1..]),
        _ => (Some('&'), &rest[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_what_a_person_sees() {
        let read = |html: &str| from_html(html).split_whitespace().collect::<Vec<_>>().join(" ");
        for (html, want) in [
            ("<p>Halo <b>Bu</b>di</p><p>apa</p>kabar", "Halo Budi apa kabar"),
            ("<STYLE>p{a>b}</STYLE >x<script>if(a</b){}</script>y", "xy"),
            ("a<!-- b > c -->d &amp; &#233; &#x1F600; &nbsp;f &unknown; & g", "ad & é 😀 f &unknown; & g"),
            ("3 < 5 dan <br/>6 > 2", "3 < 5 dan 6 > 2"),
            ("<table><tr><td>satu</td><td>dua</td></tr></table>", "satu dua"),
            ("putus <a href=", "putus"),
            ("<style>tak pernah tutup", ""),
            ("é<ü &é;", "é<ü &é;"),
        ] {
            assert_eq!(read(html), want, "{html}");
        }
    }
}
