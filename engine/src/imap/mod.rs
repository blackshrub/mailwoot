//! Mail of every service that speaks IMAP and SMTP. `office` answers the same calls as the Gmail API, so rules, reminders, the outbox,
//! the search and everything else work here as they do there. `talk` speaks IMAP over a `wire`, `smtp` sends, and `books` remembers which
//! mail lies in which folder.
use serde::{Deserialize, Serialize};

pub mod books;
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
    pub incoming: Host,
    pub outgoing: Host,
    /// The service puts a mail that goes out among the sent ones by itself.
    #[serde(default)]
    pub keeps: bool,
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
