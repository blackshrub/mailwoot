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
use objc2_foundation::{NSError, NSObject, NSString, NSURL};

use crate::settings;

#[link(name = "UserNotifications", kind = "framework")]
unsafe extern "C" {}

thread_local! {
    static WAITING: RefCell<Vec<u32>> = const { RefCell::new(vec![]) };
    static PAUSED: Cell<bool> = const { Cell::new(false) };
}

fn center() -> Retained<NSObject> {
    // SAFETY: the class and the method exist since macOS 10.14, and the program runs from its app folder.
    unsafe { msg_send![class!(UNUserNotificationCenter), currentNotificationCenter] }
}

/// `delegate` hears about clicks, also about the one that started the program. For that it has to be known before the start is over.
pub fn listen(delegate: &AnyObject) {
    // SAFETY: the delegate lives as long as the program.
    unsafe { msg_send![&center(), setDelegate: delegate] }
}

/// macOS asks the person once and remembers what they say.
pub fn allow() {
    const BADGE_SOUND_ALERT: usize = 1 | 2 | 4;
    // The number on the icon needs this permission too, and macOS does not show one that was set before.
    let answered = RcBlock::new(|yes: Bool, _: *mut NSError| {
        let yes = yes.as_bool();
        DispatchQueue::main().exec_async(move || crate::may_notify(yes));
    });
    // SAFETY: the types are the ones in Apple's documentation.
    unsafe { msg_send![&center(), requestAuthorizationWithOptions: BADGE_SOUND_ALERT, completionHandler: &*answered] }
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
    WAITING.with_borrow_mut(|waiting| waiting.extend(mails));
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
            show("many", &format!("{many} Unread Messages"), "", "");
            (None, 0)
        }
    });
    if let Some(mail) = one {
        crate::with_mails(|mails| {
            if let Some((from, subject, preview)) = mails.brief(mail) {
                let (subtitle, body) = if subject.is_empty() { (preview, String::new()) } else { (subject, preview) };
                show(&mail.to_string(), &from, &subtitle, &body);
            }
        });
    }
    PAUSED.set(left > 0);
    if left > 0 {
        let later = DispatchTime::try_from(Duration::from_secs(2)).expect("two seconds fit");
        let _ = DispatchQueue::main().after(later, next);
    }
}

fn show(id: &str, title: &str, subtitle: &str, body: &str) {
    // SAFETY: the types are the ones in Apple's documentation.
    unsafe {
        let content: Retained<NSObject> = msg_send![class!(UNMutableNotificationContent), new];
        let sound: Retained<NSObject> = msg_send![class!(UNNotificationSound), defaultSound];
        let () = msg_send![&content, setTitle: &*NSString::from_str(title)];
        let () = msg_send![&content, setSubtitle: &*NSString::from_str(subtitle)];
        let () = msg_send![&content, setBody: &*NSString::from_str(body)];
        if settings::with(|settings| settings.notification_sound) {
            let () = msg_send![&content, setSound: &*sound];
        }
        let request: Retained<NSObject> = msg_send![
            class!(UNNotificationRequest), requestWithIdentifier: &*NSString::from_str(id), content: &*content, trigger: None::<&NSObject>
        ];
        let () = msg_send![&center(), addNotificationRequest: &*request, withCompletionHandler: None::<&Block<dyn Fn(*mut NSError)>>];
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
