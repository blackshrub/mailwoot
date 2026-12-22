//! How the interface answers the pointer: a control changes under it and while it is pressed, and everything moves instead of jumping.
use std::cell::Cell;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, class, msg_send};
use objc2_app_kit::{NSAnimationContext, NSTrackingArea, NSTrackingAreaOptions as Track, NSView, NSWorkspace};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSRect, NSString};

use crate::draw::{Pen, Theme};

/// Which control of a view is under the pointer, and which one is held down.
#[derive(Default)]
pub struct Touch {
    over: Cell<Option<usize>>,
    down: Cell<Option<usize>>,
}

impl Touch {
    /// From now on the view hears where the pointer is.
    pub fn watch(view: &NSView) {
        let how = Track::MouseEnteredAndExited | Track::MouseMoved | Track::ActiveInKeyWindow | Track::InVisibleRect;
        // SAFETY: a view is a valid owner, and it has the methods for the pointer.
        let area = unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), NSRect::ZERO, how, Some(view), None) };
        view.addTrackingArea(&area);
    }

    pub fn over(&self, view: &NSView, at: Option<usize>) {
        if self.over.replace(at) != at {
            fade(view);
        }
    }

    pub fn down(&self, view: &NSView, at: Option<usize>) {
        if self.down.replace(at) != at {
            fade(view);
        }
    }

    /// The button that was held down, if the pointer is still on it.
    pub fn up(&self, view: &NSView, at: Option<usize>) -> Option<usize> {
        let held = self.down.get();
        self.down(view, None);
        held.filter(|_| held == at)
    }

    /// What lies behind control `n` right now.
    pub fn draw(&self, pen: &Pen, theme: &Theme, n: usize, area: CGRect, radius: f64) {
        if self.down.get() == Some(n) {
            pen.round(area, radius, &theme.down);
        } else if self.over.get() == Some(n) {
            pen.round(area, radius, &theme.over);
        }
    }
}

/// Draws the view again and blends from the old picture into the new one.
pub fn fade(view: &NSView) {
    // SAFETY: the types are the ones in Apple's documentation, and a view without a layer gives null, which takes any message.
    unsafe {
        let layer: *mut AnyObject = msg_send![view, layer];
        if !layer.is_null() {
            let blend: Retained<AnyObject> = msg_send![class!(CATransition), animation];
            let () = msg_send![&blend, setDuration: 0.12_f64];
            let () = msg_send![layer, addAnimation: &*blend, forKey: &*NSString::from_str("blend")];
        }
    }
    view.setNeedsDisplay(true);
}

/// Carries out `change`, which moves views through their `animator`, and then calls `then`. Who wants less motion gets the result at once.
pub fn glide(seconds: f64, change: impl Fn() + 'static, then: impl Fn() + 'static) {
    // SAFETY: the method exists since macOS 10.12.
    let still: bool = unsafe { msg_send![&NSWorkspace::sharedWorkspace(), accessibilityDisplayShouldReduceMotion] };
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
