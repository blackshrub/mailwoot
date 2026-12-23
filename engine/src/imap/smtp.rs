//! Hands a mail to the service that delivers it.
use std::io;
use std::sync::Arc;

use rustls::ClientConfig;

use super::talk::{Result, Trouble};
use super::wire::Wire;
use super::{Guard, Host, Secret, TURNED_AWAY, crlf};
use crate::mime::pack;

pub struct Letter<'a> {
    pub from: &'a str,
    pub to: &'a [String],
    pub mail: &'a [u8],
}

struct Clerk {
    wire: Wire,
    /// What the service is able to do, in capitals.
    can: Vec<String>,
}

fn away(trouble: io::Error) -> Trouble {
    Trouble::Away(trouble.to_string())
}

impl Clerk {
    fn hear(&mut self) -> io::Result<(u16, Vec<String>)> {
        let mut lines = vec![];
        loop {
            let line = String::from_utf8_lossy(&self.wire.line()?).into_owned();
            let code = line.get(..3).and_then(|code| code.parse().ok()).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, line.clone()))?;
            lines.push(line.get(4..).unwrap_or_default().trim().to_string());
            if line.as_bytes().get(3) != Some(&b'-') {
                return Ok((code, lines));
            }
        }
    }

    /// A command before the mail itself goes out. Whatever goes wrong here, nothing was sent.
    fn ask(&mut self, command: &str) -> Result<(u16, String)> {
        self.wire.send(format!("{command}\r\n").as_bytes()).map_err(away)?;
        let (code, lines) = self.hear().map_err(away)?;
        Ok((code, lines.join(" ")))
    }

    fn must(&mut self, command: &str) -> Result<String> {
        judge(self.ask(command)?)
    }

    fn greet(&mut self) -> Result<()> {
        self.wire.send(b"EHLO [127.0.0.1]\r\n").map_err(away)?;
        let (code, lines) = self.hear().map_err(away)?;
        self.can = if code == 250 { lines.into_iter().skip(1).map(|line| line.to_uppercase()).collect() } else { vec![] };
        if code == 250 { Ok(()) } else { self.must("HELO [127.0.0.1]").map(drop) }
    }

    fn able(&self, what: &str) -> bool {
        self.can.iter().any(|line| line.split([' ', '=']).next() == Some(what))
    }

    fn enter(&mut self, user: &str, secret: &Secret) -> Result<()> {
        let ways: Vec<String> = self.can.iter().filter(|line| line.starts_with("AUTH")).flat_map(|line| line[4..].split([' ', '='])).map(String::from).collect();
        let is_way = |way: &str| ways.iter().any(|one| one == way);
        let answer = match secret {
            Secret::Token(token) => self.ask(&format!("AUTH XOAUTH2 {}", pack(format!("user={user}\x01auth=Bearer {token}\x01\x01").as_bytes())))?,
            Secret::Word(word) if is_way("PLAIN") || !is_way("LOGIN") => self.ask(&format!("AUTH PLAIN {}", pack(format!("\0{user}\0{word}").as_bytes())))?,
            Secret::Word(word) => {
                self.ask("AUTH LOGIN")?;
                self.ask(&pack(user.as_bytes()))?;
                self.ask(&pack(word.as_bytes()))?
            }
        };
        match answer {
            (200..300, _) => Ok(()),
            // Why the key is no good, to which an empty line is the answer.
            (334, _) => match self.ask("")? {
                (400..500, why) => Err(Trouble::Away(why)),
                (_, why) => Err(Trouble::Refused(why)),
            },
            (400..500, why) => Err(Trouble::Away(why)),
            (_, why) => Err(Trouble::Refused(why)),
        }
    }
}

fn judge((code, why): (u16, String)) -> Result<String> {
    match code {
        200..400 => Ok(why),
        // Not now, says the service. Later it may.
        400..500 => Err(Trouble::Away(why)),
        _ => Err(Trouble::No(why)),
    }
}

/// Knocks and shows the key.
fn open(host: &Host, user: &str, secret: &Secret, config: &Arc<ClientConfig>) -> Result<Clerk> {
    let mut wire = Wire::open(&host.name, host.port).map_err(away)?;
    if host.guard == Guard::Tls {
        wire.secure(&host.name, config).map_err(away)?;
    }
    let mut clerk = Clerk { wire, can: vec![] };
    let (code, lines) = clerk.hear().map_err(away)?;
    // Before the lock anybody on the way may have written the answer, so the person never gets to read it.
    let private = clerk.wire.is_private();
    if code != 220 {
        return Err(Trouble::Away(if private { lines.join(" ") } else { TURNED_AWAY.into() }));
    }
    clerk.greet().map_err(|trouble| if private { trouble } else { Trouble::Away(TURNED_AWAY.into()) })?;
    if host.guard == Guard::Start {
        clerk.must("STARTTLS").map_err(|_| Trouble::Away("no private connection".into()))?;
        clerk.wire.secure(&host.name, config).map_err(away)?;
        clerk.greet()?;
    }
    if !clerk.wire.is_private() && !host.is_here() {
        return Err(Trouble::Away("no private connection".into()));
    }
    clerk.enter(user, secret)?;
    Ok(clerk)
}

/// Whether the service lets this person send.
pub fn knock(host: &Host, user: &str, secret: &Secret, config: &Arc<ClientConfig>) -> Result<()> {
    let mut clerk = open(host, user, secret, config)?;
    let _ = clerk.wire.send(b"QUIT\r\n");
    Ok(())
}

/// Sends a mail to everybody or to nobody. `maybe` runs right before the line that makes it final: from there on, an answer that does not come
/// leaves open whether it went out, and only then the trouble is `Lost`.
pub fn send(host: &Host, user: &str, secret: &Secret, config: &Arc<ClientConfig>, letter: &Letter, maybe: &mut dyn FnMut() -> Result<()>) -> Result<()> {
    let mut clerk = open(host, user, secret, config)?;
    let mail = in_the_open(letter.mail);
    let size = if clerk.able("SIZE") { format!(" SIZE={}", mail.len()) } else { String::new() };
    let eight = if clerk.able("8BITMIME") && !letter.mail.is_ascii() { " BODY=8BITMIME" } else { "" };
    let wide = !letter.from.is_ascii() || letter.to.iter().any(|to| !to.is_ascii());
    if wide && !clerk.able("SMTPUTF8") {
        return Err(Trouble::No("The service cannot send to an address with letters outside of a to z.".into()));
    }
    clerk.must(&format!("MAIL FROM:<{}>{size}{eight}{}", letter.from, if wide { " SMTPUTF8" } else { "" }))?;
    for to in letter.to {
        clerk.must(&format!("RCPT TO:<{to}>")).map_err(|trouble| match trouble {
            Trouble::No(why) => Trouble::No(format!("{to}: {why}")),
            trouble => trouble,
        })?;
    }
    clerk.must("DATA")?;
    clerk.wire.send(&mail).map_err(away)?;
    maybe()?;
    clerk.wire.send(b".\r\n")?;
    let (code, lines) = clerk.hear()?;
    if !(200..300).contains(&code) {
        return Err(Trouble::No(lines.join(" ")));
    }
    let _ = clerk.wire.send(b"QUIT\r\n");
    Ok(())
}

/// The mail as everybody gets it: without the names of those who get it in secret, and with a second dot where a line begins with one.
fn in_the_open(mail: &[u8]) -> Vec<u8> {
    let mail = crlf(mail);
    let mut all = Vec::with_capacity(mail.len() + 64);
    let (mut head, mut secret) = (true, false);
    for line in mail.split_inclusive(|byte| *byte == b'\n') {
        if head {
            if line == b"\r\n" {
                head = false;
            } else {
                if !line.starts_with(b" ") && !line.starts_with(b"\t") {
                    let name = line.split(|byte| *byte == b':').next().unwrap_or_default();
                    secret = name.eq_ignore_ascii_case(b"bcc") || name.eq_ignore_ascii_case(b"resent-bcc");
                }
                if secret {
                    continue;
                }
            }
        }
        if line.starts_with(b".") {
            all.push(b'.');
        }
        all.extend(line);
    }
    if !all.ends_with(b"\r\n") {
        all.extend(b"\r\n");
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_sees_who_gets_it_in_secret() {
        let mail = in_the_open(b"To: a@x.example\nBcc: b@x.example,\n c@x.example\nSubject: Bcc: d\n\nBcc: stays\n.\n..two\nend");
        assert_eq!(String::from_utf8_lossy(&mail), "To: a@x.example\r\nSubject: Bcc: d\r\n\r\nBcc: stays\r\n..\r\n...two\r\nend\r\n");
    }
}
