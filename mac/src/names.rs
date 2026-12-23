//! The names of companies that are often misused grow without a new version of the app: a signed list on the website, fetched together with the look for
//! a new version. It is the same file for everybody, so it tells nothing about who fetches it.
use std::cell::Cell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::ptr::{null_mut, NonNull};
use std::time::{Duration, Instant};

use engine::doubt::Names;
use objc2_core_foundation::{CFData, CFDictionary, CFRetained, CFString, CFType};

use crate::{option, update, with_mails};

const ADDRESS: &str = "https://mailwoot.com/names.txt";
/// Who signs the list: tools/names.sh, with the other half of this key.
const KEY: &str = "04d62aafad60d7ab03b10ba37673f2d174d2868ba9f7d736f3fd1f21879ce7f04bf5682d8daf401a97f8524c2c3e2865d31a1d3cc5c5d51f1bbad91a1f42f94a05";
const LARGEST: usize = 1 << 20;
const AGAIN: Duration = Duration::from_secs(20 * 3600);

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecAttrKeyType: &'static CFString;
    static kSecAttrKeyTypeECSECPrimeRandom: &'static CFString;
    static kSecAttrKeyClass: &'static CFString;
    static kSecAttrKeyClassPublic: &'static CFString;
    static kSecKeyAlgorithmECDSASignatureMessageX962SHA256: &'static CFString;
    fn SecKeyCreateWithData(key: &CFData, about: &CFDictionary, trouble: *mut *mut c_void) -> *mut CFType;
    fn SecKeyVerifySignature(key: &CFType, how: &CFString, text: &CFData, sign: &CFData, trouble: *mut *mut c_void) -> u8;
}

fn bytes(hex: &str) -> Option<Vec<u8>> {
    (0..hex.len()).step_by(2).map(|at| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok()).collect()
}

fn is_ours(text: &[u8], sign: &[u8]) -> bool {
    // SAFETY: as Apple's documentation shows it. A key that is made belongs to us.
    unsafe {
        let about = CFDictionary::<CFString, CFString>::from_slices(&[kSecAttrKeyType, kSecAttrKeyClass], &[kSecAttrKeyTypeECSECPrimeRandom, kSecAttrKeyClassPublic]);
        let Some(key) = NonNull::new(SecKeyCreateWithData(&CFData::from_bytes(&bytes(KEY).unwrap_or_default()), about.as_opaque(), null_mut())) else { return false };
        let key = CFRetained::from_raw(key);
        SecKeyVerifySignature(&key, kSecKeyAlgorithmECDSASignatureMessageX962SHA256, &CFData::from_bytes(text), &CFData::from_bytes(sign), null_mut()) != 0
    }
}

/// The names in a list that is ours. The first line is the signature of the others.
fn opened(list: &[u8]) -> Option<String> {
    let at = list.iter().position(|c| *c == b'\n')?;
    let sign = bytes(std::str::from_utf8(&list[..at]).ok()?)?;
    let text = &list[at + 1..];
    (list.len() <= LARGEST && is_ours(text, &sign)).then(|| String::from_utf8(text.to_vec()).ok())?
}

thread_local! {
    static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Gets the list about once a day.
pub fn fetch() {
    let trial = option("--updates");
    if option("--data").is_some() && trial.is_none() || LAST.get().is_some_and(|last| last.elapsed() < AGAIN) {
        return;
    }
    LAST.set(Some(Instant::now()));
    let mut file = PathBuf::new();
    with_mails(|mails| file = mails.dir().join("names"));
    let address = trial.map_or_else(|| ADDRESS.into(), |trial| trial.replace("update.json", "names.txt"));
    std::thread::spawn(move || {
        engine::haste(engine::Haste::Later);
        let Some(text) = update::get(&address).ok().flatten().and_then(|list| opened(&list)) else { return };
        if std::fs::write(&file, &text).is_ok() {
            Names::learn(&text);
        }
    });
}
