//! Everything that can be done with conversations. The menu bar, the menu under the right button, the keys, the buttons on a row and the ones
//! over the reader all come here, so each of them says the same words and does the same thing.
use std::cell::RefCell;
use std::time::{Duration, Instant};

use engine::changes::Action;
use engine::compose::is_address;
use engine::index::{FLAGGED, INBOX, PINNED, SPAM, TRASH, UNREAD, WAITS};
use engine::invite::Said;
use engine::leave::{self, Leave};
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
use crate::{glass, header, moment, picker, reader, toast, with_mails, with_window};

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
        !matches!(self, Archive | Trash | Spam | Read | Flag | Pin | Snooze | Move | Labels)
    }

    /// Its words for conversations of which any or all have these flags.
    pub fn name(self, any: u16, all: u16) -> &'static str {
        match self {
            Reply => "Reply",
            ReplyAll => "Reply All",
            Forward => "Forward",
            Archive => "Archive",
            Trash if all & TRASH != 0 => "Move to Inbox",
            Trash => "Trash",
            Spam if all & SPAM != 0 => "Not Spam",
            Spam => "Mark as Spam",
            Read if any & UNREAD != 0 => "Mark as Read",
            Read => "Mark as Unread",
            Flag if all & FLAGGED != 0 => "Unflag",
            Flag => "Flag",
            Pin if all & PINNED != 0 => "Unpin Thread",
            Pin => "Pin Thread",
            Snooze => "Snooze Thread\u{2026}",
            Remind if any & WAITS != 0 => "Cancel Reminder",
            Remind => "Remind Me if Nobody Answers\u{2026}",
            Move => "Move to Folder\u{2026}",
            Labels => "Apply Labels\u{2026}",
            Block => "Block Sender\u{2026}",
            Leave => "Unsubscribe",
            Print => "Print Thread\u{2026}",
            Pdf => "Export to PDF\u{2026}",
            Original => "Show Original",
            Find => "Find in Thread",
            Popout => "Open in New Window",
            CopyLink => "Copy Link to Thread",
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
            Leave => {
                let mut list = false;
                with_mails(|all| list = !all.leave(mails[0]).is_empty());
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
    item.setTitle(&NSString::from_str(deed.name(any, all)));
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
        let (item, name) = (NSMenuItem::new(mtm), deed.name(any, all));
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
    menu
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
    let said = match action {
        Action::Archive => Some(format!("Archived {what}")),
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
    with_window(|w| w.act(mails, action));
    if let Some(said) = said {
        toast::show(&said, Some(("Undo", Box::new(|| with_mails(|mails| mails.tell(Event::Undo))))), 5.0);
    }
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
    toast::show("Getting the text from Gmail\u{2026}", None, 30.0);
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
        let why = if crate::is_offline() { "This Mac is offline. Try again when it is online." } else { "Gmail did not answer. Please try again in a moment." };
        return crate::say("The text of this mail could not be fetched", why, None);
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
        Block => block(first),
        Rule => rule_from(first),
        Leave => leave(first),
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
    with_mails(|all| all.tell(Event::Rule(mails, rule.does())));
    toast::show(&format!("Did it with {count}"), Some(("Undo", Box::new(|| with_mails(|mails| mails.tell(Event::Undo))))), 8.0);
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

/// What this sender sends to a list counts as read from now on, and so do these mails, which are all that nobody read. Every mail stays where
/// it is.
pub fn auto_read(address: &str, name: &str, unread: Vec<u32>) {
    settings::change(|settings| settings.quiet.push(address.into()));
    tell_quiet();
    let said = match unread.len() {
        0 => format!("New mail from {name} comes in as read"),
        n => format!("Marked {} from {name} as read. New mail comes in as read.", many(n)),
    };
    if !unread.is_empty() {
        let all = unread.clone();
        with_mails(|mails| mails.tell(Event::Act(all, Action::Read)));
    }
    let who = address.to_string();
    let back = move || {
        settings::change(|settings| settings.quiet.retain(|one| *one != who));
        tell_quiet();
        if !unread.is_empty() {
            with_mails(|mails| mails.tell(Event::Act(unread.clone(), Action::Unread)));
        }
    };
    toast::show(&said, Some(("Undo", Box::new(back))), 8.0);
}

/// Their mail counts as unread again when it comes in.
pub fn count_again(address: &str, name: &str) {
    settings::change(|settings| settings.quiet.retain(|one| one != address));
    tell_quiet();
    toast::show(&format!("New mail from {name} comes in as unread again"), None, 5.0);
}

/// Keeps that this sender was asked to stop, so that the person can see whether they did, and offers to clear away what they sent.
fn has_left(mail: u32, said: &str, name: &str) {
    let mut both = None;
    with_mails(|mails| {
        let own = mails.about(mail).and_then(|(account, ..)| mails.accounts.borrow().iter().find(|own| own.id == account).map(|own| own.address.clone()));
        both = mails.sender(mail).map(|(_, address)| address.to_lowercase()).zip(own);
    });
    let Some((who, own)) = both else { return toast::show(said, None, 5.0) };
    // The page knows what lies in the Inbox until it is told that the sender was left.
    let inbox = crate::subs::inbox(&who);
    settings::change(|settings| {
        settings.left.retain(|(one, account, _)| (one, account) != (&who, &own));
        settings.left.push((who, own, when::now()));
    });
    crate::subs::renew();
    if inbox.is_empty() {
        return toast::show(said, None, 5.0);
    }
    let name = name.to_string();
    toast::show(&format!("{said}. {} still in your Inbox.", if inbox.len() == 1 { "One message is".into() } else { format!("{} messages are", inbox.len()) }), Some(("Archive", Box::new(move || crate::subs::clean(&name, &inbox)))), 10.0);
}

thread_local! {
    /// The answer to an invitation that has not left yet: the invitation, the account, the mail, and when it leaves.
    static ANSWERED: RefCell<Option<(u32, u16, String, Instant)>> = const { RefCell::new(None) };
    /// The senders that are being told that the person leaves, with the account that leaves, and have not answered yet.
    static LEAVING: RefCell<Vec<(String, u16)>> = const { RefCell::new(vec![]) };
}

/// Whether this account is leaving this sender, or any account is.
pub fn is_leaving(address: &str, account: Option<u16>) -> bool {
    LEAVING.with_borrow(|all| all.iter().any(|(one, own)| one == address && account.is_none_or(|account| account == *own)))
}

/// The buttons say how far it is, where the person has just pressed.
fn show_leaving(who: &(String, u16), on: bool) {
    LEAVING.with_borrow_mut(|all| {
        all.retain(|one| one != who);
        if on {
            all.push(who.clone());
        }
    });
    reader::all().iter().for_each(|reader| reader.paper.leaves());
    crate::subs::renew();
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
    with_mails(|mails| mails.tell(Event::Write(Paper { account, marker: marker.clone(), raw, thread: None, old: false, remind: 0 }, Some((i64::from(when::now()) + wait as i64) * 1000))));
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
        with_mails(|mails| mails.tell(Event::Away(account, marker)));
    }
}

/// Tells the sender in the way that their mail asks for, so the mail stops for every program and not only for this one.
pub fn leave(mail: u32) {
    let (mut ways, mut name, mut address, mut account) = (vec![], String::new(), String::new(), 0);
    with_mails(|mails| {
        ways = mails.leave(mail);
        (name, address) = mails.sender(mail).unwrap_or_default();
        account = mails.about(mail).map(|(account, ..)| account).unwrap_or_default();
    });
    let who = (address.to_lowercase(), account);
    if is_leaving(&who.0, Some(account)) {
        return;
    }
    leave_by(ways, mail, if name.is_empty() { address } else { name }, who);
}

/// The first of these ways. When the sender does not take it, the next one follows by itself.
fn leave_by(mut ways: Vec<Leave>, mail: u32, name: String, who: (String, u16)) {
    if ways.is_empty() {
        show_leaving(&who, false);
        let text = if crate::is_offline() { "This Mac is offline. Try again when it is online.".into() } else { format!("{name} did not accept the wish to unsubscribe. Try again later, or block the sender.") };
        return crate::say("You are still subscribed", &text, None);
    }
    match ways.remove(0) {
        Leave::Call(url) => {
            show_leaving(&who, true);
            toast::show(&format!("Unsubscribing from {name}\u{2026}"), None, 10.0);
            let done = move |took: bool| {
                dispatch2::DispatchQueue::main().exec_async(move || {
                    if took {
                        has_left(mail, &format!("Unsubscribed from {name}"), &name);
                        show_leaving(&who, false);
                    } else {
                        toast::hide();
                        leave_by(ways, mail, name, who);
                    }
                });
            };
            with_mails(|mails| mails.tell(Event::Leave(url, Box::new(done))));
        }
        Leave::Mail { to, subject, text } => {
            let mut asked = false;
            with_mails(|mails| {
                let Some((account, ..)) = mails.about(mail) else { return };
                let own = mails.accounts.borrow().iter().find(|own| own.id == account).map(|own| own.address.clone()).unwrap_or_default();
                let marker = composer::marker(&own);
                let letter = leave::letter(own, to, subject, &text);
                let raw = letter.raw(&marker, when::now());
                mails.tell(Event::Write(Paper { account, marker, raw, thread: None, old: false, remind: 0 }, Some(i64::from(when::now()) * 1000)));
                asked = true;
            });
            if !asked {
                return leave_by(ways, mail, name, who);
            }
            has_left(mail, &format!("Asked {name} by mail to take you off the list"), &name);
            show_leaving(&who, false);
        }
        Leave::Page(url) => {
            show_leaving(&who, false);
            if !crate::is_offline() && crate::paper::open_page(&url) {
                toast::show("Finish on the page that opened in your browser", None, 5.0);
            } else {
                leave_by(ways, mail, name, who);
            }
        }
    }
}
