//! What the person chose in Preferences. The names are Edison's (`config-schema.es6`), and the defaults are the ones in `docs/edison-look.md`.
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

use engine::people::addresses;
use engine::store::Account;
use serde::{Deserialize, Serialize};

/// What happens with some of the mail that comes in. The fields say which mail, and a comma in one means that either will do.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Rule {
    pub title: String,
    /// It works. Whoever writes on it turns it off, so that half a word never moves a mail.
    pub on: bool,
    /// When it was turned on. Older mail stays as it is.
    pub since: u32,
    pub account: String,
    pub from: String,
    pub to: String,
    pub subject: String,
    pub words: String,
    pub read: bool,
    pub flag: bool,
    /// The name of a label.
    pub label: String,
    /// `archive`, `trash`, or nothing for the Inbox.
    pub place: String,
}

impl Rule {
    pub fn name(&self) -> String {
        if self.title.trim().is_empty() { "Untitled Rule".into() } else { self.title.clone() }
    }

    /// What the search finds for it.
    pub fn text(&self) -> String {
        engine::rule::text(&self.from, &self.to, &self.subject, &self.words)
    }

    pub fn does(&self) -> engine::rule::Rule {
        use engine::changes::Action;
        let actions = [(self.read, Action::Read), (self.flag, Action::Flag), (self.place == "archive", Action::Archive), (self.place == "trash", Action::Trash)];
        engine::rule::Rule { text: self.text(), account: self.account.clone(), since: self.since, actions: actions.into_iter().filter(|one| one.0).map(|one| one.1).collect(), label: self.label.clone() }
    }

    /// Why it cannot work yet.
    pub fn lacks(&self) -> Option<&'static str> {
        let does = self.does();
        if does.text.is_empty() {
            Some("Say which mail this rule is for.")
        } else if does.actions.is_empty() && does.label.is_empty() {
            Some("Choose what happens with this mail.")
        } else {
            None
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Text {
    pub title: String,
    /// Only a template has one.
    pub subject: String,
    pub html: String,
    /// The person writes the HTML by hand.
    pub raw: bool,
}

/// An account that has no colour in the list.
pub const NO_COLOR: u32 = 1 << 24;

/// What belongs to one account, by its address.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Own {
    /// What the sidebar calls it, and the colour of its mails. Without them the ones that it came with.
    pub name: String,
    pub color: Option<u32>,
    /// The name that others see.
    pub sender: String,
    /// People who get a copy of everything that is sent from here.
    pub cc: String,
    pub bcc: String,
    /// The signature, counted from one. Zero for none.
    pub signature: usize,
    /// Which new mails are told: `none`, `important`, or all of them.
    pub notify: String,
    /// Other addresses that Gmail lets this account write from, with a comma between them.
    pub aliases: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub accounts: BTreeMap<String, Own>,
    /// The addresses in the order of the sidebar. Others follow.
    pub order: Vec<String>,
    pub signatures: Vec<Text>,
    pub templates: Vec<Text>,
    /// Addresses, or `@` and a domain, with the second from which on their mail goes to Trash.
    pub blocked: Vec<(String, u32)>,
    /// Addresses whose mail comes in without a notification.
    pub muted: Vec<String>,
    /// Addresses whose mail from a list comes in as read.
    pub quiet: Vec<String>,
    pub rules: Vec<Rule>,
    /// Who was asked to take the person off their list: their address, the own address that got their mail, and when.
    pub left: Vec<(String, String, u32)>,
    /// Addresses that look like somebody else's, and that the person knows to be right.
    pub trusted: Vec<String>,
    /// The person's own keys, by the name of the command.
    pub keys: BTreeMap<String, String>,

    /// Where a new mail leaves from when the list shows all accounts. Empty for the first one.
    pub default_account: String,
    /// The older mail stands under an answer.
    pub include_original: bool,
    /// It is in sight at once while the person writes, and not only after a press.
    pub show_original: bool,
    /// The person may take it into their text and change it there.
    pub edit_original: bool,
    /// Seconds in which a sent mail can be taken back.
    pub undo_send_delay: i64,
    /// `none`, `cc` or `cc+bcc`: the lines that a new mail shows.
    pub show_cc_and_bcc: String,
    pub send_sound: bool,
    /// macOS puts signs and words right while a person types, and looks after the spelling.
    pub autocorrect: bool,
    pub spellcheck: bool,
    /// Pictures that are dropped on a mail become files beside it and do not stand in the text.
    pub drop_as_attachment: bool,

    /// Minutes after midnight for later today, tomorrow and next week, for sending and for coming back, and the day of next week from Sunday on.
    pub later: [u16; 3],
    pub snooze: [u16; 3],
    pub later_day: u8,
    pub snooze_day: u8,

    /// Milliseconds. Below zero a mail stays unread until the person says so.
    pub mark_as_read_delay: i64,
    pub autoload_images: bool,
    /// `next`, `previous` or `return`.
    pub action_after_remove: String,
    /// The newest mail of a conversation stands at its top.
    pub newest_first: bool,
    pub show_important: bool,
    pub show_labels: bool,
    /// The labels that the sidebar leaves out: address, and Gmail's name for the label.
    pub hidden_labels: Vec<(String, String)>,

    pub open_folder_after_download: bool,
    /// Empty for the folder of macOS for downloads.
    pub download_folder: String,

    pub notification_sound: bool,
    /// `unread`, `total` or `hide`.
    pub count_badge: String,
    /// What macOS was told last, so that the start need not ask it. A window that nobody wants does not flash up then.
    pub opens_at_login: bool,
    pub menu_bar_icon: bool,
    /// The number of unread mails stands beside that icon.
    pub menu_bar_count: bool,
    /// macOS keeps the notifications of this app back, because the person said so.
    pub knows_silence: bool,
    /// The person wants no notifications, so Mailwoot does not offer them again.
    pub keeps_silent: bool,
    /// New versions come by themselves.
    pub auto_update: bool,

    /// `light`, `dark` or `auto`.
    pub theme: String,
    /// Mails take on the colours of a dark window.
    pub adaptive_color: bool,
    pub sidebar_icons: bool,
    pub attachment_cards: bool,
    /// `classic`, or `paper`: the mail as a sheet on a quiet ground, beside a list without lines.
    pub look: String,
    pub preview_lines: u8,
    /// The same for the look of paper, which is made for fewer.
    pub paper_lines: u8,
    /// Where the mail stands: at the `right` of the list, at the `bottom` of it, or `off`, which is over the list.
    pub reading_pane: String,
    /// A row of the list is a conversation, or else a single mail.
    pub conversations: bool,
    /// How large the list, the mail and the sidebar are, in percent.
    pub zoom: u8,
    pub account_colors: bool,
    pub profile_pictures: bool,
    /// The photos of people come from the Contacts of this Mac too.
    pub contact_photos: bool,
    /// The person has heard that Google can show the photo of an account.
    pub photo_offered: bool,
    /// `dmy`, `mdy` or `ymd`.
    pub date_format: String,
    pub hours_24: bool,

    pub quick_actions: bool,
    /// From the left.
    pub quick: [String; 4],
    pub swipe_actions: bool,
    pub left_short_action: String,
    pub left_long_action: String,
    pub right_short_action: String,
    pub right_long_action: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            accounts: BTreeMap::new(),
            order: vec![],
            signatures: vec![],
            templates: vec![],
            blocked: vec![],
            muted: vec![],
            quiet: vec![],
            rules: vec![],
            left: vec![],
            trusted: vec![],
            keys: BTreeMap::new(),
            default_account: String::new(),
            include_original: true,
            show_original: false,
            edit_original: true,
            undo_send_delay: 5,
            show_cc_and_bcc: "cc".into(),
            send_sound: true,
            autocorrect: false,
            spellcheck: false,
            drop_as_attachment: true,
            later: [18 * 60, 9 * 60, 9 * 60],
            snooze: [18 * 60, 9 * 60, 9 * 60],
            later_day: 1,
            snooze_day: 1,
            mark_as_read_delay: 0,
            autoload_images: true,
            action_after_remove: "next".into(),
            newest_first: false,
            show_important: true,
            show_labels: true,
            hidden_labels: vec![],
            open_folder_after_download: false,
            download_folder: String::new(),
            notification_sound: true,
            count_badge: "unread".into(),
            opens_at_login: false,
            menu_bar_icon: true,
            menu_bar_count: false,
            knows_silence: false,
            keeps_silent: false,
            auto_update: true,
            theme: "light".into(),
            adaptive_color: true,
            sidebar_icons: true,
            attachment_cards: true,
            look: "classic".into(),
            preview_lines: 3,
            paper_lines: 1,
            reading_pane: "right".into(),
            conversations: true,
            zoom: 100,
            account_colors: true,
            profile_pictures: true,
            contact_photos: false,
            photo_offered: false,
            date_format: "dmy".into(),
            hours_24: true,
            quick_actions: true,
            quick: ["spam", "none", "read", "trash"].map(String::from),
            swipe_actions: true,
            left_short_action: "trash".into(),
            left_long_action: "trash".into(),
            right_short_action: "read".into(),
            right_long_action: "read".into(),
        }
    }
}

impl Settings {
    /// What was chosen for the account with this address, or with this alias.
    fn own(&self, address: &str) -> Option<&Own> {
        self.accounts.get(address).or_else(|| self.accounts.values().find(|own| addresses(&own.aliases).iter().any(|(_, alias)| alias == address)))
    }

    /// The name that stands before this address in a mail from it.
    pub fn sender(&self, address: &str) -> String {
        self.own(address).map(|own| own.sender.clone()).unwrap_or_default()
    }

    /// The other addresses of an account: name and address.
    pub fn aliases(&self, address: &str) -> Vec<(String, String)> {
        self.accounts.get(address).map(|own| addresses(&own.aliases)).unwrap_or_default()
    }

    /// Who gets a copy of a mail from this address: lines for Cc and Bcc.
    pub fn copies(&self, address: &str) -> (String, String) {
        self.own(address).map(|own| (own.cc.clone(), own.bcc.clone())).unwrap_or_default()
    }

    pub fn signature_of(&self, address: &str) -> Option<usize> {
        self.own(address)?.signature.checked_sub(1).filter(|n| *n < self.signatures.len())
    }

    /// So many lines of a mail stand in its row, in the look of now.
    pub fn lines(&self) -> u8 {
        if self.look == "paper" { self.paper_lines } else { self.preview_lines }.min(4)
    }

    /// The accounts as the person wants to see them: with their names and colours, and in their order.
    pub fn dress(&self, accounts: &mut [Account]) {
        for account in accounts.iter_mut() {
            let Some(own) = self.accounts.get(&account.address) else { continue };
            if !own.name.is_empty() {
                account.name.clone_from(&own.name);
            }
            account.color = own.color.unwrap_or(account.color);
        }
        accounts.sort_by_key(|account| self.order.iter().position(|address| *address == account.address).unwrap_or(usize::MAX));
    }
}

thread_local! {
    static NOW: RefCell<(PathBuf, Settings)> = RefCell::default();
}

/// What the thread of the engine has to know of it: how many lines of a mail a row shows, whether it shows cards, whether everything in it stands
/// side by side, and whether each mail has a row of its own.
static LOOKS: AtomicU8 = AtomicU8::new(0);

/// The lines of a mail in a row, or none where everything stands side by side, and whether there are cards.
pub fn looks() -> (Option<u8>, bool) {
    let looks = LOOKS.load(Relaxed);
    ((looks & 32 == 0).then_some(looks & 15), looks & 16 != 0)
}

pub fn is_apart() -> bool {
    LOOKS.load(Relaxed) & 64 != 0
}

/// The person has chosen the look of paper.
pub fn is_paper() -> bool {
    LOOKS.load(Relaxed) & 128 != 0
}

fn tell(settings: &Settings) {
    let wide = matches!(settings.reading_pane.as_str(), "bottom" | "off");
    let on = [(settings.attachment_cards, 16), (wide, 32), (!settings.conversations, 64), (settings.look == "paper", 128)].iter().filter(|(on, _)| *on).map(|(_, bit)| bit).sum::<u8>();
    LOOKS.store(settings.lines() | on, Relaxed);
    let order = match settings.date_format.as_str() { "mdy" => 1, "ymd" => 2, _ => 0 };
    engine::when::write_as(order, settings.hours_24);
}

/// A file that cannot be read counts as none, so a damaged one never keeps the app from starting.
pub fn open(dir: &Path) {
    let file = dir.join("settings.json");
    let mut settings: Settings = std::fs::read(&file).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
    settings.keys = std::mem::take(&mut settings.keys).into_iter().map(|(name, keys)| (crate::keys::called(name), keys)).collect();
    tell(&settings);
    NOW.set((file, settings));
}

pub fn with<R>(f: impl FnOnce(&Settings) -> R) -> R {
    NOW.with_borrow(|(_, settings)| f(settings))
}

/// Takes effect at once and is kept for the next start.
pub fn change(f: impl FnOnce(&mut Settings)) {
    NOW.with_borrow_mut(|(file, settings)| {
        f(settings);
        tell(settings);
        let new = file.with_extension("new");
        let saved = serde_json::to_vec_pretty(settings).map_err(std::io::Error::from).and_then(|text| std::fs::write(&new, text)).and_then(|()| std::fs::rename(&new, &file));
        if let Err(trouble) = saved {
            eprintln!("The settings could not be saved: {trouble}");
        }
    });
}
