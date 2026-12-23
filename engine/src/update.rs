//! Newer versions of the app: what the website says about the newest one, and whether that is worth having. Nothing in here is trusted. The app
//! that comes out of the download has to carry the signature of the one that is running, which macOS checks.
use serde::Deserialize;

/// The largest download that is taken. The app itself is a tenth of it.
const LARGEST: u64 = 100 << 20;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Offer {
    pub version: String,
    /// A zip with the app in it.
    pub url: String,
    pub size: u64,
    /// Of the zip, as 64 letters.
    pub sha256: String,
    /// The oldest macOS that it runs on.
    pub macos: String,
}

/// A version as its numbers. Zeros at its end mean nothing.
fn numbers(version: &str) -> Option<Vec<u32>> {
    let mut all = version.trim().split('.').map(|part| part.parse().ok()).collect::<Option<Vec<u32>>>()?;
    while all.last() == Some(&0) {
        all.pop();
    }
    Some(all)
}

/// Whether `other` comes after `this`. What is not a version never does.
pub fn is_newer(other: &str, this: &str) -> bool {
    matches!((numbers(other), numbers(this)), (Some(other), Some(this)) if other > this)
}

/// The version that the website offers, if this Mac can use it. `Err` when the answer makes no sense.
pub fn offer(answer: &[u8], version: &str, macos: &str) -> Result<Option<Offer>, &'static str> {
    let offer: Offer = serde_json::from_slice(answer).map_err(|_| "it is not an offer")?;
    let sound = numbers(&offer.version).is_some()
        && (offer.url.starts_with("https://") || offer.url.starts_with("file://"))
        && (1..=LARGEST).contains(&offer.size)
        && offer.sha256.len() == 64;
    if !sound {
        return Err("it is not complete");
    }
    let runs = offer.macos.is_empty() || !is_newer(&offer.macos, macos);
    Ok(Some(offer).filter(|offer| runs && is_newer(&offer.version, version)))
}

/// Whether these are the bytes that were offered.
pub fn is_it(offer: &Offer, size: usize, sha256: [u8; 32]) -> bool {
    use std::fmt::Write;
    let hex = sha256.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    });
    offer.size == size as u64 && offer.sha256.eq_ignore_ascii_case(&hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions_as_numbers() {
        assert!(is_newer("0.10.0", "0.9.9") && is_newer("1", "0.9") && is_newer("1.0.1", "1"));
        assert!(!is_newer("1.0.0", "1") && !is_newer("0.9", "0.9") && !is_newer("0.8", "0.9"));
        assert!(!is_newer("", "0.1") && !is_newer("2.0-beta", "0.1") && !is_newer("9999999999", "0.1"));
    }

    #[test]
    fn takes_only_an_offer_that_makes_sense() {
        let text = |version: &str, url: &str, size: u64, macos: &str| {
            format!(r#"{{"version":"{version}","url":"{url}","size":{size},"sha256":"{}","macos":"{macos}","more":1}}"#, "0A".repeat(32)).into_bytes()
        };
        let good = text("0.2.0", "https://x.id/a.zip", 5, "14.0");
        let found = offer(&good, "0.1.0", "15.2").unwrap().unwrap();
        assert!(is_it(&found, 5, [10; 32]) && !is_it(&found, 6, [10; 32]) && !is_it(&found, 5, [11; 32]));
        assert_eq!(offer(&good, "0.2", "15.2"), Ok(None));
        assert_eq!(offer(&text("0.2.0", "https://x.id/a.zip", 5, "28.0"), "0.1.0", "27.2"), Ok(None));
        for bad in [text("new", "https://x.id/a.zip", 5, ""), text("0.2.0", "http://x.id/a.zip", 5, ""), text("0.2.0", "https://x.id/a.zip", u64::MAX, ""), b"<html>".to_vec()] {
            assert!(offer(&bad, "0.1.0", "15.2").is_err());
        }
    }
}
