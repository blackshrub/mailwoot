//! What the person chose in Preferences. The names and the defaults are Edison's (`config-schema.es6`).
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Text {
    pub title: String,
    /// Only a template has one.
    pub subject: String,
    pub html: String,
}

/// What belongs to one account, by its address.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Own {
    /// The name that others see. Without one, the name of the account if it is no address.
    pub sender: String,
    /// People who get a copy of everything that is sent from here.
    pub cc: String,
    pub bcc: String,
    /// The signature, counted from one. Zero for none.
    pub signature: usize,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub accounts: BTreeMap<String, Own>,
    pub signatures: Vec<Text>,
    pub templates: Vec<Text>,
    /// Where a new mail leaves from when the list shows all accounts. Empty for the first one.
    pub default_account: String,
    /// The usual answer goes to everybody.
    pub reply_all: bool,
    /// The older mail stands under an answer.
    pub include_original: bool,
    /// Seconds in which a sent mail can be taken back.
    pub undo_send_delay: i64,
    /// Minutes after midnight for later today, tomorrow and next Monday.
    pub later: [u16; 3],
    /// Milliseconds. Below zero a mail stays unread until the person says so.
    pub mark_as_read_delay: i64,
    pub autoload_images: bool,
    /// `next`, `previous` or `return`.
    pub action_after_remove: String,
    pub swipe_actions: bool,
    pub left_short_action: String,
    pub left_long_action: String,
    pub right_short_action: String,
    pub right_long_action: String,
    /// `unread`, `total` or `hide`.
    pub count_badge: String,
    /// The person has heard that macOS keeps the notifications of this app back.
    pub knows_silence: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            accounts: BTreeMap::new(),
            signatures: vec![],
            templates: vec![],
            default_account: String::new(),
            reply_all: true,
            include_original: true,
            undo_send_delay: 5,
            later: [18 * 60, 9 * 60, 9 * 60],
            mark_as_read_delay: 0,
            autoload_images: true,
            action_after_remove: "next".into(),
            swipe_actions: true,
            left_short_action: "archive".into(),
            left_long_action: "flag".into(),
            right_short_action: "read".into(),
            right_long_action: "trash".into(),
            count_badge: "unread".into(),
            knows_silence: false,
        }
    }
}

impl Settings {
    /// The name that stands before this address in a mail from it.
    pub fn sender(&self, address: &str) -> String {
        self.accounts.get(address).map(|own| own.sender.clone()).unwrap_or_default()
    }

    /// Who gets a copy of a mail from this address: lines for Cc and Bcc.
    pub fn copies(&self, address: &str) -> (String, String) {
        self.accounts.get(address).map(|own| (own.cc.clone(), own.bcc.clone())).unwrap_or_default()
    }

    pub fn signature_of(&self, address: &str) -> Option<usize> {
        self.accounts.get(address)?.signature.checked_sub(1).filter(|n| *n < self.signatures.len())
    }
}

thread_local! {
    static NOW: RefCell<(PathBuf, Settings)> = RefCell::default();
}

/// A file that cannot be read counts as none, so a damaged one never keeps the app from starting.
pub fn open(dir: &Path) {
    let file = dir.join("settings.json");
    let settings = std::fs::read(&file).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
    NOW.set((file, settings));
}

pub fn with<R>(f: impl FnOnce(&Settings) -> R) -> R {
    NOW.with_borrow(|(_, settings)| f(settings))
}

/// Takes effect at once and is kept for the next start.
pub fn change(f: impl FnOnce(&mut Settings)) {
    NOW.with_borrow_mut(|(file, settings)| {
        f(settings);
        let new = file.with_extension("new");
        let saved = serde_json::to_vec_pretty(settings).map_err(std::io::Error::from).and_then(|text| std::fs::write(&new, text)).and_then(|()| std::fs::rename(&new, &file));
        if let Err(trouble) = saved {
            eprintln!("The settings could not be saved: {trouble}");
        }
    });
}
