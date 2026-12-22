//! What stands in the place of the open mail while several conversations are picked: how many there are, and what can be done with them.
use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions as Fit, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::button::{Button, Style};
use crate::deed::{self, Deed};
use crate::draw::{Pen, rect, themed};

const DEEDS: [Deed; 9] = [Deed::Archive, Deed::Trash, Deed::Spam, Deed::Read, Deed::Flag, Deed::Pin, Deed::Snooze, Deed::Move, Deed::Labels];
const WIDE: f64 = 190.0;
const HIGH: f64 = 40.0;
const GAP: f64 = 12.0;

#[derive(Default)]
pub struct State {
    count: Cell<usize>,
    buttons: RefCell<Vec<Retained<Button>>>,
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailStack"]
    #[ivars = State]
    pub struct Stack;

    impl Stack {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(setFrameSize:))]
        fn set_size(&self, size: NSSize) {
            // SAFETY: the method of the class above takes the same size.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            self.place();
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Some(pen) = Pen::current() else { return };
            let (wide, top) = (self.bounds().size.width, self.top());
            themed(|t| {
                pen.fill(self.bounds(), &t.white);
                let x = wide / 2.0;
                // A small pile of letters.
                for (n, color) in [&t.line, &t.pill].into_iter().enumerate() {
                    let n = n as f64;
                    pen.round(rect(x - 34.0 + n * 6.0, top + n * 8.0, 56.0, 40.0), 6.0, color);
                }
                pen.round(rect(x - 22.0, top + 16.0, 56.0, 40.0), 6.0, &t.accent);
                pen.icon(&t.icons.email, x - 6.0, top + 24.0, 24.0, &t.on_accent);
                let count = self.ivars().count.get();
                let words = format!("{count} {} selected", if count == 1 { "message" } else { "messages" });
                let used = t.subject.width(&words);
                pen.text(&t.subject, &t.text, &words, x - used / 2.0, top + 74.0, 24.0, wide);
            });
        }

        /// Clicks that hit no button do nothing, and do not reach the mail behind.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &objc2_app_kit::NSEvent) {}
    }
);

impl Stack {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(State::default())), initWithFrame: frame] };
        this.setWantsLayer(true);
        this.setAutoresizingMask(Fit::ViewWidthSizable | Fit::ViewHeightSizable);
        let area = rect(0.0, 0.0, WIDE, HIGH);
        let mut buttons: Vec<_> = DEEDS.iter().map(|deed| Button::new(mtm, area, Some((deed.icon(0), 20.0)), deed.name(0, 0), "", Style::Framed, false, move || deed::run(*deed, &deed::chosen()))).collect();
        buttons.push(Button::new(mtm, area, None, "Clear Selection", "", Style::Main, false, || crate::with_window(|w| _ = w.list.clear())));
        buttons.iter().for_each(|button| this.addSubview(button));
        this.ivars().buttons.replace(buttons);
        this.place();
        this
    }

    /// So many are picked now, and any or all of them have these flags.
    pub fn show(&self, count: usize, mails: &[u32]) {
        self.ivars().count.set(count);
        let (mut any, mut all, mut account) = (0, 0, None);
        crate::with_mails(|own| (any, all, account) = own.flags(mails));
        for (deed, button) in DEEDS.iter().zip(self.ivars().buttons.borrow().iter()) {
            button.says(deed.name(any, all).trim_end_matches("\u{2026}"));
            button.is_off(!deed.fits(mails, any, all, account));
        }
        self.setNeedsDisplay(true);
    }

    fn top(&self) -> f64 {
        ((self.bounds().size.height - 380.0) / 2.0).max(20.0)
    }

    fn place(&self) {
        let buttons = self.ivars().buttons.borrow();
        let (Some(last), wide) = (buttons.len().checked_sub(1), self.bounds().size.width) else { return };
        let across = (((wide - 40.0 + GAP) / (WIDE + GAP)) as usize).clamp(1, 3);
        let left = (wide - across as f64 * (WIDE + GAP) + GAP) / 2.0;
        for (n, button) in buttons.iter().enumerate() {
            let (row, column) = (n / across, n % across);
            let x = if n == last { (wide - WIDE) / 2.0 } else { left + column as f64 * (WIDE + GAP) };
            let row = if n == last { last.div_ceil(across) } else { row };
            button.setFrameOrigin(NSPoint::new(x, self.top() + 122.0 + row as f64 * (HIGH + GAP)));
        }
        self.setNeedsDisplay(true);
    }
}
