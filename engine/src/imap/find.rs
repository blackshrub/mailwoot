//! Finds the servers of an address, so that a person types the address and the password and nothing else. First what is known here, then what
//! the domain says about itself, then the list that Mozilla keeps for Thunderbird, and at last the names that most services use.
use std::ffi::CString;
use std::sync::Arc;

use rustls::ClientConfig;

use super::talk::{Talk, Trouble};
use super::wire::Wire;
use super::{Guard, Host, Secret, Service, smtp};
use crate::guard;
use crate::sync::Reply;

/// Why nobody was let in, for the window to say in words.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// This address signs in on the page of Google or of Microsoft.
    Google,
    Microsoft,
    /// Microsoft asks the administrator of this company or school first.
    Company,
    /// There is no internet, or this service does not answer.
    Away,
    /// Nobody knows the servers of this address, so the person has to name them.
    Unknown,
    /// Something answers, and cannot prove that it is this server.
    Unproven(String),
    /// The name of the service, and what it said.
    Refused(String, String),
    /// The person chose IMAP, which the mailbox at Outlook.com keeps off until it is turned on there, and what the server said.
    Closed(String),
    /// Microsoft let the person in and has no mailbox for them, and what it said.
    Homeless(String),
    /// Reading works. Sending does not, for this reason.
    Mute(String, String),
    /// This address is here already, with another service.
    Here(String),
}

impl Why {
    /// What happened and what helps, for the person who tried it with this address.
    pub fn words(&self, address: &str) -> (String, String) {
        let domain = domain(address);
        let said = |said: &str| if said.is_empty() { String::new() } else { format!("\n\nIt said: {said}") };
        match self {
            Self::Google => ("This address is at Google".into(), "Choose \u{201c}Continue with Google\u{201d} to sign in to it on Google's page.\n\nIs it your Apple Account, and do you want your iCloud mail? Go back and type your iCloud address, which ends in @icloud.com, @me.com or @mac.com.".into()),
            Self::Microsoft => ("This address is at Microsoft".into(), "Choose \u{201c}Continue with Microsoft\u{201d} to sign in to it on Microsoft's page. It works without any setting. IMAP works too, if it is turned on for this mailbox.".into()),
            Self::Away => ("No answer".into(), "Look at the internet connection of this Mac, and try again.".into()),
            Self::Unknown => (format!("The servers of {domain} were not found"), "Type them below. The help pages of your mail service name them, often under IMAP.".into()),
            Self::Unproven(host) => ("This connection is not safe".into(), format!("{host} did not prove that it is this server, so Mailwoot did not send your password. Look whether its name is right, or ask your mail service.")),
            Self::Company => (
                "Microsoft did not give access".into(),
                "If its page asked for the approval of an administrator, your company or school decides which mail apps may open its mail. Send your administrator the request. Once it is approved, sign in again.".into(),
            ),
            Self::Homeless(why) => (
                "Microsoft has no mailbox for you".into(),
                format!("{address} can sign in at Microsoft, and its mail is somewhere else. Go back, choose \u{201c}Another Email Address\u{201d} and sign in at your own mail service.{}", said(why)),
            ),
            // No password went there. The person was let in on Microsoft's page, and the mail stays shut until IMAP is on.
            Self::Refused(name, why) if name == MICROSOFT_IMAP => (
                "IMAP is off for this mailbox".into(),
                format!("\u{201c}Continue with Microsoft\u{201d} opens it without IMAP. If you want IMAP, the administrator of {domain} can turn it on for your mailbox.{}", said(why)),
            ),
            Self::Closed(why) => (
                "IMAP is off for this mailbox".into(),
                format!(
                    "\u{201c}Continue with Microsoft\u{201d} opens it without any setting. If you want IMAP, turn on \u{201c}Let devices and apps use IMAP\u{201d} in the settings of Outlook.com, under Mail, Forwarding and IMAP. Then try IMAP again.{}",
                    said(why)
                ),
            ),
            Self::Refused(name, why) if page(address, name).is_empty() => (format!("{name} did not take this password"), format!("Look at the address and the password. Some services want IMAP switched on in their settings first, or a password made only for mail apps.{}", said(why))),
            Self::Refused(name, why) => (format!("{name} did not take this password"), format!("{name} wants an app password here, and not the one that you use on its website.{}", said(why))),
            Self::Mute(name, why) if name == MICROSOFT_IMAP && at_home(&domain).is_none() => (
                "Outlook does not let you send over SMTP".into(),
                format!("\u{201c}Continue with Microsoft\u{201d} needs no SMTP. If you want IMAP, the administrator of {domain} has to turn on \u{201c}Authenticated SMTP\u{201d} for your mailbox.{}", said(why)),
            ),
            Self::Mute(name, why) => (format!("{name} does not let you send"), format!("Your mail can be read, but the server for outgoing mail did not let Mailwoot in.{}", said(why))),
            Self::Here(service) => (format!("{address} is in Mailwoot already"), format!("It is there with {service}. Remove that account in Settings first if you want to add it in another way.")),
        }
    }
}

/// Services that many people use. Their mail exchangers tell when a domain of a person or a company is at one of them.
struct Known {
    name: &'static str,
    domains: &'static [&'static str],
    exchangers: &'static [&'static str],
    incoming: (&'static str, u16, Guard),
    outgoing: (&'static str, u16, Guard),
    /// Where the person makes a password for other apps, because their own one is refused.
    page: &'static str,
}

const NONE: (&str, u16, Guard) = ("", 0, Guard::Tls);
const GOOGLE: &str = "Gmail";
pub const MICROSOFT: &str = "Outlook";
/// The same for whoever chose IMAP there.
pub const MICROSOFT_IMAP: &str = "Outlook (IMAP)";

const KNOWN: &[Known] = &[
    Known { name: GOOGLE, domains: &["gmail.com", "googlemail.com"], exchangers: &["google.com", "googlemail.com"], incoming: NONE, outgoing: NONE, page: "" },
    Known {
        name: MICROSOFT, domains: &["outlook.*", "hotmail.*", "live.*", "msn.com", "passport.com", "windowslive.com"], exchangers: &["outlook.com", "mx.microsoft"], incoming: NONE, outgoing: NONE, page: "",
    },
    Known {
        name: "iCloud", domains: &["icloud.com", "me.com", "mac.com"], exchangers: &["icloud.com"], incoming: ("imap.mail.me.com", 993, Guard::Tls), outgoing: ("smtp.mail.me.com", 587, Guard::Start),
        page: "https://account.apple.com/account/manage",
    },
    Known {
        name: "Yahoo Mail", domains: &["yahoo.*", "ymail.com", "rocketmail.com", "myyahoo.com"], exchangers: &["yahoodns.net"], incoming: ("imap.mail.yahoo.com", 993, Guard::Tls), outgoing: ("smtp.mail.yahoo.com", 465, Guard::Tls),
        page: "https://login.yahoo.com/account/security",
    },
    Known {
        name: "AOL Mail", domains: &["aol.com", "aim.com", "love.com", "ygm.com"], exchangers: &[], incoming: ("imap.aol.com", 993, Guard::Tls), outgoing: ("smtp.aol.com", 465, Guard::Tls),
        page: "https://login.aol.com/account/security",
    },
    Known {
        name: "Fastmail", domains: &["fastmail.com", "fastmail.fm", "fastmail.net", "fastmail.org", "sent.com", "messagingengine.com"], exchangers: &["messagingengine.com"], incoming: ("imap.fastmail.com", 993, Guard::Tls),
        outgoing: ("smtp.fastmail.com", 465, Guard::Tls), page: "https://app.fastmail.com/settings/security/apps",
    },
    Known {
        name: "Proton Mail", domains: &["proton.me", "protonmail.com", "protonmail.ch", "pm.me"], exchangers: &["protonmail.ch"], incoming: ("127.0.0.1", 1143, Guard::Start), outgoing: ("127.0.0.1", 1025, Guard::Start),
        page: "https://proton.me/mail/bridge",
    },
    Known { name: "GMX", domains: &["gmx.net", "gmx.de", "gmx.at", "gmx.ch"], exchangers: &[], incoming: ("imap.gmx.net", 993, Guard::Tls), outgoing: ("mail.gmx.net", 465, Guard::Tls), page: "" },
    Known { name: "GMX", domains: &["gmx.com", "gmx.us", "gmx.co.uk", "gmx.fr", "gmx.es"], exchangers: &[], incoming: ("imap.gmx.com", 993, Guard::Tls), outgoing: ("mail.gmx.com", 465, Guard::Tls), page: "" },
    Known { name: "WEB.DE", domains: &["web.de"], exchangers: &[], incoming: ("imap.web.de", 993, Guard::Tls), outgoing: ("smtp.web.de", 465, Guard::Tls), page: "" },
    Known { name: "mail.com", domains: &["mail.com", "email.com"], exchangers: &[], incoming: ("imap.mail.com", 993, Guard::Tls), outgoing: ("smtp.mail.com", 465, Guard::Tls), page: "" },
    Known { name: "Mail.ru", domains: &["mail.ru", "inbox.ru", "list.ru", "bk.ru"], exchangers: &["mail.ru"], incoming: ("imap.mail.ru", 993, Guard::Tls), outgoing: ("smtp.mail.ru", 465, Guard::Tls), page: "https://account.mail.ru/user/2-step-auth/passwords" },
    Known { name: "Yandex Mail", domains: &["yandex.*", "ya.ru"], exchangers: &["yandex.net", "yandex.ru"], incoming: ("imap.yandex.com", 993, Guard::Tls), outgoing: ("smtp.yandex.com", 465, Guard::Tls), page: "https://id.yandex.com/security/app-passwords" },
    Known { name: "Zoho Mail", domains: &["zoho.com", "zohomail.com"], exchangers: &[], incoming: ("imap.zoho.com", 993, Guard::Tls), outgoing: ("smtp.zoho.com", 465, Guard::Tls), page: "https://accounts.zoho.com/home#security/app_password" },
    Known { name: "Posteo", domains: &["posteo.*"], exchangers: &["posteo.de"], incoming: ("posteo.de", 993, Guard::Tls), outgoing: ("posteo.de", 465, Guard::Tls), page: "" },
    Known { name: "mailbox.org", domains: &["mailbox.org"], exchangers: &["mailbox.org"], incoming: ("imap.mailbox.org", 993, Guard::Tls), outgoing: ("smtp.mailbox.org", 465, Guard::Tls), page: "" },
];

fn host((name, port, guard): (&str, u16, Guard)) -> Host {
    Host { name: name.into(), port, guard }
}

fn domain(address: &str) -> String {
    address.rsplit_once('@').map_or("", |(_, domain)| domain).trim().trim_end_matches('.').to_ascii_lowercase()
}

fn at_home(domain: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|known| known.domains.iter().any(|own| match own.strip_suffix(".*") {
        // Under any country: `yahoo.co.id` as well as `yahoo.de`.
        Some(name) => domain.strip_prefix(name).and_then(|rest| rest.strip_prefix('.')).is_some_and(|land| land.len() <= 6 && !land.is_empty()),
        None => domain == *own,
    }))
}

fn exchanged(host: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|known| known.exchangers.iter().any(|own| host.strip_suffix(own).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))))
}

/// Where a person makes a password for this app, if their service wants one. Nothing when it takes the usual one.
pub fn page(address: &str, service: &str) -> &'static str {
    KNOWN.iter().find(|known| known.name == service).or_else(|| at_home(&domain(address))).map_or("", |known| known.page)
}

/// The servers that this address may have, for somebody who types them. They have no name where a person signs in on a page.
pub fn servers(address: &str) -> (Host, Host) {
    let domain = domain(address);
    match at_home(&domain) {
        Some(known) if !known.incoming.0.is_empty() => (host(known.incoming), host(known.outgoing)),
        Some(_) => (host(("", 993, Guard::Tls)), host(("", 465, Guard::Tls))),
        None => (host((&format!("imap.{domain}"), 993, Guard::Tls)), host((&format!("smtp.{domain}"), 465, Guard::Tls))),
    }
}

/// How this service is called, before anybody was asked. Nothing for an address that is not known here.
pub fn called(address: &str) -> Option<&'static str> {
    at_home(&domain(address)).map(|known| known.name)
}

/// What may be right, the best first.
#[derive(Debug, Default, PartialEq)]
struct Maybe {
    name: String,
    incoming: Vec<Host>,
    outgoing: Vec<Host>,
    /// The name before the `@` alone is how this service knows people.
    short: bool,
}

impl Maybe {
    fn of(known: &Known) -> Self {
        Self { name: known.name.into(), incoming: vec![host(known.incoming)], outgoing: vec![host(known.outgoing)], short: false }
    }

    fn is_whole(&self) -> bool {
        !self.incoming.is_empty() && !self.outgoing.is_empty()
    }
}

/// What somebody can mean by this password. One that was copied from a page can bring along what nobody sees, or a dash that only looks like the one
/// on the keyboard. So it is tried without them first, and then as it is.
fn meant(word: &str) -> Vec<String> {
    let seen: String = word.chars().filter_map(|one| match one {
        '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' => None,
        '\u{2010}'..='\u{2015}' | '\u{2212}' => Some('-'),
        _ if one.is_control() => None,
        _ if one.is_whitespace() => Some(' '),
        _ => Some(one),
    }).collect();
    let seen = seen.trim();
    if seen.is_empty() || seen == word { vec![word.into()] } else { vec![seen.into(), word.into()] }
}

/// Tries to get in, and gives the servers that let this person read and send, with the password that they took. `fetch` gets pages from the internet,
/// all at the same time.
pub fn join(address: &str, word: &str, by_hand: Option<Service>, config: &Arc<ClientConfig>, fetch: &dyn Fn(&[String]) -> Vec<Reply>) -> Result<(Service, String), Why> {
    let enter = |maybe: &Maybe, users: &[&str]| {
        let mut found = Err(Why::Away);
        for word in meant(word) {
            found = enter(maybe, users, &Secret::Word(word.clone()), config).map(|service| (service, word));
            if !matches!(found, Err(Why::Refused(..))) {
                break;
            }
        }
        found
    };
    let maybe = match by_hand {
        Some(service) if is_microsoft(&service.incoming.name) => return Err(Why::Microsoft),
        Some(service) => {
            let user = if service.user.is_empty() { address } else { &service.user };
            // Somebody can have their mail at iCloud under an address of another service.
            let known = || KNOWN.iter().find(|known| service.incoming.port == known.incoming.1 && service.incoming.name.eq_ignore_ascii_case(known.incoming.0)).map_or_else(|| domain(address), |known| known.name.into());
            let name = if service.name.is_empty() { known() } else { service.name.clone() };
            let maybe = Maybe { name, incoming: vec![service.incoming.clone()], outgoing: vec![service.outgoing.clone()], short: false };
            return enter(&maybe, &if service.sender.is_empty() { vec![user] } else { vec![user, &service.sender] });
        }
        None => look_up(&domain(address), config, fetch)?,
    };
    let short = address.rsplit_once('@').map_or(address, |(short, _)| short);
    enter(&maybe, &if maybe.short { [short, address] } else { [address, short] })
}

/// Whether a server of this name is one of Microsoft's, which takes no password.
fn is_microsoft(host: &str) -> bool {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    ["office365.com", "outlook.com"].iter().any(|own| host == *own || host.strip_suffix(own).is_some_and(|rest| rest.ends_with('.')))
}

/// On whose page a person signs in to a server of this name, because it is not the place for a password.
fn on_a_page(host: &str) -> Option<Why> {
    let is_google = ["gmail.com", "googlemail.com"].iter().any(|own| host.strip_suffix(own).is_some_and(|rest| rest.ends_with('.')));
    if is_google { Some(Why::Google) } else { is_microsoft(host).then_some(Why::Microsoft) }
}

/// The same for somebody who signed in on the page of Microsoft and wants IMAP.
pub fn join_microsoft(address: &str, token: &str, personal: bool, config: &Arc<ClientConfig>) -> Result<Service, Why> {
    // A person's own address goes out through another server than one of a company.
    let own = personal || at_home(&domain(address)).is_some_and(|known| known.name == MICROSOFT);
    let outgoing = host((if own { "smtp-mail.outlook.com" } else { "smtp.office365.com" }, 587, Guard::Start));
    let maybe = Maybe { name: MICROSOFT_IMAP.into(), incoming: vec![host(("outlook.office365.com", 993, Guard::Tls))], outgoing: vec![outgoing], short: false };
    match enter(&maybe, &[address], &Secret::Token(token.into()), config) {
        Ok(service) => Ok(Service { keeps: true, ..service }),
        // Microsoft has just let the person in, so only the mailbox can be shut.
        Err(Why::Refused(_, said)) if own => Err(Why::Closed(said)),
        Err(why) => Err(why),
    }
}

fn enter(maybe: &Maybe, users: &[&str], secret: &Secret, config: &Arc<ClientConfig>) -> Result<Service, Why> {
    let (mut why, mut found) = (Why::Away, None);
    'all: for host in &maybe.incoming {
        for user in users {
            match Talk::open(host, user, secret, config) {
                Ok(_) => {
                    found = Some((host, *user));
                    break 'all;
                }
                Err(Trouble::Refused(said) | Trouble::No(said)) => why = Why::Refused(maybe.name.clone(), super::spoken(&said).into()),
                Err(Trouble::Away(said) | Trouble::Lost(said)) => {
                    if said.contains("certificate") && !matches!(why, Why::Refused(..)) {
                        why = Why::Unproven(host.name.clone());
                    }
                    // Another name for the person does not wake a server.
                    break;
                }
            }
        }
    }
    let Some((incoming, user)) = found else { return Err(why) };
    let mut why = Why::Mute(maybe.name.clone(), String::new());
    for host in &maybe.outgoing {
        for sender in std::iter::once(user).chain(users.iter().copied().filter(|other| *other != user)) {
            match smtp::knock(host, sender, secret, config) {
                Ok(()) => {
                    let sender = if sender == user { String::new() } else { sender.into() };
                    return Ok(Service { name: maybe.name.clone(), user: user.into(), sender, incoming: incoming.clone(), outgoing: host.clone(), ..Service::default() });
                }
                Err(Trouble::Refused(said) | Trouble::No(said)) => why = Why::Mute(maybe.name.clone(), super::spoken(&said).into()),
                Err(_) => break,
            }
        }
    }
    Err(why)
}

fn look_up(domain: &str, config: &Arc<ClientConfig>, fetch: &dyn Fn(&[String]) -> Vec<Reply>) -> Result<Maybe, Why> {
    let known = |known: &Known| match known.name {
        GOOGLE => Err(Why::Google),
        MICROSOFT => Err(Why::Microsoft),
        _ => Ok(Maybe::of(known)),
    };
    if let Some(at_home) = at_home(domain) {
        return known(at_home);
    }
    let exchangers = ask(domain, MX);
    if let Some(one) = exchangers.iter().find_map(|(_, host)| exchanged(host)) {
        return known(one);
    }
    // The own word of the domain comes first, and only its name goes to Mozilla, never the address.
    let ours = guard::owned(domain);
    let mut pages = vec![
        format!("https://autoconfig.{domain}/mail/config-v1.1.xml"), format!("https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml"), format!("https://autoconfig.thunderbird.net/v1.1/{domain}"),
    ];
    pages.extend(exchangers.first().map(|(_, host)| guard::owned(host)).filter(|theirs| *theirs != ours).map(|theirs| format!("https://autoconfig.thunderbird.net/v1.1/{theirs}")));
    let replies = fetch(&pages);
    for reply in &replies {
        if let Reply::Answer(200, page) = reply && let Some(found) = read(&String::from_utf8_lossy(page), domain) {
            return found;
        }
    }
    // Anybody on the way can change an answer about names. So what comes from there has to lie in the same domain, where a certificate proves it.
    let own = |mut hosts: Vec<(u16, String)>, guard: Guard| {
        hosts.retain(|(port, host)| *port > 0 && guard::owned(host) == ours);
        hosts.into_iter().map(move |(port, name)| Host { name, port, guard })
    };
    let mut maybe = Maybe { name: domain.into(), ..Maybe::default() };
    maybe.incoming.extend(own(ask(&format!("_imaps._tcp.{domain}"), SRV), Guard::Tls));
    maybe.outgoing.extend(own(ask(&format!("_submissions._tcp.{domain}"), SRV), Guard::Tls));
    maybe.outgoing.extend(own(ask(&format!("_submission._tcp.{domain}"), SRV), Guard::Start));
    if maybe.is_whole() {
        return Ok(maybe);
    }
    let names = |first: &str| {
        let mut names = vec![format!("{first}.{domain}"), format!("mail.{domain}"), domain.to_string()];
        names.extend(exchangers.iter().map(|(_, host)| host.clone()).filter(|host| guard::owned(host) == ours && !host.is_empty()));
        names
    };
    let doors = |names: Vec<String>, ports: &[(u16, Guard)]| ports.iter().flat_map(|(port, guard)| names.iter().map(|name| Host { name: name.clone(), port: *port, guard: *guard })).collect::<Vec<_>>();
    maybe.incoming.extend(doors(names("imap"), &[(993, Guard::Tls)]));
    maybe.outgoing.extend(doors(names("smtp"), &[(465, Guard::Tls), (587, Guard::Start)]));
    let mut why = Why::Unknown;
    for hosts in [&mut maybe.incoming, &mut maybe.outgoing] {
        let answers = std::thread::scope(|all| {
            let each: Vec<_> = hosts.iter().map(|host| all.spawn(|| answers(host, config))).collect();
            each.into_iter().map(|one| one.join().unwrap_or(Ok(false))).collect::<Vec<_>>()
        });
        if let Some((host, _)) = hosts.iter().zip(&answers).find(|(_, answer)| answer.is_err()) {
            why = Why::Unproven(host.name.clone());
        }
        let mut open = answers.iter().map(|answer| *answer == Ok(true));
        hosts.retain(|_| open.next() == Some(true));
    }
    if maybe.is_whole() {
        return Ok(maybe);
    }
    // Not one answer to anything means that this Mac has no internet, and not that the address is a strange one.
    Err(if exchangers.is_empty() && replies.iter().all(|reply| !matches!(reply, Reply::Answer(..))) { Why::Away } else { why })
}

/// Whether a server is there. An error when it is, and cannot prove who it is.
fn answers(host: &Host, config: &Arc<ClientConfig>) -> Result<bool, ()> {
    let Ok(mut wire) = Wire::open(&host.name, host.port) else { return Ok(false) };
    if host.guard != Guard::Tls {
        return Ok(true);
    }
    match wire.secure(&host.name, config) {
        Ok(()) => Ok(true),
        Err(trouble) if trouble.to_string().contains("certificate") => Err(()),
        Err(_) => Ok(false),
    }
}

/// The file that Thunderbird began with and that most services have. An error when it says that the mail is at Google or at Microsoft.
fn read(page: &str, domain: &str) -> Option<Result<Maybe, Why>> {
    let tag = |text: &str, name: &str| {
        let (_, rest) = text.split_once(&format!("<{name}>"))?;
        rest.split_once(&format!("</{name}>")).map(|(value, _)| value.trim().to_string())
    };
    let hosts = |kind: &str, is: &str| {
        let found: Vec<(Host, bool)> = page.split(&format!("<{kind} ")).skip(1).filter_map(|block| {
            let block = block.split(&format!("</{kind}>")).next()?;
            if !block.split('>').next()?.replace('\'', "\"").contains(&format!("type=\"{is}\"")) {
                return None;
            }
            let ways: Vec<&str> = block.split("<authentication>").skip(1).filter_map(|way| way.split('<').next()).map(str::trim).collect();
            let guard = match &*tag(block, "socketType")?.to_ascii_uppercase() { "SSL" | "TLS" => Guard::Tls, "STARTTLS" => Guard::Start, _ => return None };
            let name = tag(block, "hostname")?.replace("%EMAILDOMAIN%", domain).to_ascii_lowercase();
            let is_name = !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b".-".contains(&byte));
            let takes_word = ways.is_empty() || ways.iter().any(|way| *way != "OAuth2");
            (is_name && (takes_word || kind == "incomingServer" && on_a_page(&name).is_some())).then_some(())?;
            Some((Host { name, port: tag(block, "port")?.parse().ok()?, guard }, tag(block, "username").is_some_and(|user| user == "%EMAILLOCALPART%")))
        }).collect();
        found
    };
    let (mut incoming, mut outgoing) = (hosts("incomingServer", "imap"), hosts("outgoingServer", "smtp"));
    // A domain names the server that it likes best first.
    if let Some(why) = on_a_page(&incoming.first()?.0.name) {
        return Some(Err(why));
    }
    incoming.retain(|(host, _)| on_a_page(&host.name).is_none());
    for hosts in [&mut incoming, &mut outgoing] {
        // The lock from the first word on comes before the one that is asked for.
        hosts.sort_by_key(|(host, _)| host.guard == Guard::Start);
    }
    let short = incoming.first()?.1;
    let name = ["displayShortName", "displayName"].iter().filter_map(|name| tag(page, name)).find(|name| !name.is_empty() && name.len() <= 40 && !name.contains(['<', '%', '&'])).unwrap_or_else(|| domain.into());
    let maybe = Maybe { name, incoming: incoming.into_iter().map(|(host, _)| host).collect(), outgoing: outgoing.into_iter().map(|(host, _)| host).collect(), short };
    maybe.is_whole().then_some(Ok(maybe))
}

const MX: u16 = 15;
const SRV: u16 = 33;

#[link(name = "resolv")]
unsafe extern "C" {
    #[cfg_attr(target_vendor = "apple", link_name = "res_9_query")]
    fn res_query(name: *const libc::c_char, class: libc::c_int, kind: libc::c_int, answer: *mut u8, long: libc::c_int) -> libc::c_int;
}

/// Asks the servers of names that this computer uses. The best host comes first, with its port when the record has one.
fn ask(name: &str, kind: u16) -> Vec<(u16, String)> {
    let Ok(name) = CString::new(name) else { return vec![] };
    let mut answer = vec![0; 8 << 10];
    // SAFETY: the name ends with a zero, and the answer has as much room as it says.
    let long = unsafe { res_query(name.as_ptr(), 1, kind.into(), answer.as_mut_ptr(), answer.len() as libc::c_int) };
    // It says how long the answer is, also when that is more than there was room for.
    let long = usize::try_from(long).unwrap_or(0).min(answer.len());
    records(&answer[..long], kind).unwrap_or_default()
}

fn records(answer: &[u8], kind: u16) -> Option<Vec<(u16, String)>> {
    let two = |at: usize| Some(u16::from_be_bytes([*answer.get(at)?, *answer.get(at + 1)?]));
    let mut at = 12;
    for _ in 0..two(4)? {
        at = name(answer, at)?.1 + 4;
    }
    let mut found = vec![];
    for _ in 0..two(6)? {
        let after = name(answer, at)?.1;
        let (this, long) = (two(after)?, usize::from(two(after + 8)?));
        let data = after + 10;
        if this == kind {
            let (first, port, host) = if kind == MX { (two(data)?, 0, data + 2) } else { (two(data)?, two(data + 4)?, data + 6) };
            found.push((first, port, name(answer, host)?.0));
        }
        at = data + long;
    }
    found.sort_by_key(|(first, ..)| *first);
    Some(found.into_iter().map(|(_, port, host)| (port, host)).filter(|(_, host)| !host.is_empty()).collect())
}

/// A name in an answer, which may go on at an earlier place, and where the bytes after it begin.
fn name(answer: &[u8], mut at: usize) -> Option<(String, usize)> {
    let (mut found, mut end, mut hops) = (String::new(), None, 0);
    loop {
        let long = usize::from(*answer.get(at)?);
        if long >= 0xc0 {
            end.get_or_insert(at + 2);
            at = (long & 0x3f) << 8 | usize::from(*answer.get(at + 1)?);
            hops += 1;
            if hops > 20 {
                return None;
            }
            continue;
        }
        if long == 0 {
            return Some((found.to_ascii_lowercase(), end.unwrap_or(at + 1)));
        }
        if !found.is_empty() {
            found.push('.');
        }
        found.push_str(&String::from_utf8_lossy(answer.get(at + 1..at + 1 + long)?));
        at += 1 + long;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_microsoft_refuses_is_not_called_a_password() {
        let said = String::from("User is authenticated but not connected.");
        let (refused, closed) = (Why::Refused(MICROSOFT_IMAP.into(), said.clone()), Why::Closed(said));
        let (title, own) = closed.words("me@outlook.com");
        assert!(title == "IMAP is off for this mailbox" && own.contains("Let devices and apps use IMAP") && own.contains("without any setting") && own.ends_with("not connected."), "{own}");
        assert!(Why::Homeless(String::new()).words("me@mail.example").1.starts_with("me@mail.example can sign in at Microsoft"));
        assert!(is_microsoft("outlook.office365.com") && is_microsoft("Outlook.com") && !is_microsoft("mail.myoutlook.com"));
        let company = refused.words("me@studio.example").1;
        assert!(company.contains("administrator of studio.example") && !company.contains("password"), "{company}");
        assert!(Why::Mute(MICROSOFT_IMAP.into(), String::new()).words("me@studio.example").1.contains("Authenticated SMTP"));
    }

    #[test]
    fn knows_the_large_services() {
        assert_eq!(called("ana@yahoo.co.id"), Some("Yahoo Mail"));
        assert_eq!(called("ana@Hotmail.com"), Some(MICROSOFT));
        assert_eq!((called("ana@yahoo.example.com"), called("ana@liveshop.com"), called("ana@studio.example")), (None, None, None));
        assert_eq!(exchanged("studio-example.mail.protection.outlook.com").map(|known| known.name), Some(MICROSOFT));
        assert_eq!(exchanged("aspmx.l.google.com").map(|known| known.name), Some(GOOGLE));
        assert!(exchanged("mx.notgoogle.com").is_none());
        assert!(page("ana@me.com", "").starts_with("https://account.apple.com/"));
    }

    #[test]
    fn reads_what_a_domain_says_about_itself() {
        let page = r#"<clientConfig version="1.1"><emailProvider id="studio.example"><domain>studio.example</domain><displayName>Studio Mail</displayName>
            <incomingServer type="pop3"><hostname>pop.studio.example</hostname><port>995</port><socketType>SSL</socketType></incomingServer>
            <incomingServer type="imap"><hostname>mail.%EMAILDOMAIN%</hostname><port>143</port><socketType>STARTTLS</socketType><username>%EMAILLOCALPART%</username></incomingServer>
            <incomingServer type="imap"><hostname>mail.studio.example</hostname><port>993</port><socketType>SSL</socketType><authentication>OAuth2</authentication><authentication>password-cleartext</authentication><username>%EMAILADDRESS%</username></incomingServer>
            <incomingServer type="imap"><hostname>open.studio.example</hostname><port>143</port><socketType>plain</socketType></incomingServer>
            <outgoingServer type="smtp"><hostname>mail.studio.example</hostname><port>465</port><socketType>SSL</socketType></outgoingServer></emailProvider></clientConfig>"#;
        let host = |port, guard| Host { name: "mail.studio.example".into(), port, guard };
        let maybe = Maybe { name: "Studio Mail".into(), incoming: vec![host(993, Guard::Tls), host(143, Guard::Start)], outgoing: vec![host(465, Guard::Tls)], short: false };
        assert_eq!(read(page, "studio.example"), Some(Ok(maybe)));
        assert_eq!(read(&page.replace("mail.studio.example", "bad host/"), "studio.example"), None);
        assert_eq!(read("<html>Not found</html>", "studio.example"), None);
    }

    /// As a university writes it whose mail comes in over other servers than those of Microsoft.
    #[test]
    fn a_domain_can_say_that_its_mail_is_at_microsoft_or_google() {
        let one = |kind: &str, is: &str, host: &str, guard: &str, way: &str| format!("<{kind} type=\"{is}\">\n<hostname>{host}</hostname><port>993</port><socketType>{guard}</socketType><authentication>{way}</authentication></{kind}>");
        let page = |hosts: &[(&str, &str, &str)], out: &str| {
            let incoming: String = hosts.iter().map(|(host, guard, way)| one("incomingServer", "imap", host, guard, way)).collect();
            format!("<?php ?>\n<clientConfig version=\"1.1\"><displayShortName>Studio</displayShortName>{incoming}{}</clientConfig>", one("outgoingServer", "smtp", out, "STARTTLS", if out == "smtp.studio.example" { "password-cleartext" } else { "OAuth2" }))
        };
        let read = |hosts: &[(&str, &str, &str)], out: &str| read(&page(hosts, out), "studio.example");
        let (office, own) = (("outlook.office365.com", "SSL", "OAuth2"), ("mail.studio.example", "STARTTLS", "password-cleartext"));
        assert_eq!(read(&[office], "smtp.office365.com"), Some(Err(Why::Microsoft)));
        assert_eq!(read(&[("imap.gmail.com", "SSL", "OAuth2")], "smtp.gmail.com"), Some(Err(Why::Google)));
        assert_eq!(read(&[("outlook.office365.com", "SSL", "password-cleartext")], "smtp.office365.com"), Some(Err(Why::Microsoft)));
        // Where the mail goes out does not change where it is.
        assert_eq!(read(&[office, own], "smtp.studio.example"), Some(Err(Why::Microsoft)));
        let found = read(&[own, office], "smtp.studio.example").unwrap().unwrap();
        assert_eq!(found.incoming.iter().map(|host| &*host.name).collect::<Vec<_>>(), ["mail.studio.example"]);
        // Nobody gets into another service that takes no password.
        assert_eq!(read(&[("mail.studio.example", "SSL", "OAuth2")], "smtp.studio.example"), None);
        assert_eq!(read(&[("imap.notgmail.com", "SSL", "OAuth2")], "smtp.studio.example"), None);
    }

    #[test]
    fn a_password_from_a_page_loses_what_nobody_sees() {
        assert_eq!(meant("abcd-efgh-ijkl-mnop"), ["abcd-efgh-ijkl-mnop"]);
        for copied in ["abcd-efgh-ijkl-mnop\n", "\u{a0}abcd-efgh-ijkl-mnop ", "\u{200b}abcd-efgh-\u{ad}ijkl-mnop\u{feff}", "abcd\u{2011}efgh\u{2011}ijkl\u{2011}mnop\r\n"] {
            assert_eq!(meant(copied), ["abcd-efgh-ijkl-mnop", copied]);
        }
        // A space can be meant, so it is tried as well.
        assert_eq!(meant(" two words"), ["two words", " two words"]);
        assert_eq!(meant("  "), ["  "]);
    }

    #[test]
    fn the_servers_to_begin_with() {
        let names = |address: &str| { let (incoming, outgoing) = servers(address); (incoming.name, incoming.port, outgoing.name, outgoing.port) };
        assert_eq!(names("ana@studio.example"), ("imap.studio.example".into(), 993, "smtp.studio.example".into(), 465));
        assert_eq!(names("ana@icloud.com"), ("imap.mail.me.com".into(), 993, "smtp.mail.me.com".into(), 587));
        assert_eq!(names("ana@gmail.com"), (String::new(), 993, String::new(), 465));
        // Where the mail is counts, and not the address that somebody signs in with.
        assert!(page("ana@gmail.com", "iCloud").starts_with("https://account.apple.com/"));
    }

    #[test]
    fn reads_the_answer_about_names() {
        let mut answer = vec![0, 1, 0x81, 0x80, 0, 1, 0, 2, 0, 0, 0, 0];
        answer.extend(b"\x06studio\x07example\0\0\x0f\0\x01");
        for (first, host) in [(20, &b"\x04mail\xc0\x0c"[..]), (10, b"\x02mx\x04host\x03net\0")] {
            answer.extend([0xc0, 0x0c, 0, 15, 0, 1, 0, 0, 0, 60, 0, host.len() as u8 + 2, 0, first]);
            answer.extend(host);
        }
        assert_eq!(records(&answer, MX), Some(vec![(0, "mx.host.net".into()), (0, "mail.studio.example".into())]));
        // Whatever comes, nothing is read outside of it and nothing goes round for ever.
        for cut in 0..answer.len() {
            let _ = records(&answer[..cut], MX);
            let mut other = answer.clone();
            other[cut] = 0xc0;
            let _ = (records(&other, MX), records(&other, SRV));
        }
    }
}
