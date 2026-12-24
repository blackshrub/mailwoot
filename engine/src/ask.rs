//! Reads what a person types as a sentence, in English or Indonesian: "the receipt of the hotel in Bali last year", "tagihan listrik dari Budi bulan
//! lalu". Times become days, names become senders, small words are left out, and every other word also stands for the ones that mean the same.
//!
//! What means the same is in `meaning.txt`, one word on each line, in the order of the alphabet. `tools/meaning.py` makes it. The program only looks
//! lines up in it, so this costs no memory and no time to speak of, and nothing is sent anywhere.
use crate::index::{FILES, FLAGGED, SENT, UNREAD};
use crate::query::{Context, Query, days, today};
use crate::when;
use crate::words::{ANYWHERE, FROM, TO, split};
use std::fmt::Write;

static MEANING: &str = include_str!("meaning.txt");

/// A sentence, taken apart. A mail has to fit all of `must`. Of `about` one may be missing when no mail has them all.
#[derive(Debug, Default, PartialEq)]
pub struct Asked {
    pub must: Vec<Query>,
    pub about: Vec<Query>,
    /// How it was understood, for the person: "Similar words: receipt, nota \u{b7} from Budi \u{b7} in 2025".
    pub said: Vec<String>,
}

/// A sentence with more words than this is a text that was pasted.
const LONG: usize = 12;

impl Asked {
    /// The same in the language of commands, which Gmail reads too, and our own parser for the other services.
    pub fn written(&self) -> String {
        fn write(query: &Query, out: &mut String) {
            match query {
                Query::Any(any) => {
                    for (n, one) in any.iter().enumerate() {
                        out.push_str(if n == 0 { "(" } else { " OR " });
                        write(one, out);
                    }
                    out.push(')');
                }
                Query::All(all) => {
                    out.push('(');
                    all.iter().for_each(|one| write(one, out));
                    out.push(')');
                }
                Query::Word { word, parts, .. } => {
                    out.push_str(match *parts { FROM => "from:", TO => "to:", _ => "" });
                    out.push_str(word);
                }
                Query::Phrase { typed, parts, .. } => {
                    out.push_str(match *parts { FROM => "from:", TO => "to:", _ => "" });
                    out.push_str(&format!("\"{typed}\""));
                }
                Query::Flag { flag, .. } => out.push_str(match *flag { UNREAD => "is:unread", FILES => "has:attachment", FLAGGED => "is:starred", _ => "in:sent" }),
                Query::Since(at) => drop(write!(out, "after:{at}")),
                Query::Before(at) => drop(write!(out, "before:{at}")),
                Query::In(_) => {}
            }
            out.push(' ');
        }
        let mut out = String::new();
        self.must.iter().chain(&self.about).for_each(|one| write(one, &mut out));
        out.trim_end().replace("  ", " ").replace(" )", ")")
    }
}

/// Words that say nothing about the mail. Most of them stand in nearly every mail.
const SMALL: &str = " a about all am an and any are as at be been but by can could did do does email emails find for from get give got had has have he her him his i in into is it its list
 look mail mails me message messages mine my of on or our please search she show some that the their them there these they this those to us was we were what when where which who whom with
 would you your
 ada adalah aku anda apa apakah atau bagi bagian beberapa buat cari carikan dalam dan dari dengan di dia dong email itu ini kami kan karena ke kepada ketika kita kok lagi mana mengenai milik
 mereka mohon nya oleh pada para pernah pesan punya saja sama saya se seputar sih soal sudah surat surel tampilkan telah tentang terkait tolong tunjukkan untuk waktu ya yang ";

const MONTHS: [&str; 24] = [
    "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december", //
    "januari", "februari", "maret", "april", "mei", "juni", "juli", "agustus", "september", "oktober", "november", "desember",
];

const NUMBERS: [&str; 24] =
    ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "satu", "dua", "tiga", "empat", "lima", "enam", "tujuh", "delapan", "sembilan", "sepuluh", "sebelas", "belas"];

fn is(word: &str, list: &str) -> bool {
    list.split_ascii_whitespace().any(|one| one == word)
}

fn number(word: &str) -> Option<i64> {
    word.parse().ok().filter(|n| (1..1000).contains(n)).or_else(|| NUMBERS[..23].iter().position(|one| *one == word).map(|n| n as i64 % 12 + 1))
}

/// Days, weeks, months or years, in both languages.
fn unit(word: &str) -> Option<char> {
    let all = [('d', "day days hari"), ('w', "week weeks minggu pekan"), ('m', "month months bulan"), ('y', "year years tahun")];
    all.into_iter().find(|(_, words)| is(word, words)).map(|(unit, _)| unit)
}

/// From one day up to but not including another.
type Span = (i64, i64);

/// The day, week, month or year that lies `back` of them before today.
fn past(unit: char, back: i64, today: i64) -> Span {
    let (year, month) = month_of(today);
    match unit {
        'd' => (today - back, today - back + 1),
        // 1 January 1970 was a Thursday, and a week begins on Monday.
        'w' => {
            let monday = today - (today + 3).rem_euclid(7) - 7 * back;
            (monday, monday + 7)
        }
        'm' => whole_month(year, month - back),
        _ => (days(year - back, 1, 1), days(year - back + 1, 1, 1)),
    }
}

fn month_of(today: i64) -> (i64, i64) {
    let year = (1970..).find(|year| days(year + 1, 1, 1) > today).expect("the years go on");
    (year, (1..=12).rev().find(|month| days(year, *month, 1) <= today).unwrap_or(1))
}

/// A month, also one that is counted over the edge of its year.
fn whole_month(year: i64, month: i64) -> Span {
    let first = |n: i64| days(n.div_euclid(12), n.rem_euclid(12) + 1, 1);
    let n = year * 12 + month - 1;
    (first(n), first(n + 1))
}

/// A time at the start of `words`: how many of them it takes, and its days.
fn time(words: &[&str], today: i64) -> Option<(usize, Span)> {
    let at = |n: usize| words.get(n).copied().unwrap_or_default();
    let (now_year, now_month) = month_of(today);
    // "ago" in both languages, which may be two words.
    let ago = |n: usize| match (at(n), at(n + 1)) {
        ("ago" | "lalu" | "kemarin", _) => Some(1),
        ("yang", "lalu") => Some(2),
        _ => None,
    };
    match (at(0), at(1)) {
        ("today", _) => return Some((1, past('d', 0, today))),
        ("hari", "ini") => return Some((2, past('d', 0, today))),
        ("yesterday" | "kemarin", _) => return Some((1, past('d', 1, today))),
        _ => {}
    }
    if let ("this" | "last" | "past" | "previous", Some(unit)) = (at(0), unit(at(1))) {
        return Some((2, past(unit, i64::from(at(0) != "this"), today)));
    }
    // "the last 3 weeks", "3 minggu terakhir": up to now.
    let up_to_now = |count: i64, unit: char| (past(unit, 0, today).0.min(today) - count * match unit { 'd' => 1, 'w' => 7, 'm' => 30, _ => 365 }, today + 1);
    if let ("last" | "past", Some(count), Some(unit)) = (at(0), number(at(1)), unit(at(2))) {
        return Some((3, up_to_now(count, unit)));
    }
    if let (Some(count), Some(unit)) = (number(at(0)), unit(at(1))) {
        if at(2) == "terakhir" {
            return Some((3, up_to_now(count, unit)));
        }
        if let Some(more) = ago(2) {
            // Who says "three weeks ago" does not mean a certain Monday.
            return Some((2 + more, if unit == 'w' { (today - 7 * count - 4, today - 7 * count + 4) } else { past(unit, count, today) }));
        }
    }
    if let Some(unit) = unit(at(0)) {
        if at(1) == "ini" {
            return Some((2, past(unit, 0, today)));
        }
        if let Some(more) = ago(1) {
            return Some((1 + more, past(unit, 1, today)));
        }
    }
    if let Some(unit) = at(0).strip_prefix("se").and_then(unit) && let Some(more) = ago(1) {
        return Some((1 + more, past(unit, 1, today)));
    }
    let year = |n: usize| at(n).parse().ok().filter(|year| at(n).len() == 4 && (1980..=now_year + 1).contains(year));
    let named = usize::from(at(0) == "bulan" || at(0) == "last");
    if let Some(month) = MONTHS.iter().position(|name| *name == at(named)) {
        let (month, next) = (month as i64 % 12 + 1, named + 1);
        // Without a year it is the last one that there was.
        let latest = if month > now_month { now_year - 1 } else { now_year };
        if let Some(year) = year(next) {
            return Some((next + 1, whole_month(year, month)));
        }
        return Some(match (at(next), at(next + 1)) {
            ("last", "year") | ("tahun", "lalu" | "kemarin") => (next + 2, whole_month(now_year - 1, month)),
            ("this", "year") | ("tahun", "ini") => (next + 2, whole_month(now_year, month)),
            ("lalu" | "kemarin", _) => (next + 1, whole_month(latest, month)),
            // "may" and "march" are ordinary words too, and only a month where the words before them say so.
            _ if is(at(named), "may march") && named == 0 => return None,
            _ => (next, whole_month(latest, month)),
        });
    }
    if at(0) == "tahun" && let Some(year) = year(1) {
        return Some((2, (days(year, 1, 1), days(year + 1, 1, 1))));
    }
    None
}

/// The words that mean the same as this one.
pub fn same(word: &str) -> impl Iterator<Item = &'static str> {
    let (mut from, mut to) = (0, MEANING.len());
    while from < to {
        let middle = usize::midpoint(from, to);
        let start = MEANING.as_bytes()[..middle].iter().rposition(|sign| *sign == b'\n').map_or(0, |at| at + 1);
        let line = MEANING[start..].lines().next().unwrap_or_default();
        let (first, rest) = line.split_once(' ').unwrap_or((line, ""));
        match first.cmp(word) {
            std::cmp::Ordering::Equal => return rest.split_ascii_whitespace(),
            std::cmp::Ordering::Less => from = start + line.len() + 1,
            std::cmp::Ordering::Greater => to = start,
        }
    }
    "".split_ascii_whitespace()
}

/// The word itself or one that means the same. Indonesian hangs small words onto others: "tiketnya" is the ticket.
fn meant(word: &str) -> Query {
    let short = ["nya", "ku", "mu", "s"].into_iter().filter_map(|end| word.strip_suffix(end)).find(|short| short.len() > 3 && same(short).next().is_some());
    let root = if same(word).next().is_some() { None } else { short };
    // Longer words with the same beginning are mostly other forms of it.
    let itself = |word: &str| Query::Word { word: word.into(), whole: word.len() < 4, parts: ANYWHERE };
    let mut any = vec![itself(word)];
    any.extend(root.map(itself));
    any.extend(same(root.unwrap_or(word)).map(|word| Query::Word { word: word.into(), whole: true, parts: ANYWHERE }));
    if any.len() == 1 { any.remove(0) } else { Query::Any(any) }
}

/// What a sentence asks for. `knows` tells whether some mail has a word in that part, so that a sender is only looked for if there is one. `None`
/// when the text is written in the language of commands, or says no more than its words.
pub fn read(text: &str, context: &Context, knows: impl Fn(&str, u8) -> bool) -> Option<Asked> {
    if text.contains([':', '"', '(', ')', '@']) || text.split_whitespace().any(|word| matches!(word, "AND" | "OR")) {
        return None;
    }
    let mut list = vec![];
    split(text, |word| list.push(word.to_string()));
    let all: Vec<&str> = list.iter().map(String::as_str).collect();
    let (today, mut asked, mut n, mut plain) = (today(context), Asked::default(), 0, true);
    let mut alike: Vec<String> = vec![];
    while n < all.len() {
        let (word, rest) = (all[n], &all[n..]);
        let next = rest.get(1).copied().unwrap_or_default();
        // Whole phrases come first.
        let flags: [(&[&str], u16, bool); 15] = [
            (&["belum", "dibaca"], UNREAD, true), (&["belum", "terbaca"], UNREAD, true), (&["unread"], UNREAD, true), //
            (&["saya", "kirim"], SENT, true), (&["i", "sent"], SENT, true), (&["sent", "by", "me"], SENT, true), (&["terkirim"], SENT, true), //
            (&["attachment"], FILES, true), (&["attachments"], FILES, true), (&["attached"], FILES, true), (&["lampiran"], FILES, true), (&["terlampir"], FILES, true), //
            (&["flagged"], FLAGGED, true), (&["starred"], FLAGGED, true), (&["berbintang"], FLAGGED, true),
        ];
        if let Some((words, flag, set)) = flags.into_iter().find(|(words, ..)| rest.starts_with(words)) {
            asked.must.push(Query::Flag { flag, set });
            asked.said.push(match flag { UNREAD => "unread", FILES => "with attachments", FLAGGED => "flagged", _ => "sent by you" }.into());
            (n, plain) = (n + words.len(), false);
            continue;
        }
        let edge = if is(word, "since after sejak setelah sesudah") { '>' } else if is(word, "before until sebelum sampai hingga") { '<' } else { '=' };
        // Here "may" is a month, and a year alone is one too.
        let pointed = edge != '=' || is(word, "in during pada di selama");
        let skip = usize::from(pointed);
        let there = &rest[skip.min(rest.len())..];
        let lone = |year: i64| (1980..=month_of(today).0).contains(&year).then(|| (1, (days(year, 1, 1), days(year + 1, 1, 1))));
        let found = time(there, today).or_else(|| if pointed {
            let first = there.first()?;
            let month = MONTHS.iter().position(|name| name == first).map(|month| month as i64 % 12 + 1);
            let (year, now) = month_of(today);
            month.map(|month| (1, whole_month(if month > now { year - 1 } else { year }, month))).or_else(|| first.parse().ok().and_then(lone))
        } else { None });
        if let Some((took, (from, to))) = found {
            let (since, before) = (if edge == '>' && !is(word, "since sejak") { to } else { from }, if edge == '<' && !is(word, "until sampai hingga") { from } else { to });
            let since = context.second(since).filter(|_| edge != '<');
            let before = context.second(before).filter(|_| edge != '>');
            asked.must.extend(since.map(Query::Since));
            asked.must.extend(before.map(Query::Before));
            asked.said.push(when::span(since, before));
            (n, plain) = (n + skip + took, false);
            continue;
        }
        let part = if is(word, "from by dari oleh") { FROM } else if is(word, "to kepada") { TO } else { 0 };
        if part != 0 && next.len() > 1 && !is(next, SMALL) && knows(next, part) {
            asked.must.push(Query::Word { word: next.into(), whole: false, parts: part });
            asked.said.push(format!("{} {}{}", if part == FROM { "from" } else { "to" }, next[..1].to_uppercase(), &next[1..]));
            (n, plain) = (n + 2, false);
            continue;
        }
        n += 1;
        if is(word, SMALL) {
            plain = false;
            continue;
        }
        // "The report of 2025" may be one that says so, or one that came then.
        if word.len() == 4 && let Some((_, (from, to))) = word.parse().ok().and_then(lone) {
            let came = [context.second(from).map(Query::Since), context.second(to).map(Query::Before)].into_iter().flatten().collect();
            asked.about.push(Query::Any(vec![Query::Word { word: word.into(), whole: true, parts: ANYWHERE }, Query::All(came)]));
        } else {
            asked.about.push(meant(word));
        }
        if let Some(Query::Any(any)) = asked.about.last() {
            plain = false;
            alike.extend(any.iter().find_map(|one| match one { Query::Word { word: other, whole: true, .. } if !other.starts_with(word) && !word.starts_with(&**other) => Some(other.clone()), _ => None }));
        }
    }
    if !alike.is_empty() {
        alike.truncate(3);
        asked.said.insert(0, format!("Similar words: {}", alike.join(", ")));
    }
    // Then it finds what the words themselves have found already.
    if plain || asked.about.len() > LONG || asked.must.is_empty() && asked.about.is_empty() { None } else { Some(asked) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i64, month: i64, day: i64) -> i64 {
        days(year, month, day)
    }

    #[test]
    fn times_are_understood() {
        // A Tuesday.
        let now = day(2026, 12, 22);
        let span = |text: &str| time(&text.split(' ').collect::<Vec<_>>(), now);
        for (text, took, from, to) in [
            ("today", 1, now, now + 1),
            ("hari ini", 2, now, now + 1),
            ("kemarin sore", 1, now - 1, now),
            ("last week", 2, day(2026, 12, 14), day(2026, 12, 21)),
            ("minggu lalu", 2, day(2026, 12, 14), day(2026, 12, 21)),
            ("minggu kemarin", 2, day(2026, 12, 14), day(2026, 12, 21)),
            ("this month", 2, day(2026, 12, 1), day(2027, 1, 1)),
            ("bulan lalu", 2, day(2026, 11, 1), day(2026, 12, 1)),
            ("bulan yang lalu", 3, day(2026, 11, 1), day(2026, 12, 1)),
            ("tahun lalu", 2, day(2025, 1, 1), day(2026, 1, 1)),
            ("last year from", 2, day(2025, 1, 1), day(2026, 1, 1)),
            ("setahun yang lalu", 3, day(2025, 1, 1), day(2026, 1, 1)),
            ("three weeks ago", 3, day(2026, 11, 27), day(2026, 12, 5)),
            ("3 minggu lalu", 3, day(2026, 11, 27), day(2026, 12, 5)),
            ("dua tahun yang lalu", 4, day(2024, 1, 1), day(2025, 1, 1)),
            ("14 months ago", 3, day(2025, 10, 1), day(2025, 11, 1)),
            ("5 hari terakhir", 3, now - 5, now + 1),
            ("last 5 days", 3, now - 5, now + 1),
            ("maret", 1, day(2026, 3, 1), day(2026, 4, 1)),
            ("march 2024 report", 2, day(2024, 3, 1), day(2024, 4, 1)),
            ("bulan mei 2025", 3, day(2025, 5, 1), day(2025, 6, 1)),
            ("maret tahun lalu", 3, day(2025, 3, 1), day(2025, 4, 1)),
            ("desember lalu", 2, day(2026, 12, 1), day(2027, 1, 1)),
            ("last february", 2, day(2026, 2, 1), day(2026, 3, 1)),
            ("tahun 2023", 2, day(2023, 1, 1), day(2024, 1, 1)),
        ] {
            assert_eq!(span(text), Some((took, (from, to))), "{text}");
        }
        for text in ["may", "march with us", "hotel", "last", "3 tickets", "week", "bulan madu", "2024", ""] {
            assert_eq!(span(text), None, "{text}");
        }
    }

    #[test]
    fn a_sentence_is_taken_apart() {
        let context = Context { now: 1_797_897_600, offset: &|_| 7 * 3600, account: None, place: &|_| None };
        let read = |text: &str| read(text, &context, |word, part| matches!((word, part), ("budi" | "anna", FROM) | ("shop", TO)));
        let firsts = |list: &[Query]| list.iter().map(|one| match one {
            Query::Any(any) => match &any[0] { Query::Word { word, .. } => word.clone(), other => format!("{other:?}") },
            Query::Word { word, parts, .. } => if *parts == ANYWHERE { word.clone() } else { format!("{word}@{parts}") },
            Query::Since(at) => format!(">={at}"),
            Query::Before(at) => format!("<{at}"),
            Query::Flag { flag, .. } => format!("+{flag}"),
            other => format!("{other:?}"),
        }).collect::<Vec<_>>().join(" ");
        for (text, must, about) in [
            ("kuitansi hotel bali tahun lalu", ">=1735664400 <1767200400", "kuitansi hotel bali"),
            ("the receipt of the hotel in Bali last year", ">=1735664400 <1767200400", "receipt hotel bali"),
            ("tagihan listrik dari Budi", "budi@1", "tagihan listrik"),
            ("invoice from Anna before March", "anna@1 <1772298000", "invoice"),
            ("dari hotel", "", "hotel"),
            ("surat yang belum dibaca dari budi", &format!("+{UNREAD} budi@1"), ""),
            ("contract I sent to the shop in 2025", &format!("+{SENT} >=1735664400 <1767200400"), "contract shop"),
            ("kontrak dengan lampiran sejak 2024", &format!("+{FILES} >=1704042000"), "kontrak"),
        ] {
            let asked = read(text).unwrap_or_else(|| panic!("{text} says nothing"));
            assert_eq!((firsts(&asked.must).as_str(), firsts(&asked.about).as_str()), (must, about), "{text}");
        }
        for text in ["", "from:budi", "\"tagihan listrik\"", "a@b.example", "xyzzy", "xyzzy plugh", "stock OR box"] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn words_that_mean_the_same_are_found() {
        for (word, other) in [("invoice", "faktur"), ("gaji", "salary"), ("salary", "gaji"), ("penerbangan", "flight"), ("rapat", "meeting"), ("kontrak", "contract"), ("garansi", "warranty")] {
            assert!(same(word).any(|one| one == other), "{word}: {:?}", same(word).collect::<Vec<_>>());
        }
        for word in ["", "a", "bali", "jakarta", "anna", "monday", "senin", "zzzz", "\n"] {
            assert_eq!(same(word).next(), None, "{word}");
        }
        // Every line can be found, so the file is in the order that the search takes for granted.
        let lines: Vec<&str> = MEANING.lines().collect();
        assert!(lines.len() > 20_000 && lines.is_sorted_by_key(|line| line.split(' ').next()));
        assert!(lines.iter().step_by(97).chain(lines.last()).all(|line| line.split_once(' ').is_some_and(|(word, rest)| same(word).eq(rest.split(' ')))));
        assert!(matches!(meant("tiketnya"), Query::Any(any) if any.len() > 2));
    }
}
