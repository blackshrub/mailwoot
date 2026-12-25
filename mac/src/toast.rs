//! A short word about what was just done, with a way to take it back. It floats over the lower edge of the window that the person is working in, in the
//! opposite colours of that window, because on its own white ground nobody saw it (24 December 2026).
use std::cell::{Cell, RefCell};
use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSBackingStoreType, NSColor, NSControlSize, NSEvent,
    NSPanel, NSProgressIndicator, NSProgressIndicatorStyle, NSView, NSWindowOrderingMode, NSWindowStyleMask,
};
use objc2_foundation::{NSIntersectsRect, NSPointInRect, NSRect, NSString};

use crate::button::{Button, Style};
use crate::draw::{Pen, rect, themed};
use crate::touch::glide;

const HIGH: f64 = 48.0;
const LINE: f64 = 20.0;
const SIGN: f64 = 20.0;
/// Where the words begin.
const LEFT: f64 = 48.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Sign {
    Done,
    Care,
    Wait,
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailToast"]
    /// The words, the room for them, and what stands before them.
    #[ivars = (String, f64, Sign)]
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
                let (words, room, sign) = self.ivars();
                // The colour of text may let a little through, so there is a whole ground under it.
                pen.round(area, HIGH / 2.0, &t.white);
                pen.round(area, HIGH / 2.0, &t.text);
                let icon = match sign {
                    Sign::Done => Some(&t.icons.ring_full),
                    Sign::Care => Some(&t.icons.warning),
                    Sign::Wait => None,
                };
                if let Some(icon) = icon {
                    pen.icon(icon, 18.0, (area.size.height - SIGN) / 2.0, SIGN, &t.white);
                }
                if area.size.height > HIGH {
                    pen.paragraph(&t.said, &t.white, words, LEFT, (area.size.height - 2.0 * LINE) / 2.0, LINE, *room, 2);
                } else {
                    pen.text(&t.said, &t.white, words, LEFT, 0.0, HIGH, *room);
                }
            });
        }
    }
);

pub type Back = (&'static str, Box<dyn Fn()>);

thread_local! {
    static NOW: RefCell<Option<Retained<NSPanel>>> = const { RefCell::new(None) };
    /// What the button in it does.
    static BACK: RefCell<Option<Back>> = const { RefCell::new(None) };
    static TURN: Cell<u32> = const { Cell::new(0) };
    /// Something else was done after what it tells about.
    static PASSED: Cell<bool> = const { Cell::new(false) };
}

/// Tells what was done. It stays for at least so many seconds, and longer while the pointer is on it or the person is in another app.
pub fn show(text: &str, back: Option<Back>, seconds: f64) {
    let least = if back.is_some() { 8.0 } else { 4.0 };
    put(Sign::Done, text, back, seconds.max(least), 20);
}

/// The same for what can be taken back only for so many seconds.
pub fn until(text: &str, back: Back, seconds: f64) {
    put(Sign::Done, text, Some(back), seconds, 0);
}

/// Something did not go as the person expects.
pub fn warn(text: &str) {
    put(Sign::Care, text, None, 7.0, 20);
}

/// Something takes a while. Whoever says so hides it, or says how it ended.
pub fn wait(text: &str, seconds: f64) {
    put(Sign::Wait, text, None, seconds, 0);
}

/// So far over the foot of the window it stands when nothing is in the way.
const FOOT: f64 = 28.0;

/// How far up it has to stand to cover no button of the open mail. With buttons everywhere it stays at the foot.
fn clear(place: impl Fn(f64) -> NSRect, foot: f64) -> f64 {
    let mut buttons = Vec::new();
    crate::reader::with_front(|reader| buttons = reader.paper.buttons());
    let mut up = foot;
    for _ in 0..4 {
        let area = place(up);
        let Some(top) = buttons.iter().filter(|button| NSIntersectsRect(**button, area)).map(|button| button.origin.y + button.size.height).reduce(f64::max) else { return up };
        up += top - area.origin.y + 10.0;
    }
    foot
}

/// A new one takes the place of the one before, as Edison does.
fn put(sign: Sign, text: &str, back: Option<Back>, seconds: f64, holds: u32) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let fresh = NOW.with_borrow(Option::is_none);
    hide();
    let turn = TURN.get();
    crate::with_front_window(|window| {
        let around = window.frame();
        let words = themed(|t| t.said.width(text)).ceil();
        let button = back.as_ref().map(|(name, _)| Button::new(mtm, rect(0.0, 0.0, 10.0, 32.0), None, name, "", Style::Full, false, press));
        let beside = button.as_ref().map_or(20.0, |button| button.room() + 24.0);
        let wide = (LEFT + words + beside).min(around.size.width - 32.0);
        // What does not fit beside the button goes on in a second line.
        let room = wide - LEFT - beside;
        let high = if words > room { HIGH + LINE } else { HIGH };
        let place = |up: f64| rect(around.origin.x + ((around.size.width - wide) / 2.0).round(), around.origin.y + up, wide, high);
        let foot = clear(place, FOOT);
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm), place(if fresh { foot - 20.0 } else { foot }), NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel, NSBackingStoreType::Buffered, false,
        );
        // SAFETY: this program keeps it for as long as it needs it, so AppKit may not release it.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(true);
        panel.setHidesOnDeactivate(false);
        // SAFETY: the usual way to make a view.
        let toast: Retained<Toast> = unsafe { msg_send![super(Toast::alloc(mtm).set_ivars((text.into(), room, sign))), initWithFrame: rect(0.0, 0.0, wide, high)] };
        toast.setWantsLayer(true);
        if let Some(button) = button {
            button.setFrame(rect(wide - button.room() - 8.0, (high - 32.0) / 2.0, button.room(), 32.0));
            toast.addSubview(&button);
        }
        if sign == Sign::Wait {
            let wheel = NSProgressIndicator::new(mtm);
            wheel.setStyle(NSProgressIndicatorStyle::Spinning);
            wheel.setControlSize(NSControlSize::Small);
            wheel.setFrame(rect(20.0, (high - 16.0) / 2.0, 16.0, 16.0));
            // SAFETY: constants that AppKit has had since macOS 10.14.
            let opposite = unsafe { if themed(|t| t.dark) { NSAppearanceNameAqua } else { NSAppearanceNameDarkAqua } };
            wheel.setAppearance(NSAppearance::appearanceNamed(opposite).as_deref());
            // SAFETY: the method takes any sender.
            unsafe { wheel.startAnimation(None) };
            toast.addSubview(&wheel);
        }
        BACK.set(back);
        PASSED.set(false);
        panel.setContentView(Some(&toast));
        // VoiceOver says it, because it is gone before anybody could look for it.
        speak(&toast, text);
        panel.setAlphaValue(0.0);
        // SAFETY: the panel is in no other window.
        unsafe { window.addChildWindow_ordered(&panel, NSWindowOrderingMode::Above) };
        let (moved, end) = (panel.clone(), place(foot));
        glide(0.2, move || {
            moved.animator().setAlphaValue(1.0);
            moved.animator().setFrame_display(end, true);
        }, || {});
        NOW.set(Some(panel));
    });
    stay(turn, seconds, holds);
}

/// Hides it after so many seconds, unless it is held: then it looks again a little later, so many times.
fn stay(turn: u32, seconds: f64, holds: u32) {
    let _ = DispatchQueue::main().after(DispatchTime::try_from(Duration::from_secs_f64(seconds)).unwrap_or(DispatchTime::NOW), move || {
        if TURN.get() != turn {
        } else if holds > 0 && is_held() {
            stay(turn, 3.0, holds - 1);
        } else {
            hide();
        }
    });
}

/// The person is about to press it, or cannot have seen it yet.
fn is_held() -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    !NSApplication::sharedApplication(mtm).isActive() || window().is_some_and(|panel| NSPointInRect(NSEvent::mouseLocation(), panel.frame()))
}

/// Goes up with each one that comes or goes, so whoever remembers it knows whether theirs is still there.
pub fn turn() -> u32 {
    TURN.get()
}

/// The one that is there now.
pub fn window() -> Option<Retained<NSPanel>> {
    NOW.with_borrow(Clone::clone)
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

pub fn press() {
    if let Some((_, act)) = BACK.take() {
        hide();
        act();
    }
}

/// Something was done that no toast tells about. The button here still takes back its own, and the key for Undo the newer one.
pub fn pass() {
    PASSED.set(true);
}

/// Takes back what it tells about, as its button does. False when there is nothing to take back.
pub fn undo() -> bool {
    let can = BACK.with_borrow(|back| back.as_ref().is_some_and(|(name, _)| *name == "Undo")) && !PASSED.get();
    if can {
        press();
    }
    can
}

pub fn hide() {
    TURN.set(TURN.get() + 1);
    BACK.set(None);
    let Some(panel) = NOW.take() else { return };
    if let Some(window) = panel.parentWindow() {
        window.removeChildWindow(&panel);
    }
    let last = panel.clone();
    glide(0.12, move || panel.animator().setAlphaValue(0.0), move || last.orderOut(None));
}
