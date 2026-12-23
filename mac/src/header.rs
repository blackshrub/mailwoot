//! The toolbar of a window with mail: the name of the open place, the buttons for its conversations, and the search field. All of it is AppKit's
//! own, so that it takes on the glass, the sizes and the motion of each macOS.
use std::cell::{Cell, OnceCell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControl, NSControlTextEditingDelegate, NSImage, NSMenu, NSMenuDelegate, NSMenuToolbarItem, NSSearchFieldDelegate, NSSearchToolbarItem, NSSplitView,
    NSTextFieldDelegate, NSTextView, NSToolbar, NSToolbarDelegate, NSToolbarDisplayMode, NSToolbarFlexibleSpaceItemIdentifier, NSToolbarItem, NSToolbarItemIdentifier,
    NSToolbarSidebarTrackingSeparatorItemIdentifier, NSToolbarSpaceItemIdentifier, NSToolbarToggleSidebarItemIdentifier, NSTrackingSeparatorToolbarItem, NSWindow,
    NSWindowToolbarStyle,
};
use objc2_foundation::{NSArray, NSNotification, NSObject, NSObjectProtocol, NSString};

use crate::composer::{self, Start};
use crate::deed::{self, Deed};
use crate::reader;

/// A button by its name, what it does, and its symbol.
const BUTTONS: [(&str, Do, &str); 9] = [
    ("Refresh", Do::Refresh, "arrow.clockwise"),
    ("Compose", Do::Compose, "square.and.pencil"),
    ("Mark as Spam", Do::Deed(Deed::Spam), "exclamationmark.octagon"),
    ("Mark as Read or Unread", Do::Deed(Deed::Read), "envelope.badge"),
    ("Trash", Do::Deed(Deed::Trash), "trash"),
    ("Reply", Do::Deed(Deed::Reply), "arrowshape.turn.up.left"),
    ("Forward", Do::Deed(Deed::Forward), "arrowshape.turn.up.right"),
    (MORE, Do::Nothing, "ellipsis"),
    ("Open in New Window", Do::Deed(Deed::Popout), "arrow.up.forward.square"),
];
const MORE: &str = "More";
const SEARCH: &str = "Search";
/// The line between the list and the mail goes on through the toolbar.
const BETWEEN: &str = "Between";

#[derive(Clone, Copy, PartialEq)]
enum Do {
    Refresh,
    Compose,
    Deed(Deed),
    Nothing,
}

#[derive(Default)]
pub struct HeaderState {
    window: OnceCell<Weak<NSWindow>>,
    bar: OnceCell<Retained<NSToolbar>>,
    /// The panes of the window with the list. A conversation in a window of its own has none.
    split: Option<Retained<NSSplitView>>,
    /// What works on a conversation, and so only while there is one.
    needs_mail: RefCell<Vec<Retained<NSToolbarItem>>>,
    open: Cell<bool>,
    search: OnceCell<Retained<NSSearchToolbarItem>>,
    /// The field was emptied by its own button if this says otherwise.
    searched: Cell<bool>,
}

define_class!(
    // SAFETY: NSObject has no conditions for subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "EmailHeader"]
    #[ivars = HeaderState]
    pub struct Header;

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for Header {}

    // SAFETY: the methods have the signatures that AppKit calls.
    unsafe impl NSToolbarDelegate for Header {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn item(&self, _bar: &NSToolbar, name: &NSToolbarItemIdentifier, _now: bool) -> Option<Retained<NSToolbarItem>> {
            self.make(name)
        }

        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn usual(&self, _bar: &NSToolbar) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            self.names()
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn allowed(&self, _bar: &NSToolbar) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            self.names()
        }
    }

    impl Header {
        #[unsafe(method(pressed:))]
        fn pressed(&self, item: &NSToolbarItem) {
            match BUTTONS.get(item.tag() as usize).map(|button| button.1) {
                Some(Do::Compose) => composer::open(Start::New),
                // The same as coming back to the window: all accounts are asked now.
                Some(Do::Refresh) => crate::with_mails(|mails| mails.tell(engine::worker::Event::Front(true))),
                Some(Do::Deed(deed)) => deed::run(deed, &self.mails()),
                _ => {}
            }
        }

        /// The x in the field. While somebody types, the field tells its delegate.
        #[unsafe(method(emptied:))]
        fn emptied(&self, _sender: Option<&AnyObject>) {
            if self.typed().is_empty() && self.ivars().searched.get() {
                self.search("");
            }
        }
    }

    // SAFETY: the method has the signature that AppKit calls.
    unsafe impl NSMenuDelegate for Header {
        /// What More offers depends on the conversation, so it is put together when somebody looks.
        #[unsafe(method(menuNeedsUpdate:))]
        fn fill(&self, menu: &NSMenu) {
            menu.removeAllItems();
            let fresh = deed::menu(self.mtm(), &self.mails(), true);
            for item in fresh.itemArray().to_vec() {
                fresh.removeItem(&item);
                menu.addItem(&item);
            }
        }
    }

    // SAFETY: the methods have the signatures that AppKit calls.
    unsafe impl NSControlTextEditingDelegate for Header {
        #[unsafe(method(controlTextDidChange:))]
        fn changed(&self, _note: &NSNotification) {
            let typed = self.typed();
            self.ivars().searched.set(!typed.is_empty());
            crate::with_window(|w| w.search(&typed));
        }

        /// Escape ends the search. Return and the arrow down go to the list.
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, _field: &NSControl, _editor: &NSTextView, command: Sel) -> bool {
            let ours = [sel!(cancelOperation:), sel!(insertNewline:), sel!(moveDown:)].contains(&command);
            if command == sel!(cancelOperation:) && !self.typed().is_empty() {
                self.search("");
            }
            if ours {
                crate::with_window(|w| {
                    w.window.makeFirstResponder(Some(&w.list));
                });
            }
            ours
        }
    }

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSTextFieldDelegate for Header {}
    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSSearchFieldDelegate for Header {}
);

/// One of the symbols of macOS, with the words for who cannot see it.
pub fn symbol(name: &str, says: &str) -> Option<Retained<NSImage>> {
    NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), Some(&NSString::from_str(says)))
}

impl Header {
    /// Gives a window its toolbar. `split` holds the panes of the window with the list.
    pub fn new(window: &NSWindow, split: Option<Retained<NSSplitView>>) -> Retained<Self> {
        let mtm = window.mtm();
        let name = if split.is_some() { "mail" } else { "conversation" };
        let state = HeaderState { split, ..HeaderState::default() };
        state.window.set(Weak::new(window)).ok();
        // SAFETY: the usual way to make an object.
        let this: Retained<Self> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(state)), init] };
        let bar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &NSString::from_str(name));
        // The toolbar does not hold on to it. Whoever has the window does.
        bar.setDelegate(Some(ProtocolObject::from_ref(&*this)));
        bar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
        bar.setAllowsUserCustomization(false);
        window.setToolbarStyle(NSWindowToolbarStyle::Unified);
        if !crate::measure::without("toolbar") && !crate::measure::with("late") {
            window.setToolbar(Some(&bar));
        }
        this.ivars().bar.set(bar).ok();
        this
    }

    /// Trial only: the toolbar comes after the first picture.
    pub fn late(&self) {
        if crate::measure::with("late") && let Some(window) = self.window() {
            window.setToolbar(self.ivars().bar.get().map(|bar| &**bar));
        }
    }

    fn names(&self) -> Retained<NSArray<NSToolbarItemIdentifier>> {
        // SAFETY: names that AppKit exports.
        let (space, stretch, toggle, side) = unsafe {
            (NSToolbarSpaceItemIdentifier, NSToolbarFlexibleSpaceItemIdentifier, NSToolbarToggleSidebarItemIdentifier, NSToolbarSidebarTrackingSeparatorItemIdentifier)
        };
        let own: Vec<_> = BUTTONS.iter().map(|button| NSString::from_str(button.0)).collect();
        let (between, search) = (NSString::from_str(BETWEEN), NSString::from_str(SEARCH));
        // Buttons side by side share one piece of glass, and a space parts them.
        let deeds = [&own[2], &own[3], &own[4], space, &own[5], &own[6], space, &own[7]];
        let mut names: Vec<&NSString> = vec![];
        if crate::measure::with("empty") {
            return NSArray::from_slice(&names);
        }
        if self.ivars().split.is_some() {
            names.extend([toggle, side, stretch, &own[0], &own[1], &between]);
            names.extend(deeds);
            names.extend([&*own[8], stretch]);
            if !crate::measure::without("search") {
                names.push(&search);
            }
        } else {
            names.push(stretch);
            names.extend(deeds);
        }
        if crate::measure::with("simple") {
            names.retain(|name| ![toggle, side, &*between].contains(name));
        }
        NSArray::from_slice(&names)
    }

    fn make(&self, name: &NSToolbarItemIdentifier) -> Option<Retained<NSToolbarItem>> {
        let (mtm, state, called) = (self.mtm(), self.ivars(), name.to_string());
        if called == BETWEEN {
            let split = state.split.as_deref()?;
            return Some(NSTrackingSeparatorToolbarItem::trackingSeparatorToolbarItemWithIdentifier_splitView_dividerIndex(name, split, 1).into_super());
        }
        if called == SEARCH {
            let item = NSSearchToolbarItem::initWithItemIdentifier(NSSearchToolbarItem::alloc(mtm), name);
            let field = item.searchField();
            field.setPlaceholderString(Some(&NSString::from_str("Search all emails")));
            // SAFETY: the toolbar lives as long as this object does, and `emptied:` exists above.
            unsafe {
                field.setDelegate(Some(ProtocolObject::from_ref(self)));
                field.setTarget(Some(self));
                field.setAction(Some(sel!(emptied:)));
            }
            item.setPreferredWidthForSearchField(260.0);
            state.search.set(item.clone()).ok();
            return Some(item.into_super());
        }
        let n = BUTTONS.iter().position(|button| button.0 == called)?;
        let (_, does, icon) = BUTTONS[n];
        let item = if called == MORE && !crate::measure::with("simple") {
            let item = NSMenuToolbarItem::initWithItemIdentifier(NSMenuToolbarItem::alloc(mtm), name);
            let menu = NSMenu::new(mtm);
            menu.setDelegate(Some(ProtocolObject::from_ref(self)));
            item.setMenu(&menu);
            item.setShowsIndicator(false);
            item.into_super()
        } else {
            let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), name);
            // SAFETY: `pressed:` exists above, and the item goes with this object.
            unsafe {
                item.setTarget(Some(self));
                item.setAction(Some(sel!(pressed:)));
            }
            item
        };
        item.setTag(n as isize);
        item.setLabel(name);
        item.setToolTip(Some(name));
        item.setImage(symbol(icon, &called).filter(|_| !crate::measure::without("symbols")).as_deref());
        item.setBordered(!crate::measure::with("plain"));
        item.setAutovalidates(false);
        if !matches!(does, Do::Compose | Do::Refresh) {
            item.setEnabled(state.open.get());
            state.needs_mail.borrow_mut().push(item.clone());
        }
        Some(item)
    }

    fn window(&self) -> Option<Retained<NSWindow>> {
        self.ivars().window.get()?.load()
    }

    /// The conversations that the buttons work on: the picked ones, or the open one.
    fn mails(&self) -> Vec<u32> {
        let mut mails = vec![];
        if self.ivars().split.is_some() {
            crate::with_window(|w| mails = w.list.meant());
        }
        if mails.is_empty() && let Some(window) = self.window() {
            mails.extend(reader::open_in(&window));
        }
        mails
    }

    /// Whether there is a conversation to work on.
    pub fn opened(&self, open: bool) {
        if self.ivars().open.replace(open) != open {
            self.ivars().needs_mail.borrow().iter().for_each(|item| item.setEnabled(open));
        }
    }

    pub fn typed(&self) -> String {
        self.ivars().search.get().map(|item| item.searchField().stringValue().to_string()).unwrap_or_default()
    }

    pub fn name(&self, title: &str) {
        if let Some(window) = self.window() {
            window.setTitle(&NSString::from_str(title));
        }
    }

    /// The small line under the name.
    pub fn tell(&self, words: &str) {
        if let Some(window) = self.window().filter(|window| window.subtitle().to_string() != words) {
            window.setSubtitle(&NSString::from_str(words));
        }
    }

    pub fn focus(&self) {
        if let Some(item) = self.ivars().search.get() {
            item.beginSearchInteraction();
        }
    }

    /// Changes the text without anybody typing, and does what typing it would do.
    pub fn search(&self, text: &str) {
        self.write(text);
        crate::with_window(|w| w.search(text));
    }

    pub fn write(&self, text: &str) {
        self.ivars().searched.set(!text.is_empty());
        if let Some(item) = self.ivars().search.get() {
            item.searchField().setStringValue(&NSString::from_str(text));
        }
    }
}
