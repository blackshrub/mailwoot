//! A word from macOS when mail comes in, with Edison's rules (`unread-notifications/lib/main.es6`): one mail at a time, and five or more
//! waiting together become a single line.
use std::cell::{Cell, RefCell};
use std::time::Duration;

use block2::{Block, RcBlock};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_app_kit::NSWorkspace;
use engine::changes::Action;
use objc2_foundation::{NSArray, NSError, NSObject, NSString, NSURL};

use crate::{measure, settings, welcome};

thread_local! {
    static WAITING: RefCell<Vec<u32>> = const { RefCell::new(vec![]) };
    static PAUSED: Cell<bool> = const { Cell::new(false) };
    /// What macOS lets us do, as far as it has told us.
    static MAY: Cell<Option<May>> = const { Cell::new(None) };
    /// The person is in System Settings.
    static FOLLOWING: Cell<bool> = const { Cell::new(false) };
    /// The offer waits until nothing else hangs on the window.
    static OFFERS: Cell<bool> = const { Cell::new(false) };
}

/// What macOS lets us do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum May {
    /// Nobody has asked the person yet.
    Unasked,
    /// The person said no, or has not answered. macOS puts its question once, as a notification that is easy to miss, and says no from then on.
    Nothing,
    /// Everything but the number on the icon, which the person has turned off there.
    NoNumber,
    All,
}

fn center() -> Retained<NSObject> {
    crate::library("UserNotifications");
    // SAFETY: the class and the method exist since macOS 10.14, and the program runs from its app folder.
    unsafe { msg_send![class!(UNUserNotificationCenter), currentNotificationCenter] }
}

/// `delegate` hears about clicks, also about the one that started the program. For that it has to be known before the start is over.
pub fn listen(delegate: &AnyObject) {
    // SAFETY: the delegate lives as long as the program.
    let () = unsafe { msg_send![&center(), setDelegate: delegate] };
    offer_actions();
}

/// Asks macOS what we may do. It tells nobody when that changes.
pub fn check() {
    let answered = RcBlock::new(|now: *mut NSObject| {
        // SAFETY: macOS gives its settings, which have both numbers since macOS 10.14.
        let (may, number): (isize, isize) = unsafe { (msg_send![now, authorizationStatus], msg_send![now, badgeSetting]) };
        DispatchQueue::main().exec_async(move || heard(may, number));
    });
    // SAFETY: the types are the ones in Apple's documentation.
    unsafe { msg_send![&center(), getNotificationSettingsWithCompletionHandler: &*answered] }
}

/// The same, as long as there is more that macOS could let us do. The first time comes by itself, once the window has its first picture.
pub fn check_again() {
    if MAY.get().is_some_and(|may| may != May::All) {
        check();
    }
}

/// The numbers are the ones of Apple's `UNAuthorizationStatus` and `UNNotificationSetting`.
fn heard(may: isize, number: isize) {
    let now = match (may, number) {
        (0, _) => May::Unasked,
        (1, _) => May::Nothing,
        (_, 2) => May::All,
        _ => May::NoNumber,
    };
    let was = MAY.replace(Some(now));
    if was != Some(now) {
        measure::log(&format!("macOS lets us notify: {now:?}"));
        crate::may_notify(now != May::Nothing);
        crate::number();
        // The Dock may hear of it a moment later than we do, and shows no number that was there before.
        if was.is_some() && now == May::All {
            crate::later(3_000, crate::number_again);
        }
        // Whoever turns them off while Mailwoot runs means it.
        if is_on(was) && now == May::Nothing {
            settings::change(|settings| settings.keeps_silent = true);
        }
        crate::prefs::renew();
    }
    if !is_on(Some(now)) {
        WAITING.with_borrow_mut(Vec::clear);
    } else if was.is_none() {
        next();
    }
    if is_on(Some(now)) && welcome::offers() {
        welcome::done();
        crate::toast::show("Notifications are on", None, 5.0);
    }
    offer();
}

fn is_on(may: Option<May>) -> bool {
    matches!(may, Some(May::NoNumber | May::All))
}

/// Without notifications a mail app only works while somebody looks at it. So whoever has not turned them on is offered that as soon as the window
/// with the mail is there, at every start, until they are on or the person says to keep them off.
pub fn offer() {
    let due = MAY.get().is_some_and(|may| !is_on(Some(may))) && !settings::with(|settings| settings.keeps_silent) && crate::has_accounts() && !welcome::offers();
    // A trial with invented mail has nothing to tell, unless it is about this.
    if !due || OFFERS.get() || crate::net::is_trial() && crate::option("--offer").is_none() {
        return;
    }
    let (mut seen, mut busy) = (false, welcome::is_open() || crate::update::is_deciding());
    crate::with_window(|w| {
        seen = w.window.isVisible();
        busy |= w.window.attachedSheet().is_some();
    });
    if !seen {
        return;
    }
    if busy {
        OFFERS.set(true);
        return crate::later(500, || {
            OFFERS.set(false);
            offer();
        });
    }
    measure::log("offers notifications");
    welcome::offer(MAY.get() == Some(May::Unasked));
    follow();
    // A trial that wants to see the question of macOS.
    if crate::option("--offer").is_some_and(|how| how == "press") {
        crate::later(2_000, welcome::go_on);
    }
}

pub fn may() -> Option<May> {
    MAY.get()
}

/// Another app came to the front, or the offer is there. While that or System Settings is open the person may turn something on or off, and sees it
/// here at once.
pub fn follow() {
    // Mailwoot itself comes to the front as it starts, which is no time for questions.
    if MAY.get().is_some() && !FOLLOWING.replace(true) {
        look();
    }
}

fn look() {
    let front = NSWorkspace::sharedWorkspace().frontmostApplication().and_then(|app| app.bundleIdentifier());
    let there = welcome::offers() || front.is_some_and(|id| id.to_string() == "com.apple.systempreferences");
    // Once more after the person has left.
    check();
    FOLLOWING.set(there);
    if there {
        crate::later(1_000, look);
    }
}

/// The person wants to hear about new mail. macOS puts its own question then, but only the first time.
pub fn turn_on() {
    let answered = RcBlock::new(|yes: Bool, trouble: *mut NSError| {
        // SAFETY: macOS gives an error or nothing.
        let trouble = unsafe { trouble.as_ref() }.map(NSError::code);
        measure::log(&format!("macOS answers about notifications: {}, error {trouble:?}", yes.as_bool()));
        let yes = yes.as_bool();
        DispatchQueue::main().exec_async(move || {
            check();
            if yes {
            } else if welcome::offers() {
                welcome::offer(false);
            } else {
                open_settings();
            }
        });
    });
    // The number, the sound and the banner.
    let options: usize = 1 | 2 | 4;
    // SAFETY: the types are the ones in Apple's documentation.
    unsafe { msg_send![&center(), requestAuthorizationWithOptions: options, completionHandler: &*answered] }
}

/// The person wants none.
pub fn keep_off() {
    settings::change(|settings| settings.keeps_silent = true);
    welcome::done();
}

/// The page of System Settings about this app.
pub fn open_settings() {
    let page = NSURL::URLWithString(&NSString::from_str(&format!("x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={}", crate::ID)));
    if let Some(page) = page {
        NSWorkspace::sharedWorkspace().openURL(&page);
    }
}

/// These mails just came into an Inbox.
pub fn came(mut mails: Vec<u32>) {
    crate::with_mails(|all| mails.retain(|mail| all.is_told(*mail)));
    if mails.is_empty() {
        return;
    }
    WAITING.with_borrow_mut(|waiting| waiting.extend(mails));
    // What waits is told as soon as macOS has said what we may.
    if MAY.get().is_none() {
        return check();
    }
    if !PAUSED.get() {
        next();
    }
}

fn next() {
    let (one, left) = WAITING.with_borrow_mut(|waiting| match waiting.len() {
        0 => (None, 0),
        1..5 => (Some(waiting.remove(0)), waiting.len()),
        many => {
            waiting.clear();
            show("many", &format!("{many} Unread Messages"), "", "", "");
            (None, 0)
        }
    });
    if let Some(mail) = one {
        crate::with_mails(|mails| {
            if let Some((to, subject)) = mails.unanswered(mail) {
                show(&mail.to_string(), "No answer yet", &to, &subject, "mail");
            } else if let Some((from, subject, preview)) = mails.brief(mail) {
                let fake = mails.is_fake(mail);
                let code = mails.code(mail).filter(|_| !fake);
                let (subtitle, body) = if subject.is_empty() { (preview, String::new()) } else { (subject, preview) };
                let from = if fake { format!("Possibly fake: {from}") } else { from };
                match code {
                    Some(code) => show(&mail.to_string(), &from, &format!("Your code is {code}"), &subtitle, "code"),
                    None => show(&mail.to_string(), &from, &subtitle, &body, "mail"),
                }
            }
        });
    }
    PAUSED.set(left > 0);
    if left > 0 {
        let later = DispatchTime::try_from(Duration::from_secs(2)).expect("two seconds fit");
        let _ = DispatchQueue::main().after(later, next);
    }
}

/// `kind` says what macOS offers beside it.
fn show(id: &str, title: &str, subtitle: &str, body: &str, kind: &str) {
    // SAFETY: the types are the ones in Apple's documentation.
    unsafe {
        let content: Retained<NSObject> = msg_send![class!(UNMutableNotificationContent), new];
        let sound: Retained<NSObject> = msg_send![class!(UNNotificationSound), defaultSound];
        let () = msg_send![&content, setTitle: &*NSString::from_str(title)];
        let () = msg_send![&content, setSubtitle: &*NSString::from_str(subtitle)];
        let () = msg_send![&content, setBody: &*NSString::from_str(body)];
        let () = msg_send![&content, setCategoryIdentifier: &*NSString::from_str(kind)];
        if settings::with(|settings| settings.notification_sound) {
            let () = msg_send![&content, setSound: &*sound];
        }
        let request: Retained<NSObject> = msg_send![
            class!(UNNotificationRequest), requestWithIdentifier: &*NSString::from_str(id), content: &*content, trigger: None::<&NSObject>
        ];
        let () = msg_send![&center(), addNotificationRequest: &*request, withCompletionHandler: None::<&Block<dyn Fn(*mut NSError)>>];
    }
}

/// This account gets no mail until the person signs in again, and there is no window that could say so.
pub fn lost(address: &str) {
    show("sign in", "Sign in again", address, "Until then no new mail comes for this account.", "");
}

/// A mail did not leave, and there is no window that could say so.
pub fn unsent(to: &str, subject: &str) {
    show("unsent", "Message not sent", to, subject, "");
}

/// What the person can do with a mail without opening the app. A single one stands on the notification itself, so a code has nothing beside it.
const ACTIONS: [(&str, &[(&str, &str)]); 2] = [("mail", &[("read", "Mark as Read"), ("archive", "Archive")]), ("code", &[("copy", "Copy Code")])];

fn offer_actions() {
    // SAFETY: the types are the ones in Apple's documentation.
    unsafe {
        let kinds = ACTIONS.map(|(kind, actions)| -> Retained<NSObject> {
            let actions: Vec<Retained<NSObject>> = actions.iter().map(|(id, title)| {
                msg_send![class!(UNNotificationAction), actionWithIdentifier: &*NSString::from_str(id), title: &*NSString::from_str(title), options: 0_usize]
            }).collect();
            let actions = NSArray::from_retained_slice(&actions);
            msg_send![class!(UNNotificationCategory), categoryWithIdentifier: &*NSString::from_str(kind), actions: &*actions, intentIdentifiers: &*NSArray::<NSString>::new(), options: 0_usize]
        });
        let all: Retained<NSObject> = msg_send![class!(NSSet), setWithArray: &*NSArray::from_retained_slice(&kinds)];
        let () = msg_send![&center(), setNotificationCategories: &*all];
    }
}

/// What the person pressed on a notification.
pub enum Chosen {
    /// The notification itself.
    Mail,
    Act(Action),
    Copy,
}

pub fn chosen(response: &NSObject) -> Chosen {
    // SAFETY: a response always has the name of what was chosen.
    let id: Retained<NSString> = unsafe { msg_send![response, actionIdentifier] };
    match &*id.to_string() {
        "read" => Chosen::Act(Action::Read),
        "archive" => Chosen::Act(Action::Archive),
        "copy" => Chosen::Copy,
        _ => Chosen::Mail,
    }
}

/// The mail that a clicked notification was about. `None` for the one about several.
pub fn clicked(response: &NSObject) -> Option<u32> {
    // SAFETY: a response always has its notification, and that its request.
    let id: Retained<NSString> = unsafe {
        let notification: Retained<NSObject> = msg_send![response, notification];
        let request: Retained<NSObject> = msg_send![&notification, request];
        msg_send![&request, identifier]
    };
    id.to_string().parse().ok()
}

/// Mail has to come in while the window is out of sight. The Mac may still go to sleep.
pub fn stay_awake() {
    const USER_INITIATED_ALLOWING_IDLE_SYSTEM_SLEEP: u64 = 0x00EF_FFFF;
    // SAFETY: the types are the ones in Apple's documentation. The token is never given back, so this holds as long as the program runs.
    unsafe {
        let info: Retained<NSObject> = msg_send![class!(NSProcessInfo), processInfo];
        let token: Retained<NSObject> = msg_send![&info, beginActivityWithOptions: USER_INITIATED_ALLOWING_IDLE_SYSTEM_SLEEP, reason: &*NSString::from_str("New mail")];
        std::mem::forget(token);
    }
}
