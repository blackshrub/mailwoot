//! Is the sender who they say they are? Finds names that only look like ones the person knows, such as `paypa1.com` or a Cyrillic letter in a Latin
//! word, a name that shows another address, and a check of the sender that failed at the mail service. It says so only when there is a good reason,
//! because a warning that comes often is not read.
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, RwLock};

use crate::guard::owned;
use crate::logo::{Logos, Print};
use crate::people::{Person, is_machine};
use crate::words::split;

#[derive(Clone, Debug, PartialEq)]
pub enum Doubt {
    /// The address is made to look like this place, which it is not.
    Imitates { place: String, real: String },
    /// Its letters come from several alphabets, which only look the same.
    Mixed { place: String },
    /// The name shows this address, but the mail comes from another one.
    SaysOther { said: String, from: String },
    /// The name is that of a company, and the address belongs to somebody else.
    NotFrom { company: String, place: String },
    /// The person writes with somebody of this name at another address.
    OtherAddress { name: String, known: String, from: String },
    /// A company that writes regularly has this name, and writes from another place.
    OtherPlace { name: String, known: String, place: String },
    /// The mail shows the sign of a company that it does not come from.
    Shows { company: String, place: String },
    /// Its first picture is the logo of a place that the person knows.
    Wears { known: String, place: String },
    /// It claims to be a company or an office, and writes from an address that anybody can make.
    Private { name: String, place: String },
    /// The mail service checked whether the mail comes from the place that it names, and it does not.
    Unproven { place: String },
}

/// Names that are often misused: how it is written, the words of it, and places that belong to it beside the ones that carry its name.
const COMPANIES: [(&str, &str, &[&str]); 47] = [
    ("PayPal", "paypal", &[]), ("Microsoft", "microsoft", &["microsoftonline.com", "office.com", "office365.com", "outlook.com", "live.com", "sharepointonline.com", "azure.com"]),
    ("Google", "google", &["youtube.com", "googlemail.com", "android.com"]), ("Apple", "apple", &["icloud.com", "itunes.com", "me.com"]),
    ("Amazon", "amazon", &["amazonaws.com", "aws.com", "marketplace.amazon"]), ("Netflix", "netflix", &[]), ("Facebook", "facebook", &["facebookmail.com", "fb.com", "meta.com", "metamail.com"]),
    ("Instagram", "instagram", &["facebookmail.com", "meta.com"]), ("WhatsApp", "whatsapp", &["facebookmail.com", "meta.com"]), ("LinkedIn", "linkedin", &[]), ("Dropbox", "dropbox", &["dropboxmail.com"]),
    ("Docusign", "docusign", &[]), ("Adobe", "adobe", &["adobesign.com"]), ("GitHub", "github", &[]), ("Coinbase", "coinbase", &[]), ("Binance", "binance", &[]), ("Telegram", "telegram", &[]),
    ("Spotify", "spotify", &[]), ("Tokopedia", "tokopedia", &[]), ("Shopee", "shopee", &[]), ("Traveloka", "traveloka", &[]),
    ("Gojek", "gojek", &["go-jek.com", "gotocompany.com"]), ("Bank Mandiri", "bank mandiri", &["bankmandiri.co.id"]), ("BCA", "bca", &["bca.co.id", "klikbca.com"]),
    ("Bank BCA", "bank bca", &["bca.co.id", "klikbca.com"]), ("KlikBCA", "klikbca", &["bca.co.id"]), ("Bank BRI", "bank bri", &["bri.co.id"]), ("Bank BNI", "bank bni", &["bni.co.id"]),
    ("Telkomsel", "telkomsel", &[]), ("Bank Central Asia", "bank central asia", &["bca.co.id", "klikbca.com"]), ("Bank Rakyat Indonesia", "bank rakyat indonesia", &["bri.co.id"]),
    ("Bank Negara Indonesia", "bank negara indonesia", &["bni.co.id"]), ("Bank Syariah Indonesia", "bank syariah indonesia", &["bankbsi.co.id"]), ("CIMB Niaga", "cimb niaga", &["cimbniaga.co.id"]),
    ("GoPay", "gopay", &["gojek.com", "gotocompany.com"]), ("OVO", "ovo", &["ovo.id"]), ("Pos Indonesia", "pos indonesia", &["posindonesia.co.id"]), ("JNE", "jne", &[]), ("DHL", "dhl", &[]),
    ("FedEx", "fedex", &[]), ("BPJS Kesehatan", "bpjs kesehatan", &["bpjs-kesehatan.go.id"]), ("Direktorat Jenderal Pajak", "direktorat jenderal pajak", &["pajak.go.id"]), ("Mastercard", "mastercard", &[]),
    // What each of them says about its own mail: partner.booking.com (online security awareness), help.revolut.com (suspicious emails), ups.com (learn to recognize fraud), gov.uk (genuine HMRC emails).
    ("Booking.com", "booking com", &["booking.com"]), ("Revolut", "revolut", &[]), ("UPS", "ups", &["upsemail.com"]), ("HMRC", "hmrc", &["hmrc.gov.uk", "service.gov.uk", "tax.service.gov.uk"]),
];

/// Their signs stand in the mails of everybody, who can be followed or paid there.
const EVERYWHERE: [&str; 13] = ["Google", "Apple", "Amazon", "Facebook", "Instagram", "WhatsApp", "LinkedIn", "Telegram", "Spotify", "GitHub", "Mastercard", "UPS", "Booking.com"];

/// Words with which a name claims to be a large company or an office of one.
const CLAIMS: [&str; 17] = [
    "bank", "tbk", "persero", "official", "resmi", "security", "keamanan", "billing", "customer", "support", "verification", "verifikasi", "layanan", "nasabah", "helpdesk", "pajak", "refund",
];

/// More places that are often imitated.
const PLACES: [&str; 19] = [
    "Outlook", "Hotmail", "iCloud", "Yahoo", "eBay", "FedEx", "Mastercard", "American Express", "Wells Fargo", "Bank of America", "Citibank", "Stripe", "Bank Mandiri", "Bukalapak", "Cloudflare", "Samsung",
    "YouTube", "Office 365", "Booking",
];

/// What stands beside the name of a company when the mail wants to look official.
const OFFICIAL: [&str; 68] = [
    "account", "accounts", "admin", "alert", "alerts", "billing", "care", "center", "centre", "customer", "help", "id", "indonesia", "info", "notification", "notifications", "official", "payment", "payments",
    "security", "service", "services", "support", "team", "update", "updates", "verification", "no", "reply", "noreply",
    "logo", "pt", "tbk", "persero", "inc", "ltd", "limited", "llc", "corp", "corporation", "company", "group", "the", "halo", "contact", "cs", "online", "secure", "department", "desk", "helpdesk", "tim", "layanan",
    "nasabah", "pelanggan", "keamanan", "resmi", "verifikasi", "pusat", "bantuan", "pembayaran", "tagihan", "akun", "24", "jam", "express", "global", "promo",
];

/// Everybody can have an address there, so the place says nothing about the person.
pub(crate) const FREE: [&str; 21] = [
    "gmail.com", "googlemail.com", "outlook.com", "hotmail.com", "live.com", "msn.com", "yahoo.com", "ymail.com", "rocketmail.com", "icloud.com", "me.com", "aol.com", "gmx.com", "gmx.net", "gmx.de",
    "mail.com", "mail.ru", "yandex.com", "yandex.ru", "proton.me", "protonmail.com",
];

/// `xn--...` as people see it.
fn seen(label: &str) -> Option<String> {
    let Some(code) = label.strip_prefix("xn--") else { return Some(label.into()) };
    // RFC 3492.
    let (plain, code) = code.rsplit_once('-').unwrap_or(("", code));
    let mut out: Vec<char> = plain.chars().collect();
    let (mut n, mut i, mut bias, mut first) = (128_u32, 0_u32, 72_u32, true);
    let mut digits = code.bytes();
    while digits.len() > 0 {
        let (before, mut weight, mut k) = (i, 1_u32, 36_u32);
        loop {
            let digit = match digits.next()? {
                c @ b'a'..=b'z' => c - b'a',
                c @ b'0'..=b'9' => c - b'0' + 26,
                _ => return None,
            };
            i = i.checked_add(u32::from(digit).checked_mul(weight)?)?;
            let edge = k.saturating_sub(bias).clamp(1, 26);
            if u32::from(digit) < edge {
                break;
            }
            weight = weight.checked_mul(36 - edge)?;
            k += 36;
        }
        let long = out.len() as u32 + 1;
        let mut delta = if first { (i - before) / 700 } else { (i - before) / 2 };
        first = false;
        delta += delta / long;
        let mut steps = 0;
        while delta > 455 {
            delta /= 35;
            steps += 36;
        }
        bias = steps + 36 * delta / (delta + 38);
        n = n.checked_add(i / long)?;
        i %= long;
        out.insert(i as usize, char::from_u32(n)?);
        i += 1;
    }
    Some(out.into_iter().collect())
}

/// The Latin letter that this one looks like.
fn like(c: char) -> char {
    match c {
        'а' | 'α' | 'ɑ' => 'a', 'в' | 'ь' => 'b', 'с' | 'ϲ' => 'c', 'ԁ' => 'd', 'е' | 'ҽ' | 'є' => 'e', 'ɡ' => 'g', 'һ' | 'н' => 'h', 'і' | 'ι' | 'ı' | 'ӏ' | 'l' | 'i' | '1' | '|' => 'l',
        'ј' => 'j', 'к' | 'κ' => 'k', 'м' => 'm', 'п' | 'ո' | 'η' => 'n', 'о' | 'ο' | 'σ' | '0' => 'o', 'р' | 'ρ' => 'p', 'ԛ' => 'q', 'г' => 'r', 'ѕ' | '5' => 's', 'т' | 'τ' => 't',
        'υ' | 'ս' => 'u', 'ν' | 'ѵ' => 'v', 'ԝ' | 'ω' => 'w', 'х' | 'χ' => 'x', 'у' | 'γ' => 'y', '3' => 'e',
        c => c,
    }
}

/// Two names with the same shape look the same to somebody in a hurry.
fn shape(name: &str) -> String {
    let mut plain = String::new();
    // Without accents and in small letters, letter by letter.
    for c in name.chars().map(like) {
        split(c.encode_utf8(&mut [0; 4]), |letter| plain.extend(letter.chars().map(like)));
    }
    let mut out = String::new();
    for c in plain.replace("rn", "m").replace("vv", "w").chars() {
        // "gooogle" and "tokoppedia"
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

/// The part of a place that carries its name: "example" of `mail.example.co.uk`.
fn label(place: &str) -> &str {
    owned(place).split('.').next().unwrap_or_default()
}

/// Letters that belong to no alphabet but one, of two alphabets in one word.
fn is_mixed(label: &str) -> bool {
    let latin = label.chars().any(|c| c.is_ascii_alphabetic());
    latin && label.chars().any(|c| matches!(c, '\u{370}'..='\u{52f}' | '\u{530}'..='\u{58f}'))
}

fn words(name: &str) -> Vec<String> {
    let mut all = vec![];
    split(name, |word| all.push(word.to_string()));
    all
}

/// A name as it stands in an address.
fn plain(name: &str) -> String {
    name.replace(' ', "").to_lowercase()
}

struct Company {
    name: String,
    /// Its words, by their shapes.
    words: Vec<String>,
    /// Places that belong to it beside the ones that carry its name.
    places: Vec<String>,
}

impl Company {
    fn owns(&self, place: &str) -> bool {
        plain(&self.name) == label(place) || self.places.iter().any(|own| own == place)
    }
}

/// Everybody whose name is often misused: the lists above, and what the website added to them since this version was made.
pub struct Names {
    companies: Vec<Company>,
    /// All of them and the imitated places by their shape. A short name has too many neighbours that mean nothing by it.
    shapes: HashMap<String, String>,
}

static NOW: RwLock<Option<Arc<Names>>> = RwLock::new(None);

impl Default for Names {
    fn default() -> Self {
        Self::with("")
    }
}

impl Names {
    /// Each line of `more` is a company and the places that belong to it, "Harbor Bank: harborbank.example hb.example", or with "@" before it a place that
    /// is often imitated. A line can only add: nobody can take a name out of the lists above.
    pub fn with(more: &str) -> Self {
        let mut all = Self { companies: vec![], shapes: HashMap::new() };
        COMPANIES.iter().for_each(|(name, _, places)| all.add(name, places.iter().copied()));
        PLACES.iter().for_each(|name| all.shape(name));
        for line in more.lines().take(5000).map(str::trim).filter(|line| !line.starts_with('#')) {
            let (name, places) = line.split_once(':').unwrap_or((line, ""));
            match name.strip_prefix('@') {
                _ if !(3..60).contains(&name.len()) => {}
                Some(place) => all.shape(place),
                None => all.add(name.trim(), places.split_whitespace()),
            }
        }
        all
    }

    /// Takes the names of the website from now on.
    pub fn learn(more: &str) {
        NOW.write().unwrap_or_else(|broken| broken.into_inner()).replace(Arc::new(Self::with(more)));
    }

    fn now() -> Arc<Self> {
        let now = NOW.read().unwrap_or_else(|broken| broken.into_inner()).clone();
        now.unwrap_or_default()
    }

    fn add<'a>(&mut self, name: &str, places: impl Iterator<Item = &'a str>) {
        let places = places.map(str::to_lowercase);
        if let Some(known) = self.companies.iter_mut().find(|one| one.name.eq_ignore_ascii_case(name)) {
            return known.places.extend(places);
        }
        self.companies.push(Company { name: name.into(), words: words(name).iter().map(|word| shape(word)).collect(), places: places.collect() });
        self.shape(name);
    }

    fn shape(&mut self, name: &str) {
        if name.len() > 4 {
            self.shapes.insert(shape(&plain(name)), name.into());
        }
    }
}

/// Whether a name is this one, with nothing beside it but words that sound official.
fn is_named(form: &[String], its: &[String]) -> bool {
    let at = form.windows(its.len().max(1)).position(|words| words == its);
    at.is_some_and(|at| form[..at].iter().chain(&form[at + its.len()..]).all(|word| SIGNS.contains(word)))
}

/// What the first picture with words in a mail is called. That is where a company puts its sign.
fn sign(body: &str) -> Option<String> {
    let of = |tag: &str| {
        let (_, rest) = tag[..tag.find('>').unwrap_or(tag.len())].split_once("alt=")?;
        let end = rest.chars().next().filter(|c| "\"'".contains(*c))?;
        let words = rest[1..].split(end).next()?.trim();
        (!words.is_empty()).then(|| words.to_string())
    };
    body.split("<img").skip(1).take(8).find_map(of)
}

static SIGNS: LazyLock<HashSet<String>> = LazyLock::new(|| OFFICIAL.iter().map(|word| shape(word)).collect());

/// From so many mails on, a place that the person never wrote to is known as well.
const REGULAR: u32 = 10;

/// What this person's own mail says about who is who. It grows by itself, so whoever writes to them regularly needs no place in the lists above:
/// those are for the first day, and for companies that they have nothing to do with.
#[derive(Default)]
pub struct Known {
    /// The addresses that the person writes to, by the shape of their name.
    people: HashMap<String, Vec<String>>,
    /// Places by the shape of their name.
    places: HashMap<String, String>,
    /// Companies that write regularly: the shapes of the words of their name, the name and their place.
    companies: Vec<(Vec<String>, String, String)>,
    /// The places as they are written, and the addresses that the person writes to.
    own: HashSet<String>,
    names: Arc<Names>,
}

impl Known {
    /// `people` are those that the person wrote to and those that wrote to them.
    pub fn new(people: &[Person], own: &[String]) -> Self {
        let mut known = Self { names: Names::now(), ..Self::default() };
        let place_of = |address: &str| owned(address.to_lowercase().rsplit('@').next().unwrap_or_default()).to_string();
        let mut places: HashMap<String, (u32, u32)> = own.iter().map(|own| (place_of(own), (u32::MAX, 0))).collect();
        for one in people {
            let count = places.entry(place_of(&one.address)).or_default();
            *count = (count.0.saturating_add(one.sent), count.1.saturating_add(one.received));
        }
        let mut places: Vec<_> = places.into_iter().filter(|(_, (sent, received))| *sent > 0 || *received >= REGULAR).collect();
        places.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        for (place, (sent, _)) in places {
            let form = shape(&seen(label(&place)).unwrap_or_default());
            let taken = known.names.shapes.get(&form).is_some_and(|name| plain(name) != label(&place)) || known.places.get(&form).is_some_and(|other| label(other) != label(&place));
            // Writing often does not make a false place a real one.
            if sent == 0 && taken {
                continue;
            }
            if label(&place).len() > 4 {
                known.places.entry(form).or_insert_with(|| place.clone());
            }
            known.own.insert(place);
        }
        known.own.extend(own.iter().map(|own| own.to_lowercase()));
        for one in people {
            let (all, place) = (words(&one.name), place_of(&one.address));
            if one.sent > 0 {
                known.own.insert(one.address.to_lowercase());
                // One word such as "Budi" is the name of many.
                if all.len() > 1 {
                    known.people.entry(shape(&one.name)).or_default().push(one.address.clone());
                }
            }
            // The name of a company stands in its place too. That of a person who writes through a service does not.
            let its = label(&place);
            if one.received >= REGULAR && its.len() > 2 && all.concat().contains(its) && known.own.contains(&place) && !FREE.contains(&&*place) {
                known.companies.push((all.iter().map(|word| shape(word)).collect(), one.name.clone(), place));
            }
        }
        known
    }

    /// What is wrong with a sender. `failed` when the mail service could not confirm the place in the address.
    pub fn doubt(&self, name: &str, address: &str, failed: bool) -> Option<Doubt> {
        let address = address.to_lowercase();
        let place = owned(address.rsplit('@').next()?.trim_end_matches('.'));
        self.looks(name, &address, place).or_else(|| failed.then(|| Doubt::Unproven { place: place.into() }))
    }

    fn looks(&self, name: &str, address: &str, place: &str) -> Option<Doubt> {
        if self.own.contains(address) {
            return None;
        }
        let whole: Vec<String> = place.split('.').map(seen).collect::<Option<_>>()?;
        let (shown, label) = (whole.join("."), whole.first()?);
        if !self.own.contains(place) {
            // Many honest places in another alphabet end in Latin letters, so only one word counts.
            if is_mixed(label) {
                return Some(Doubt::Mixed { place: shown });
            }
            let form = shape(label);
            let company = self.names.shapes.get(&form).filter(|name| plain(name) != *label).cloned();
            let known = || self.places.get(&form).filter(|known| self::label(known) != label).cloned();
            if let Some(real) = company.or_else(known) {
                return Some(Doubt::Imitates { place: shown, real });
            }
        }
        if let Some(said) = name.split([' ', '<', '>', '(', ')', '"', '\'', ',', ';']).find(|word| word.contains('@') && word.rsplit('@').next().is_some_and(|end| end.contains('.'))) {
            let said = said.trim_matches('.').to_lowercase();
            if owned(said.rsplit('@').next().unwrap_or_default()) != place {
                return Some(Doubt::SaysOther { said, from: address.into() });
            }
        }
        let form: Vec<String> = words(name).iter().map(|word| shape(word)).collect();
        if let Some(company) = self.names.companies.iter().find(|one| is_named(&form, &one.words) && !one.owns(place)) {
            return Some(Doubt::NotFrom { company: company.name.clone(), place: shown });
        }
        if !self.own.contains(place)
            && let Some((_, name, known)) = self.companies.iter().find(|(its, _, known)| is_named(&form, its) && self::label(known) != label)
        {
            return Some(Doubt::OtherPlace { name: name.clone(), known: known.clone(), place: shown });
        }
        let known = self.people.get(&shape(name)).filter(|_| FREE.contains(&place) && !is_machine(address)).and_then(|known| known.last());
        if let Some(known) = known {
            return Some(Doubt::OtherAddress { name: name.into(), known: known.clone(), from: address.into() });
        }
        let claims = FREE.contains(&place) && words(name).iter().any(|word| CLAIMS.contains(&&**word));
        claims.then(|| Doubt::Private { name: name.into(), place: place.into() })
    }

    /// Whether the text of a mail has to be looked at too. Nobody has to read the mails of those who are known.
    pub fn is_stranger(&self, address: &str) -> bool {
        let address = address.to_lowercase();
        !self.own.contains(&address) && address.rsplit('@').next().is_some_and(|place| !self.own.contains(owned(place)) || FREE.contains(&owned(place)))
    }

    /// The place of an address that is known well enough to learn its logo.
    pub fn place_with_logo(&self, address: &str) -> Option<String> {
        let address = address.to_lowercase();
        let place = owned(address.rsplit('@').next()?);
        (self.own.contains(place) && !FREE.contains(&place)).then(|| place.to_string())
    }

    /// Whether the first picture in the mail of a stranger is the logo of somebody else. Who passes a mail on shows the logo that is in it.
    pub fn wears(&self, logos: &Logos, print: Print, address: &str, subject: &str) -> Option<Doubt> {
        let small = subject.trim_start().to_lowercase();
        if ["fwd:", "fw:", "wg:", "tr:", "rv:", "i:", "enc:", "re:", "aw:"].iter().any(|sign| small.starts_with(sign)) || !self.is_stranger(address) {
            return None;
        }
        let address = address.to_lowercase();
        let place = owned(address.rsplit('@').next()?);
        let known = logos.whose(print, place).filter(|known| self.own.contains(*known) && label(known) != label(place))?;
        Some(Doubt::Wears { known: known.into(), place: place.split('.').map(seen).collect::<Option<Vec<_>>>()?.join(".") })
    }

    /// Whether the mail of a stranger shows the sign of a company that it does not come from.
    pub fn shows(&self, body: &str, address: &str) -> Option<Doubt> {
        let address = address.to_lowercase();
        let place = owned(address.rsplit('@').next()?);
        let form: Vec<String> = words(&sign(body)?).iter().map(|word| shape(word)).collect();
        let listed = self.names.companies.iter().filter(|one| !EVERYWHERE.contains(&&*one.name) && !one.owns(place)).find(|one| is_named(&form, &one.words)).map(|one| one.name.clone());
        let learned = || self.companies.iter().find(|(its, _, known)| label(known) != label(place) && is_named(&form, its)).map(|(_, name, _)| name.clone());
        let place = place.split('.').map(seen).collect::<Option<Vec<_>>>()?.join(".");
        listed.or_else(learned).map(|company| Doubt::Shows { company, place })
    }
}

/// Whether the mail service found that a mail does not come from the place that it names. A mailing list or a forwarded mail fails for honest
/// reasons, and that excuses only places that do not ask for a strict check.
pub fn failed(results: &str, list: &str) -> bool {
    let small = results.to_ascii_lowercase();
    let has = |wanted: &str| small.split([' ', ';', '\t', '\r', '\n', '(', ')']).any(|word| word == wanted);
    let strict = ["p=quarantine", "p=reject", "action=quarantine", "action=oreject", "action=reject"].into_iter().any(has);
    has("dmarc=fail") && (strict || list.is_empty() && !has("arc=pass"))
}

/// Whether the mail service says that it did not check who sent a mail.
pub fn unchecked(results: &str) -> bool {
    results.split_once(';').is_some_and(|(_, said)| said.trim() == "none")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Known {
        let one = |name: &str, address: &str, sent, received| Person { name: name.into(), address: address.into(), sent, received, last: 0 };
        let people = [
            one("Ana Reyes", "ana@studionorte.example", 4, 3), one("Budi", "budi@gmail.com", 2, 3), one("News Shop", "news@shopping.example", 0, 3), one("Lumenbank", "no-reply@mail.lumenbank.example", 0, 40),
            one("Lumenbank", "no-reply@lumenbamk.example", 0, 12), one("", "a@1umenbank.example", 0, 15), one("Ana Reyes", "notifications@social.example", 0, 90), one("Support", "help@desk.example", 0, 30),
        ];
        Known::new(&people, &["me@harborgoods.example".into()])
    }

    #[test]
    fn sees_names_that_only_look_right() {
        let of = |name: &str, address: &str| known().doubt(name, address, false);
        for (place, real) in [("paypa1.com", "PayPal"), ("rnicrosoft.com", "Microsoft"), ("gooogle.com", "Google"), ("tokopedla.co.id", "Tokopedia"), ("micros0ft.net", "Microsoft"), ("b00king.com", "Booking"), ("arnericanexpress.com", "American Express"), ("xn--pypal-4ve.com", "PayPal")] {
            let found = of("", &format!("help@mail.{place}"));
            assert!(matches!(&found, Some(Doubt::Imitates { real: is, .. }) if is == real) || matches!(&found, Some(Doubt::Mixed { .. })), "{place}: {found:?}");
        }
        assert_eq!(of("Ana Reyes", "ana@studi0norte.example"), Some(Doubt::Imitates { place: "studi0norte.example".into(), real: "studionorte.example".into() }));
        assert!(matches!(of("", "a@harb0rgoods.example"), Some(Doubt::Imitates { .. })));
        assert_eq!(of("ceo@bank.example", "x@gmail.com"), Some(Doubt::SaysOther { said: "ceo@bank.example".into(), from: "x@gmail.com".into() }));
        assert_eq!(of("PayPal Support", "x@secure-login.example"), Some(Doubt::NotFrom { company: "PayPal".into(), place: "secure-login.example".into() }));
        assert!(matches!(of("Pаypal", "x@secure-login.example"), Some(Doubt::NotFrom { .. })), "a Cyrillic letter in the name");
        assert!(matches!(of("BCA", "info@bca-promo.example"), Some(Doubt::NotFrom { .. })));
        for name in ["PT Bank Central Asia Tbk", "Halo BCA", "Tim Keamanan Tokopedia", "Security PayPal", "PayPal Inc.", "DHL Express", "Layanan Nasabah Bank Mandiri", "BPJS Kesehatan", "Booking.com", "Revolut Support", "UPS Customer Service", "HMRC"] {
            assert!(matches!(of(name, "kq81x@jrtwo.example"), Some(Doubt::NotFrom { .. })), "{name}");
        }
        for name in ["Bank Jago Official", "Customer Service", "PT Sumber Makmur Tbk"] {
            assert!(matches!(of(name, "kq81x@gmail.com"), Some(Doubt::Private { .. })), "{name}");
        }
        assert!(matches!(of("Ana Reyes", "ana.reyes.office@gmail.com"), Some(Doubt::OtherAddress { .. })));
        assert_eq!(known().doubt("Ana", "ana@studionorte.example", true), Some(Doubt::Unproven { place: "studionorte.example".into() }));
    }

    #[test]
    fn sees_the_sign_of_a_company() {
        let of = |alt: &str, address: &str| known().shows(&format!("<p>Hello</p><img src='x'><img src=\"cid:1\" alt=\"{alt}\"><img alt='DHL'>"), address);
        assert_eq!(of("BCA logo", "kq81x@jrtwo.example"), Some(Doubt::Shows { company: "BCA".into(), place: "jrtwo.example".into() }));
        assert!(matches!(of("Lumenbank", "kq81x@gmail.com"), Some(Doubt::Shows { .. })), "one that was learned");
        assert!(of("BCA", "info@mail.bca.co.id").is_none() && of("Lumenbank", "a@lumenbank.example").is_none() && of("Our new caps", "shop@caps.example").is_none());
        assert!(of("Instagram", "shop@caps.example").is_none(), "where people can follow a shop");
        assert!(of("", "a@dhl.com").is_none() && known().shows("no picture", "a@b.example").is_none());
        assert!(known().is_stranger("x@jrtwo.example") && known().is_stranger("x@gmail.com") && !known().is_stranger("budi@gmail.com") && !known().is_stranger("new@studionorte.example"));
    }

    #[test]
    fn learns_who_writes_regularly() {
        let of = |name: &str, address: &str| known().doubt(name, address, false);
        assert_eq!(of("", "x@lumenbank.example"), None);
        // Fifteen mails from a false place do not make it a real one.
        for place in ["lurnenbank.example", "1umenbank.example", "lumenbank-login.example"] {
            let found = of("Lumenbank", &format!("a@{place}"));
            assert!(matches!(&found, Some(Doubt::Imitates { real, .. }) if real == "lumenbank.example") || matches!(&found, Some(Doubt::OtherPlace { known, .. }) if known == "lumenbank.example"), "{place}: {found:?}");
        }
        assert!(matches!(of("Lumenbank Support", "a@secure.example"), Some(Doubt::OtherPlace { .. })));
        assert_eq!(of("Support", "a@elsewhere.example"), None);
        assert_eq!(of("Lumenbank Fans Jakarta", "a@elsewhere.example"), None);
    }

    #[test]
    #[ignore = "a measurement"]
    fn how_fast() {
        let person = |n: usize| Person { name: format!("Person{} Family{}", n % 700, n / 7), address: format!("p{n}@place{}.example", n % 900), sent: (n % 5 == 0) as u32, received: (n % 40) as u32, last: 0 };
        let known = Known::new(&(0..5000).map(person).collect::<Vec<_>>(), &["me@home.example".into()]);
        let mails: Vec<_> = (0..1000).map(|n| person(n * 13)).collect();
        let start = std::time::Instant::now();
        let doubts = (0..200).flat_map(|_| &mails).filter(|one| std::hint::black_box(known.doubt(&one.name, &one.address, false)).is_some()).count();
        println!("{:.0} ns a sender, 5,000 people known, {doubts} doubts in 200,000", start.elapsed().as_secs_f64() * 1e9 / 2e5);
    }

    #[test]
    fn leaves_honest_mail_alone() {
        for (name, address) in [
            ("PayPal", "service@intl.paypal.com"), ("PayPal", "service@paypal.co.uk"), ("Google", "no-reply@accounts.google.com"), ("Facebook", "security@facebookmail.com"), ("BCA", "info@klikbca.com"),
            ("Apple Orchard Farm", "hello@orchard.example"), ("Google Maps Meetup Jakarta", "x@meetup.example"), ("Ana Reyes", "ana@studionorte.example"), ("Ana Reyes", "notifications@github.com"),
            ("Ana Reyes", "ana@home.example"), ("Budi", "budi.other@gmail.com"), ("News Shop", "news@shopping2.example"), ("me@mail.shop.example", "me@shop.example"), ("", "a@b.example"), ("", "not an address"),
            ("Иван", "ivan@почта.рф"), ("Müller", "info@xn--mller-kva.example"), ("Yahoo", "a@yahoo.com"), ("Mia", "mia@mall.example"), ("Shop", "a@mail.example"),
            ("Harbor", "news@harborgoods.example"), ("Norte", "office@mail.studionorte.example"), ("American Express", "a@americanexpress.com"), ("Studio Norte", "a@studionorte.id"), ("CV Maju Jaya", "cvmajujaya@gmail.com"), ("Halo BCA", "halobca@bca.co.id"), ("Dana Putri", "dana@gmail.com"),
            ("PT Bank Central Asia Tbk", "ebanking@klikbca.com"), ("Bank Account Movers", "a@movers.example"), ("Pajak Center", "info@pajak.go.id"),
            ("Booking.com", "noreply@booking.com"), ("Booking.com Customer Service", "customer.service@mail.booking.com"), ("Revolut", "no-reply@revolut.com"), ("UPS", "pkginfo@ups.com"), ("UPS", "news@links4.upsemail.com"),
            ("HMRC", "no-reply@advice.hmrc.gov.uk"), ("HMRC", "no-reply@tax.service.gov.uk"), ("Hotel Miramar via Booking.com", "miramar@hotel.example"), ("Ups and Downs", "hello@podcast.example"),
        ] {
            assert_eq!(known().doubt(name, address, false), None, "{name} {address}");
        }
        assert_eq!(seen("xn--mller-kva").as_deref(), Some("müller"));
        assert_eq!(seen("xn--bcher-kva").as_deref(), Some("bücher"));
    }

    #[test]
    fn reads_what_the_mail_service_found() {
        let of = |how: &str| format!("mx.google.com;\r\n dkim=pass header.i=@a.example;\r\n spf=pass smtp.mailfrom=a@a.example;\r\n dmarc={how} (p=NONE sp=NONE dis=NONE) header.from=b.example");
        assert!(failed(&of("fail"), "") && !failed(&of("pass"), "") && !failed(&of("fail"), "<list.example>") && !failed("", ""));
        assert!(!failed(&format!("{}; arc=pass (i=1)", of("fail")), "") && failed(&of("fail").replace("p=NONE", "p=REJECT"), "<list.example>"));
    }

    #[test]
    fn learns_more_names_and_never_forgets_one() {
        let known = Known { names: Arc::new(Names::with("# added later\nHarbor Bank: harborbank.example hb.example\n@Riverpost\nPayPal: paypal-mail.example\n:x\n")), ..Known::default() };
        assert!(matches!(known.doubt("Harbor Bank", "x@elsewhere.example", false), Some(Doubt::NotFrom { company, .. }) if company == "Harbor Bank"));
        assert_eq!(known.doubt("Harbor Bank Support", "x@hb.example", false), None);
        assert!(matches!(known.doubt("Post", "x@rlverpost.example", false), Some(Doubt::Imitates { real, .. }) if real == "Riverpost"));
        assert_eq!(known.doubt("PayPal", "x@paypal-mail.example", false), None, "a new place of a known company");
        assert!(known.doubt("PayPal", "x@elsewhere.example", false).is_some() && known.doubt("Netflix", "x@elsewhere.example", false).is_some());
    }
}
