//! The strip over list and reader: the name of the open place and the search field.
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSColor, NSFocusRingType, NSFont, NSFontAttributeName, NSFontWeightRegular,
    NSForegroundColorAttributeName, NSKernAttributeName, NSTextField, NSView,
};
use objc2_foundation::{NSAttributedString, NSDictionary, NSNumber, NSRect, NSString};

use crate::draw::{Pen, rect, themed};

pub const HEIGHT: f64 = 68.0;
/// From the left edge of the search field to the right edge of the window, and how wide the field is.
const FROM_RIGHT: f64 = 400.0;
const WIDE: f64 = 380.0;

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailHeader"]
    pub struct Header;

    impl Header {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Some(pen) = Pen::current() else { return };
            let wide = self.bounds().size.width;
            themed(|t| {
                pen.fill(self.bounds(), &t.white);
                pen.fill(rect(0.0, HEIGHT - 1.0, wide, 1.0), &t.line);
                pen.text(&t.title, &t.text, "All Inboxes", 20.0, 14.0, 38.0, wide - FROM_RIGHT - 40.0);
                let x = wide - FROM_RIGHT;
                pen.round(rect(x, 14.0, WIDE, 40.0), 6.0, &t.field);
                pen.icon(&t.icons.search, x + 7.0, 24.0, 20.0, &t.light);
            });
        }
    }
);

impl Header {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![Self::alloc(mtm), initWithFrame: frame] };
        let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), rect(frame.size.width - FROM_RIGHT + 30.0, 25.0, WIDE - 44.0, 18.0));
        // SAFETY: a constant exported by AppKit.
        let font = NSFont::systemFontOfSize_weight(14.0, unsafe { NSFontWeightRegular });
        let light = NSColor::colorWithSRGBRed_green_blue_alpha(182.0 / 255.0, 189.0 / 255.0, 194.0 / 255.0, 1.0);
        // SAFETY: both keys hold the type of object that AppKit expects.
        let place = unsafe {
            let kern = NSNumber::new_f64(-0.47);
            let looks = NSDictionary::from_slices(
                &[NSFontAttributeName, NSForegroundColorAttributeName, NSKernAttributeName], &[font.as_ref(), light.as_ref(), kern.as_ref()],
            );
            NSAttributedString::new_with_attributes(&NSString::from_str("Search all emails"), &looks)
        };
        field.setFont(Some(&font));
        field.setPlaceholderAttributedString(Some(&place));
        field.setBezeled(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin);
        this.addSubview(&field);
        this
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
