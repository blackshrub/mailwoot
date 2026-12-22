//! The strip over list and reader: the name of the open place and the search field.
use std::cell::{OnceCell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSControl, NSControlTextEditingDelegate, NSEvent, NSFocusRingType, NSFont, NSFontAttributeName, NSFontWeightRegular,
    NSForegroundColorAttributeName, NSKernAttributeName, NSTextField, NSTextFieldDelegate, NSTextView, NSView,
};
use objc2_foundation::{NSAttributedString, NSDictionary, NSNotification, NSNumber, NSObjectProtocol, NSRect, NSString};

use crate::draw::{Pen, native, rect, themed};
use crate::tiles;

pub const HEIGHT: f64 = 68.0;
/// From the left edge of the search field to the right edge of the window, and how wide the field is.
const FROM_RIGHT: f64 = 400.0;
const WIDE: f64 = 380.0;

#[derive(Default)]
pub struct HeaderState {
    title: RefCell<String>,
    field: OnceCell<Retained<NSTextField>>,
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailHeader"]
    #[ivars = HeaderState]
    pub struct Header;

    impl Header {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_layer(&self) -> bool {
            true
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            tiles::show(self, self.bounds(), true, &|pen, _| {
                let wide = self.bounds().size.width;
                themed(|t| {
                    pen.fill(self.bounds(), &t.white);
                    pen.fill(rect(0.0, HEIGHT - 1.0, wide, 1.0), &t.line);
                    pen.text(&t.title, &t.text, &self.ivars().title.borrow(), 20.0, 14.0, 38.0, wide - FROM_RIGHT - 40.0);
                    let x = wide - FROM_RIGHT;
                    pen.round(rect(x, 14.0, WIDE, 40.0), 6.0, &t.field);
                    pen.icon(&t.icons.search, x + 7.0, 24.0, 20.0, &t.light);
                    if !self.typed().is_empty() {
                        pen.icon(&t.icons.close, x + 355.0, 24.0, 20.0, &t.light);
                    }
                });
            });
        }

        /// The magnifier starts typing, the x empties the field.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let x = self.convertPoint_fromView(event.locationInWindow(), None).x - (self.bounds().size.width - FROM_RIGHT);
            if (350.0..WIDE).contains(&x) && !self.typed().is_empty() {
                self.search("");
            } else if (0.0..WIDE).contains(&x) {
                self.focus();
            }
        }
    }

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for Header {}

    // SAFETY: the methods have the signatures that AppKit calls.
    unsafe impl NSControlTextEditingDelegate for Header {
        #[unsafe(method(controlTextDidChange:))]
        fn changed(&self, _note: &NSNotification) {
            crate::with_window(|w| w.search(&self.typed()));
        }

        /// Escape empties the field, or leaves it when it is empty. Return and the arrow down go to the list.
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, _field: &NSControl, _editor: &NSTextView, command: Sel) -> bool {
            let ours = [sel!(cancelOperation:), sel!(insertNewline:), sel!(moveDown:)].contains(&command);
            if command == sel!(cancelOperation:) && !self.typed().is_empty() {
                self.search("");
            } else if ours {
                crate::with_window(|w| {
                    w.window.makeFirstResponder(Some(&w.list));
                });
            }
            ours
        }
    }

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSTextFieldDelegate for Header {}
);

impl Header {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(HeaderState::default());
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), rect(frame.size.width - FROM_RIGHT + 30.0, 25.0, WIDE - 60.0, 18.0));
        // SAFETY: a constant exported by AppKit.
        let font = NSFont::systemFontOfSize_weight(14.0, unsafe { NSFontWeightRegular });
        field.setFont(Some(&font));
        field.setBezeled(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        if let Some(cell) = field.cell() {
            // One line that moves along with the cursor.
            cell.setScrollable(true);
        }
        this.addSubview(&field);
        // SAFETY: the header lives as long as the program, and so does its field.
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*this))) };
        this.ivars().field.set(field).ok();
        this.redress();
        this
    }

    /// Takes the colours of now.
    pub fn redress(&self) {
        let Some(field) = self.ivars().field.get() else { return };
        let Some(font) = field.font() else { return };
        let light = themed(|t| native(t.light_hex));
        // SAFETY: the keys hold the type of object that AppKit expects.
        let place = unsafe {
            let kern = NSNumber::new_f64(-0.47);
            let looks = NSDictionary::from_slices(
                &[NSFontAttributeName, NSForegroundColorAttributeName, NSKernAttributeName], &[font.as_ref(), light.as_ref(), kern.as_ref()],
            );
            NSAttributedString::new_with_attributes(&NSString::from_str("Search all emails"), &looks)
        };
        field.setPlaceholderAttributedString(Some(&place));
        self.setNeedsDisplay(true);
    }

    pub fn typed(&self) -> String {
        self.ivars().field.get().map(|field| field.stringValue().to_string()).unwrap_or_default()
    }

    pub fn name(&self, title: &str) {
        *self.ivars().title.borrow_mut() = title.into();
        self.setNeedsDisplay(true);
    }

    pub fn focus(&self) {
        if let (Some(field), Some(window)) = (self.ivars().field.get(), self.window()) {
            window.makeFirstResponder(Some(field));
        }
    }

    /// Changes the text without anybody typing, and does what typing it would do.
    pub fn search(&self, text: &str) {
        self.write(text);
        crate::with_window(|w| w.search(text));
    }

    pub fn write(&self, text: &str) {
        if let Some(field) = self.ivars().field.get() {
            field.setStringValue(&NSString::from_str(text));
        }
        self.setNeedsDisplay(true);
    }
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailLine"]
    pub struct Line;

    impl Line {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            if let Some(pen) = Pen::current() {
                themed(|t| pen.fill(self.bounds(), &t.line));
            }
        }
    }
);

impl Line {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        // SAFETY: the usual way to make a view.
        unsafe { msg_send![Self::alloc(mtm), initWithFrame: frame] }
    }
}
