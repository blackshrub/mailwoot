//! Signing in with Microsoft, in the browser as with Google. What comes back opens the mail of Outlook.com and of a company at Microsoft 365
//! over Microsoft Graph, which needs no setting of the mailbox. Whoever wants IMAP and SMTP gets a key for those. Microsoft takes no password there.
use std::io;
use std::path::Path;

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use serde::Deserialize;

use crate::google::{Code, Door, Token, form};
use crate::sync::Method;
use crate::worker::Request;

const API: &str = "https://graph.microsoft.com/v1.0";
/// For accounts of a company or a school and for those of a person.
const PAGE: &str = "https://login.microsoftonline.com/common/oauth2/v2.0";

/// The way into a mailbox at Microsoft.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Way {
    #[default]
    Graph,
    /// Only for whoever chooses it, because the mailbox has to allow it.
    Imap,
}

impl Way {
    /// What the page of Microsoft asks the person for: to read and to send.
    fn asks(self) -> [&'static str; 2] {
        match self {
            Self::Graph => ["https://graph.microsoft.com/Mail.ReadWrite", "https://graph.microsoft.com/Mail.Send"],
            Self::Imap => ["https://outlook.office.com/IMAP.AccessAsUser.All", "https://outlook.office.com/SMTP.Send"],
        }
    }

    fn scope(self) -> String {
        format!("{} offline_access openid email profile", self.asks().join(" "))
    }
}

/// How this app is known to Microsoft. An app on a computer has no secret there.
#[derive(Clone, Deserialize)]
pub struct Microsoft {
    client_id: String,
    /// Only trials have another one.
    #[serde(default = "page")]
    page: String,
    /// Where the mail is asked for. Trials have their own here too.
    #[serde(default = "api")]
    pub api: String,
}

fn api() -> String {
    API.into()
}

fn page() -> String {
    PAGE.into()
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Who {
    email: String,
    preferred_username: String,
    tid: String,
}

/// Where Microsoft keeps the accounts of persons, as its guide to the id token names it. A company has another number.
const PERSONS: &str = "9188040d-6c67-4c5b-b112-36a304b66dad";

impl Microsoft {
    pub fn read(path: &Path) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(path).ok()?).ok()
    }

    /// See `Google::door`.
    pub fn door(&self, way: Way, address: Option<&str>, random: &[u8; 48], sha256: impl Fn(&[u8]) -> [u8; 32]) -> io::Result<Door> {
        let scope = way.scope();
        let whose = address.map_or(("prompt", "select_account"), |address| ("login_hint", address));
        let asked = [("client_id", &*self.client_id), ("response_type", "code"), ("response_mode", "query"), ("scope", &*scope), whose];
        // Any port is allowed for this name, and not for the number of this computer.
        Door::open("localhost", &format!("{}/authorize", self.page), &asked, random, sha256)
    }

    /// The page where the administrator of a company or a school approves this app for everybody there.
    pub fn approval(&self) -> String {
        let asked = form(&[("client_id", &*self.client_id), ("scope", &Way::Graph.scope()), ("redirect_uri", "http://localhost")]);
        format!("{}/adminconsent?{asked}", self.page.replace("/common/oauth2/", "/organizations/"))
    }

    pub fn exchange(&self, way: Way, code: &Code) -> Request {
        self.token(way, &[("grant_type", "authorization_code"), ("code", code.code()), ("code_verifier", code.verifier()), ("redirect_uri", code.door())])
    }

    pub fn refresh(&self, way: Way, key: &str) -> Request {
        self.token(way, &[("grant_type", "refresh_token"), ("refresh_token", key)])
    }

    fn token(&self, way: Way, asked: &[(&str, &str)]) -> Request {
        // A person can have allowed both ways, and a key opens only one of them.
        let body = form(&[asked, &[("client_id", &self.client_id), ("scope", &way.scope())]].concat());
        Request { method: Method::Post, url: format!("{}/token", self.page), token: String::new(), kind: "application/x-www-form-urlencoded", body: Some(body.into_bytes()), more: vec![] }
    }
}

/// Whether the page of a company or a school said no, by the reason that came back. Such a reason has a number. The page for the account of a person,
/// who can press Cancel there, gives none.
pub fn is_company(reason: &str) -> bool {
    reason.contains("AADSTS")
}

/// Whether it opens the mail, also to send, and stays good.
pub fn is_enough(way: Way, token: &Token) -> bool {
    // Microsoft leaves its own address out of the names now and then.
    way.asks().iter().all(|ask| token.allows(ask) || token.allows(ask.rsplit('/').next().unwrap_or(ask))) && !token.refresh_token.is_empty()
}

/// It came straight from Microsoft over a private connection, so its signature proves nothing more.
fn who(token: &Token) -> Option<Who> {
    let who = BASE64_URL_SAFE_NO_PAD.decode(token.id_token.split('.').nth(1)?.trim_end_matches('=')).ok()?;
    serde_json::from_slice(&who).ok()
}

/// Whose it is.
pub fn address(token: &Token) -> Option<String> {
    let who = who(token)?;
    [who.email, who.preferred_username].into_iter().find(|address| address.contains('@'))
}

/// Whether it is the account of a person, who has no administrator. Its address can be at any mail service.
pub fn is_personal(token: &Token) -> bool {
    who(token).is_some_and(|who| who.tid == PERSONS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_mail_and_reads_whose_it_is() {
        let microsoft: Microsoft = serde_json::from_str(r#"{"client_id":"ours"}"#).unwrap();
        let door = microsoft.door(Way::Graph, None, &[7; 48], |_| [0; 32]).unwrap();
        assert!(door.page.starts_with("https://login.microsoftonline.com/common/oauth2/v2.0/authorize?client_id=ours&response_type=code&"), "{}", door.page);
        assert!(door.page.contains("&redirect_uri=http%3A%2F%2Flocalhost%3A") && door.page.contains("&prompt=select_account"), "{}", door.page);
        assert!(microsoft.door(Way::Imap, Some("me@x.example"), &[7; 48], |_| [0; 32]).unwrap().page.contains("&login_hint=me%40x.example"));
        assert!(door.page.contains("graph.microsoft.com%2FMail.ReadWrite") && !door.page.contains("IMAP"), "{}", door.page);
        let body = |way| String::from_utf8(microsoft.refresh(way, "a+b").body.unwrap()).unwrap();
        assert!(body(Way::Graph).starts_with("grant_type=refresh_token&refresh_token=a%2Bb&client_id=ours&scope=https%3A%2F%2Fgraph.microsoft.com%2FMail.ReadWrite"), "{}", body(Way::Graph));
        assert!(body(Way::Imap).contains("&scope=https%3A%2F%2Foutlook.office.com%2FIMAP.AccessAsUser.All"), "{}", body(Way::Imap));
        let page = microsoft.approval();
        assert!(page.starts_with("https://login.microsoftonline.com/organizations/v2.0/adminconsent?client_id=ours&scope=https%3A%2F%2Fgraph.microsoft.com%2FMail.ReadWrite") && page.ends_with("&redirect_uri=http%3A%2F%2Flocalhost"), "{page}");
        assert!(is_company("AADSTS65004: User declined to consent to access the app.") && !is_company("The user has denied access to the scope requested by the client application."));
        let personal = |tid: &str| {
            let who = BASE64_URL_SAFE_NO_PAD.encode(format!(r#"{{"email":"me@mail.example","tid":"{tid}"}}"#));
            is_personal(&serde_json::from_str(&format!(r#"{{"access_token":"a","expires_in":1,"id_token":"x.{who}.x"}}"#)).unwrap())
        };
        assert!(personal(PERSONS) && !personal("72f988bf-0000-0000-0000-000000000000"));
        let who = BASE64_URL_SAFE_NO_PAD.encode(r#"{"preferred_username":"me@studio.example"}"#);
        let token = |scope: &str| serde_json::from_str::<Token>(&format!(r#"{{"access_token":"a","expires_in":1,"refresh_token":"b","scope":"{scope}","id_token":"x.{who}.y"}}"#)).unwrap();
        assert_eq!(address(&token("")).as_deref(), Some("me@studio.example"));
        let both = Way::Graph.asks().join(" ");
        assert!(is_enough(Way::Graph, &token(&format!("openid {both}"))) && is_enough(Way::Graph, &token("Mail.Send Mail.ReadWrite openid")));
        assert!(!is_enough(Way::Graph, &token("Mail.ReadWrite")) && !is_enough(Way::Imap, &token(&both)));
    }
}
