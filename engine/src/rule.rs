//! What the person wants to happen with some of the mail that comes in. A rule looks for its mail with the search, so what the person sees
//! while they write one is what it will find.
use crate::bits::Bits;
use crate::changes::Action;
use crate::query::{self, Context};
use crate::words::Words;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rule {
    /// As `text` writes it.
    pub text: String,
    /// The address of the only account that it is for, or nothing.
    pub account: String,
    /// Mail from before this second is none of its business.
    pub since: u32,
    pub actions: Vec<Action>,
    /// The name of a label. Every account has its own one with this name, or none.
    pub label: String,
}

/// The search for a rule. A comma in a field means that either will do. Nothing when no field says anything.
pub fn text(from: &str, to: &str, subject: &str, words: &str) -> String {
    let field = |key: &str, value: &str| {
        let any: Vec<String> = value.split(',').map(|one| one.replace('"', " ")).filter(|one| one.contains(char::is_alphanumeric)).map(|one| format!("{key}\"{}\"", one.trim())).collect();
        if any.len() > 1 { format!("({})", any.join(" or ")) } else { any.concat() }
    };
    [field("from:", from), field("to:", to), field("subject:", subject), field("", words)].into_iter().filter(|one| !one.is_empty()).collect::<Vec<_>>().join(" ")
}

impl Rule {
    /// The ones among these mails that fit. Their words have to be in the search already.
    pub fn fits(&self, words: &Words, mails: &[u32]) -> Vec<u32> {
        let nowhere = |_: &str| None;
        let query = query::parse(&self.text, &Context { now: 0, offset: &|_| 0, account: None, place: &nowhere });
        let (Some(query), Some(last)) = (query, mails.iter().max()) else { return vec![] };
        let found: Bits = query::in_words(&query, words, *last as usize + 1);
        mails.iter().copied().filter(|mail| found.has(*mail)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words;

    #[test]
    fn finds_what_the_search_finds() {
        assert_eq!(text("@shop.example, Hannah \"W\"", "", " , ", "late fee"), "(from:\"@shop.example\" or from:\"Hannah  W\") \"late fee\"");
        assert_eq!(text("", " ", ",", "\""), "");
        let dir = std::env::temp_dir().join(format!("rule-{}", std::process::id()));
        let words = Words::open(&dir).unwrap();
        for (mail, from, subject, body) in [(1, "Shop <orders@shop.example>", "Invoice 7", "late fees apply"), (2, "Hannah Whitlock <h@office.example>", "Lunch", "the fee is late"), (3, "Else <a@else.example>", "Invoice", "late fee")] {
            words.add(mail, &[(words::FROM, from), (words::SUBJECT, subject), (words::BODY, body)]);
        }
        let fits = |from: &str, subject: &str, body: &str, mails: &[u32]| Rule { text: text(from, "", subject, body), ..Rule::default() }.fits(&words, mails);
        assert_eq!(fits("@shop.example, hannah", "", "late fee", &[1, 2, 3]), [1, 2]);
        assert_eq!(fits("", "invoice", "", &[1, 2, 3]), [1, 3]);
        // Only the mails that it is asked about, and never all of them when it says nothing.
        assert_eq!(fits("", "invoice", "", &[3]), [3]);
        assert!(fits("", "", "", &[1, 2, 3]).is_empty() && fits("", "invoice", "", &[]).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
