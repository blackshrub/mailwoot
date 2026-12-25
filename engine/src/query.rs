//! Reads what a person types into the search field, with the words Edison knows: `from:` `to:` `subject:` `in:` `is:` `has:` `before:`
//! `since:` (or `after:`), AND, OR, brackets and quotes. As there, OR binds more tightly than AND, and a word also finds longer ones.
//!
//! The word index tells which mails have a word, and not where. So a phrase takes the mails that have all of its words from there, and their texts
//! tell in which of them the words stand together. That goes from the newest mail to the oldest and stops when its time is over: the list shows what is
//! sure by then, and grows.
use crate::bits::Bits;
use crate::index::{DRAFT, FILES, FLAGGED, Filter, GONE, Index, Row, SENT, SPAM, UNREAD};
use crate::ask;
use crate::words::{self, Words};
use std::collections::{HashMap, hash_map::Entry};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum Query {
    All(Vec<Query>),
    Any(Vec<Query>),
    Word { word: String, whole: bool, parts: u8 },
    /// Words that stand together in this order. `typed` is how the person wrote them, and only the last one may go on when it is not `whole`.
    Phrase { words: Vec<String>, typed: String, whole: bool, parts: u8 },
    Flag { flag: u16, set: bool },
    In(String),
    Since(u32),
    Before(u32),
}

/// What the words of a date and a place mean now.
pub struct Context<'a> {
    /// Seconds since 1970.
    pub now: u32,
    /// What to add at a given moment to get the local time. Where the clocks change in summer it is not the same all year.
    pub offset: &'a dyn Fn(u32) -> i32,
    /// Only the mails of this one.
    pub account: Option<u16>,
    /// The place or label with this name.
    pub place: &'a dyn Fn(&str) -> Option<Filter>,
}

impl Context<'_> {
    /// The first second of a day, counted in days from 1 January 1970, by the clock of that day.
    pub fn second(&self, day: i64) -> Option<u32> {
        let at = |offset: i32| u32::try_from(day * 86_400 - i64::from(offset)).ok();
        // The offset of a moment that is some hours away from midnight leads to one that is at most an hour away, and that one's offset to midnight.
        let near = at((self.offset)(at(0)?))?;
        at((self.offset)(near))
    }
}

/// The day it is now, counted from 1 January 1970.
pub fn today(context: &Context) -> i64 {
    (i64::from(context.now) + i64::from((context.offset)(context.now))).div_euclid(86_400)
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

/// Whoever pastes a whole mail into the field looks for its beginning, and brackets count this deep. More of either would only take time and memory.
const LONGEST: usize = 2000;
const DEEPEST: u8 = 16;

/// `None` when there is nothing to look for yet.
pub fn parse(text: &str, context: &Context) -> Option<Query> {
    let end = text.char_indices().nth(LONGEST).map_or(text.len(), |(at, _)| at);
    let tokens = tokens(&text[..end]);
    let mut parser = Parser { tokens: &tokens, context, deep: 0, inside: "" };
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
    /// How many brackets are open here.
    deep: u8,
    /// The name before the bracket that is open, as in from:(ana or budi).
    inside: &'static str,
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
                if self.deep == DEEPEST {
                    return None;
                }
                self.deep += 1;
                let inside = self.all();
                self.deep -= 1;
                self.tokens = self.tokens.get(1..).unwrap_or_default();
                inside
            }
            Token::Text { text, quoted } => {
                self.tokens = rest;
                if let ([Token::Colon, after @ ..], false) = (rest, quoted) {
                    let known = ["from", "to", "subject", "in", "is", "has", "before", "since", "after"];
                    if let Some(key) = known.iter().find(|k| text.eq_ignore_ascii_case(k)) {
                        if let Some(Token::Open) = after.first() {
                            self.tokens = after;
                            let before = std::mem::replace(&mut self.inside, key);
                            let all = self.one();
                            self.inside = before;
                            return all;
                        }
                        let Some((Token::Text { text, .. }, after)) = after.split_first() else {
                            self.tokens = after;
                            return None;
                        };
                        self.tokens = after;
                        return self.key(key, text);
                    }
                }
                if self.inside.is_empty() { words(text, words::ANYWHERE, false) } else { self.key(self.inside, text) }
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
    fn day(&self, text: &str) -> Option<u32> {
        let today = today(self.context);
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
                    // Seconds, as Gmail reads them too.
                    [at] if at > 100_000_000 => return u32::try_from(at).ok(),
                    [y] if y > 1900 => (y, 1, 1),
                    _ => return None,
                };
                if !(1..=12).contains(&month) || !(1..=31).contains(&day) || !(1970..2106).contains(&year) {
                    return None;
                }
                let first = days(year, month, day);
                // The 31st of a month with 30 days is no day, and not the first of the next month.
                if day > 28 && first >= days(year + month / 12, month % 12 + 1, 1) {
                    return None;
                }
                first
            }
        };
        self.context.second(days)
    }
}

/// Days from 1 January 1970 to this date, with the year made to start in March so that a leap day comes last.
pub fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month < 3 { year - 1 } else { year };
    let in_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let century = year.div_euclid(400);
    let of_400 = year.rem_euclid(400);
    century * 146_097 + of_400 * 365 + of_400 / 4 - of_400 / 100 + in_year - 719_468
}

/// One word, or several that stand together: what is between quotes, an address, the signs of a Chinese word.
fn words(text: &str, parts: u8, whole: bool) -> Option<Query> {
    let mut words = vec![];
    words::split(text, |word| words.push(word.to_string()));
    if words.len() > 1 {
        let typed = text.split(|c: char| c.is_whitespace() || c.is_control()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
        return Some(Query::Phrase { words, typed, whole, parts });
    }
    words.pop().map(|word| Query::Word { word, whole, parts })
}

/// The texts of a mail with the part that each belongs to: with `false` the ones of its head, with `true` what it says.
pub type Read<'a> = &'a dyn Fn(u32, bool) -> Vec<(u8, String)>;

/// Whether the words stand in the text one after the other. Of a longer phrase the first 64 words count.
fn stands(text: &str, phrase: &[String], whole: bool) -> bool {
    let phrase = &phrase[..phrase.len().min(64)];
    let Some((last, before)) = phrase.split_last() else { return false };
    // Bit n says that the words up to number n stand right before this place.
    let (mut open, mut found) = (0_u64, false);
    words::split(text, |word| {
        if !found {
            let here = before.iter().enumerate().fold(0, |all, (n, one)| all | u64::from(one == word) << n);
            let ends = if whole { word == last } else { word.starts_with(last.as_str()) };
            open = (open << 1 | 1) & (here | u64::from(ends) << before.len());
            found = open >> before.len() & 1 == 1;
        }
    });
    found
}

/// Which mails were compared with a phrase, and whether they have it.
type Compared = (Query, HashMap<u32, bool>);

/// What a search knows beyond the word index. It stays while the person goes on with the same search.
#[derive(Default)]
pub struct Sure {
    compared: Vec<Compared>,
    /// Mails whose text is not here, of which the mail service says that they fit, and the ones that fit what the sentence means.
    told: Vec<u32>,
    close: Vec<u32>,
}

impl Sure {
    /// The mail service found this one, by the words or by what they mean.
    pub fn tell(&mut self, mail: u32, means: bool) {
        if means { self.close.push(mail) } else { self.told.push(mail) }
    }

    /// Another search begins.
    pub fn forget_told(&mut self) {
        self.told.clear();
        self.close.clear();
    }

    /// These mails have another text now.
    pub fn forget(&mut self, mails: &[u32]) {
        self.compared.iter_mut().for_each(|(_, known)| mails.iter().for_each(|mail| _ = known.remove(mail)));
    }

    /// Reads the mails that have all words of a phrase, newest first, until `time` is over. Says whether some are left.
    fn compare(&mut self, find: &Find, query: &Query, mails: impl FnOnce(&Bits) -> Vec<u32>, read: Read, time: Duration) -> bool {
        let since = Instant::now();
        let mut phrases = vec![];
        phrases_of(query, &mut phrases);
        let mut before = std::mem::take(&mut self.compared);
        for phrase in &phrases {
            let same = before.iter().position(|(one, _)| one == *phrase).map(|at| before.swap_remove(at));
            // Whoever types on asks for less with each key, so what did not fit before does not fit now.
            self.compared.push(same.unwrap_or_else(|| {
                let without = before.iter().find(|(one, _)| goes_on(one, phrase)).map(|(_, known)| known.iter().filter(|(_, has)| !**has).map(|(mail, _)| (*mail, false)).collect());
                ((*phrase).clone(), without.unwrap_or_default())
            }));
        }
        if phrases.is_empty() {
            return false;
        }
        let mut each: Vec<(Bits, &mut Compared)> = self.compared.iter_mut().map(|one| (find.look(&one.0), one)).collect();
        for mail in mails(&find.look(query)) {
            for (_, (phrase, known)) in each.iter_mut().filter(|(own, _)| own.has(mail)) {
                if let Entry::Vacant(new) = known.entry(mail) {
                    new.insert(has(phrase, mail, read));
                    if since.elapsed() >= time {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// Whether a phrase is an earlier one with more behind it, so that it only stands where that one does.
fn goes_on(earlier: &Query, phrase: &Query) -> bool {
    let (Query::Phrase { words: old, whole: false, parts, .. }, Query::Phrase { words: new, parts: same, .. }) = (earlier, phrase) else { return false };
    let Some((last, before)) = old.split_last() else { return false };
    parts == same && new.len() <= 64 && new.starts_with(before) && new.get(before.len()).is_some_and(|word| word.starts_with(last.as_str()))
}

fn has(phrase: &Query, mail: u32, read: Read) -> bool {
    let Query::Phrase { words, whole, parts, .. } = phrase else { return false };
    let any = |body: bool| read(mail, body).iter().any(|(part, text)| part & parts != 0 && stands(text, words, *whole));
    any(false) || parts & words::BODY != 0 && any(true)
}

fn phrases_of<'a>(query: &'a Query, phrases: &mut Vec<&'a Query>) {
    match query {
        Query::All(parts) | Query::Any(parts) => parts.iter().for_each(|part| phrases_of(part, phrases)),
        Query::Phrase { .. } if !phrases.contains(&query) => phrases.push(query),
        _ => {}
    }
}

/// Where mails are looked up.
struct Find<'a> {
    words: &'a Words,
    len: usize,
    filter: &'a dyn Fn(Filter) -> Bits,
    place: &'a dyn Fn(&str) -> Option<Filter>,
    /// Without it a phrase finds every mail that has its words, in any order.
    sure: Option<&'a Sure>,
}

impl Find<'_> {
    fn look(&self, query: &Query) -> Bits {
        match query {
            Query::All(parts) | Query::Any(parts) => {
                let mut found = parts.iter().map(|part| self.look(part));
                let first = found.next().unwrap_or_default();
                let and = matches!(query, Query::All(_));
                found.fold(first, |mut all, one| {
                    if and { all.and(&one) } else { all.or(&one) }
                    all
                })
            }
            Query::Word { word, whole, parts } => {
                let mut found = Bits::new(self.len);
                self.words.find(word, *whole, *parts, &mut found);
                self.told(&mut found);
                found
            }
            Query::Phrase { words, whole, parts, .. } => {
                let mut found = Bits::new(self.len);
                if let Some(sure) = self.sure {
                    let known = sure.compared.iter().find(|(phrase, _)| phrase == query);
                    known.into_iter().flat_map(|(_, known)| known).filter(|(_, has)| **has).for_each(|(mail, _)| found.set(*mail));
                    self.told(&mut found);
                    return found;
                }
                for (n, word) in words.iter().enumerate() {
                    let mut one = Bits::new(self.len);
                    self.words.find(word, *whole || n + 1 < words.len(), *parts, &mut one);
                    if n == 0 { found = one } else { found.and(&one) }
                }
                found
            }
            Query::Flag { flag, set: true } => (self.filter)(Filter { all: *flag, none: GONE, ..Filter::default() }),
            Query::Flag { flag, set: false } => (self.filter)(Filter { none: GONE | *flag, ..Filter::default() }),
            Query::In(name) => (self.place)(name).map_or_else(|| Bits::new(self.len), self.filter),
            Query::Since(since) => (self.filter)(Filter { since: *since, none: GONE, ..Filter::default() }),
            Query::Before(before) => (self.filter)(Filter { before: *before, none: GONE, ..Filter::default() }),
        }
    }

    fn told(&self, found: &mut Bits) {
        self.sure.iter().flat_map(|sure| &sure.told).for_each(|mail| found.set(*mail));
    }
}

fn find(query: &Query, index: &Index, words: &Words, context: &Context, sure: Option<&Sure>) -> Bits {
    Find { words, len: index.len(), filter: &|filter| index.select(&filter), place: context.place, sure }.look(query)
}

/// The ones among these mails that have the words of a query. Whatever else it asks for finds nothing.
pub fn in_words(query: &Query, words: &Words, mails: &[u32], read: Read) -> Vec<u32> {
    let len = mails.iter().max().map_or(0, |last| *last as usize + 1);
    let mut find = Find { words, len, filter: &|_| Bits::new(len), place: &|_| None, sure: None };
    let mut sure = Sure::default();
    sure.compare(&find, query, |found| mails.iter().copied().filter(|mail| found.has(*mail)).collect(), read, Duration::MAX);
    find.sure = Some(&sure);
    let found = find.look(query);
    mails.iter().copied().filter(|mail| found.has(*mail)).collect()
}

/// The words to mark in subject and preview, each as the beginning of a word there. One with a space after it is only marked as a whole word.
fn marks(query: &Query, exact: bool, marked: &mut Vec<String>) {
    match query {
        Query::All(parts) | Query::Any(parts) => parts.iter().for_each(|part| marks(part, exact, marked)),
        Query::Word { word, parts, whole } if parts & (words::SUBJECT | words::BODY) != 0 && !marked.contains(word) => {
            marked.push(if *whole && exact { format!("{word} ") } else { word.clone() });
        }
        Query::Phrase { words, parts, .. } if parts & (words::SUBJECT | words::BODY) != 0 => {
            words.iter().for_each(|word| if !marked.contains(word) { marked.push(word.clone()) });
        }
        _ => {}
    }
}

fn names_a_place(query: &Query) -> bool {
    match query {
        Query::All(parts) | Query::Any(parts) => parts.iter().any(names_a_place),
        other => matches!(other, Query::In(_)),
    }
}

/// What a search found.
#[derive(Default)]
pub struct Hits {
    pub rows: Vec<Row>,
    /// From this row on the mails do not have the words that were typed. They fit what the sentence means, and this is how it was understood.
    pub alike: Option<(usize, String)>,
    /// The words to mark in subject and preview.
    pub marks: Vec<String>,
    /// Some mails have all words of a phrase and were not compared with it yet. The same search again goes on with them.
    pub is_left: bool,
}

/// A search that is written as a sentence, among `len` mails. Senders and receivers are only taken for such when there is mail with them.
pub fn asked(text: &str, len: usize, words: &Words, context: &Context) -> Option<ask::Asked> {
    ask::read(text, context, |word, part| {
        let mut any = Bits::new(len);
        words.find(word, false, part, &mut any);
        any.count() > 0
    })
}

/// The mails that a sentence is about. When none has everything, and it says at least three things, one of them may be missing.
fn about(asked: &ask::Asked, index: &Index, words: &Words, context: &Context, shown: &Bits) -> Bits {
    let mut must = shown.clone();
    asked.must.iter().for_each(|one| must.and(&find(one, index, words, context, None)));
    let each: Vec<Bits> = asked.about.iter().map(|one| find(one, index, words, context, None)).collect();
    let without = |out: usize| {
        let mut all = must.clone();
        each.iter().enumerate().filter(|(n, _)| *n != out).for_each(|(_, one)| all.and(one));
        all
    };
    let mut found = without(usize::MAX);
    if each.len() > 2 && found.count() == 0 {
        (0..each.len()).for_each(|out| found.or(&without(out)));
    }
    found
}

/// The conversations that fit what was typed, and under them the ones that fit what it means. `None` when there is nothing to look for yet. Trash
/// and Spam are left out unless the person names a place. Phrases are compared with the texts of the mails for as long as `time` says.
pub fn search(text: &str, index: &mut Index, words: &Words, context: &Context, sure: &mut Sure, read: Read, time: Duration) -> Option<Hits> {
    let query = parse(text, context)?;
    let none = if names_a_place(&query) { GONE } else { Filter::default().none };
    let shown = index.select(&Filter { none, account: context.account, ..Filter::default() });
    index.sort();
    let is_left = {
        let find = Find { words, len: index.len(), filter: &|filter| index.select(&filter), place: context.place, sure: None };
        sure.compare(&find, &query, |found| index.newest(|mail| found.has(mail) && shown.has(mail)), read, time)
    };
    let mut found = find(&query, index, words, context, Some(sure));
    found.and(&shown);
    let mut hits = Hits { rows: index.rows(&found, &shown), is_left, ..Hits::default() };
    marks(&query, false, &mut hits.marks);
    if let Some(asked) = asked(text, index.len(), words, context) {
        let mut close = about(&asked, index, words, context, &shown);
        sure.close.iter().filter(|mail| shown.has(**mail)).for_each(|mail| close.set(*mail));
        let mut there = Bits::new(index.len());
        hits.rows.iter().for_each(|row| there.set(row.thread));
        let from = hits.rows.len();
        if close.count() > 0 {
            hits.rows.extend(index.rows(&close, &shown).into_iter().filter(|row| !there.has(row.thread)));
        }
        if hits.rows.len() > from {
            hits.alike = Some((from, asked.said.join(" \u{b7} ")));
            asked.about.iter().for_each(|one| marks(one, true, &mut hits.marks));
        }
    }
    Some(hits)
}

/// The single mails from others that fit, the ones in Trash too. For a rule, which has to do with mails and not with conversations.
pub fn mails(text: &str, index: &Index, words: &Words, context: &Context, read: Read) -> Vec<u32> {
    let Some(query) = parse(text, context) else { return vec![] };
    let shown = index.select(&Filter { none: GONE | SPAM | SENT | DRAFT, account: context.account, ..Filter::default() });
    let all = |found: &Bits| (0..index.len() as u32).filter(|mail| found.has(*mail) && shown.has(*mail)).collect();
    let mut sure = Sure::default();
    let find = Find { words, len: index.len(), filter: &|filter| index.select(&filter), place: context.place, sure: None };
    sure.compare(&find, &query, all, read, Duration::MAX);
    all(&Find { sure: Some(&sure), ..find }.look(&query))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> String {
        // 22 December 2026, 07:00 in Jakarta
        let context = Context { now: 1_797_897_600, offset: &|_| 7 * 3600, account: None, place: &|_| None };
        fn show(q: &Query) -> String {
            let list = |parts: &[Query], with: &str| format!("({})", parts.iter().map(show).collect::<Vec<_>>().join(with));
            match q {
                Query::All(p) => list(p, " & "),
                Query::Any(p) => list(p, " | "),
                Query::Word { word, whole, parts } => format!("{word}{}{}", if *whole { "" } else { "*" }, if *parts == 15 { String::new() } else { format!("@{parts}") }),
                Query::Phrase { words, whole, parts, .. } => format!("\"{}\"{}{}", words.join(" "), if *whole { "" } else { "*" }, if *parts == 15 { String::new() } else { format!("@{parts}") }),
                Query::Flag { flag, set } => format!("{}{flag}", if *set { '+' } else { '-' }),
                Query::In(name) => format!("in {name}"),
                Query::Since(t) => format!(">={t}"),
                Query::Before(t) => format!("<{t}"),
            }
        }
        parse(text, &context).as_ref().map_or_else(|| "nothing".into(), show)
    }

    /// Somebody can paste anything into the search field.
    #[test]
    fn a_text_full_of_brackets_is_read_to_its_end() {
        let context = Context { now: 1_798_170_000, offset: &|_| 0, account: None, place: &|_| None };
        let deep = std::thread::Builder::new().stack_size(512 << 10).spawn(move || {
            let context = Context { now: 1_798_170_000, offset: &|_| 0, account: None, place: &|_| None };
            assert_eq!(parse(&"(".repeat(200_000), &context), None);
            assert!(parse(&format!("{}invoice", "(a b ".repeat(50_000)), &context).is_some());
        });
        deep.unwrap().join().unwrap();
        assert_eq!(parse("((invoice))", &context), parse("invoice", &context));
        assert_eq!(parse("(a or b) (c or d)", &context), parse("(a or b) and (c or d)", &context));
    }

    #[test]
    fn reads_what_edison_reads() {
        for (text, want) in [
            ("invoice", "invoice*"),
            ("invoice glass", "(invoice* & glass*)"),
            ("a OR b c", "((a* | b*) & c*)"),
            ("a and (b or c)", "(a* & (b* | c*))"),
            ("from:budi@mail.example", "\"budi mail example\"*@1"),
            ("FROM: budi to:\"Shop Book\"", "(budi*@1 & \"shop book\"*@2)"),
            ("subject:stock", "stock@4"),
            ("is:unread has:attachment is:unstarred", "(+1 & +4 & -2)"),
            ("in:\"Kerja Besar\" x", "(in Kerja Besar & x*)"),
            ("since:2026-12-01", ">=1796058000"),
            ("before:01/12/2026", "<1796058000"),
            ("after:12/26", ">=1796058000"),
            ("since:today", ">=1797872400"),
            ("since:yesterday", ">=1797786000"),
            // brackets after a name count for everything in them
            ("from:(ana or budi)", "(ana*@1 | budi*@1)"),
            ("from:(ana or budi) invoice", "((ana*@1 | budi*@1) & invoice*)"),
            ("subject:(stock list)", "(stock@4 & list@4)"),
            ("from:(ana to:budi)", "(ana*@1 & budi*@2)"),
            // no such day
            ("since:31/02/2026", "nothing"),
            ("before:29/02/2027", "nothing"),
            ("since:31/04/2026", "nothing"),
            // half typed, or not meant as a command
            ("from:(", "nothing"),
            ("from:(ana", "ana*@1"),
            ("", "nothing"),
            ("from:", "nothing"),
            ("from: ", "nothing"),
            ("budi from:", "budi*"),
            ("(budi", "budi*"),
            ("budi) shop", "(budi* & shop*)"),
            ("\"two word", "\"two word\"*"),
            ("subject:\"two words\"", "\"two words\"@4"),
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
    fn a_sentence_finds_what_it_means() {
        use crate::index::Mail;
        let dir = std::env::temp_dir().join(format!("asked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let words = Words::open(&dir).unwrap();
        let mut index = Index::default();
        // 22 December 2026, 07:00 in Jakarta, and days before it.
        let now = 1_797_897_600;
        for (n, (from, subject, ago)) in [
            ("budi", "Receipt of your hotel in Bali", 400), ("shop", "kuitansi hotel bali tahun lalu", 3), ("budi", "Kwitansi penginapan Bali", 380),
            ("anna", "Receipt of the hotel in Bali", 5), ("shop", "A bill for billiards", 9), ("anna", "Faktur", 20),
        ].into_iter().enumerate() {
            index.put(&Mail { id: n as u32, account: 0, thread: n as u64, date: now - ago * 86_400, flags: UNREAD, labels: vec![] });
            words.add(n as u32, &[(words::FROM, from), (words::SUBJECT, subject)]);
        }
        let context = Context { now, offset: &|_| 7 * 3600, account: None, place: &|_| None };
        let mut look = |text: &str| {
            let hits = search(text, &mut index, &words, &context, &mut Sure::default(), &|_, _| vec![], Duration::MAX).unwrap();
            (hits.rows.iter().map(|row| row.mail).collect::<Vec<_>>(), hits.alike.map(|(from, _)| from), hits.marks)
        };
        // Whoever typed the very words of a mail finds it first, and then the receipts of last year.
        let (rows, from, marks) = look("kuitansi hotel bali tahun lalu");
        assert_eq!((rows, from), (vec![1, 2, 0], Some(1)));
        assert!(marks.contains(&"hotel".into()) && marks.contains(&"receipt ".into()), "{marks:?}");
        assert_eq!(look("receipt hotel from budi").0, [2, 0]);
        assert_eq!(look("bill"), (vec![4, 5], Some(1), look("bill").2));
        // Nothing has all four, so one may be missing.
        assert_eq!(look("receipt hotel bali garansi").0, [1, 3, 2, 0]);
        // The language of commands means what it says.
        assert_eq!((look("subject:invoice").0, look("\"invoice\"").0, look("bali").1), (vec![], vec![], None));
        let asked = asked("tagihan dari budi tahun lalu dengan lampiran", 6, &words, &context).unwrap();
        assert!(asked.written().starts_with("from:budi after:1735664400 before:1767200400 has:attachment (tagihan OR "), "{}", asked.written());
        // Our own parser reads the same from it.
        let Some(Query::All(again)) = parse(&asked.written(), &context) else { panic!("{}", asked.written()) };
        assert_eq!(again[1..4], asked.must[1..]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_day_begins_by_its_own_clock() {
        // New York: five hours behind in winter, four from 8 March to 1 November 2026, when the clocks change at two in the night.
        let offset = |time: u32| if (1_772_953_200..1_793_512_800).contains(&time) { -4 * 3600 } else { -5 * 3600 };
        // Berlin, and Lord Howe Island, which changes by half an hour.
        let berlin = |time: u32| if (1_774_746_000..1_792_890_000).contains(&time) { 2 * 3600 } else { 3600 };
        let island = |time: u32| if (1_775_314_800..1_790_996_400).contains(&time) { 37_800 } else { 39_600 };
        // 22 December 2026, about noon in Greenwich.
        let day = |text: &str, offset: &dyn Fn(u32) -> i32| match parse(text, &Context { now: 1_797_940_800, offset, account: None, place: &|_| None }) {
            Some(Query::Before(at) | Query::Since(at)) => i64::from(at),
            other => panic!("{other:?}"),
        };
        let greenwich = |year, month, date| days(year, month, date) * 86_400;
        for (text, year, month, date, hours) in [
            ("before:2026-07-01", 2026, 7, 1, 4), ("since:2026-12-01", 2026, 12, 1, 5), ("before:2026-03-08", 2026, 3, 8, 5), ("before:2026-03-09", 2026, 3, 9, 4),
            ("before:2026-11-01", 2026, 11, 1, 4), ("before:2026-11-02", 2026, 11, 2, 5), ("since:today", 2026, 12, 22, 5),
        ] {
            assert_eq!(day(text, &offset), greenwich(year, month, date) + hours * 3600, "{text}");
        }
        for (text, month, date, hours) in [("before:2026-07-01", 7, 1, 2), ("before:2026-03-29", 3, 29, 1), ("before:2026-03-30", 3, 30, 2), ("before:2026-10-25", 10, 25, 2), ("before:2026-10-26", 10, 26, 1)] {
            assert_eq!(day(text, &berlin), greenwich(2026, month, date) - hours * 3600, "{text}");
        }
        assert_eq!([day("before:2026-07-01", &island), day("before:2026-12-01", &island)], [greenwich(2026, 7, 1) - 37_800, greenwich(2026, 12, 1) - 39_600]);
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
        let context = Context { now: 86_400, offset: &|_| 0, account: None, place: &place };
        let mut look = |text: &str| search(text, &mut index, &words, &context, &mut Sure::default(), &|_, _| vec![], Duration::MAX).map(|hits| hits.rows.iter().map(|r| r.mail).collect::<Vec<_>>());
        for (text, want) in [
            ("glass", vec![0]), ("stock", vec![1, 0]), ("stock from:budi", vec![0]), ("meeting or box", vec![2, 1]), ("budi (meeting OR glass)", vec![2, 0]),
            ("is:unread", vec![0]), ("is:read stock", vec![1]), ("has:attachment", vec![1]), ("in:trash glass", vec![3]), ("in:trash", vec![3]),
            // What means the same comes under what was typed: "stock" is a sentence of one word.
            ("meet", vec![2]), ("rapat", vec![2]), ("rapat dari budi", vec![2]), ("pertemuan stok kaca", vec![0]), ("pertemuan kaca", vec![]), ("in:nowhere", vec![]), ("subject:sto", vec![]), ("subject:stock", vec![1, 0]), ("since:1970", vec![2, 1, 0]), ("before:1970", vec![]),
        ] {
            assert_eq!(look(text), Some(want), "{text}");
        }
        assert_eq!(look("  "), None);
        index.put(&Mail { id: 9, account: 1, thread: 0, date: 900, flags: INBOX, labels: vec![] });
        words.add(9, &[(words::SUBJECT, "glass")]);
        for (account, want) in [(None, vec![9, 0]), (Some(1), vec![9]), (Some(2), vec![])] {
            let rows = search("glass", &mut index, &words, &Context { account, ..context }, &mut Sure::default(), &|_, _| vec![], Duration::MAX).unwrap().rows;
            assert_eq!(rows.iter().map(|r| r.mail).collect::<Vec<_>>(), want);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn a_phrase_stands_as_it_is_written() {
        use crate::index::Mail;
        let is = |text: &str, phrase: &[&str], whole| stands(text, &phrase.iter().map(|word| word.to_string()).collect::<Vec<_>>(), whole);
        assert!(is("The Pump-Caps are here", &["pump", "caps"], true) && is("pump pump caps", &["pump", "caps"], true) && is("a a b a a c", &["a", "a", "c"], true));
        assert!(is("pump capsules", &["pump", "caps"], false) && !is("pump capsules", &["pump", "caps"], true) && !is("caps for the pump", &["pump", "caps"], false));

        let dir = std::env::temp_dir().join(format!("phrase-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let words = Words::open(&dir).unwrap();
        let mut index = Index::default();
        let mails = [
            ("Anna <anna@shop.example>", "Order", "New pump caps came in"), ("Budi <budi@mail.example>", "Order", "The caps for the pump are here"),
            ("Budi <budi@mail.example>", "Pump caps", "See the picture"), ("Mail <example@anna.shop>", "Caps", "One pump"), ("Budi <budi@mail.example>", "\u{4f1a}\u{8b70}\u{8cc7}\u{6599}", "\u{8cc7}\u{4f1a}"),
        ];
        let put = |index: &mut Index, n: usize| index.put(&Mail { id: n as u32, account: 0, thread: n as u64, date: 100 + n as u32, flags: 0, labels: vec![] });
        for (n, (from, subject, body)) in mails.into_iter().enumerate() {
            put(&mut index, n);
            words.add(n as u32, &[(words::FROM, from), (words::SUBJECT, subject), (words::BODY, body)]);
        }
        let read = |mail: u32, body: bool| {
            let (from, subject, text) = mails[mail as usize];
            if body { vec![(words::BODY, text.into())] } else { vec![(words::FROM, from.into()), (words::SUBJECT, subject.into())] }
        };
        let context = Context { now: 86_400, offset: &|_| 0, account: None, place: &|_| None };
        let rows = |hits: Hits| hits.rows.iter().map(|row| row.mail).collect::<Vec<_>>();
        for (text, want) in [
            ("pump caps", vec![3, 2, 1, 0]), ("\"pump caps\"", vec![2, 0]), ("\"pump ca", vec![2, 0]), ("\"caps pump\"", vec![]), ("subject:\"pump caps\"", vec![2]),
            ("\"pump caps\" from:anna", vec![0]), ("\"pump caps\" or picture or here", vec![2, 1, 0]), ("\"pump caps\" or \"for the pump\"", vec![2, 1, 0]),
            ("from:anna@shop.example", vec![0]), ("anna@shop", vec![3, 0]), ("\u{8cc7}\u{6599}", vec![4]), ("\u{6599}\u{8cc7}", vec![]),
        ] {
            assert_eq!(rows(search(text, &mut index, &words, &context, &mut Sure::default(), &read, Duration::MAX).unwrap()), want, "{text}");
            assert_eq!(super::mails(text, &index, &words, &context, &read), want.into_iter().rev().collect::<Vec<_>>(), "{text}");
        }

        // Without time it looks at one mail, says that others are left, and goes on with those.
        let (mut sure, seen) = (Sure::default(), std::cell::RefCell::new(vec![]));
        let looks = |mail: u32, body: bool| {
            if !body {
                seen.borrow_mut().push(mail);
            }
            read(mail, body)
        };
        for (want, left) in [(vec![], true), (vec![2], true), (vec![2], true), (vec![2, 0], true), (vec![2, 0], false)] {
            let hits = search("\"pump caps\"", &mut index, &words, &context, &mut sure, &looks, Duration::ZERO).unwrap();
            assert_eq!((hits.is_left, rows(hits)), (left, want));
        }
        assert_eq!(*seen.borrow(), [3, 2, 1, 0]);

        // Whoever types on asks only the mails that may still fit.
        for (text, want, asked) in [("\"pump c", vec![2, 0], vec![3, 2, 1, 0]), ("\"pump ca", vec![2, 0], vec![2, 0]), ("\"pump caps c", vec![0], vec![2, 0])] {
            seen.borrow_mut().clear();
            assert_eq!(rows(search(text, &mut index, &words, &context, &mut sure, &looks, Duration::MAX).unwrap()), want, "{text}");
            assert_eq!(*seen.borrow(), asked, "{text}");
        }
        search("\"pump caps\"", &mut index, &words, &context, &mut sure, &looks, Duration::MAX).unwrap();
        seen.borrow_mut().clear();

        // A mail whose text is not here is found because its service says so, and only where everything else fits too.
        put(&mut index, 9);
        sure.tell(9, false);
        for (text, want) in [("\"pump caps\"", vec![9, 2, 0]), ("\"pump caps\" is:unread", vec![])] {
            assert_eq!(rows(search(text, &mut index, &words, &context, &mut sure, &looks, Duration::MAX).unwrap()), want, "{text}");
        }
        assert!(seen.borrow().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
