//! Reads what a person types into the search field, with the words Edison knows: `from:` `to:` `subject:` `in:` `is:` `has:` `before:`
//! `since:` (or `after:`), AND, OR, brackets and quotes. As there, OR binds more tightly than AND, and a word also finds longer ones.
use crate::bits::Bits;
use crate::index::{DRAFT, FILES, FLAGGED, Filter, GONE, Index, Row, SENT, SPAM, UNREAD};
use crate::words::{self, Words};

#[derive(Clone, Debug, PartialEq)]
pub enum Query {
    All(Vec<Query>),
    Any(Vec<Query>),
    Word { word: String, whole: bool, parts: u8 },
    Flag { flag: u16, set: bool },
    In(String),
    Since(u32),
    Before(u32),
}

/// What the words of a date and a place mean now.
pub struct Context<'a> {
    /// Seconds since 1970, and what to add to get the local time.
    pub now: u32,
    pub offset: i32,
    /// Only the mails of this one.
    pub account: Option<u16>,
    /// The place or label with this name.
    pub place: &'a dyn Fn(&str) -> Option<Filter>,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Open,
    Close,
    Colon,
    Text { text: String, quoted: bool },
}

fn tokens(text: &str) -> Vec<Token> {
    let mut tokens = vec![];
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let sign = match first {
            '(' => Some(Token::Open),
            ')' => Some(Token::Close),
            ':' => Some(Token::Colon),
            _ => None,
        };
        if let Some(sign) = sign {
            tokens.push(sign);
            rest = &rest[1..];
        } else if first == '"' {
            // While a person types, the closing sign is still missing.
            let (inside, after) = rest[1..].split_once('"').unwrap_or((&rest[1..], ""));
            tokens.push(Token::Text { text: inside.into(), quoted: true });
            rest = after;
        } else {
            let end = rest.find(|c: char| c.is_whitespace() || "():".contains(c)).unwrap_or(rest.len());
            tokens.push(Token::Text { text: rest[..end].into(), quoted: false });
            rest = &rest[end..];
        }
        rest = rest.trim_start();
    }
    tokens
}

/// `None` when there is nothing to look for yet.
pub fn parse(text: &str, context: &Context) -> Option<Query> {
    let tokens = tokens(text);
    let mut parser = Parser { tokens: &tokens, context };
    let mut all = vec![];
    while !parser.tokens.is_empty() {
        all.extend(parser.all());
        // A bracket that closes nothing.
        parser.tokens = parser.tokens.get(1..).unwrap_or_default();
    }
    join(all, Query::All)
}

fn join(mut parts: Vec<Query>, with: fn(Vec<Query>) -> Query) -> Option<Query> {
    if parts.len() < 2 { parts.pop() } else { Some(with(parts)) }
}

struct Parser<'a> {
    tokens: &'a [Token],
    context: &'a Context<'a>,
}

impl Parser<'_> {
    fn next_is(&mut self, word: &str) -> bool {
        let is = matches!(self.tokens.first(), Some(Token::Text { text, quoted: false }) if text.eq_ignore_ascii_case(word));
        if is {
            self.tokens = &self.tokens[1..];
        }
        is
    }

    fn all(&mut self) -> Option<Query> {
        let mut parts = vec![];
        while !matches!(self.tokens.first(), None | Some(Token::Close)) {
            parts.extend(self.any());
            while self.next_is("and") {}
        }
        join(parts, Query::All)
    }

    fn any(&mut self) -> Option<Query> {
        let mut parts = vec![];
        loop {
            parts.extend(self.one());
            if !self.next_is("or") {
                return join(parts, Query::Any);
            }
        }
    }

    fn one(&mut self) -> Option<Query> {
        let (first, rest) = self.tokens.split_first()?;
        match first {
            Token::Close => None,
            Token::Colon => {
                self.tokens = rest;
                None
            }
            Token::Open => {
                self.tokens = rest;
                let inside = self.all();
                self.tokens = self.tokens.get(1..).unwrap_or_default();
                inside
            }
            Token::Text { text, quoted } => {
                self.tokens = rest;
                if let ([Token::Colon, after @ ..], false) = (rest, quoted) {
                    let known = ["from", "to", "subject", "in", "is", "has", "before", "since", "after"];
                    if let Some(key) = known.iter().find(|k| text.eq_ignore_ascii_case(k)) {
                        let Some((Token::Text { text, .. }, after)) = after.split_first() else {
                            self.tokens = after;
                            return None;
                        };
                        self.tokens = after;
                        return self.key(key, text);
                    }
                }
                words(text, words::ANYWHERE, false)
            }
        }
    }

    fn key(&self, key: &str, text: &str) -> Option<Query> {
        match key {
            "from" => words(text, words::FROM, false),
            "to" => words(text, words::TO, false),
            // Edison finds only whole words in a subject that is asked for by name.
            "subject" => words(text, words::SUBJECT, true),
            "in" => Some(Query::In(text.into())),
            "before" => self.day(text).map(Query::Before),
            "since" | "after" => self.day(text).map(Query::Since),
            _ => {
                let (flag, set) = match (key, text.to_ascii_lowercase().as_str()) {
                    ("is", "unread") => (UNREAD, true),
                    ("is", "read") => (UNREAD, false),
                    ("is", "starred" | "flagged") => (FLAGGED, true),
                    ("is", "unstarred") => (FLAGGED, false),
                    ("has", "attachment" | "attachments") => (FILES, true),
                    _ => return None,
                };
                Some(Query::Flag { flag, set })
            }
        }
    }

    /// The first second of a day: 2026-12-22, 22/12/2026, 22/12/26, 12/2026, 2026, today, yesterday.
    /// shortcut: the clock change of summer time is not looked up, do that when somebody who has one uses the app.
    fn day(&self, text: &str) -> Option<u32> {
        let today = (i64::from(self.context.now) + i64::from(self.context.offset)).div_euclid(86_400);
        let days = match text.to_ascii_lowercase().as_str() {
            "today" => today,
            "yesterday" => today - 1,
            text => {
                let numbers: Vec<i64> = text.split(['-', '/', '.']).map(|n| n.parse().ok().filter(|n| *n >= 0)).collect::<Option<_>>()?;
                let year = |y: i64| if y < 100 { y + 2000 } else { y };
                let (year, month, day) = match numbers[..] {
                    [y, m, d] if y > 31 => (y, m, d),
                    [d, m, y] => (year(y), m, d),
                    [y, m] if y > 31 => (y, m, 1),
                    [m, y] => (year(y), m, 1),
                    [y] if y > 1900 => (y, 1, 1),
                    _ => return None,
                };
                if !(1..=12).contains(&month) || !(1..=31).contains(&day) || !(1970..2106).contains(&year) {
                    return None;
                }
                days(year, month, day)
            }
        };
        u32::try_from(days * 86_400 - i64::from(self.context.offset)).ok()
    }
}

/// Days from 1 January 1970 to this date, with the year made to start in March so that a leap day comes last.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month < 3 { year - 1 } else { year };
    let in_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let century = year.div_euclid(400);
    let of_400 = year.rem_euclid(400);
    century * 146_097 + of_400 * 365 + of_400 / 4 - of_400 / 100 + in_year - 719_468
}

/// shortcut: the words of a quoted phrase or an address are found in any order. Compare with the text of the mail once the reader marks hits.
fn words(text: &str, parts: u8, whole: bool) -> Option<Query> {
    let mut list = vec![];
    words::split(text, |word| list.push(Query::Word { word: word.into(), whole: true, parts }));
    if let Some(Query::Word { whole: last, .. }) = list.last_mut() {
        *last = whole;
    }
    join(list, Query::All)
}

fn find(query: &Query, index: &Index, words: &Words, context: &Context) -> Bits {
    look(query, words, index.len(), &|filter| index.select(&filter), context.place)
}

/// The mails below `len` that have these words. Whatever else the query asks for finds nothing.
pub fn in_words(query: &Query, words: &Words, len: usize) -> Bits {
    look(query, words, len, &|_| Bits::new(len), &|_| None)
}

fn look(query: &Query, words: &Words, len: usize, filter: &dyn Fn(Filter) -> Bits, place: &dyn Fn(&str) -> Option<Filter>) -> Bits {
    match query {
        Query::All(parts) | Query::Any(parts) => {
            let mut found = parts.iter().map(|part| look(part, words, len, filter, place));
            let first = found.next().unwrap_or_default();
            let and = matches!(query, Query::All(_));
            found.fold(first, |mut all, one| {
                if and { all.and(&one) } else { all.or(&one) }
                all
            })
        }
        Query::Word { word, whole, parts } => {
            let mut found = Bits::new(len);
            words.find(word, *whole, *parts, &mut found);
            found
        }
        Query::Flag { flag, set: true } => filter(Filter { all: *flag, none: GONE, ..Filter::default() }),
        Query::Flag { flag, set: false } => filter(Filter { none: GONE | *flag, ..Filter::default() }),
        Query::In(name) => place(name).map_or_else(|| Bits::new(len), filter),
        Query::Since(since) => filter(Filter { since: *since, none: GONE, ..Filter::default() }),
        Query::Before(before) => filter(Filter { before: *before, none: GONE, ..Filter::default() }),
    }
}

/// The words to mark in subject and preview, each as the beginning of a word there.
pub fn marks(text: &str, context: &Context) -> Vec<String> {
    fn collect(query: &Query, marks: &mut Vec<String>) {
        match query {
            Query::All(parts) | Query::Any(parts) => parts.iter().for_each(|part| collect(part, marks)),
            Query::Word { word, parts, .. } if parts & (words::SUBJECT | words::BODY) != 0 => marks.push(word.clone()),
            _ => {}
        }
    }
    let mut marks = vec![];
    if let Some(query) = parse(text, context) {
        collect(&query, &mut marks);
    }
    marks
}

fn names_a_place(query: &Query) -> bool {
    match query {
        Query::All(parts) | Query::Any(parts) => parts.iter().any(names_a_place),
        other => matches!(other, Query::In(_)),
    }
}

/// The conversations that fit what was typed. `None` when there is nothing to look for yet. Trash and Spam are left out unless the
/// person names a place.
pub fn search(text: &str, index: &mut Index, words: &Words, context: &Context) -> Option<Vec<Row>> {
    let query = parse(text, context)?;
    let none = if names_a_place(&query) { GONE } else { Filter::default().none };
    let shown = index.select(&Filter { none, account: context.account, ..Filter::default() });
    let mut found = find(&query, index, words, context);
    found.and(&shown);
    Some(index.rows(&found, &shown))
}

/// The single mails from others that fit, the ones in Trash too. For a rule, which has to do with mails and not with conversations.
pub fn mails(text: &str, index: &Index, words: &Words, context: &Context) -> Vec<u32> {
    let Some(query) = parse(text, context) else { return vec![] };
    let mut found = find(&query, index, words, context);
    found.and(&index.select(&Filter { none: GONE | SPAM | SENT | DRAFT, account: context.account, ..Filter::default() }));
    (0..index.len() as u32).filter(|mail| found.has(*mail)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> String {
        // 22 December 2026, 07:00 in Jakarta
        let context = Context { now: 1_797_897_600, offset: 7 * 3600, account: None, place: &|_| None };
        fn show(q: &Query) -> String {
            let list = |parts: &[Query], with: &str| format!("({})", parts.iter().map(show).collect::<Vec<_>>().join(with));
            match q {
                Query::All(p) => list(p, " & "),
                Query::Any(p) => list(p, " | "),
                Query::Word { word, whole, parts } => format!("{word}{}{}", if *whole { "" } else { "*" }, if *parts == 15 { String::new() } else { format!("@{parts}") }),
                Query::Flag { flag, set } => format!("{}{flag}", if *set { '+' } else { '-' }),
                Query::In(name) => format!("in {name}"),
                Query::Since(t) => format!(">={t}"),
                Query::Before(t) => format!("<{t}"),
            }
        }
        parse(text, &context).as_ref().map_or_else(|| "nothing".into(), show)
    }

    #[test]
    fn reads_what_edison_reads() {
        for (text, want) in [
            ("invoice", "invoice*"),
            ("invoice glass", "(invoice* & glass*)"),
            ("a OR b c", "((a* | b*) & c*)"),
            ("a and (b or c)", "(a* & (b* | c*))"),
            ("from:budi@mail.example", "(budi@1 & mail@1 & example*@1)"),
            ("FROM: budi to:\"Shop Book\"", "(budi*@1 & (shop@2 & book*@2))"),
            ("subject:stock", "stock@4"),
            ("is:unread has:attachment is:unstarred", "(+1 & +4 & -2)"),
            ("in:\"Kerja Besar\" x", "(in Kerja Besar & x*)"),
            ("since:2026-12-01", ">=1796058000"),
            ("before:01/12/2026", "<1796058000"),
            ("after:12/26", ">=1796058000"),
            ("since:today", ">=1797872400"),
            ("since:yesterday", ">=1797786000"),
            // half typed, or not meant as a command
            ("", "nothing"),
            ("from:", "nothing"),
            ("from: ", "nothing"),
            ("budi from:", "budi*"),
            ("(budi", "budi*"),
            ("budi) shop", "(budi* & shop*)"),
            ("\"two word", "(two & word*)"),
            ("a or", "a*"),
            ("or", "or*"),
            ("before:someday", "nothing"),
            ("jam 10:30", "(jam* & 10* & 30*)"),
            ("()::", "nothing"),
        ] {
            assert_eq!(read(text), want, "{text:?}");
        }
    }

    #[test]
    fn days_agree_with_the_calendar() {
        assert_eq!([days(1970, 1, 1), days(2000, 3, 1), days(2026, 12, 22), days(2024, 2, 29), days(2100, 3, 1)], [0, 11_017, 20_809, 19_782, 47_541]);
    }

    #[test]
    fn finds_what_the_query_says() {
        use crate::index::{INBOX, Mail, TRASH};
        let dir = std::env::temp_dir().join(format!("query-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let words = Words::open(&dir).unwrap();
        let mut index = Index::default();
        let mails = [("budi", "stock glass", INBOX | UNREAD), ("shop", "stock box", INBOX | FILES), ("budi", "meeting", FLAGGED), ("shop", "glass old", TRASH), ("budi", "glass lost", GONE)];
        for (n, (from, subject, flags)) in mails.into_iter().enumerate() {
            index.put(&Mail { id: n as u32, account: 0, thread: n as u64, date: 100 + n as u32, flags, labels: vec![] });
            words.add(n as u32, &[(words::FROM, from), (words::SUBJECT, subject)]);
        }
        let place = |name: &str| (name == "trash").then(|| Filter { all: TRASH, none: GONE, ..Filter::default() });
        let context = Context { now: 86_400, offset: 0, account: None, place: &place };
        let mut look = |text: &str| search(text, &mut index, &words, &context).map(|rows| rows.iter().map(|r| r.mail).collect::<Vec<_>>());
        for (text, want) in [
            ("glass", vec![0]), ("stock", vec![1, 0]), ("stock from:budi", vec![0]), ("meeting or box", vec![2, 1]), ("budi (meeting OR glass)", vec![2, 0]),
            ("is:unread", vec![0]), ("is:read stock", vec![1]), ("has:attachment", vec![1]), ("in:trash glass", vec![3]), ("in:trash", vec![3]),
            ("in:nowhere", vec![]), ("subject:sto", vec![]), ("subject:stock", vec![1, 0]), ("since:1970", vec![2, 1, 0]), ("before:1970", vec![]),
        ] {
            assert_eq!(look(text), Some(want), "{text}");
        }
        assert_eq!(look("  "), None);
        index.put(&Mail { id: 9, account: 1, thread: 0, date: 900, flags: INBOX, labels: vec![] });
        words.add(9, &[(words::SUBJECT, "glass")]);
        for (account, want) in [(None, vec![9, 0]), (Some(1), vec![9]), (Some(2), vec![])] {
            let rows = search("glass", &mut index, &words, &Context { account, ..context }).unwrap();
            assert_eq!(rows.iter().map(|r| r.mail).collect::<Vec<_>>(), want);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
