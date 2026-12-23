//! A short word at the bottom of the window about what was just done, with a way to take it back.
use std::cell::{Cell, RefCell};
use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSView};
use objc2_foundation::{NSRect, NSString};

use crate::button::{Button, Style};
use crate::draw::{Pen, rect, themed};
use crate::touch::{come, leave};

const HIGH: f64 = 44.0;
const LINE: f64 = 18.0;

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailToast"]
    /// The words, and the room for them.
    #[ivars = (String, f64)]
    pub struct Toast;

    impl Toast {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Some(pen) = Pen::current() else { return };
            let area = self.bounds();
            themed(|t| {
                let (words, room) = self.ivars();
                crate::glass::draw(&pen, t, area.size.width, area.size.height);
                if area.size.height > HIGH {
                    pen.paragraph(&t.side, &t.text, words, 20.0, (area.size.height - 2.0 * LINE) / 2.0, LINE, *room, 2);
                } else {
                    pen.text(&t.side, &t.text, words, 20.0, 0.0, HIGH, *room);
                }
            });
        }
    }
);

pub type Back = (&'static str, Box<dyn Fn()>);

thread_local! {
    static NOW: RefCell<Option<Retained<NSView>>> = const { RefCell::new(None) };
    /// What the button in it does.
    static BACK: RefCell<Option<Back>> = const { RefCell::new(None) };
    static TURN: Cell<u32> = const { Cell::new(0) };
}

/// Shows it for so many seconds. A new one takes the place of the one before, as Edison does.
pub fn show(text: &str, back: Option<Back>, seconds: f64) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    hide();
    let turn = TURN.get();
    crate::with_window(|w| {
        let Some(root) = crate::ground(&w.list) else { return };
        let words = themed(|t| t.side.width(text));
        let button = back.as_ref().map_or(0.0, |(name, _)| themed(|t| t.side.width(name)) + 26.0);
        let wide = (words + button + 52.0).min(root.bounds().size.width - 24.0);
        // What does not fit beside the button goes on in a second line.
        let room = wide - button - 36.0;
        let high = if words > room { HIGH + LINE } else { HIGH };
        let frame = rect(12.0, root.bounds().size.height - high - 10.0, wide, high);
        // SAFETY: the usual way to make a view.
        let toast: Retained<Toast> = unsafe { msg_send![super(Toast::alloc(mtm).set_ivars((text.into(), room))), initWithFrame: frame] };
        toast.setWantsLayer(true);
        toast.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
        if let Some((name, act)) = back {
            BACK.set(Some((name, act)));
            toast.addSubview(&Button::new(mtm, rect(wide - button - 10.0, (high - 28.0) / 2.0, button, 28.0), None, name, "", Style::Toast, false, press));
        }
        // VoiceOver says it, because it is gone before anybody could look for it.
        speak(&root, text);
        let toast = crate::glass::under(&toast);
        root.addSubview(&toast);
        come(&toast);
        NOW.set(Some(toast));
    });
    let _ = DispatchQueue::main().after(DispatchTime::try_from(Duration::from_secs_f64(seconds)).unwrap_or(DispatchTime::NOW), move || if TURN.get() == turn { hide() });
}

pub fn speak(from: &NSView, text: &str) {
    use objc2::runtime::AnyObject;
    use objc2_foundation::{NSDictionary, NSNumber};
    let words = NSString::from_str(text);
    let level = NSNumber::new_isize(50);
    let about = NSDictionary::<NSString, AnyObject>::from_slices(&[&*NSString::from_str("AXAnnouncementKey"), &*NSString::from_str("AXPriorityKey")], &[&*words as &AnyObject, &*level as &AnyObject]);
    unsafe extern "C" {
        fn NSAccessibilityPostNotificationWithUserInfo(element: *const AnyObject, name: *const NSString, about: *const AnyObject);
    }
    let about: *const AnyObject = Retained::as_ptr(&about).cast();
    // SAFETY: AppKit has this function since 10.7, and the types are the ones in its documentation.
    unsafe { NSAccessibilityPostNotificationWithUserInfo((from as *const NSView).cast(), Retained::as_ptr(&NSString::from_str("AXAnnouncementRequested")), about) };
}

fn press() {
    if let Some((_, act)) = BACK.take() {
        hide();
        act();
    }
}

/// Takes back what it tells about, as its button does. False when there is nothing to take back.
pub fn undo() -> bool {
    let can = BACK.with_borrow(|back| back.as_ref().is_some_and(|(name, _)| *name == "Undo"));
    if can {
        press();
    }
    can
}

pub fn hide() {
    TURN.set(TURN.get() + 1);
    BACK.set(None);
    if let Some(toast) = NOW.take() {
        leave(toast);
    }
}
