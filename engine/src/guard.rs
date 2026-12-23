//! Looks at a link before it opens, so that nobody has to: takes out what only tells who clicked, and sees when the words of a link name another
//! place than the one it leads to.

/// Names in a link that follow a person from the mail to the page. The page works the same without them.
const FOLLOW: [&str; 16] = [
    "fbclid", "gclid", "dclid", "gbraid", "wbraid", "msclkid", "yclid", "igshid", "mc_eid", "mkt_tok", "_hsenc", "_hsmi", "vero_id", "oly_anon_id", "oly_enc_id", "ck_subscriber_id",
];

/// Services that senders of real mail let their links run through, so another name says nothing about them.
const COUNTERS: [&str; 24] = [
    "sendgrid.net", "list-manage.com", "mandrillapp.com", "mailgun.org", "sparkpostmail.com", "awstrack.me", "klaviyomail.com", "exct.net", "exacttarget.com", "rs6.net", "hubspotemail.net",
    "hubspotlinks.com", "customeriomail.com", "sendinblue.com", "brevo.com", "mailchimp.com", "createsend.com", "cmail19.com", "cmail20.com", "safelinks.protection.outlook.com", "urldefense.com",
    "urldefense.proofpoint.com", "google.com", "mimecast.com",
];

/// The link without what only follows the person. Everything else stays letter for letter.
pub fn clean(link: &str) -> String {
    let (front, mark) = link.split_once('#').map_or((link, None), |(front, mark)| (front, Some(mark)));
    let Some((place, asked)) = front.split_once('?') else { return link.into() };
    let follows = |part: &&str| {
        let name = part.split('=').next().unwrap_or_default().to_ascii_lowercase();
        name.starts_with("utm_") || FOLLOW.contains(&&*name)
    };
    if !asked.split('&').any(|part| follows(&part)) {
        return link.into();
    }
    let kept = asked.split('&').filter(|part| !follows(part)).collect::<Vec<_>>().join("&");
    let mut whole = place.to_string();
    for (sign, part) in [('?', Some(kept.as_str()).filter(|kept| !kept.is_empty())), ('#', mark)] {
        if let Some(part) = part {
            whole.push(sign);
            whole.push_str(part);
        }
    }
    whole
}

/// A link as people mean it: `www.shop.example/out` is a page, though it does not say so.
pub fn whole(link: &str) -> String {
    let link = link.trim();
    let front = link.split(['/', '?', '#']).next().unwrap_or_default();
    let (is_bare, names) = (!front.contains(':') || front.rsplit(':').next().is_some_and(|port| !port.is_empty() && port.bytes().all(|c| c.is_ascii_digit())), front.contains('.'));
    match link.strip_prefix("//") {
        Some(rest) => format!("https://{rest}"),
        None if is_bare && names && host(link).is_some() => format!("http://{link}"),
        None => link.into(),
    }
}

/// The link with the signs that may not stand in one written as numbers.
pub fn escaped(link: &str) -> String {
    use std::fmt::Write;
    let mut safe = String::with_capacity(link.len());
    for c in link.chars() {
        if c.is_ascii_graphic() && !"\"<>\\^`{|}".contains(c) {
            safe.push(c);
        } else {
            c.encode_utf8(&mut [0; 4]).bytes().for_each(|byte| _ = write!(safe, "%{byte:02X}"));
        }
    }
    safe
}

/// The name of the computer in a link, or in words that look like one.
pub fn host(text: &str) -> Option<String> {
    let text = text.trim();
    let rest = text.split_once("://").map_or(text, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#', '\\']).next()?;
    let host = host.rsplit('@').next()?.split(':').next()?.trim_end_matches('.').to_ascii_lowercase();
    let end = host.rsplit('.').next()?;
    let is_name = host.contains('.') && !host.contains(char::is_whitespace) && !host.contains("..") && end.len() >= 2 && end.chars().all(char::is_alphabetic);
    is_name.then_some(host)
}

/// The part of a name that somebody owns: `shop.example.co.uk` belongs to `example.co.uk`.
pub(crate) fn owned(host: &str) -> &str {
    let dots: Vec<usize> = host.rmatch_indices('.').map(|(at, _)| at).collect();
    // "co.uk", "com.au" and "or.id" belong to nobody.
    let shared = dots.len() > 1 && host.len() - dots[0] == 3 && dots[0] - dots[1] <= 4;
    dots.get(if shared { 2 } else { 1 }).map_or(host, |at| &host[at + 1..])
}

/// When the words of a link name one place and it leads to another: the place in the words and the real one.
pub fn lies(words: &str, link: &str) -> Option<(String, String)> {
    let words = words.trim();
    // Only words that are an address promise one. "Pay now" does not, and "Node.js" has no way in it.
    let promises = words.contains("://") || words.to_ascii_lowercase().starts_with("www.") || words.contains('/');
    if !promises || words.contains(char::is_whitespace) || words.contains('@') {
        return None;
    }
    let said = host(words)?;
    let place = link.split_once("://").map_or(link, |(_, rest)| rest).split(['/', '?', '#', '\\']).next()?.rsplit('@').next()?;
    let real = host(link).unwrap_or_else(|| place.to_string());
    let counts = COUNTERS.iter().any(|one| real == *one || real.strip_suffix(one).is_some_and(|front| front.ends_with('.')));
    (owned(&said) != owned(&real) && !counts).then_some((said, real))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_lose_what_follows_people() {
        assert_eq!(clean("https://a.com/x?id=5&utm_source=mail&fbclid=9#top"), "https://a.com/x?id=5#top");
        assert_eq!(clean("https://a.com/x?utm_source=mail"), "https://a.com/x");
        assert_eq!(clean("https://a.com/x?UTM_Medium=mail&b=%20&&c"), "https://a.com/x?b=%20&&c");
        for same in ["https://a.com", "https://a.com/x?id=5&&b", "https://a.com/#a?utm_source=1", "mailto:a@b.com?subject=utm"] {
            assert_eq!(clean(same), same);
        }
    }

    #[test]
    fn a_link_without_a_kind_is_a_page() {
        for (link, page) in [("www.shop.example/out?a=1", "http://www.shop.example/out?a=1"), ("//shop.example/a", "https://shop.example/a"), (" shop.example:8080/a", "http://shop.example:8080/a")] {
            assert_eq!(whole(link), page);
        }
        for same in ["https://a.com/x", "mailto:a@b.com", "tel:+62", "#top", "*|UNSUB|*", "", "javascript:alert(1.5)"] {
            assert_eq!(whole(same), same);
        }
        assert_eq!(escaped("https://a.com/{id}/a b|\u{e9}?x=%20"), "https://a.com/%7Bid%7D/a%20b%7C%C3%A9?x=%20");
    }

    #[test]
    fn a_link_that_names_another_place_is_seen() {
        let lie = |words, link| lies(words, link).map(|(_, real)| real);
        assert_eq!(lie("https://www.bank.com/login", "https://bank.com.evil.ru/login").as_deref(), Some("bank.com.evil.ru"));
        assert_eq!(lie("www.bank.com", "http://203.0.113.9/a").as_deref(), Some("203.0.113.9"));
        assert_eq!(lie("https://bank.com", "https://bank.com@evil.ru/").as_deref(), Some("evil.ru"));
        assert_eq!(lie("www.example.co.uk", "https://other.co.uk/").as_deref(), Some("other.co.uk"));
        for (words, link) in [
            ("www.bank.com", "https://login.bank.com/a"), ("Pay now", "https://evil.ru"), ("Node.js", "https://nodejs.org"), ("https://a.com/x", "https://u1.ct.sendgrid.net/ls/click"),
            ("me@bank.com", "mailto:me@bank.com"), ("and/or", "https://a.com"), ("shop.example.co.uk/a", "https://example.co.uk/"), ("24/7", "https://a.com"),
        ] {
            assert_eq!(lie(words, link), None, "{words}");
        }
    }
}
