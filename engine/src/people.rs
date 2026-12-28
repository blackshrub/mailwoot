//! Whom does the person mean while typing a recipient? The ones they deal with most, as far as the letters fit.
use crate::words::split;

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub address: String,
    pub name: String,
    /// Mails to this person, mails from them, and when the last one was.
    pub sent: u32,
    pub received: u32,
    pub last: u32,
}

/// Every address ever written to or heard from.
#[derive(Default)]
pub struct People {
    list: Vec<Person>,
    /// The words of name and address, each after a space.
    words: Vec<String>,
}

/// To, Cc and Bcc of a mail as the store keeps them, a line for each. Mail that came before the store told them apart has a single line.
pub fn kept(lines: [String; 3]) -> String {
    lines.map(|line| line.replace(['\r', '\n'], " ")).join("\n")
}

/// What `kept` made: the lines of To, Cc and Bcc, or nothing where nobody knows yet who stood in which of them.
pub fn groups(kept: &str) -> Option<[&str; 3]> {
    let mut lines = kept.split('\n');
    Some([lines.next()?, lines.next()?, lines.next()?])
}

/// Name and address of each person in a line such as `"Book, Shop" <shop@mail.example>, budi@mail.example`, or in several lines. Addresses in
/// small letters.
pub fn addresses(line: &str) -> Vec<(String, String)> {
    let (mut found, mut quoted, mut angle, mut start) = (vec![], false, false, 0);
    let mut one = |part: &str| {
        let (name, address) = match part.rsplit_once('<') {
            Some((name, address)) => (name, address.split('>').next().unwrap_or_default()),
            None => ("", part),
        };
        let address = address.trim().to_lowercase();
        if address.contains('@') {
            let name = name.trim().trim_matches(['"', '\'']).replace("\\\"", "\"");
            found.push((if name.eq_ignore_ascii_case(&address) { String::new() } else { name }, address));
        }
    };
    let mut before = ' ';
    for (at, c) in line.char_indices() {
        match c {
            '"' if before != '\\' => quoted = !quoted,
            '<' if !quoted => angle = true,
            '>' if !quoted => angle = false,
            ',' if !quoted && !angle => {
                one(&line[start..at]);
                start = at + 1;
            }
            // Whatever a sender left open in one line does not reach into the next.
            '\n' => {
                one(&line[start..at]);
                (start, quoted, angle) = (at + 1, false, false);
            }
            _ => {}
        }
        before = c;
    }
    one(&line[start..]);
    found
}

/// Nobody writes to these.
pub(crate) fn is_machine(address: &str) -> bool {
    let name: String = address.split('@').next().unwrap_or_default().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    ["noreply", "donotreply", "mailerdaemon", "bounce", "unsubscribe"].iter().any(|machine| name.contains(machine))
}

impl People {
    pub fn new(list: Vec<Person>) -> Self {
        let words = list.iter().map(|p| spaced(&format!("{} {}", p.name, p.address))).collect();
        Self { list, words }
    }

    /// The best `count` people for what was typed so far, without the ones in `chosen`. Nothing typed gives the ones dealt with most.
    pub fn suggest(&self, typed: &str, now: u32, chosen: &[&str], count: usize) -> Vec<&Person> {
        let mut typed_words = vec![];
        split(typed, |word| typed_words.push(format!(" {word}")));
        let mut best: Vec<(f64, &Person)> = vec![];
        for (person, words) in self.list.iter().zip(&self.words) {
            let mut fit = 1.0;
            for word in &typed_words {
                fit *= if words.starts_with(word) {
                    1.0
                } else if words.contains(word) {
                    0.6
                } else if word.len() > 2 && words.contains(&word[1..]) {
                    // In the middle of a word: below everybody whose name starts like this, however well known.
                    1e-6
                } else {
                    0.0
                };
            }
            if fit > 0.0 && !is_machine(&person.address) && !chosen.contains(&person.address.as_str()) {
                best.push((fit * closeness(person, now), person));
            }
        }
        let first = |a: &(f64, &Person), b: &(f64, &Person)| b.0.total_cmp(&a.0).then_with(|| a.1.address.cmp(&b.1.address));
        if best.len() > count && count > 0 {
            best.select_nth_unstable_by(count - 1, first);
            best.truncate(count);
        }
        best.sort_by(first);
        best.into_iter().take(count).map(|(_, person)| person).collect()
    }
}

/// Whether somebody has typed an address to its end: "laura@che" is on its way to a known one, "laura@chen.co" can be a new one.
pub fn is_whole(typed: &str) -> bool {
    let end = addresses(typed).pop().and_then(|(_, address)| address.rsplit_once('@').map(|(_, host)| host.to_string()));
    end.as_deref().and_then(|host| host.rsplit_once('.')).is_some_and(|(host, end)| !host.is_empty() && end.chars().count() > 1)
}

fn spaced(text: &str) -> String {
    let mut words = String::new();
    split(text, |word| words.extend([" ", word]));
    words
}

/// Writing to somebody says far more than hearing from them, which newsletters do daily. Half a year of silence halves the weight.
fn closeness(person: &Person, now: u32) -> f64 {
    let mails = if person.sent > 0 { f64::from(person.sent) * 5.0 + f64::from(person.received) } else { f64::from(person.received).sqrt() * 0.2 };
    let days = f64::from(now.saturating_sub(person.last)) / 86_400.0;
    mails / (1.0 + days / 180.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_whole_address() {
        for typed in ["laura@chen.co", "Laura Chen <laura@chen.example>", "me@post.example.org"] {
            assert!(is_whole(typed), "{typed}");
        }
        for typed in ["", "laura", "laura@", "laura@che", "laura@chen.", "laura@chen.c", "laura@.co", "laura.chen"] {
            assert!(!is_whole(typed), "{typed}");
        }
    }

    #[test]
    fn reads_address_lines() {
        let read = |line| addresses(line).into_iter().map(|(n, a)| format!("{n}|{a}")).collect::<Vec<_>>();
        assert_eq!(read(r#""Book, Shop" <Shop@Mail.example>, budi@mail.example"#), ["Book, Shop|shop@mail.example", "|budi@mail.example"]);
        assert_eq!(read(r#"Ratna "Nana" P <r@c.example>,, x, "a@b.example" <a@b.example>"#), [r#"Ratna "Nana" P|r@c.example"#, "|a@b.example"]);
        assert!(read("undisclosed-recipients:;").is_empty());
    }

    #[test]
    fn keeps_to_and_cc_apart() {
        let kept = kept([r#""Ana <ana@mail.example>"#.into(), "Budi <budi@mail.example>,\n c@mail.example".into(), String::new()]);
        assert_eq!(groups(&kept).unwrap()[1..], ["Budi <budi@mail.example>,  c@mail.example", ""]);
        // The quotation mark that Ana's program forgot to close ends with her line.
        assert_eq!(addresses(&kept).iter().map(|one| &*one.1).collect::<Vec<_>>(), ["ana@mail.example", "budi@mail.example", "c@mail.example"]);
        assert_eq!(groups("ana@mail.example, budi@mail.example"), None);
        assert_eq!(groups(&super::kept(Default::default())), Some(["", "", ""]));
    }

    #[test]
    fn puts_the_closest_first() {
        const DAY: u32 = 86_400;
        let person = |name: &str, address: &str, sent, received, days: u32| Person { name: name.into(), address: address.into(), sent, received, last: 1000 * DAY - days * DAY };
        let people = People::new(vec![
            person("Budi Old", "budi@old.example", 40, 40, 900),
            person("Budi New", "budi@new.example", 20, 10, 3),
            person("Shop Budi Jaya", "sales@shop.example", 21, 0, 3),
            person("Bulletin Budi", "are you@bulletin.example", 0, 900, 0),
            person("Budi", "no-reply@budi.example", 0, 90, 0),
            person("Sinta Rambudi", "sinta@mail.example", 300, 300, 0),
            person("José Ábudi", "jose@mail.example", 1, 0, 0),
        ]);
        let names = |typed: &str, chosen: &[&str]| people.suggest(typed, 1000 * DAY, chosen, 5).iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        assert_eq!(names("budi", &[]), ["Budi New", "Shop Budi Jaya", "Budi Old", "Bulletin Budi", "Sinta Rambudi"]);
        assert_eq!(names("Budi", &["budi@new.example"])[0], "Shop Budi Jaya");
        assert_eq!(names("budi@n", &[])[0], "Budi New");
        assert_eq!(names("jaya bud", &[]), ["Shop Budi Jaya"]);
        assert_eq!(names("abu", &[]), ["José Ábudi"]);
        assert_eq!(names("", &[])[0], "Sinta Rambudi");
        assert!(names("no such", &[]).is_empty());
        assert!(people.suggest("budi", 0, &[], 0).is_empty());
    }
}
