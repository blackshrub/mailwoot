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

/// Name and address of each person in a line such as `"Buku, Toko" <toko@contoh.example>, budi@contoh.example`. Addresses in small letters.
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
            _ => {}
        }
        before = c;
    }
    one(&line[start..]);
    found
}

/// Nobody writes to these.
fn is_machine(address: &str) -> bool {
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
    fn reads_address_lines() {
        let read = |line| addresses(line).into_iter().map(|(n, a)| format!("{n}|{a}")).collect::<Vec<_>>();
        assert_eq!(read(r#""Buku, Toko" <Toko@Contoh.example>, budi@contoh.example"#), ["Buku, Toko|toko@contoh.example", "|budi@contoh.example"]);
        assert_eq!(read(r#"Ratna "Nana" P <r@c.example>,, x, "a@b.example" <a@b.example>"#), [r#"Ratna "Nana" P|r@c.example"#, "|a@b.example"]);
        assert!(read("undisclosed-recipients:;").is_empty());
    }

    #[test]
    fn puts_the_closest_first() {
        const DAY: u32 = 86_400;
        let person = |name: &str, address: &str, sent, received, days: u32| Person { name: name.into(), address: address.into(), sent, received, last: 1000 * DAY - days * DAY };
        let people = People::new(vec![
            person("Budi Lama", "budi@lama.example", 40, 40, 900),
            person("Budi Baru", "budi@baru.example", 20, 10, 3),
            person("Toko Budi Jaya", "jual@toko.example", 21, 0, 3),
            person("Buletin Budi", "kabar@buletin.example", 0, 900, 0),
            person("Budi", "no-reply@budi.example", 0, 90, 0),
            person("Sinta Rambudi", "sinta@contoh.example", 300, 300, 0),
            person("José Ábudi", "jose@contoh.example", 1, 0, 0),
        ]);
        let names = |typed: &str, chosen: &[&str]| people.suggest(typed, 1000 * DAY, chosen, 5).iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        assert_eq!(names("budi", &[]), ["Budi Baru", "Toko Budi Jaya", "Budi Lama", "Buletin Budi", "Sinta Rambudi"]);
        assert_eq!(names("Budi", &["budi@baru.example"])[0], "Toko Budi Jaya");
        assert_eq!(names("budi@b", &[])[0], "Budi Baru");
        assert_eq!(names("jaya bud", &[]), ["Toko Budi Jaya"]);
        assert_eq!(names("abu", &[]), ["José Ábudi"]);
        assert_eq!(names("", &[])[0], "Sinta Rambudi");
        assert!(names("tidak ada", &[]).is_empty());
        assert!(people.suggest("budi", 0, &[], 0).is_empty());
    }
}
