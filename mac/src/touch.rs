//! How the interface answers the pointer: a control changes under it and while it is pressed, and everything moves instead of jumping.
use std::cell::Cell;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{AnyThread, Message, class, msg_send};
use objc2_app_kit::{NSAnimatablePropertyContainer, NSAnimationContext, NSTrackingArea, NSTrackingAreaOptions as Track, NSView, NSWorkspace};
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_foundation::{NSNumber, NSPoint, NSRect, NSString};
use objc2_quartz_core::CALayer;

use crate::draw::{Pen, Theme};

/// Which control of a view is under the pointer, and which one is held down.
#[derive(Default)]
pub struct Touch {
    over: Cell<Option<usize>>,
    down: Cell<Option<usize>>,
    /// Where the press began, also while the pointer has left it.
    held: Cell<Option<usize>>,
}

impl Touch {
    /// From now on the view hears where the pointer is. What stands in a title bar listens also when its window has no keys, because in full
    /// screen the title bar is a window of its own.
    pub fn watch(view: &NSView, in_bar: bool) {
        let how = Track::MouseEnteredAndExited | Track::MouseMoved | Track::InVisibleRect | if in_bar { Track::ActiveInActiveApp } else { Track::ActiveInKeyWindow };
        // SAFETY: a view is a valid owner, and it has the methods for the pointer.
        let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), NSRect::ZERO, how, Some(view), None) };
        view.addTrackingArea(&area);
    }

    pub fn over(&self, view: &NSView, at: Option<usize>) {
        if self.over.replace(at) != at {
            fade(view);
        }
    }

    /// The finger feels it at once, so the answer is whole in the next frame. Only letting go blends.
    pub fn down(&self, view: &NSView, at: Option<usize>) {
        self.held.set(at);
        self.shown(view, at);
    }

    /// The pointer moves while the button is held down. Beside the control the press lets go, and back on it, it holds again.
    pub fn drag(&self, view: &NSView, at: Option<usize>) {
        self.shown(view, self.held.get().filter(|held| Some(*held) == at));
    }

    fn shown(&self, view: &NSView, at: Option<usize>) {
        if self.down.replace(at) != at {
            if at.is_some() { at_once(view) } else { fade(view) }
        }
    }

    /// The button that was held down, if the pointer is still on it.
    pub fn up(&self, view: &NSView, at: Option<usize>) -> Option<usize> {
        let held = self.held.get();
        self.down(view, None);
        // Nothing told where the pointer went in the meantime.
        self.over(view, at);
        held.filter(|_| held == at)
    }

    /// A control that nobody can press answers no pointer.
    pub fn rest(&self) {
        for one in [&self.over, &self.down, &self.held] {
            one.set(None);
        }
    }

    pub fn behind(&self, n: usize) -> Behind {
        if self.down.get() == Some(n) {
            Behind::Down
        } else if self.over.get() == Some(n) {
            Behind::Over
        } else {
            Behind::Nothing
        }
    }

    /// What lies behind control `n` right now.
    pub fn draw(&self, pen: &Pen, theme: &Theme, n: usize, area: CGRect, radius: f64) {
        self.behind(n).draw(pen, theme, area, radius);
    }
}

/// What lies behind a control or a line.
#[derive(Clone, Copy, PartialEq)]
pub enum Behind {
    Nothing,
    Over,
    Down,
    Chosen,
}

impl Behind {
    pub fn draw(self, pen: &Pen, theme: &Theme, area: CGRect, radius: f64) {
        match self {
            Self::Nothing => {}
            Self::Over => pen.round(area, radius, &theme.over),
            Self::Down => pen.round(area, radius, &theme.down),
            Self::Chosen => pen.round(area, radius, &theme.idle),
        }
    }
}

/// macOS keeps a `CATransition` under this name, whatever name it is given. Under any other one it is not found again, and nothing stops it.
const BLEND: &str = "transition";

/// Draws the view again in the next frame, also while it still blends into what it was before.
pub fn at_once(view: &NSView) {
    // SAFETY: as in `fade`.
    unsafe {
        let layer: *mut AnyObject = msg_send![view, layer];
        let () = msg_send![layer, removeAnimationForKey: &*NSString::from_str(BLEND)];
    }
    view.setNeedsDisplay(true);
}

thread_local! {
    static HELD: Cell<isize> = const { Cell::new(0) };
}

/// While something moves in a view, nothing blends: two pictures of a moving line over each other are hard on the eyes. `by` counts up when a
/// motion begins and down when it ends.
pub fn hold_blends(by: isize) {
    HELD.set(HELD.get() + by);
}

/// Draws the view again and blends from the old picture into the new one.
pub fn fade(view: &NSView) {
    if HELD.get() > 0 {
        return at_once(view);
    }
    // SAFETY: the types are the ones in Apple's documentation, and a view without a layer gives null, which takes any message.
    unsafe {
        let layer: *mut AnyObject = msg_send![view, layer];
        if !layer.is_null() {
            let blend: Retained<AnyObject> = msg_send![class!(CATransition), animation];
            let () = msg_send![&blend, setDuration: 0.12_f64];
            let () = msg_send![layer, addAnimation: &*blend, forKey: &*NSString::from_str(BLEND)];
        }
    }
    view.setNeedsDisplay(true);
}

/// Whether the person asked macOS for less motion.
pub fn is_still() -> bool {
    // SAFETY: the method exists since macOS 10.12.
    unsafe { msg_send![&NSWorkspace::sharedWorkspace(), accessibilityDisplayShouldReduceMotion] }
}

/// The way from `by` points beside its place to the place itself, for the picture of a view that stands there already. So whatever happens to
/// the view meanwhile need not wait, and a second way adds to the first one instead of breaking it off.
fn way(class: &AnyClass, path: &str, by: f64) -> Retained<AnyObject> {
    // SAFETY: the types are the ones in Apple's documentation of the animations of a property.
    unsafe {
        let way: Retained<AnyObject> = msg_send![class, animationWithKeyPath: &*NSString::from_str(path)];
        let () = msg_send![&way, setFromValue: &*NSNumber::new_f64(by)];
        let () = msg_send![&way, setToValue: &*NSNumber::new_f64(0.0)];
        let () = msg_send![&way, setAdditive: true];
        way
    }
}

/// Lets a layer come from `by` beside its place to the place itself. A second time breaks off the first one.
pub fn drift(layer: &CALayer, path: &str, by: f64, seconds: f64) {
    let way = way(class!(CABasicAnimation), path, by);
    // SAFETY: as in `way`.
    unsafe {
        let () = msg_send![&way, setDuration: seconds];
        let curve: Retained<AnyObject> = msg_send![class!(CAMediaTimingFunction), functionWithName: &*NSString::from_str("easeOut")];
        let () = msg_send![&way, setTimingFunction: &*curve];
        let () = msg_send![layer, addAnimation: &*way, forKey: &*NSString::from_str(path)];
    }
}

/// Lets a view come from another place to the one where it stands.
pub fn slide(view: &NSView, from: NSPoint, seconds: f64) {
    if is_still() {
        return;
    }
    // SAFETY: the types are the ones in Apple's documentation, and a view without a layer gives null, which takes any message.
    unsafe {
        let layer: *mut AnyObject = msg_send![view, layer];
        // The layer may count from the other side, so its own places are what counts.
        let place = |at: NSPoint| -> CGPoint {
            view.setFrameOrigin(at);
            msg_send![layer, position]
        };
        let to = view.frame().origin;
        let (was, is) = (place(from), place(to));
        for (path, by) in [("position.x", was.x - is.x), ("position.y", was.y - is.y)] {
            if by.abs() > 0.5 {
                let way = way(class!(CABasicAnimation), path, by);
                let () = msg_send![&way, setDuration: seconds];
                let curve: Retained<AnyObject> = msg_send![class!(CAMediaTimingFunction), functionWithName: &*NSString::from_str("easeOut")];
                let () = msg_send![&way, setTimingFunction: &*curve];
                let () = msg_send![layer, addAnimation: &*way, forKey: None::<&NSString>];
            }
        }
    }
}

/// Lets a view that a hand has let go of `x` points beside its place spring back, with the speed that the hand had, in points a second.
pub fn spring(view: &NSView, x: f64, speed: f64, then: impl Fn() + 'static) {
    if is_still() || x.abs() < 1.0 {
        return then();
    }
    let back = way(class!(CASpringAnimation), "position.x", x);
    let then = RcBlock::new(then);
    // SAFETY: as in `slide`.
    unsafe {
        // It goes past its place by a hair, and is there after about a quarter of a second.
        let () = msg_send![&back, setStiffness: 520.0_f64];
        let () = msg_send![&back, setDamping: 38.0_f64];
        // In parts of the whole way, towards its end.
        let () = msg_send![&back, setInitialVelocity: (-speed / x).clamp(-20.0, 20.0)];
        let long: f64 = msg_send![&back, settlingDuration];
        let () = msg_send![&back, setDuration: long.min(0.6)];
        let layer: *mut AnyObject = msg_send![view, layer];
        let () = msg_send![class!(CATransaction), begin];
        let () = msg_send![class!(CATransaction), setCompletionBlock: &*then];
        let () = msg_send![layer, addAnimation: &*back, forKey: None::<&NSString>];
        let () = msg_send![class!(CATransaction), commit];
    }
}

/// Ends every motion of a view that shows something else from now on.
pub fn stop(view: &NSView) {
    // SAFETY: as in `slide`.
    unsafe {
        let layer: *mut AnyObject = msg_send![view, layer];
        let () = msg_send![layer, removeAllAnimations];
    }
}

/// Lets a view appear.
pub fn come(view: &NSView) {
    view.setAlphaValue(0.0);
    let view = view.retain();
    glide(0.15, move || view.animator().setAlphaValue(1.0), || {});
}

/// Lets a view disappear and takes it away. That is shorter than coming.
pub fn leave(view: Retained<NSView>) {
    stop(&view);
    let last = view.clone();
    glide(0.12, move || view.animator().setAlphaValue(0.0), move || last.removeFromSuperview());
}

/// Carries out `change`, which moves views through their `animator`, and then calls `then`. Who wants less motion gets the result at once.
pub fn glide(seconds: f64, change: impl Fn() + 'static, then: impl Fn() + 'static) {
    let still = is_still();
    let change = RcBlock::new(move |context: std::ptr::NonNull<NSAnimationContext>| {
        // SAFETY: AppKit hands over the running context, and the types are the ones in Apple's documentation.
        unsafe {
            let context = context.as_ref();
            context.setDuration(if still { 0.0 } else { seconds });
            let curve: Retained<AnyObject> = msg_send![class!(CAMediaTimingFunction), functionWithName: &*NSString::from_str("easeOut")];
            let () = msg_send![context, setTimingFunction: &*curve];
        }
        change();
    });
    let then = RcBlock::new(then);
    NSAnimationContext::runAnimationGroup_completionHandler(&change, Some(&then));
}
