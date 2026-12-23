//! The glass of macOS under the few things that float over the mail. An older macOS gets a plain ground with a shadow, which the view draws itself.
use objc2::rc::Retained;
use objc2::runtime::AnyClass;
use objc2::{MainThreadOnly, Message};
use objc2_app_kit::{NSAutoresizingMaskOptions as Fit, NSGlassEffectView, NSView};

use crate::draw::{Pen, Theme, rect};

pub fn is_there() -> bool {
    AnyClass::get(c"NSGlassEffectView").is_some()
}

/// Puts this view on glass of its size. What comes back is what goes into the window, and out of it again.
pub fn under(view: &NSView) -> Retained<NSView> {
    if !is_there() {
        return view.retain();
    }
    let frame = view.frame();
    let glass = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(view.mtm()), frame);
    glass.setCornerRadius(frame.size.height.min(44.0) / 2.0);
    glass.setAutoresizingMask(view.autoresizingMask());
    view.setFrame(rect(0.0, 0.0, frame.size.width, frame.size.height));
    view.setAutoresizingMask(Fit::ViewWidthSizable | Fit::ViewHeightSizable);
    glass.setContentView(Some(view));
    glass.into_super()
}

/// The ground of such a view where there is no glass.
pub fn draw(pen: &Pen, t: &Theme, wide: f64, high: f64) {
    if !is_there() {
        plain(pen, t, wide, high);
    }
}

/// A capsule that floats a little, on a ground where glass would show nothing but white.
pub fn plain(pen: &Pen, t: &Theme, wide: f64, high: f64) {
    let (area, round) = (rect(4.0, 4.0, wide - 8.0, high - 8.0), high.min(44.0) / 2.0 - 4.0);
    pen.shadowed(1.0, 4.0, &t.shade, || pen.round(area, round, &t.white));
    if t.dark {
        // A shadow does not show on black, so there the capsule is lighter than its ground.
        pen.round(area, round, &t.pill);
    }
}
