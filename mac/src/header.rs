//! The toolbar of a window with mail: the name of the open place, the buttons for its conversations, and the search field. The window with the list
//! has our own one (`strip`), because it is there at every start. A conversation in a window of its own has the one of macOS.
use std::cell::{Cell, OnceCell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSControl, NSControlTextEditingDelegate, NSImage, NSMenu, NSMenuDelegate, NSMenuToolbarItem, NSSearchFieldDelegate, NSSplitView,
    NSTextFieldDelegate, NSTextView, NSToolbar, NSToolbarDelegate, NSToolbarDisplayMode, NSToolbarFlexibleSpaceItemIdentifier, NSToolbarItem, NSToolbarItemIdentifier,
    NSToolbarSpaceItemIdentifier, NSWindow, NSWindowToolbarStyle,
};
use objc2_foundation::{NSArray, NSNotification, NSObject, NSObjectProtocol, NSString};

use crate::composer::{self, Start};
use crate::deed::{self, Deed};
use crate::reader;
use crate::strip::Strip;

/// A button of a conversation in a window of its own: its name, what it does, and its symbol.
const BUTTONS: [(&str, Do, &str); 7] = [
    ("Mark as Spam", Do::Deed(Deed::Spam), "exclamationmark.octagon"),
    ("Mark as Read or Unread", Do::Deed(Deed::Read), "envelope.badge"),
    ("Trash", Do::Deed(Deed::Trash), "trash"),
    ("Reply", Do::Deed(Deed::Reply), "arrowshape.turn.up.left"),
    ("Reply All", Do::Deed(Deed::ReplyAll), "arrowshape.turn.up.left.2"),
    ("Forward", Do::Deed(Deed::Forward), "arrowshape.turn.up.right"),
    (MORE, Do::More, "ellipsis"),
];
const MORE: &str = "More";

#[derive(Clone, Copy, PartialEq)]
pub enum Do {
    Refresh,
    Compose,
    Deed(Deed),
    /// Opens the menu with everything else.
    More,
    Sidebar,
    /// From the mail that lies over the list to the list.
    Back,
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
        if let Some(split) = this.ivars().split.clone()
            && let Some(strip) = Strip::new(window, split, &this)
        {
            this.ivars().strip.set(strip).ok();
        }
        this
    }

    fn names(&self) -> Retained<NSArray<NSToolbarItemIdentifier>> {
        if self.ivars().split.is_some() {
            // Our own ones stand there.
            return NSArray::new();
        }
        // SAFETY: names that AppKit exports.
        let (space, stretch) = unsafe { (NSToolbarSpaceItemIdentifier, NSToolbarFlexibleSpaceItemIdentifier) };
        let own: Vec<_> = BUTTONS.iter().map(|button| NSString::from_str(button.0)).collect();
        // Buttons side by side share one piece of glass, and a space parts them.
        NSArray::from_slice(&[stretch, &own[0], &own[1], &own[2], space, &own[3], &own[4], &own[5], space, &own[6]])
    }

    fn make(&self, name: &NSToolbarItemIdentifier) -> Option<Retained<NSToolbarItem>> {
        let (mtm, state, called) = (self.mtm(), self.ivars(), name.to_string());
        let n = BUTTONS.iter().position(|button| button.0 == called)?;
        let icon = BUTTONS[n].2;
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
        item.setEnabled(state.open.get());
        state.needs_mail.borrow_mut().push(item.clone());
        Some(item)
    }

    pub fn run(&self, does: Do) {
        match does {
            Do::Compose => composer::open(Start::New),
            Do::Back => crate::with_window(|w| _ = w.back_to_list()),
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

    /// The panes stand somewhere else now.
    pub fn place(&self) {
        self.ivars().strip.get().inspect(|strip| strip.place());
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
        self.ivars().strip.get().map(|strip| strip.typed()).unwrap_or_default()
    }

    pub fn name(&self, title: &str) {
        if let Some(window) = self.window() {
            window.setTitle(&NSString::from_str(title));
        }
        self.ivars().strip.get().inspect(|strip| strip.name(title));
    }

    /// The small line under the name.
    pub fn tell(&self, words: &str) {
        self.ivars().strip.get().inspect(|strip| strip.tell(words));
    }

    /// Trial only: what stands there.
    pub fn told(&self) -> String {
        self.ivars().strip.get().map(|strip| strip.told()).unwrap_or_default()
    }

    pub fn focus(&self) {
        self.ivars().strip.get().inspect(|strip| strip.focus());
    }

    /// Changes the text without anybody typing, and does what typing it would do.
    pub fn search(&self, text: &str) {
        self.write(text);
        crate::with_window(|w| w.search(text));
    }

    pub fn write(&self, text: &str) {
        self.ivars().searched.set(!text.is_empty());
        self.ivars().strip.get().inspect(|strip| strip.write(text));
    }
}
