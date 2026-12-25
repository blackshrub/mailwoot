//! Asks for a time: when a mail leaves, or when a conversation comes back. Edison's panel with its three choices and a date of one's own.
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use engine::when;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{NSAccessibility, NSBackingStoreType, NSDatePicker, NSDatePickerElementFlags, NSDatePickerStyle, NSEvent, NSView, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSArray, NSDate, NSRect, NSString};

use crate::button::{Button, Style};
use crate::draw::{Pen, rect, themed};
use crate::marks::{self, About, Is};
use crate::touch::Touch;

const WIDE: f64 = 480.0;
const HIGH: f64 = 372.0;
const FIRST: f64 = 72.0;
const STEP: f64 = 50.0;

pub struct State {
    title: String,
    /// Words, time in words, and the time.
    choices: Vec<(String, String, u32)>,
    chosen: Cell<usize>,
    touch: Touch,
    date: OnceCell<Retained<NSDatePicker>>,
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailMoment"]
    #[ivars = State]
    struct Moment;

    impl Moment {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let (Some(pen), state) = (Pen::current(), self.ivars()) else { return };
            themed(|t| {
                pen.fill(self.bounds(), &t.white);
                let used = pen.text(&t.answer, &t.text, &state.title, 24.0, 18.0, 24.0, 200.0);
                pen.text(&t.side, &t.grey, &format!("All times are in {}", when::zone(when::now())), 24.0 + used + 12.0, 18.0, 24.0, 230.0);
                pen.fill(rect(0.0, FIRST - 12.0, WIDE, 1.0), &t.line);
                let own = [("Pick date & time".to_string(), String::new(), 0)];
                for (n, (name, time, _)) in state.choices.iter().chain(&own).enumerate() {
                    let y = FIRST + STEP * n as f64;
                    state.touch.draw(&pen, t, n, rect(12.0, y + 3.0, WIDE - 24.0, STEP - 6.0), 8.0);
                    let used = pen.text(&t.side, &t.text, name, 24.0, y, STEP, 220.0);
                    pen.text(&t.side, &t.grey, time, 24.0 + used + 10.0, y, STEP, 180.0);
                    let ring = rect(WIDE - 48.0, y + 13.0, 24.0, 24.0);
                    if state.chosen.get() == n {
                        pen.disc(ring, &t.accent);
                        pen.icon(&t.icons.check, ring.origin.x + 4.0, ring.origin.y + 4.0, 16.0, &t.on_accent);
                    } else {
                        pen.border(ring, 12.0, &t.grey);
                    }
                }
            });
        }

        #[unsafe(method(mouseMoved:))]
        fn moved(&self, event: &NSEvent) {
            self.ivars().touch.over(self, self.at(event));
        }

        #[unsafe(method(mouseExited:))]
        fn exited(&self, _event: &NSEvent) {
            self.ivars().touch.over(self, None);
        }

        #[unsafe(method(mouseDown:))]
        fn down(&self, event: &NSEvent) {
            self.ivars().touch.down(self, self.at(event));
        }

        #[unsafe(method(mouseDragged:))]
        fn dragged(&self, event: &NSEvent) {
            self.ivars().touch.drag(self, self.at(event));
        }

        #[unsafe(method(mouseUp:))]
        fn up(&self, event: &NSEvent) {
            if let Some(n) = self.ivars().touch.up(self, self.at(event)) {
                self.choose(n);
            }
        }

        #[unsafe(method(keyDown:))]
        fn key(&self, event: &NSEvent) {
            let (now, last) = (self.ivars().chosen.get(), self.ivars().choices.len());
            match event.keyCode() {
                125 => self.choose((now + 1).min(last)),
                126 => self.choose(now.saturating_sub(1)),
                // SAFETY: hands a key we do not use to the class above.
                _ => unsafe { msg_send![super(self), keyDown: event] },
            }
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityRole))]
        fn role(&self) -> Retained<NSString> {
            NSString::from_str("AXRadioGroup")
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn label(&self) -> Option<Retained<NSString>> {
            let state = self.ivars();
            let now = state.choices.get(state.chosen.get()).map_or("Pick date & time".into(), |(name, time, _)| format!("{name} {time}"));
            Some(NSString::from_str(&format!("{}: {now}", state.title)))
        }

        #[unsafe(method_id(accessibilityChildren))]
        fn children(&self) -> Option<Retained<NSArray>> {
            let (state, this) = (self.ivars(), self.retain());
            let names = state.choices.iter().map(|(name, time, _)| format!("{name}, {time}")).chain(["Pick date & time".into()]);
            Some(marks::all(self, names.enumerate().map(|(n, words)| {
                let this = this.clone();
                About { words, area: rect(12.0, FIRST + STEP * n as f64, WIDE - 24.0, STEP), is: Is::Pick(state.chosen.get() == n, Rc::new(move || this.choose(n))) }
            }).collect()))
        }
    }
);

impl Moment {
    fn at(&self, event: &NSEvent) -> Option<usize> {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        let n = ((at.y - FIRST) / STEP).floor();
        (n >= 0.0 && n <= self.ivars().choices.len() as f64 && (12.0..WIDE - 12.0).contains(&at.x)).then_some(n as usize)
    }

    fn choose(&self, n: usize) {
        let state = self.ivars();
        state.chosen.set(n);
        if let Some(date) = state.date.get() {
            date.setHidden(n < state.choices.len());
        }
        crate::touch::fade(self);
    }

    fn when(&self) -> u32 {
        let state = self.ivars();
        state.choices.get(state.chosen.get()).map_or_else(|| state.date.get().map_or(0, |date| date.dateValue().timeIntervalSince1970() as u32), |choice| choice.2)
    }
}

/// Hangs the panel on a window. `then` gets the time in seconds since 1970, and always one that is still to come.
pub fn ask(over: &NSWindow, title: &str, button: &str, choices: Vec<(String, String, u32)>, then: impl Fn(u32) + 'static) {
    let mtm = over.mtm();
    let now = when::now();
    let state = State { title: title.into(), choices, chosen: Cell::new(0), touch: Touch::default(), date: OnceCell::new() };
    // SAFETY: the usual way to make a view.
    let view: Retained<Moment> = unsafe { msg_send![super(Moment::alloc(mtm).set_ivars(state)), initWithFrame: rect(0.0, 0.0, WIDE, HIGH)] };
    Touch::watch(&view, false);
    let own = FIRST + STEP * view.ivars().choices.len() as f64;
    let date = NSDatePicker::initWithFrame(NSDatePicker::alloc(mtm), rect(180.0, own + 11.0, 220.0, 28.0));
    date.setDatePickerStyle(NSDatePickerStyle::TextFieldAndStepper);
    date.setDatePickerElements(NSDatePickerElementFlags::YearMonthDay | NSDatePickerElementFlags::HourMinute);
    let from = |seconds: u32| NSDate::dateWithTimeIntervalSince1970(f64::from(seconds));
    date.setMinDate(Some(&from(now + 60)));
    date.setDateValue(&from(now - now % 3600 + 7200));
    date.setHidden(true);
    date.setAccessibilityLabel(Some(&NSString::from_str("Date and time")));
    view.addSubview(&date);
    view.ivars().date.set(date).ok();
    // SAFETY: the usual way to make a window. It is let go of when the sheet ends, so AppKit may not release it as well.
    let sheet = unsafe {
        let sheet = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), rect(0.0, 0.0, WIDE, HIGH), NSWindowStyleMask::Titled, NSBackingStoreType::Buffered, false);
        sheet.setReleasedWhenClosed(false);
        sheet
    };
    sheet.setContentView(Some(&view));
    let close = {
        let (over, sheet) = (over.retain(), sheet.clone());
        Rc::new(move || over.endSheet(&sheet))
    };
    let then = Rc::new(RefCell::new(Some(then)));
    let (shut, asked) = (close.clone(), view.clone());
    let done = Button::new(mtm, rect(WIDE / 2.0 - 60.0, HIGH - 62.0, WIDE / 2.0 + 36.0, 40.0), None, button, "", Style::Full, false, move || {
        let when = asked.when();
        // The panel can stand open until the time is over.
        if when > when::now() && let Some(then) = then.take() {
            shut();
            then(when);
        }
    });
    let shut = close.clone();
    let cancel = Button::new(mtm, rect(24.0, HIGH - 62.0, WIDE / 2.0 - 100.0, 40.0), None, "Cancel", "", Style::Framed, false, move || shut());
    view.addSubview(&cancel);
    view.addSubview(&done);
    over.beginSheet_completionHandler(&sheet, None);
    sheet.makeFirstResponder(Some(&view));
}
