//! The toolbar of a window with mail: the name of the open place, the buttons for its conversations, and the search field. The window with the list
//! has our own one (`strip`), because it is there at every start. A conversation in a window of its own has the one of macOS.
use std::cell::{Cell, OnceCell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSControl, NSControlTextEditingDelegate, NSImage, NSMenu, NSMenuDelegate, NSMenuToolbarItem, NSSearchFieldDelegate, NSSearchToolbarItem, NSSplitView,
    NSTextFieldDelegate, NSTextView, NSToolbar, NSToolbarDelegate, NSToolbarDisplayMode, NSToolbarFlexibleSpaceItemIdentifier, NSToolbarItem, NSToolbarItemIdentifier,
    NSToolbarSidebarTrackingSeparatorItemIdentifier, NSToolbarSpaceItemIdentifier, NSToolbarToggleSidebarItemIdentifier, NSTrackingSeparatorToolbarItem, NSWindow,
    NSWindowToolbarStyle,
};
use objc2_foundation::{NSArray, NSNotification, NSObject, NSObjectProtocol, NSString};

use crate::composer::{self, Start};
use crate::deed::{self, Deed};
use crate::reader;
use crate::strip::Strip;

/// A button by its name, what it does, and its symbol.
const BUTTONS: [(&str, Do, &str); 9] = [
    ("Refresh", Do::Refresh, "arrow.clockwise"),
    ("Compose", Do::Compose, "square.and.pencil"),
    ("Mark as Spam", Do::Deed(Deed::Spam), "exclamationmark.octagon"),
    ("Mark as Read or Unread", Do::Deed(Deed::Read), "envelope.badge"),
    ("Trash", Do::Deed(Deed::Trash), "trash"),
    ("Reply", Do::Deed(Deed::Reply), "arrowshape.turn.up.left"),
    ("Forward", Do::Deed(Deed::Forward), "arrowshape.turn.up.right"),
    (MORE, Do::More, "ellipsis"),
    ("Open in New Window", Do::Deed(Deed::Popout), "arrow.up.forward.square"),
];
const MORE: &str = "More";
const SEARCH: &str = "Search";
/// The line between the list and the mail goes on through the toolbar.
const BETWEEN: &str = "Between";

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    Refresh,
    Compose,
    Deed(Deed),
    /// Opens the menu with everything else.
    More,
    Sidebar,
}

#[derive(Default)]
pub struct HeaderState {
    window: OnceCell<Weak<NSWindow>>,
    strip: OnceCell<Retained<Strip>>,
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
            BUTTONS.get(item.tag() as usize).inspect(|button| self.run(button.1));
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
            self.ivars().strip.get().inspect(|strip| strip.edited());
            crate::with_window(|w| w.search(&typed));
        }

        #[unsafe(method(controlTextDidEndEditing:))]
        fn ended(&self, _note: &NSNotification) {
            self.ivars().strip.get().inspect(|strip| strip.typing(false));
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
                    if !w.window.isKeyWindow() {
                        w.window.makeKeyWindow();
                    }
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

/// Trial only: the window with the list gets the toolbar of macOS too, to see what ours saves.
fn is_native() -> bool {
    crate::measure::with("native")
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
        window.setToolbar(Some(&bar));
        if let Some(split) = this.ivars().split.clone().filter(|_| !is_native())
            && let Some(strip) = Strip::new(window, split, &this)
        {
            this.ivars().strip.set(strip).ok();
        }
        this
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
        if self.ivars().split.is_some() && !is_native() {
            // Our own ones stand there.
        } else if self.ivars().split.is_some() {
            names.extend([toggle, side, stretch, &own[0], &own[1], &between]);
            names.extend(deeds);
            names.extend([&*own[8], stretch, &search]);
        } else {
            names.push(stretch);
            names.extend(deeds);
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
        let item = if called == MORE {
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
        item.setImage(symbol(icon, &called).as_deref());
        item.setBordered(true);
        item.setAutovalidates(false);
        if !matches!(does, Do::Compose | Do::Refresh) {
            item.setEnabled(state.open.get());
            state.needs_mail.borrow_mut().push(item.clone());
        }
        Some(item)
    }

    pub fn run(&self, does: Do) {
        match does {
            Do::Compose => composer::open(Start::New),
            Do::Refresh => crate::with_mails(|mails| mails.tell(engine::worker::Event::Check)),
            Do::Deed(deed) => deed::run(deed, &self.mails()),
            Do::More => {
                if let Some(button) = self.ivars().strip.get().and_then(|strip| strip.button(MORE)) {
                    deed::menu(self.mtm(), &self.mails(), true).popUpMenuPositioningItem_atLocation_inView(None, button.foot(), Some(&button));
                }
            }
            // SAFETY: `toggleSidebar:` takes any sender or none.
            Do::Sidebar => _ = unsafe { NSApplication::sharedApplication(self.mtm()).sendAction_to_from(sel!(toggleSidebar:), None, None) },
        }
    }

    /// Trial only: presses a button by its name.
    pub fn press(&self, name: &str) -> bool {
        self.ivars().strip.get().and_then(|strip| strip.button(name)).is_some_and(|button| button.accessibilityPerformPress())
    }

    /// Everything looks different now.
    pub fn redress(&self) {
        self.ivars().strip.get().inspect(|strip| strip.redress());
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
            self.ivars().strip.get().inspect(|strip| strip.opened(open));
        }
    }

    pub fn typed(&self) -> String {
        if let Some(strip) = self.ivars().strip.get() {
            return strip.typed();
        }
        self.ivars().search.get().map(|item| item.searchField().stringValue().to_string()).unwrap_or_default()
    }

    pub fn name(&self, title: &str) {
        if let Some(window) = self.window() {
            window.setTitle(&NSString::from_str(title));
        }
        self.ivars().strip.get().inspect(|strip| strip.name(title));
    }

    /// The small line under the name.
    pub fn tell(&self, words: &str) {
        if let Some(strip) = self.ivars().strip.get() {
            return strip.tell(words);
        }
        if let Some(window) = self.window().filter(|window| window.subtitle().to_string() != words) {
            window.setSubtitle(&NSString::from_str(words));
        }
    }

    pub fn focus(&self) {
        if let Some(strip) = self.ivars().strip.get() {
            return strip.focus();
        }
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
        if let Some(strip) = self.ivars().strip.get() {
            return strip.write(text);
        }
        if let Some(item) = self.ivars().search.get() {
            item.searchField().setStringValue(&NSString::from_str(text));
        }
    }
}
