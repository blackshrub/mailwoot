//! The icon in the menu bar. It says whether there is unread mail, and its menu opens an account or a new mail, also while there is no window.
use std::cell::{Cell, RefCell};
use std::mem::ManuallyDrop;

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength};
use objc2_foundation::NSString;

use crate::keys::{KEYS, What};
use crate::{header, settings, with_mails};

thread_local! {
    /// Never let go of when the program ends. Its window would close then, and tell parts of the app that are gone already.
    static ICON: RefCell<ManuallyDrop<Option<Retained<NSStatusItem>>>> = const { RefCell::new(ManuallyDrop::new(None)) };
    static UNREAD: Cell<u32> = const { Cell::new(0) };
}

/// There is so much unread mail now.
pub fn count(unread: u32) {
    let fresh = ICON.with_borrow(|icon| icon.is_none());
    if UNREAD.replace(unread) != unread || fresh {
        renew();
    }
}

/// After a change of the settings, the accounts or the unread mail.
pub fn renew() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let (shows, counts) = settings::with(|settings| (settings.menu_bar_icon, settings.menu_bar_count));
    let mut names = vec![];
    with_mails(|mails| names.extend(mails.accounts.borrow().iter().map(|own| own.name.clone())));
    if !shows || names.is_empty() {
        if let Some(icon) = ICON.with_borrow_mut(|icon| icon.take()) {
            NSStatusBar::systemStatusBar().removeStatusItem(&icon);
        }
        return;
    }
    // SAFETY: AppKit has had this number since its first version.
    let icon = ICON.with_borrow_mut(|icon| icon.get_or_insert_with(|| NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength)).clone());
    let unread = UNREAD.get();
    if let Some(button) = icon.button(mtm) {
        let (name, about) = if unread > 0 { ("envelope.badge", format!("Mailwoot, {unread} unread")) } else { ("envelope", "Mailwoot, no unread mail".into()) };
        button.setImage(header::symbol(name, &about).as_deref());
        let number = match unread {
            1..100 if counts => format!(" {unread}"),
            100.. if counts => " 99+".into(),
            _ => String::new(),
        };
        button.setTitle(&NSString::from_str(&number));
    }
    let menu = NSMenu::new(mtm);
    let add = |title: &str, action: Sel, tag: usize| {
        // SAFETY: the delegate of the app, or the app itself, has every one of these methods.
        let item = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(title), Some(action), &NSString::new()) };
        item.setTag(tag as isize);
        menu.addItem(&item);
    };
    add("All Inboxes", sel!(goToAccount:), 0);
    names.iter().enumerate().for_each(|(n, name)| add(name, sel!(goToAccount:), n + 1));
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    add("New Message", sel!(command:), KEYS.iter().position(|key| key.what == What::New).unwrap_or_default());
    add("Settings\u{2026}", sel!(showSettings:), 0);
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    add("Quit Mailwoot", sel!(terminate:), 0);
    icon.setMenu(Some(&menu));
}
