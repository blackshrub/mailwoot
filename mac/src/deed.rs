//! Everything that can be done with conversations. The menu bar, the menu under the right button, the keys, the buttons on a row and the ones
//! over the reader all come here, so each of them says the same words and does the same thing.
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::time::{Duration, Instant};

use engine::changes::Action;
use engine::compose::{bare, is_address};
use engine::index::{DRAFT, FLAGGED, INBOX, PINNED, SPAM, TRASH, UNREAD, WAITS};
use engine::invite::Said;
use engine::leave::Stage;
use engine::when;
use engine::worker::{Event, Paper};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSMenu, NSMenuItem};
use objc2_foundation::NSString;

use crate::button::Pick;
use crate::composer::{self, Start};
use crate::mails::Missing;
use crate::draw::themed;
use crate::settings;
use crate::{glass, header, leaving, moment, picker, reader, toast, with_mails, with_window};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Deed {
    Reply,
    ReplyAll,
    Forward,
    Archive,
    Trash,
    Spam,
    Read,
    Flag,
    Pin,
    Snooze,
    /// Says when nobody has answered.
    Remind,
    Move,
    Labels,
    Block,
    Leave,
    Print,
    Pdf,
    Original,
    Find,
    Popout,
    CopyLink,
    /// The three answers to an invitation.
    Accept,
    Maybe,
    Decline,
    Rule,
}

use Deed::*;

/// A menu item keeps its place in here as its tag.
pub const ALL: [Deed; 25] =
    [Reply, ReplyAll, Forward, Archive, Trash, Spam, Read, Flag, Pin, Snooze, Move, Labels, Block, Leave, Print, Pdf, Original, Find, Popout, CopyLink, Remind, Accept, Maybe, Decline, Rule];

/// The menu of a conversation. `None` is a line between two groups.
const MENU: [Option<Deed>; 25] = [
    Some(Accept), Some(Maybe), Some(Decline), None,
    Some(Reply), Some(ReplyAll), Some(Forward), None, Some(Archive), Some(Trash), Some(Spam), None, Some(Read), Some(Flag), Some(Pin), Some(Snooze), Some(Remind), None, Some(Move),
    Some(Labels), None, Some(Rule), Some(Block), Some(Leave), Some(Popout),
];
/// What the reader adds to it.
const READER: [Option<Deed>; 6] = [None, Some(Find), Some(Print), Some(Pdf), Some(Original), Some(CopyLink)];

impl Deed {
    pub fn tag(self) -> isize {
        ALL.iter().position(|deed| *deed == self).unwrap_or(0) as isize
    }

    /// Works for one conversation and not for several.
    fn single(self) -> bool {
        !matches!(self, Archive | Trash | Spam | Read | Flag | Pin | Snooze | Move | Labels | Block | Leave)
    }

    /// Its words for conversations of which any or all have these flags.
    pub fn name(self, any: u16, all: u16) -> &'static str {
        match self {
            Reply => "Reply",
            ReplyAll => "Reply All",
            Forward => "Forward",
            Archive => "Archive",
            Trash if all & TRASH != 0 => "Move to Inbox",
            // They do not go to Trash: Gmail deletes a draft at once.
            Trash if all & DRAFT != 0 => "Delete Draft",
            Trash => "Trash",
            Spam if all & SPAM != 0 => "Not Spam",
            Spam => "Mark as Spam",
            Read if any & UNREAD != 0 => "Mark as Read",
            Read => "Mark as Unread",
            Flag if all & FLAGGED != 0 => "Unflag",
            Flag => "Flag",
            Pin if all & PINNED != 0 => "Unpin",
            Pin => "Pin",
            Snooze => "Snooze\u{2026}",
            Remind if any & WAITS != 0 => "Cancel Reminder",
            Remind => "Remind Me if Nobody Answers\u{2026}",
            Move => "Move to Folder\u{2026}",
            Labels => "Apply Labels\u{2026}",
            Block => "Block Sender\u{2026}",
            Leave => "Unsubscribe",
            Print => "Print\u{2026}",
            Pdf => "Export to PDF\u{2026}",
            Original => "Show Original",
            Find => "Find in Conversation",
            Popout => "Open in New Window",
            CopyLink => "Copy Link",
            Accept => "Accept Invitation",
            Maybe => "Answer with Maybe",
            Decline => "Decline Invitation",
            Rule => "Make a Rule\u{2026}",
        }
    }

    pub fn icon(self, any: u16) -> Pick {
        match self {
            Archive => |i| &i.archive,
            Trash => |i| &i.trash,
            Spam => |i| &i.spam,
            Read if any & UNREAD != 0 => |i| &i.read,
            Read => |i| &i.unread,
            Flag => |i| &i.flag,
            Pin => |i| &i.pin,
            Snooze => |i| &i.snoozed,
            Remind => |i| &i.remind,
            Move => |i| &i.folder,
            Labels => |i| &i.label,
            Print => |i| &i.print,
            Popout => |i| &i.popout,
            Reply => |i| &i.reply,
            ReplyAll => |i| &i.reply_all,
            Block => |i| &i.block,
            Forward => |i| &i.forward,
            Leave => |i| &i.leave,
            Find => |i| &i.search,
            Pdf => |i| &i.pdf,
            Original => |i| &i.code,
            CopyLink => |i| &i.link,
            Accept => |i| &i.check,
            Maybe => |i| &i.today,
            Decline => |i| &i.close,
            Rule => |i| &i.rules,
        }
    }

    fn symbol(self, any: u16) -> &'static str {
        themed(|t| self.icon(any)(&t.icons).symbol)
    }

    /// From its name in the settings.
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "archive" => Archive,
            "trash" => Trash,
            "spam" => Spam,
            "read" => Read,
            "flag" => Flag,
            "pin" => Pin,
            "snooze" => Snooze,
            "folder" => Move,
            "label" => Labels,
            _ => return None,
        })
    }

    /// Whether it can be done with conversations that have these flags.
    pub fn fits(self, mails: &[u32], any: u16, all: u16, account: Option<u16>) -> bool {
        match self {
            _ if mails.is_empty() || self.single() && mails.len() > 1 => false,
            // Nobody answers, moves or marks what is not sent yet.
            _ if all & DRAFT != 0 => matches!(self, Trash | Pin | Print | Pdf | Original | Find | Popout | CopyLink),
            Archive => any & INBOX != 0 || all & (TRASH | SPAM) != 0,
            Snooze => all & (TRASH | SPAM) == 0,
            // Only where the last word is the person's own.
            Remind => {
                let mut mine = any & WAITS != 0;
                with_mails(|all| mine |= all.is_mine(mails[0]));
                mine && all & (TRASH | SPAM) == 0
            }
            Accept | Maybe | Decline => {
                let mut asks = false;
                with_mails(|all| asks = all.asks(mails[0]).is_some());
                asks
            }
            Labels => account.is_some() && all & (TRASH | SPAM) == 0,
            Move => account.is_some(),
            CopyLink => {
                let mut link = None;
                with_mails(|all| link = all.link(mails[0]));
                link.is_some()
            }
            Leave => {
                let mut list = false;
                with_mails(|all| list = mails.iter().take(MANY).any(|mail| !all.leave(*mail).is_empty()));
                list
            }
            _ => true,
        }
    }
}

/// What the menu item was made for: the conversations that it names, or else the ones that are chosen now.
pub fn targets(item: &NSMenuItem) -> Vec<u32> {
    let named = item.representedObject().and_then(|about| about.downcast::<NSString>().ok()).map(|about| about.to_string());
    named.map_or_else(chosen, |named| named.split(',').filter_map(|mail| mail.parse().ok()).collect())
}

/// The conversations that the person means now: the one in the window in front, or what is chosen in the list.
pub fn chosen() -> Vec<u32> {
    if let Some(mail) = reader::front() {
        return vec![mail];
    }
    let mut mails = vec![];
    with_window(|w| if w.window.isKeyWindow() || w.window.isMainWindow() { mails = w.list.meant() });
    mails
}

/// What a command is called for so many conversations with these flags.
pub fn called(deed: Deed, any: u16, all: u16, count: usize) -> &'static str {
    match deed.name(any, all) {
        "Delete Draft" if count > 1 => "Delete Drafts",
        name => name,
    }
}

/// Puts a symbol before a menu item, as macOS does since 26.
pub fn picture(item: &NSMenuItem, name: &str) {
    if glass::is_there() {
        item.setImage(header::symbol(name, "").as_deref());
    }
}

/// Gives a menu item the words that fit its conversations, and says whether it can be chosen.
pub fn validate(item: &NSMenuItem) -> bool {
    let (Some(deed), mails) = (ALL.get(item.tag() as usize), targets(item)) else { return false };
    let (mut any, mut all, mut account) = (0, 0, None);
    with_mails(|own| (any, all, account) = own.flags(&mails));
    item.setTitle(&NSString::from_str(called(*deed, any, all, mails.len())));
    picture(item, deed.symbol(any));
    deed.fits(&mails, any, all, account)
}

/// The menu for these conversations.
pub fn menu(mtm: MainThreadMarker, mails: &[u32], reader: bool) -> Retained<NSMenu> {
    let menu = NSMenu::new(mtm);
    let named = mails.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
    let (mut any, mut all, mut account) = (0, 0, None);
    with_mails(|own| (any, all, account) = own.flags(mails));
    let mut line = false;
    for deed in MENU.iter().chain(READER.iter().filter(|_| reader)) {
        let Some(deed) = deed.filter(|deed| deed.fits(mails, any, all, account)) else {
            line |= deed.is_none();
            continue;
        };
        if std::mem::take(&mut line) && menu.numberOfItems() > 0 {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
        }
        let (item, name) = (NSMenuItem::new(mtm), called(deed, any, all, mails.len()));
        item.setTitle(&NSString::from_str(name));
        // SAFETY: the delegate of the app has `deed:`, and any object may be kept with a menu item.
        unsafe {
            item.setAction(Some(sel!(deed:)));
            item.setRepresentedObject(Some(&NSString::from_str(&named)));
        }
        item.setTag(deed.tag());
        // Apple shows the keys in the menu bar only.
        picture(&item, deed.symbol(any));
        menu.addItem(&item);
    }
    if let [mail] = mails[..] {
        about_sender(mtm, &menu, mail, reader);
    }
    menu
}

/// What the menu of one conversation offers about whoever wrote it and what it is about.
fn about_sender(mtm: MainThreadMarker, menu: &NSMenu, mail: u32, reader: bool) {
    let (mut from, mut subject, mut mine) = (None, String::new(), false);
    with_mails(|mails| {
        from = mails.sender(mail).filter(|(_, address)| is_address(address));
        subject = mails.brief(mail).map(|brief| brief.1).unwrap_or_default();
        mine = mails.is_mine(mail);
    });
    let mut entries = vec![];
    if let Some((_, address)) = from {
        if !mine {
            let muted = settings::with(|settings| settings.muted.contains(&address.to_lowercase()));
            let words = if muted { "Unmute Notifications from Sender" } else { "Mute Notifications from Sender" };
            entries.push((words.to_string(), sel!(muteSender:), address.clone()));
        }
        if !reader {
            entries.push((format!("Search for {address}"), sel!(searchFor:), format!("from:{address}")));
        }
    }
    let subject = bare(&subject).to_string();
    if !reader && !subject.is_empty() {
        let short: String = subject.chars().take(35).collect();
        let words = if short.len() < subject.len() { format!("Search for \u{201c}{}\u{2026}\u{201d}", short.trim_end()) } else { format!("Search for \u{201c}{short}\u{201d}") };
        entries.push((words, sel!(searchFor:), format!("subject:\"{}\"", subject.replace('"', " "))));
    }
    if !entries.is_empty() {
        menu.addItem(&NSMenuItem::separatorItem(mtm));
    }
    for (words, action, about) in entries {
        let item = NSMenuItem::new(mtm);
        item.setTitle(&NSString::from_str(&words));
        // SAFETY: the delegate of the app has both methods, and any object may be kept with a menu item.
        unsafe {
            item.setAction(Some(action));
            item.setRepresentedObject(Some(&NSString::from_str(&about)));
        }
        menu.addItem(&item);
    }
}

/// Mail of this sender tells of itself or not. It comes into the Inbox as before.
pub fn mute(address: &str) {
    let address = address.to_lowercase();
    let muted = settings::with(|settings| settings.muted.contains(&address));
    settings::change(|settings| if muted { settings.muted.retain(|one| *one != address) } else { settings.muted.push(address.clone()) });
    let said = if muted { format!("New mail from {address} shows notifications again") } else { format!("No more notifications for mail from {address}") };
    toast::show(&said, Some(("Undo", Box::new(move || mute(&address)))), 6.0);
}

fn many(count: usize) -> String {
    if count == 1 { "1 message".into() } else { format!("{count} messages") }
}

/// The days on offer to wait for an answer, at the time of the morning that the person set for snoozed mail.
pub fn answer_times() -> Vec<(String, String, u32)> {
    when::waits(when::now(), settings::with(|settings| settings.snooze[1]))
}

/// Does it, and says what was done where the list does not show it by itself.
pub fn act(mails: &[u32], action: Action) {
    if mails.is_empty() {
        return;
    }
    let what = many(mails.len());
    let mut drafts = false;
    with_mails(|all| drafts = all.flags(mails).1 & DRAFT != 0);
    let said = match action {
        Action::Archive => Some(format!("Archived {what}")),
        Action::Trash if drafts => Some(if mails.len() == 1 { "Draft deleted".into() } else { format!("{} drafts deleted", mails.len()) }),
        Action::Trash => Some(format!("Trashed {what}")),
        Action::Spam => Some(format!("Marked {what} as Spam")),
        Action::Inbox => Some(format!("Moved {what} to Inbox")),
        Action::Snooze(until) => Some(format!("Snoozed {what} until {}", when::in_mail(until, when::now()))),
        Action::Remind(until) => Some(format!("Reminder set for {}, if nobody answers", when::in_mail(until, when::now()))),
        Action::Unremind => Some("Reminder canceled".into()),
        Action::Move(to, _) => {
            let mut name = String::new();
            with_mails(|all| name = all.flags(mails).2.and_then(|account| all.labels(account).into_iter().find(|label| label.0 == to)).map(|label| label.2).unwrap_or_default());
            Some(format!("Moved {what} to {name}"))
        }
        _ => None,
    };
    let Some(said) = said else {
        with_window(|w| w.act(mails, action));
        return if action != Action::Read { toast::pass() };
    };
    let back = back();
    with_window(|w| w.act(mails, action));
    toast::show(&said, Some(back), 5.0);
}

/// An Undo for what the person does next with some mails. It takes back that and nothing that is done after it.
pub fn back() -> toast::Back {
    thread_local! { static LAST: Cell<u32> = const { Cell::new(0) } }
    let name = LAST.get() + 1;
    LAST.set(name);
    with_mails(|mails| mails.tell(Event::Name(name)));
    ("Undo", Box::new(move || with_mails(|mails| mails.tell(Event::TakeBack(name)))))
}

/// Deletes a draft in a conversation. The conversation stays open if there is anything else in it.
pub fn discard(draft: u32) {
    let mut rest = None;
    with_mails(|mails| rest = mails.talk(draft, false).mails.iter().rev().find(|letter| letter.id != draft).map(|letter| letter.id));
    let Some(rest) = rest else { return act(&[draft], Action::Trash) };
    // Whoever came from the drafts has the draft itself open, and that is no longer there.
    reader::all().iter().for_each(|reader| reader.stand_for(draft, rest));
    let back = back();
    with_mails(|mails| mails.discard(draft));
    toast::show("Draft deleted", Some(back), 5.0);
}

fn talk_of(mail: u32) -> Vec<u32> {
    let mut all = vec![];
    with_mails(|mails| all = mails.talk(mail, false).mails.iter().map(|letter| letter.id).collect());
    all
}

/// Whether the text of all these mails is on this Mac. If not, it is fetched, and `then` goes on once it is here.
pub fn has_text(mails: &[u32], then: impl FnOnce() + Send + 'static) -> bool {
    let mut missing = vec![];
    with_mails(|own| {
        own.fetch_again();
        missing = mails.iter().copied().filter(|mail| own.missing(*mail).is_some()).collect();
    });
    if missing.is_empty() {
        return true;
    }
    toast::wait("Getting the text of this message\u{2026}", 30.0);
    // Whoever reads one of them may have asked for it already, so this looks at what is here instead of counting answers.
    with_mails(|own| missing.iter().for_each(|mail| own.fetch(*mail, || reader::all().iter().for_each(|reader| reader.relabel()))));
    wait_for(missing, Instant::now(), then);
    false
}

fn wait_for(mails: Vec<u32>, since: Instant, then: impl FnOnce() + Send + 'static) {
    const LONG: Duration = Duration::from_secs(30);
    let mut left = vec![];
    with_mails(|own| left = mails.iter().filter_map(|mail| Some((*mail, own.missing(*mail)?))).collect());
    if left.is_empty() {
        toast::hide();
        return then();
    }
    if left.iter().any(|(_, why)| *why != Missing::Coming) || since.elapsed() > LONG {
        toast::hide();
        let why = if crate::is_offline() { "This Mac is offline. Try again when it is online." } else { "The mail service did not answer. Please try again in a moment." };
        return crate::say("The text of this message could not be fetched", why, None);
    }
    crate::later(30, move || wait_for(left.into_iter().map(|(mail, _)| mail).collect(), since, then));
}

pub fn run(deed: Deed, mails: &[u32]) {
    let Some(first) = mails.first().copied() else { return };
    let (mut any, mut all, mut account) = (0, 0, None);
    with_mails(|own| (any, all, account) = own.flags(mails));
    if !deed.fits(mails, any, all, account) {
        return;
    }
    let either = |on: bool, yes, no| act(mails, if on { yes } else { no });
    match deed {
        Reply => composer::open(Start::Answer(first, false)),
        ReplyAll => composer::open(Start::Answer(first, true)),
        Forward => composer::open(Start::Forward(first)),
        Archive => act(mails, Action::Archive),
        Trash => either(all & TRASH != 0, Action::Inbox, Action::Trash),
        Spam => either(all & SPAM != 0, Action::Inbox, Action::Spam),
        Read => either(any & UNREAD != 0, Action::Read, Action::Unread),
        Flag => either(all & FLAGGED != 0, Action::Unflag, Action::Flag),
        Pin => either(all & PINNED != 0, Action::Unpin, Action::Pin),
        Snooze => {
            let mails = mails.to_vec();
            with_window(|w| moment::ask(&w.window, "Snooze", "Snooze", settings::with(|settings| when::choices(when::now(), settings.snooze, settings.snooze_day)), move |until| act(&mails, Action::Snooze(until))));
        }
        Remind if any & WAITS != 0 => act(mails, Action::Unremind),
        Remind => with_window(|w| moment::ask(&w.window, "Remind Me if Nobody Answers", "Remind Me", answer_times(), move |until| act(&[first], Action::Remind(until)))),
        Move => picker::open(picker::Kind::Move, mails, account),
        Labels => picker::open(picker::Kind::Labels, mails, account),
        Accept | Maybe | Decline => {
            let mut asked = None;
            with_mails(|mails| asked = mails.asks(first));
            if let Some((mail, _)) = asked {
                answer(mail, match deed { Accept => Said::Yes, Maybe => Said::Maybe, _ => Said::No });
            }
        }
        Block => block_senders(mails),
        Rule => rule_from(first),
        Leave => leave_senders(mails),
        Print => if has_text(&talk_of(first), move || crate::print::paper(first)) { crate::print::paper(first) },
        Pdf => if has_text(&talk_of(first), move || crate::print::pdf(first)) { crate::print::pdf(first) },
        Original => crate::source::open(first),
        Find => reader::with_front(|reader| reader.find()),
        Popout => reader::popout(first),
        CopyLink => {
            let mut link = None;
            with_mails(|own| link = own.link(first));
            if let Some(link) = link {
                crate::paper::keep(&link);
                toast::show("Copied", None, 2.0);
            }
        }
    }
}

/// Of a longer choice no more mails than these are looked at to know whether a command fits.
const MANY: usize = 300;

/// Anybody can have an address there, so blocking all of it would hit people that the person knows.
const SHARED: [&str; 14] = [
    "gmail.com", "googlemail.com", "yahoo.com", "yahoo.co.id", "ymail.com", "hotmail.com", "outlook.com", "live.com", "msn.com", "icloud.com", "me.com", "aol.com", "proton.me", "gmx.com",
];

pub fn block(mail: u32) {
    let mut from = None;
    with_mails(|mails| from = mails.sender(mail));
    let Some((_, address)) = from.filter(|(_, address)| is_address(address)) else { return };
    let domain = address.rsplit_once('@').map(|(_, domain)| domain.to_string()).unwrap_or_default();
    let mut buttons = vec!["Block Sender".to_string()];
    if !SHARED.contains(&domain.as_str()) {
        buttons.push(format!("Block @{domain}"));
    }
    let text = "New mail from there goes to Trash without a notification. You can take this back in Settings, under Blocked Senders.";
    crate::ask(&format!("Block {address}?"), text, &buttons, move |n| block_these(vec![if n == 0 { address.clone() } else { format!("@{domain}") }]));
}

/// Whoever wrote these mails.
fn block_senders(mails: &[u32]) {
    let mut who: Vec<(u32, String)> = vec![];
    with_mails(|all| for mail in mails {
        if let Some((_, address)) = all.sender(*mail).filter(|(_, address)| is_address(address) && !all.is_mine(*mail)) && !who.iter().any(|(_, one)| *one == address) {
            who.push((*mail, address));
        }
    });
    if let [(mail, _)] = who[..] { block(mail) } else if who.is_empty() { mails.iter().take(1).for_each(|mail| block(*mail)) } else { block_all(who.into_iter().map(|(_, address)| address).collect()) }
}

/// Several senders at once, by their addresses.
pub fn block_all(who: Vec<String>) {
    let text = "New mail from them goes to Trash without a notification. You can take this back in Settings, under Blocked Senders.";
    crate::ask(&format!("Block {}?", leaving::many(who.len())), text, &["Block".into()], move |_| block_these(who.clone()));
}

pub fn block_these(who: Vec<String>) {
    let said = if let [one] = &who[..] { format!("Blocked {one}") } else { format!("Blocked {} senders", who.len()) };
    settings::change(|settings| {
        settings.blocked.retain(|(old, _)| !who.contains(old));
        settings.blocked.extend(who.iter().map(|who| (who.clone(), when::now())));
    });
    tell_blocked();
    toast::show(&said, Some(("Undo", Box::new(move || unblock(&who)))), 5.0);
}

pub fn unblock(who: &[String]) {
    settings::change(|settings| settings.blocked.retain(|(old, _)| !who.contains(old)));
    tell_blocked();
}

/// The rules for mail that comes in, after the start.
pub fn tell_rules() {
    tell_blocked();
    with_mails(|mails| mails.tell(Event::Quiet(settings::with(|settings| settings.quiet.clone()))));
    tell_own_rules();
}

/// The person changed their own rules. Those that are off or say too little do nothing.
pub fn tell_own_rules() {
    let rules = settings::with(|settings| settings.rules.iter().filter(|rule| rule.on && rule.lacks().is_none()).map(settings::Rule::does).collect());
    with_mails(|mails| mails.tell(Event::Rules(rules)));
}

/// Does what a rule says with mails that are here already.
pub fn rule_now(rule: &settings::Rule, mails: Vec<u32>) {
    let count = many(mails.len());
    let back = back();
    with_mails(|all| all.tell(Event::Rule(mails, rule.does())));
    toast::show(&format!("Did it with {count}"), Some(back), 8.0);
}

/// Begins a rule for mail like this one. It does nothing until the person turns it on.
fn rule_from(mail: u32) {
    let mut from = None;
    with_mails(|mails| from = mails.sender(mail));
    let Some((name, address)) = from else { return };
    crate::prefs::new_rule(settings::Rule { title: if name.is_empty() { address.clone() } else { name }, from: address, ..settings::Rule::default() });
}

fn tell_blocked() {
    with_mails(|mails| mails.tell(Event::Blocked(settings::with(|settings| settings.blocked.clone()))));
    crate::subs::renew();
}

fn tell_quiet() {
    with_mails(|mails| mails.tell(Event::Quiet(settings::with(|settings| settings.quiet.clone()))));
    crate::subs::renew();
}

/// What these senders, each with its name, send to a list counts as read from now on, and so do these mails, which are all that nobody read.
/// Every mail stays where it is.
pub fn auto_read(who: Vec<(String, String)>, unread: Vec<u32>) {
    let from = if let [(_, name)] = &who[..] { name.clone() } else { leaving::many(who.len()) };
    let who: Vec<String> = who.into_iter().map(|(address, _)| address).collect();
    settings::change(|settings| settings.quiet.extend(who.iter().cloned()));
    tell_quiet();
    let said = match unread.len() {
        0 => format!("New mail from {from} comes in as read"),
        n => format!("Marked {} from {from} as read. New mail comes in as read.", many(n)),
    };
    if !unread.is_empty() {
        let all = unread.clone();
        with_mails(|mails| mails.tell(Event::Act(all, Action::Read)));
    }
    let back = move || {
        settings::change(|settings| settings.quiet.retain(|one| !who.contains(one)));
        tell_quiet();
        if !unread.is_empty() {
            with_mails(|mails| mails.tell(Event::Act(unread.clone(), Action::Unread)));
        }
    };
    toast::show(&said, Some(("Undo", Box::new(back))), 8.0);
}

/// Their mail counts as unread again when it comes in.
pub fn count_again(who: Vec<(String, String)>) {
    settings::change(|settings| settings.quiet.retain(|one| !who.iter().any(|(address, _)| address == one)));
    tell_quiet();
    let from = if let [(_, name)] = &who[..] { name.clone() } else { leaving::many(who.len()) };
    toast::show(&format!("New mail from {from} comes in as unread again"), None, 5.0);
}

thread_local! {
    /// The answer to an invitation that has not left yet: the invitation, the account, the mail, and when it leaves.
    static ANSWERED: RefCell<Option<(u32, u16, String, Instant)>> = const { RefCell::new(None) };
}

/// Shows and keeps what the person says to an invitation.
fn say(mail: u32, said: Said) {
    reader::all().iter().for_each(|reader| reader.paper.say(mail, said));
    with_mails(|mails| mails.tell(Event::Said(mail, said)));
}

/// Tells the organizer whether the person comes. Until it leaves, it can be taken back, and another answer takes its place.
pub fn answer(mail: u32, said: Said) {
    let (mut before, mut reply) = (Said::Nothing, None);
    with_mails(|mails| (before, reply) = (mails.asks(mail).map(|asked| asked.1).unwrap_or_default(), mails.reply(mail, said)));
    let Some((account, own, letter)) = reply.filter(|_| before != said) else { return };
    take_answer_back(mail);
    let wait = settings::with(|settings| settings.undo_send_delay).clamp(0, 60) as u64;
    let marker = composer::marker(&own);
    let raw = letter.raw(&marker, when::now());
    say(mail, said);
    with_mails(|mails| mails.tell(Event::Write(Paper { account, marker: marker.clone(), raw, thread: None, old: false, from: None, remind: 0 }, Some((i64::from(when::now()) + wait as i64) * 1000))));
    ANSWERED.set(Some((mail, account, marker, Instant::now() + Duration::from_secs(wait))));
    let what = match said { Said::Yes => "Accepted", Said::Maybe => "Answered with maybe", _ => "Declined" };
    let undo: toast::Back = ("Undo", Box::new(move || {
        take_answer_back(mail);
        say(mail, before);
    }));
    toast::show(&format!("{what}. {}", if crate::is_offline() { "The organizer hears it when this Mac is online" } else { "The organizer gets an answer by mail" }), (wait > 0).then_some(undo), wait.max(4) as f64);
}

fn take_answer_back(mail: u32) {
    if let Some((_, account, marker, _)) = ANSWERED.take().filter(|(one, .., leaves)| *one == mail && *leaves > Instant::now()) {
        with_mails(|mails| mails.tell(Event::Away(account, marker, None)));
    }
}

/// A sender that seems to be a false one must not learn that somebody reads its mail, so blocking comes first.
pub fn ask_fake(name: &str, mail: u32, mails: Vec<u32>) {
    let text = "Unsubscribing would tell them that somebody reads this address. Blocking tells them nothing.";
    crate::ask(&format!("{name} may be a fake sender"), text, &["Block".into(), "Unsubscribe Anyway".into()], move |n| {
        let mails = mails.clone();
        // The first question has to be gone before the next one can come.
        dispatch2::DispatchQueue::main().exec_async(move || if n == 0 { block(mail) } else { leaving::start(&mails) });
    });
}

/// Leaves the list of every one of these mails that came through one, each sender once for each account.
fn leave_senders(mails: &[u32]) {
    let (mut ones, mut fakes): (Vec<(u32, String, u16)>, Vec<String>) = (vec![], vec![]);
    with_mails(|all| for mail in mails.iter().filter(|mail| !all.leave(**mail).is_empty()) {
        let (Some((_, address)), Some((account, ..))) = (all.sender(*mail), all.about(*mail)) else { continue };
        let who = address.to_lowercase();
        if fakes.contains(&who) || ones.iter().any(|(_, one, own)| *one == who && *own == account) {
            continue;
        }
        if mails.len() > 1 && all.is_fake(*mail) { fakes.push(who) } else { ones.push((*mail, who, account)) }
    });
    let senders: HashSet<&String> = ones.iter().map(|(_, who, _)| who).collect();
    let mails: Vec<u32> = ones.iter().map(|(mail, ..)| *mail).collect();
    match (&mails[..], fakes.len()) {
        // One is not asked about, unless it seems to be a false one.
        ([mail], 0) => leave(*mail),
        ([], 0) => {}
        ([], _) => crate::ask("These senders look fake", "Unsubscribing would tell them that somebody reads this address. Blocking tells them nothing.", &["Block".into()], move |_| {
            let fakes = fakes.clone();
            // The first question has to be gone before the next one can come.
            dispatch2::DispatchQueue::main().exec_async(move || block_all(fakes));
        }),
        (_, count) => leaving::ask_first(senders.len(), count, move || leaving::start(&mails)),
    }
}

/// The button of a mail that leaves its list, whatever it says at the moment.
pub fn leave(mail: u32) {
    let (mut who, mut name, mut account, mut fake) = (String::new(), String::new(), None, false);
    with_mails(|mails| {
        let (said, address) = mails.sender(mail).unwrap_or_default();
        name = if said.is_empty() { address.clone() } else { said };
        (who, account, fake) = (address.to_lowercase(), mails.about(mail).map(|(account, ..)| account), mails.is_fake(mail));
    });
    match leaving::stage(&who, account) {
        Some(Stage::Page(_, true)) => leaving::finish(&who, account),
        Some(Stage::Page(_, false)) => leaving::open(&who, account),
        Some(Stage::Waits | Stage::Asks | Stage::Reads) => {}
        _ if fake => ask_fake(&name, mail, vec![mail]),
        _ => leaving::start(&[mail]),
    }
}
