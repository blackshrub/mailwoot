//! Names of people as Edison shortens them, and the colours of the round picture. Ported from Edison's `contact.es6` and `colors.es6`.
use crate::store::Account;

/// Upper and lower colour of the round pictures.
const COLORS: [(u32, u32); 6] =
    [(0xff5939, 0xff2d60), (0xff8d09, 0xff5e3a), (0x4ee3ca, 0x54c4f6), (0x16c8fd, 0x1966f2), (0xe94cc0, 0xc643fc), (0xb647f6, 0x5856d6)];
const PREFIXES: [&str; 106] = [
    "2dlt", "2lt", "adm", "administrative", "admiral", "amb", "ambassador", "attorney", "atty", "baron", "baroness", "bishop", "br",
    "brnss", "brother", "capt", "captain", "chancellor", "chaplain", "chapln", "cmdr", "cntss", "coach", "col", "colonel", "commander",
    "corporal", "count", "countess", "cpl", "cpo", "cpt", "doctor", "dr", "drs", "duke", "ens", "ensign", "father", "fr", "frau", "friar",
    "gen", "general", "gov", "governor", "hon", "honorable", "judge", "justice", "lieutenant", "lord", "lt", "ltc", "ltg", "m", "madame",
    "mademoiselle", "maj", "miss", "mlle", "mme", "monsieur", "monsignor", "mr", "ms", "msgr", "ofc", "officer", "president", "princess",
    "private", "prof", "professor", "pvt", "rabbi", "radm", "rep", "representative", "rev", "reverend", "reverends", "revs", "rtrev",
    "sargent", "sec", "secretary", "sen", "senator", "senor", "senora", "senorita", "sergeant", "sgt", "sheikh", "sir", "sister", "sr",
    "sra", "srta", "superintendent", "supt", "treas", "treasurer", "trust", "vadm",
];
const SUFFIXES: [&str; 63] = [
    "1", "1st", "2", "2nd", "3", "3rd", "4", "4th", "5", "5th", "6", "6th", "7", "7th", "cfx", "cnd", "cpa", "csb", "csc", "csfn", "csj",
    "dc", "dds", "esq", "esquire", "first", "fs", "fsc", "i", "ihm", "ii", "iii", "iv", "ix", "jd", "jr", "md", "ocd", "ofm", "op", "osa",
    "osb", "osf", "phd", "pm", "rdc", "ret", "rsm", "second", "sj", "sm", "snd", "sp", "sr", "ssj", "usa", "usaf", "usn", "v", "vi", "vii",
    "viii", "vm",
];

/// The words of a name, without titles and without a "via LinkedIn" behind it.
fn parts(name: &str, address: &str) -> Vec<String> {
    let name = if name.is_empty() { address.split('@').next().filter(|before| !before.is_empty()).unwrap_or(address) } else { name };
    let end = (0..name.len()).find(|at| {
        name.get(*at..at + 3).is_some_and(|word| word.eq_ignore_ascii_case("via"))
            && name[..*at].ends_with(char::is_whitespace)
            && name[at + 3..].starts_with(char::is_whitespace)
    });
    let name = name[..end.unwrap_or(name.len())].trim();

    // "Book, Shop (Kudus)"
    let mut sides = name.split(", ");
    if let (Some(last), Some(rest)) = (sides.next(), sides.next().filter(|rest| !rest.is_empty())) {
        let (first, note) = rest.split_once('(').map_or((rest, None), |(first, note)| (first, Some(note)));
        let turned: Vec<String> = [Some(first.trim().into()), Some(last.trim().into()), note.map(|note| format!("({}", note.trim()))].into_iter().flatten().collect();
        if turned.iter().any(|part| !part.is_empty()) {
            return turned;
        }
    }
    let title = |word: &str, list: &[&str]| list.contains(&word.to_lowercase().replacen('.', "", 1).as_str());
    let mut words: Vec<&str> = name.split_whitespace().collect();
    if words.first().is_some_and(|word| title(word, &PREFIXES)) {
        words.remove(0);
    }
    if words.last().is_some_and(|word| title(word, &SUFFIXES)) {
        words.pop();
    }
    if words.is_empty() { vec![if name.is_empty() { address.into() } else { name.into() }] } else { words.into_iter().map(Into::into).collect() }
}

/// How a person is called in the list. `short` is for a line with several people, `account` the one the mail is in.
pub fn shown(name: &str, address: &str, short: bool, account: u16, mine: &[Account]) -> String {
    match mine.iter().find(|own| own.address == address) {
        Some(own) if own.id == account => "Me".into(),
        Some(own) => format!("{} (Me)", if own.name.is_empty() { &own.address } else { &own.name }),
        None if name.is_empty() => address.into(),
        None if short => {
            let left_out = ["a", "the", "dr.", "mrs.", "mr.", "mx.", "prof.", "ph.d."];
            parts(name, address).into_iter().find(|word| !left_out.contains(&word.to_lowercase().as_str())).unwrap_or_default()
        }
        None => parts(name, address).join(" "),
    }
}

/// The letter in the round picture and its two colours.
pub fn picture(name: &str, address: &str) -> (String, (u32, u32)) {
    let letter = [name, address].into_iter().find_map(|text| text.trim().chars().next()).map_or("?".into(), |c| c.to_uppercase().to_string());
    let sum = address.trim().encode_utf16().fold(0_i32, |sum, unit| (sum << 5).wrapping_sub(sum).wrapping_add(unit.into()));
    (letter, COLORS[(sum % 6).unsigned_abs() as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortens_names_as_edison_does() {
        for (name, full, short) in [
            ("Ratna Puspitasari", "Ratna Puspitasari", "Ratna"),
            ("Book, Shop (Kudus)", "Shop Book (Kudus)", "Shop"),
            ("Dr. Budi Santoso Ph.D", "Budi Santoso", "Budi"),
            ("Olivia Via", "Olivia Via", "Olivia"),
            ("Mike Kaylor via LinkedIn", "Mike Kaylor", "Mike"),
            ("Mr", "Mr", "Mr"),
            ("", "a.b@mail.example", "a.b@mail.example"),
            ("İ via X", "İ", "İ"),
        ] {
            let of = |only_first| shown(name, "a.b@mail.example", only_first, 0, &[]);
            assert_eq!((of(false).as_str(), of(true).as_str()), (full, short));
        }
        let own = |id, name: &str| Account { id, name: name.into(), address: format!("{id}@mail.example"), color: 0, service: String::new() };
        let mine = [own(0, "Office"), own(1, "Shop")];
        assert_eq!(shown("Mine", "0@mail.example", true, 0, &mine), "Me");
        assert_eq!(shown("Mine", "1@mail.example", true, 0, &mine), "Shop (Me)");
    }

    #[test]
    fn picks_the_colours_edison_picks() {
        // Worked out with Edison's own function.
        assert_eq!(picture(" ratna", "ratna@contoh.example"), ("R".into(), COLORS[1]));
        assert_eq!(picture("", "budi@contoh.example"), ("B".into(), COLORS[5]));
        assert_eq!(picture("", "").0, "?");
    }
}
