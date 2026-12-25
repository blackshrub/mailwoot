//! Mail of every service that speaks IMAP and SMTP. `office` answers the same calls as the Gmail API, so rules, reminders, the outbox,
//! the search and everything else work here as they do there. `talk` speaks IMAP over a `wire`, `smtp` sends, and `books` remembers which
//! mail lies in which folder.
use serde::{Deserialize, Serialize};

pub mod books;
pub mod find;
pub mod office;
pub mod smtp;
pub mod talk;
pub mod wire;

/// How a connection becomes private.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Guard {
    #[default]
    Tls,
    /// It begins in the open and is locked before the first secret.
    Start,
    /// Only for a service on this very computer.
    None,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Host {
    pub name: String,
    pub port: u16,
    #[serde(default)]
    pub guard: Guard,
}

impl Host {
    /// Whether it is this computer, where nobody can listen in on the way.
    pub fn is_here(&self) -> bool {
        matches!(&*self.name, "127.0.0.1" | "::1" | "localhost")
    }
}

/// In place of what a service says before the connection is private.
const TURNED_AWAY: &str = "the service let nobody in";

/// What proves to the service who asks.
#[derive(Clone, PartialEq)]
pub enum Secret {
    Word(String),
    /// Good for an hour, from the service's own page.
    Token(String),
}

/// Everything that is needed to reach the mail of an account.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Service {
    /// As the person knows it, such as `Outlook`.
    pub name: String,
    pub user: String,
    /// How the person is called where mail goes out, when that is something else.
    #[serde(default)]
    pub sender: String,
    pub incoming: Host,
    pub outgoing: Host,
    /// The service puts a mail that goes out among the sent ones by itself.
    #[serde(default)]
    pub keeps: bool,
    /// Where the service answers over HTTP, as Microsoft does. Empty for one that speaks IMAP and SMTP.
    #[serde(default)]
    pub graph: String,
}

impl Service {
    fn sender(&self) -> &str {
        if self.sender.is_empty() { &self.user } else { &self.sender }
    }
}

/// What the Keychain holds for an account that is not at Gmail: where its mail is, and the password or the key that stays.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pass {
    pub service: Service,
    #[serde(default)]
    pub word: String,
    #[serde(default)]
    pub key: String,
}

impl Pass {
    /// Nothing for the key of a Gmail account, which is a text of its own.
    pub fn read(text: &str) -> Option<Self> {
        if text.starts_with('{') { serde_json::from_str(text).ok() } else { None }
    }

    pub fn text(&self) -> String {
        serde_json::to_string(self).expect("text can be written as JSON")
    }
}

/// What the service says to a person, without the codes for programs before it.
fn spoken(why: &str) -> &str {
    let text = why.trim();
    let text = text.strip_prefix('[').and_then(|text| text.split_once(']')).map_or(text, |(_, text)| text.trim());
    if text.is_empty() { "The mail service said no without a reason." } else { text }
}

/// A mail with the line ends that every service expects.
pub fn crlf(raw: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    if memchr::memchr_iter(b'\n', raw).all(|n| n > 0 && raw[n - 1] == b'\r') {
        return raw.into();
    }
    let mut all = Vec::with_capacity(raw.len() + raw.len() / 40);
    for line in raw.split_inclusive(|byte| *byte == b'\n') {
        match line.strip_suffix(b"\n") {
            Some(text) => {
                all.extend(text.strip_suffix(b"\r").unwrap_or(text));
                all.extend(b"\r\n");
            }
            None => all.extend(line),
        }
    }
    all.into()
}
