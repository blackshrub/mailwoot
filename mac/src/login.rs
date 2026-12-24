//! Mailwoot opens when the person logs in to this Mac, if they want that. macOS keeps the list, so what stands there counts and not what we remember.
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Off,
    On,
    /// The person switched it off in System Settings, and only there it can be switched on again.
    Refused,
}

/// This app in the list of macOS.
fn own() -> Retained<AnyObject> {
    // SAFETY: the class is there since macOS 13, and this gives an object at all times.
    unsafe { msg_send![class!(SMAppService), mainAppService] }
}

pub fn state() -> State {
    // SAFETY: a number, as in Apple's documentation.
    let status: isize = unsafe { msg_send![&own(), status] };
    match status { 1 => State::On, 2 => State::Refused, _ => State::Off }
}

/// Says whether it is now as the person wants it.
pub fn set(on: bool) -> bool {
    let none = std::ptr::null_mut::<*mut AnyObject>();
    // SAFETY: both methods take a place for the error or none, and say whether it worked.
    let _: bool = unsafe { if on { msg_send![&own(), registerAndReturnError: none] } else { msg_send![&own(), unregisterAndReturnError: none] } };
    (state() == State::On) == on
}

pub fn open_system_settings() {
    // SAFETY: takes nothing and gives nothing.
    let () = unsafe { msg_send![class!(SMAppService), openSystemSettingsLoginItems] };
}

/// Whether macOS started this program because the person logged in. Only while the app is told that it has started.
pub fn started() -> bool {
    const OPEN_APP: u32 = u32::from_be_bytes(*b"oapp");
    const ABOUT: u32 = u32::from_be_bytes(*b"prdt");
    const LOGIN_ITEM: u32 = u32::from_be_bytes(*b"lgit");
    // SAFETY: the methods and their types are the ones in Apple's documentation.
    unsafe {
        let all: Retained<AnyObject> = msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
        let event: Option<Retained<AnyObject>> = msg_send![&all, currentAppleEvent];
        let Some(event) = event else { return false };
        let name: u32 = msg_send![&event, eventID];
        let about: Option<Retained<AnyObject>> = msg_send![&event, paramDescriptorForKeyword: ABOUT];
        let what: u32 = about.map_or(0, |about| msg_send![&about, enumCodeValue]);
        name == OPEN_APP && what == LOGIN_ITEM
    }
}
