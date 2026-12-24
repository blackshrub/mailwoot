//! Which file of a mail has the words that somebody searched for, and what it says around them.
use crate::line::{Card, Line, cut};
use crate::words::{marked, seek};

/// So many letters stand before the word that was found, and so many after its beginning.
const BEFORE: usize = 24;
const AFTER: usize = 120;

#[derive(Clone, Debug, PartialEq)]
pub struct Cited {
    pub mail: u32,
    pub n: usize,
    pub name: String,
    /// What the file says around the first word that was found. Empty where only its name fits.
    pub words: String,
    /// Where that word begins in it, in bytes.
    pub at: usize,
    /// The words of the search that the file has, one bit each.
    has: u64,
}

/// A mail with the names of its files, one in a line, and what those say that were read.
pub type Filed = (u32, String, Vec<(String, String)>);

/// The files that have the most of the words that were searched for. A file that has only one of three says little when another has them all.
pub fn cited(mails: Vec<Filed>, marks: &[String]) -> Vec<Cited> {
    let mut all = vec![];
    for (mail, names, mut says) in mails {
        for (n, name) in names.lines().enumerate() {
            // Two files can have the same name. They are kept in the order in which they hang on the mail.
            let text = says.iter().position(|(one, _)| one == name).map(|at| says.remove(at).1).unwrap_or_default();
            let (mut has, mut first) = (0, None);
            let every = !0 >> (64 - marks.len().clamp(1, 64));
            seek(&text, marks, |mark, from, _| {
                has |= 1 << mark.min(63);
                first.get_or_insert(from);
                has != every
            });
            let (words, at) = first.map_or_else(Default::default, |from| around(&text, from));
            seek(name, marks, |mark, _, _| {
                has |= 1 << mark.min(63);
                true
            });
            if has != 0 {
                all.push(Cited { mail, n, name: name.into(), words, at, has });
            }
        }
    }
    let most = all.iter().map(|one| one.has.count_ones()).max();
    all.retain(|one| Some(one.has.count_ones()) == most);
    all
}

/// The words around the place `from`, counted in the UTF-16 units that a mark has, in one line, and where that place is in them.
fn around(text: &str, from: usize) -> (String, usize) {
    let mut units = 0;
    let at = text.char_indices().find(|(_, c)| { units += c.len_utf16(); units > from }).map_or(text.len(), |(at, _)| at);
    let mut start = text[..at].char_indices().rev().take(BEFORE).last().map_or(at, |(start, _)| start);
    // It begins with a whole word, if there is one.
    if start > 0 && !text[..start].ends_with(char::is_whitespace) {
        start += text[start..at].find(char::is_whitespace).unwrap_or(0);
    }
    let end = text[at..].char_indices().nth(AFTER).map_or(text.len(), |(end, _)| at + end);
    let line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (before, after) = (line(&text[start..at]), line(&text[at..end]));
    let mut words = String::from(if text[..start].trim().is_empty() { "" } else { "\u{2026}" });
    words += &before;
    if !before.is_empty() && text[..at].ends_with(char::is_whitespace) {
        words.push(' ');
    }
    let at = words.len();
    words += &after;
    if !text[end..].trim().is_empty() {
        words.push('\u{2026}');
    }
    (words, at)
}

impl Cited {
    /// From the word that was found on, for a place with little room.
    pub fn from_word(&self) -> String {
        let more = if self.at > 0 { "\u{2026}" } else { "" };
        format!("{more}{}", &self.words[self.at..])
    }
}

impl Line {
    /// Shows why a search found this conversation: the files that have its words come first, and what one of them says stands in place of how the mail
    /// begins, when it has a word that nothing else on the row shows.
    pub fn cite(&mut self, cited: &[Cited], marks: &[String]) {
        let cards = cited.iter().map(|one| Card { name: one.name.clone(), mail: one.mail, n: one.n });
        let others = self.files.iter().filter(|card| !cited.iter().any(|one| (one.mail, one.n) == (card.mail, card.n))).cloned();
        self.files = cards.chain(others).take(10.max(self.files.len())).collect();
        let shows = |mark: usize| [&self.names, &self.subject, &self.preview].iter().any(|text| !marked(text, &marks[mark..=mark]).is_empty());
        let news = |one: &&Cited| !one.words.is_empty() && (0..marks.len().min(64)).any(|mark| one.has & 1 << mark != 0 && !shows(mark));
        if let Some(one) = cited.iter().find(news) {
            self.preview = format!("In {}: {}", cut(&one.name, 24), one.words);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(all: &[&str]) -> Vec<String> {
        all.iter().map(|mark| mark.to_string()).collect()
    }

    fn says(all: &[(&str, &str)]) -> Vec<(String, String)> {
        all.iter().map(|(name, text)| (name.to_string(), text.to_string())).collect()
    }

    #[test]
    fn names_the_file_that_has_the_words() {
        let long = format!("{} the lease of the harbour\n  house for 2027 {}", "before ".repeat(50), "after ".repeat(50));
        let mails = || vec![
            (7, "plan.pdf\nlogo.png\nlease.pdf".to_string(), says(&[("plan.pdf", "The harbour from above"), ("lease.pdf", &long)])),
            (9, "Harbour 2027.docx".to_string(), vec![]),
        ];
        let found = cited(mails(), &marks(&["harbour", "2027"]));
        assert_eq!(found.iter().map(|one| (one.mail, one.n, &*one.name)).collect::<Vec<_>>(), [(7, 2, "lease.pdf"), (9, 0, "Harbour 2027.docx")]);
        assert!(found[0].words.starts_with("\u{2026}the lease of the harbour house for 2027 after") && found[0].words.ends_with('\u{2026}'), "{}", found[0].words);
        assert!(found[0].from_word().starts_with("\u{2026}harbour house for 2027"));
        assert_eq!((&*found[1].words, found[1].from_word()), ("", String::new()));
        // When no file has them all, the ones with the most count.
        assert_eq!(cited(mails(), &marks(&["harbour", "above", "sea"])).iter().map(|one| one.n).collect::<Vec<_>>(), [0]);
        assert!(cited(mails(), &marks(&["sea"])).is_empty() && cited(mails(), &[]).is_empty());
        // Two files with one name are told apart, and letters of more than one byte break nothing.
        let twins = vec![(1, "a.txt\na.txt".to_string(), says(&[("a.txt", "nothing"), ("a.txt", "😀😀 é車 Café crème")]))];
        let found = cited(twins, &marks(&["cafe"]));
        assert_eq!((found.len(), found[0].n, &*found[0].words, &*found[0].from_word()), (1, 1, "😀😀 é車 Café crème", "\u{2026}Café crème"));
    }

    /// `tools/test.sh test --release -p engine looks_through -- --ignored --nocapture`
    #[test]
    #[ignore = "measures"]
    fn looks_through_long_files() {
        let text = "The quick brown fox signs the lease of a house by the sea, for \u{20ac}900 a month. ".repeat(7_000);
        for (name, text) in [("usual, 20 KB", &text[..20_000]), ("longest, 512 KB", &text[..512 << 10])] {
            for (kind, words) in [("found", ["house", "month"]), ("not found", ["house", "harbour"])] {
                let mails: Vec<Filed> = (0..40).map(|n| (n, "a.pdf".into(), says(&[("a.pdf", text)]))).collect();
                let started = std::time::Instant::now();
                assert_eq!(cited(mails, &marks(&words)).len(), 40);
                println!("{name}, {kind}: {:.3} ms a file", started.elapsed().as_secs_f64() * 1000.0 / 40.0);
            }
        }
    }

    #[test]
    fn a_row_says_why_it_was_found() {
        let card = |n: usize| Card { name: format!("{n}.pdf"), mail: 3, n };
        let row = Line { subject: "Papers".into(), preview: "Attached is all of it.".into(), files: (0..10).map(card).collect(), filed: 12, ..Line::default() };
        let names = (0..12).map(|n| format!("{n}.pdf")).collect::<Vec<_>>().join("\n");
        let with = |text: &str| {
            let (mut row, marks) = (row.clone(), marks(&["harbour", "papers"]));
            row.cite(&cited(vec![(3, names.clone(), says(&[("11.pdf", text)]))], &marks), &marks);
            row
        };
        // The file that fits had no card before, because there are too many.
        let found = with("The harbour house");
        assert_eq!((&*found.files[0].name, found.files.len(), &*found.preview), ("11.pdf", 10, "In 11.pdf: The harbour house"));
        // The row shows this word itself, so the mail begins as always.
        assert_eq!(with("All papers").preview, row.preview);
        let mut same = row.clone();
        same.cite(&[], &marks(&["harbour"]));
        assert_eq!(same, row);
    }
}
