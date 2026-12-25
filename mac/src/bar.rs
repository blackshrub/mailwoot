//! A toolbar out of AppKit's own items, for the windows beside the one with the mail.
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSMenu, NSMenuDelegate, NSMenuToolbarItem, NSToolbar, NSToolbarDelegate, NSToolbarDisplayMode, NSToolbarFlexibleSpaceItemIdentifier, NSToolbarItem, NSToolbarItemIdentifier,
    NSToolbarItemStyle, NSToolbarSidebarTrackingSeparatorItemIdentifier, NSToolbarSpaceItemIdentifier, NSWindow, NSWindowToolbarStyle,
};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString};

use crate::header::symbol;

pub enum Item {
    /// Its name, what it says under the pointer, its symbol, and what it does.
    Press(&'static str, &'static str, &'static str, Rc<dyn Fn()>),
    /// The same with its name beside the symbol, for what nobody would guess from a symbol alone.
    Named(&'static str, &'static str, &'static str, Rc<dyn Fn()>),
    /// The same for the one thing that the window is for, in the accent colour.
    Main(&'static str, &'static str, &'static str, Rc<dyn Fn()>),
    /// Opens a menu, which is put together when somebody looks.
    Menu(&'static str, &'static str, Rc<dyn Fn(&NSMenu)>),
    Space,
    Stretch,
    /// Where the sidebar ends.
    Side,
}

impl Item {
    fn name(&self) -> Retained<NSString> {
        // SAFETY: names that AppKit exports.
        unsafe {
            match self {
                Self::Press(name, ..) | Self::Named(name, ..) | Self::Main(name, ..) | Self::Menu(name, ..) => NSString::from_str(name),
                Self::Space => NSToolbarSpaceItemIdentifier.into(),
                Self::Stretch => NSToolbarFlexibleSpaceItemIdentifier.into(),
                Self::Side => NSToolbarSidebarTrackingSeparatorItemIdentifier.into(),
            }
        }
    }
}

define_class!(
    // SAFETY: NSObject has no conditions for subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "EmailBar"]
    #[ivars = Vec<Item>]
    pub struct Bar;

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for Bar {}

    // SAFETY: the methods have the signatures that AppKit calls.
    unsafe impl NSToolbarDelegate for Bar {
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

    // SAFETY: the method has the signature that AppKit calls.
    unsafe impl NSMenuDelegate for Bar {
        #[unsafe(method(menuNeedsUpdate:))]
        fn fill(&self, menu: &NSMenu) {
            menu.removeAllItems();
            for item in self.ivars() {
                if let Item::Menu(name, _, fill) = item && menu.title().to_string() == *name {
                    fill(menu);
                }
            }
        }
    }

    impl Bar {
        #[unsafe(method(pressed:))]
        fn pressed(&self, item: &NSToolbarItem) {
            if let Some(Item::Press(.., then) | Item::Named(.., then) | Item::Main(.., then)) = self.ivars().get(item.tag() as usize) {
                then();
            }
        }
    }
);

impl Bar {
    /// Gives the window this toolbar. Whoever has the window keeps what comes back, because the toolbar does not.
    pub fn new(window: &NSWindow, name: &str, items: Vec<Item>) -> Retained<Self> {
        let mtm = window.mtm();
        // SAFETY: the usual way to make an object.
        let this: Retained<Self> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(items)), init] };
        let bar = NSToolbar::initWithIdentifier(NSToolbar::alloc(mtm), &NSString::from_str(name));
        bar.setDelegate(Some(ProtocolObject::from_ref(&*this)));
        bar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
        bar.setAllowsUserCustomization(false);
        window.setToolbarStyle(NSWindowToolbarStyle::Unified);
        window.setToolbar(Some(&bar));
        this
    }

    /// Other words, another symbol and other words under the pointer for a button that does something else for a while.
    pub fn change(&self, window: &NSWindow, name: &str, title: &str, hint: &str, icon: &str) {
        let Some(bar) = window.toolbar() else { return };
        for item in bar.items().to_vec().iter().filter(|item| item.itemIdentifier().to_string() == name) {
            item.setTitle(&NSString::from_str(title));
            item.setToolTip(Some(&NSString::from_str(hint)));
            item.setImage(symbol(icon, hint).as_deref());
        }
    }

    fn names(&self) -> Retained<NSArray<NSToolbarItemIdentifier>> {
        NSArray::from_retained_slice(&self.ivars().iter().map(Item::name).collect::<Vec<_>>())
    }

    fn make(&self, name: &NSToolbarItemIdentifier) -> Option<Retained<NSToolbarItem>> {
        let (mtm, called) = (self.mtm(), name.to_string());
        let (n, one) = self.ivars().iter().enumerate().find(|(_, item)| item.name().to_string() == called)?;
        let (item, hint, icon) = match one {
            Item::Press(_, hint, icon, _) | Item::Named(_, hint, icon, _) | Item::Main(_, hint, icon, _) => {
                let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), name);
                // SAFETY: `pressed:` exists above, and the item goes with this object.
                unsafe {
                    item.setTarget(Some(self));
                    item.setAction(Some(sel!(pressed:)));
                }
                (item, *hint, *icon)
            }
            Item::Menu(_, icon, _) => {
                let (item, menu) = (NSMenuToolbarItem::initWithItemIdentifier(NSMenuToolbarItem::alloc(mtm), name), NSMenu::initWithTitle(NSMenu::alloc(mtm), name));
                menu.setDelegate(Some(ProtocolObject::from_ref(self)));
                item.setMenu(&menu);
                (item.into_super(), &*called, *icon)
            }
            _ => return None,
        };
        item.setTag(n as isize);
        item.setLabel(name);
        item.setToolTip(Some(&NSString::from_str(hint)));
        item.setImage(symbol(icon, &called).as_deref());
        if matches!(one, Item::Named(..)) {
            item.setTitle(name);
        }
        item.setBordered(true);
        item.setAutovalidates(false);
        // Since macOS 26. Before that every button looks the same.
        if matches!(one, Item::Main(..)) && item.respondsToSelector(sel!(setStyle:)) {
            item.setStyle(NSToolbarItemStyle::Prominent);
        }
        Some(item)
    }
}
