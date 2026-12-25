//! Signing in with Google the way it is meant for programs on a computer: the person agrees in their own browser, which then hands a code to
//! an address on this computer. The password never comes here.
use std::fmt::Write as _;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use serde::Deserialize;

use crate::sync::Method;
use crate::worker::Request;

/// To read, sort, write and send, and nothing else: every call that the engine makes is allowed by this one. Google refuses programs that ask
/// for more than they use.
const MAIL: &str = "https://www.googleapis.com/auth/gmail.modify";
/// The person's own photo, for the disc of their account. Mail works without it.
const FACE: &str = "https://www.googleapis.com/auth/userinfo.profile";
/// What earlier versions asked for. It holds all of the above.
const ALL: &str = "https://mail.google.com/";

/// The file that Google's console gives for a client of the kind "Desktop app". It is not part of the program.
#[derive(Clone, Deserialize)]
pub struct Google {
    client_id: String,
    client_secret: String,
    auth_uri: String,
    token_uri: String,
    /// Only trials have another one.
    #[serde(default = "gmail")]
    pub api_uri: String,
}

fn gmail() -> String {
    "https://gmail.googleapis.com".into()
}

#[derive(Deserialize)]
struct File {
    installed: Google,
}

/// What Google gives for a code or a key.
#[derive(Debug, Deserialize)]
pub struct Token {
    pub access_token: String,
    /// In seconds.
    pub expires_in: i64,
    /// The key that stays. Only the first answer has it.
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    scope: String,
    /// Says whose it is. Google is asked for that in another way.
    #[serde(default)]
    pub id_token: String,
}

impl Token {
    /// The person can leave out a permission on Google's page.
    pub fn is_enough(&self) -> bool {
        (self.allows(MAIL) || self.allows(ALL)) && !self.refresh_token.is_empty()
    }

    pub fn allows(&self, what: &str) -> bool {
        self.scope.split(' ').any(|scope| scope == what)
    }

    /// Accounts that were added before Mailwoot asked for the photo do not have this.
    pub fn has_face(&self) -> bool {
        self.allows(FACE)
    }
}

/// What the browser brought back.
#[derive(Debug)]
pub struct Code {
    code: String,
    verifier: String,
    door: String,
}

impl Code {
    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn verifier(&self) -> &str {
        &self.verifier
    }

    pub fn door(&self) -> &str {
        &self.door
    }
}

/// The address on this computer where the browser brings the code.
pub struct Door {
    listener: TcpListener,
    state: String,
    verifier: String,
    door: String,
    /// Whose page it is.
    who: &'static str,
    /// The page to show to the person.
    pub page: String,
}

impl Google {
    pub fn read(path: &Path) -> Option<Self> {
        serde_json::from_slice::<File>(&std::fs::read(path).ok()?).ok().map(|file| file.installed)
    }

    /// `random` must be new each time. `sha256` comes from the system. With an address Google does not ask which account it is about.
    pub fn door(&self, address: Option<&str>, random: &[u8; 48], sha256: impl Fn(&[u8]) -> [u8; 32]) -> io::Result<Door> {
        let scope = format!("{MAIL} {FACE}");
        let mut asked = vec![("client_id", &*self.client_id), ("response_type", "code"), ("scope", &*scope), ("access_type", "offline"), ("prompt", if address.is_some() { "consent" } else { "select_account consent" })];
        asked.extend(address.map(|address| ("login_hint", address)));
        Door::open("Google", "127.0.0.1", &self.auth_uri, &asked, random, sha256)
    }

    pub fn exchange(&self, code: &Code) -> Request {
        self.token(&[("grant_type", "authorization_code"), ("code", &code.code), ("code_verifier", &code.verifier), ("redirect_uri", &code.door)])
    }

    /// A new access token, which is good for an hour.
    pub fn refresh(&self, key: &str) -> Request {
        self.token(&[("grant_type", "refresh_token"), ("refresh_token", key)])
    }

    /// Asks where the photo of the person is.
    pub fn face(&self, token: &str) -> Request {
        let api = if self.api_uri == gmail() { "https://www.googleapis.com" } else { &self.api_uri };
        Request { method: Method::Get, url: format!("{api}/oauth2/v2/userinfo?fields=picture"), token: token.into(), kind: "", body: None }
    }

    fn token(&self, asked: &[(&str, &str)]) -> Request {
        let body = form(&[asked, &[("client_id", &self.client_id), ("client_secret", &self.client_secret)]].concat());
        Request { method: Method::Post, url: self.token_uri.clone(), token: String::new(), kind: "application/x-www-form-urlencoded", body: Some(body.into_bytes()) }
    }
}

impl Door {
    /// `here` is how `who` calls this computer.
    pub(crate) fn open(who: &'static str, here: &str, page: &str, asked: &[(&str, &str)], random: &[u8; 48], sha256: impl Fn(&[u8]) -> [u8; 32]) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let door = format!("http://{here}:{}", listener.local_addr()?.port());
        let (state, verifier) = (BASE64_URL_SAFE_NO_PAD.encode(&random[..16]), BASE64_URL_SAFE_NO_PAD.encode(&random[16..]));
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(sha256(verifier.as_bytes()));
        let asked = form(&[asked, &[("redirect_uri", &door), ("state", &state), ("code_challenge", &challenge), ("code_challenge_method", "S256")]].concat());
        Ok(Self { listener, state, verifier, who, page: format!("{page}?{asked}"), door })
    }

    /// Waits for the browser. Without a code, what the page gave as the reason, which is empty when it gave none.
    pub fn wait(self) -> io::Result<Result<Code, String>> {
        loop {
            let (mut browser, _) = self.listener.accept()?;
            browser.set_read_timeout(Some(Duration::from_secs(5)))?;
            let (mut asked, mut part) = (vec![], [0; 2048]);
            while !asked.windows(4).any(|end| end == b"\r\n\r\n") && asked.len() < 16_384 {
                match browser.read(&mut part) {
                    Ok(count @ 1..) => asked.extend(&part[..count]),
                    _ => break,
                }
            }
            let asked = String::from_utf8_lossy(&asked);
            let query = asked.split(' ').nth(1).and_then(|path| path.split_once('?')).map_or("", |(_, query)| query);
            let of = |name: &str| query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('=')).map(plain);
            // Browsers also ask for an icon, and anyone on this computer can knock.
            let ours = of("state").as_deref() == Some(&self.state);
            let code = of("code");
            let text = match (ours, &code) {
                (false, _) => String::new(),
                (_, Some(_)) => page("You can close this tab", &format!("Mailwoot has the answer from {} and goes on in its own window.", self.who)),
                (_, None) => page("The account was not added", "Nothing was changed. To try again, go back to Mailwoot and add the account once more."),
            };
            let _ = write!(
                browser, "HTTP/1.1 {}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                if ours { "200 OK" } else { "404 Not Found" }, text.len(),
            );
            if ours {
                return Ok(code.map(|code| Code { code, verifier: self.verifier, door: self.door }).ok_or_else(|| of("error_description").unwrap_or_default()));
            }
        }
    }
}

/// What the browser shows at the end. It asks for nothing from the internet, and its button opens the app, which is known to macOS by that address.
fn page(title: &str, text: &str) -> String {
    format!(
        "<!DOCTYPE html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{title}</title><link rel=\"icon\" href=\"data:,\">\
         <style>:root{{color-scheme:light dark;--ground:#f5f5f7;--text:#1d1d1f;--grey:#6e6e73;--blue:#0068d6}}\
         @media(prefers-color-scheme:dark){{:root{{--ground:#1c1c1e;--text:#f5f5f7;--grey:#a1a1a6;--blue:#0071e3}}}}\
         body{{margin:0;min-height:100vh;display:grid;place-items:center;background:var(--ground);color:var(--text);font:17px/1.5 system-ui}}\
         main{{max-width:26em;padding:32px;text-align:center}}svg{{width:88px}}h1{{margin:20px 0 8px;font-size:28px;line-height:1.2}}p{{margin:0 0 28px;color:var(--grey)}}\
         a{{display:inline-block;padding:10px 22px;border-radius:99px;background:var(--blue);color:#fff;text-decoration:none;font-weight:600}}</style>\
         <main><svg viewBox=\"0 0 88 64\" fill=\"none\" aria-hidden=\"true\"><rect width=\"88\" height=\"64\" rx=\"13\" fill=\"var(--blue)\"/>\
         <path d=\"M9 13l29.500 25a8.500 8.500 0 0 0 11 0L79 13\" stroke=\"#fff\" stroke-width=\"5\" stroke-linecap=\"round\"/></svg>\
         <h1>{title}</h1><p>{text}</p><a href=\"mailwoot:\">Open Mailwoot</a></main></html>"
    )
}

pub(crate) fn form(pairs: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (name, value) in pairs {
        let _ = write!(out, "{}{name}=", if out.is_empty() { "" } else { "&" });
        for byte in value.bytes() {
            let _ = if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) { write!(out, "{}", byte as char) } else { write!(out, "%{byte:02X}") };
        }
    }
    out
}

/// A value from an address, without its percent signs.
fn plain(text: &str) -> String {
    let mut parts = text.split('%');
    let mut out = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        match part.get(..2).and_then(|two| u8::from_str_radix(two, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                out.extend(&part.as_bytes()[2..]);
            }
            None => out.extend([b"%", part.as_bytes()].concat()),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;

    #[test]
    fn needs_the_permission_for_mail() {
        let token = |scope: &str| serde_json::from_str::<Token>(&format!(r#"{{"access_token":"a","expires_in":1,"refresh_token":"b","scope":"{scope}"}}"#)).unwrap().is_enough();
        assert!(token("openid https://www.googleapis.com/auth/gmail.modify") && token(ALL));
        assert!(!token("https://www.googleapis.com/auth/gmail.readonly") && !token(""));
    }

    #[test]
    fn takes_only_the_answer_it_asked_for() {
        let file = r#"{"installed":{"client_id":"ours.apps","client_secret":"secret","auth_uri":"https://login.example/a","token_uri":"https://login.example/t","project_id":"x"}}"#;
        let google = serde_json::from_str::<File>(file).unwrap().installed;
        assert_eq!(google.api_uri, "https://gmail.googleapis.com");
        let door = google.door(None, &[7; 48], |_| [0; 32]).unwrap();
        assert!(google.door(Some("me+a@x.id"), &[7; 48], |_| [0; 32]).unwrap().page.contains("&prompt=consent&login_hint=me%2Ba%40x.id&"));
        assert!(door.page.contains("&scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fgmail.modify%20https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fuserinfo.profile&"), "{}", door.page);
        assert!(door.page.starts_with("https://login.example/a?client_id=ours.apps&") && door.page.contains("&redirect_uri=http%3A%2F%2F127.0.0.1%3A"), "{}", door.page);
        let (address, state) = (door.door.strip_prefix("http://").unwrap().to_string(), door.state.clone());
        let knock = move |path: String| {
            let mut browser = TcpStream::connect(&address).unwrap();
            write!(browser, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut answer = String::new();
            browser.read_to_string(&mut answer).unwrap();
            answer[9..12].to_string()
        };
        let browser = std::thread::spawn(move || {
            [knock("/favicon.ico".into()), knock("/?state=other&code=palsu".into()), knock(format!("/?state={state}&code=4%2F0Abc&scope=x"))]
        });
        let code = door.wait().unwrap().unwrap();
        assert_eq!(browser.join().unwrap(), ["404", "404", "200"]);
        let asked = String::from_utf8(google.exchange(&code).body.unwrap()).unwrap();
        assert!(asked.contains("&code=4%2F0Abc&code_verifier=") && asked.ends_with("&client_id=ours.apps&client_secret=secret"), "{asked}");
    }
}
