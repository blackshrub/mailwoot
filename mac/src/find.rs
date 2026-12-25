//! The small field over a conversation that looks for words in it.
use std::cell::{OnceCell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions as Fit, NSApplication, NSControl, NSControlTextEditingDelegate, NSEventModifierFlags, NSFocusRingType, NSFont, NSTextField, NSTextFieldDelegate,
    NSTextView, NSView,
};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSPoint, NSRect, NSString};

use crate::button::Button;
use crate::draw::{Pen, rect, themed};
use crate::reader;

pub const WIDE: f64 = 360.0;
pub const HIGH: f64 = 44.0;
/// How far the mail goes down for it.
pub const ROOM: f64 = HIGH + 8.0;

define_class!(
    /// The line that the field stands on. The mail slides down from over it, so that the field never covers a word of the mail.
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailFinderLine"]
    pub struct Strip;

    impl Strip {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            if let Some(pen) = Pen::current() {
                themed(|t| pen.fill(dirty, &t.white));
            }
        }

        /// What lies under it gets no clicks.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &objc2_app_kit::NSEvent) {}
    }

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for Strip {}
);

impl Strip {
    pub fn new(mtm: MainThreadMarker, wide: f64) -> Retained<Self> {
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(())), initWithFrame: rect(0.0, 0.0, wide, ROOM)] };
        this.setAutoresizingMask(Fit::ViewWidthSizable);
        this
    }
}

#[derive(Default)]
pub struct State {
    field: OnceCell<Retained<NSTextField>>,
    says: RefCell<String>,
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailFinder"]
    #[ivars = State]
    pub struct Finder;

    impl Finder {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Some(pen) = Pen::current() else { return };
            themed(|t| {
                crate::glass::draw(&pen, t, WIDE, HIGH);
                pen.icon(&t.icons.search, 15.0, 13.0, 18.0, &t.grey);
                pen.text_right(&t.time, &t.grey, &self.ivars().says.borrow(), WIDE - 108.0, 4.0, HIGH - 8.0);
            });
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &objc2_app_kit::NSEvent) {
            self.focus();
        }
    }

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for Finder {}

    // SAFETY: the methods have the signatures that AppKit calls.
    unsafe impl NSControlTextEditingDelegate for Finder {
        #[unsafe(method(controlTextDidChange:))]
        fn changed(&self, _note: &NSNotification) {
            reader::of(self, |reader| reader.seek(&self.typed()));
        }

        /// Return goes to the next place, with Shift to the one before. Escape closes the field.
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, _field: &NSControl, _editor: &NSTextView, command: Sel) -> bool {
            self.done(command)
        }
    }

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSTextFieldDelegate for Finder {}
);

impl Finder {
    fn done(&self, command: Sel) -> bool {
        if command == sel!(insertNewline:) {
            let back = NSApplication::sharedApplication(self.mtm()).currentEvent().is_some_and(|event| event.modifierFlags().contains(NSEventModifierFlags::Shift));
            reader::of(self, |reader| reader.seek_next(if back { -1 } else { 1 }));
        } else if command == sel!(cancelOperation:) {
            reader::of(self, |reader| reader.stop_seeking());
        } else {
            return false;
        }
        true
    }

    pub fn new(mtm: MainThreadMarker, at: NSPoint) -> Retained<Self> {
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(State::default())), initWithFrame: rect(at.x, at.y, WIDE, HIGH)] };
        this.setWantsLayer(true);
        this.setAutoresizingMask(Fit::ViewMinXMargin);
        let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), rect(38.0, 13.0, 160.0, 18.0));
        field.setFont(Some(&NSFont::systemFontOfSize(14.0)));
        field.setPlaceholderString(Some(&NSString::from_str("Find in conversation")));
        field.setAccessibilityLabel(Some(&NSString::from_str("Find in conversation")));
        field.setBezeled(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        if let Some(cell) = field.cell() {
            cell.setScrollable(true);
        }
        this.addSubview(&field);
        // SAFETY: the field is inside this view and goes with it.
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*this))) };
        this.ivars().field.set(field).ok();
        let owner = objc2::rc::Weak::from_retained(&this);
        let with = move |then: fn(&reader::Reader)| {
            let owner = owner.clone();
            move || if let Some(this) = owner.load() { reader::of(&this, then) }
        };
        for (x, icon, hint, act) in [
            (WIDE - 86.0, (|i| &i.up) as crate::button::Pick, "Previous", with(|reader| reader.seek_next(-1))),
            (WIDE - 56.0, |i| &i.below, "Next", with(|reader| reader.seek_next(1))),
            (WIDE - 26.0, |i| &i.close, "Close", with(|reader| reader.stop_seeking())),
        ] {
            this.addSubview(&Button::icon(mtm, (x, HIGH / 2.0), icon, 18.0, hint, act));
        }
        this
    }

    pub fn typed(&self) -> String {
        self.ivars().field.get().map(|field| field.stringValue().to_string()).unwrap_or_default()
    }

    pub fn focus(&self) {
        if let (Some(field), Some(window)) = (self.ivars().field.get(), self.window()) {
            window.makeFirstResponder(Some(field));
            // SAFETY: the method takes any sender or none.
            unsafe { field.selectText(None) };
        }
    }

    /// "2 of 7".
    pub fn says(&self, (at, count): (usize, usize)) {
        *self.ivars().says.borrow_mut() = match count {
            _ if self.typed().is_empty() => String::new(),
            0 => "No match".into(),
            _ => format!("{} of {count}", at + 1),
        };
        self.setNeedsDisplay(true);
    }
}
