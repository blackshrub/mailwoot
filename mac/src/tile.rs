//! The number on the icon in the Dock, drawn by us for as long as macOS does not show its own.
use std::cell::RefCell;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSCompositingOperation, NSFontWeightMedium, NSImage, NSImageView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::draw::{self, Font, rect, rgb};

thread_local! {
    static DRAWN: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// The side of the icon that the sizes here are for.
const SIDE: f64 = 128.0;
/// How high the red ground is. A single digit has a circle.
const HIGH: f64 = 42.0;

/// Puts this number on the icon, or takes ours away.
pub fn draw(mtm: MainThreadMarker, text: Option<String>) {
    if DRAWN.with_borrow(|drawn| *drawn == text) {
        return;
    }
    let tile = NSApplication::sharedApplication(mtm).dockTile();
    let view = text.as_deref().and_then(|text| picture(mtm, text)).map(|picture| NSImageView::imageViewWithImage(&picture, mtm));
    tile.setContentView(view.as_deref().map(|view| &***view));
    tile.display();
    DRAWN.set(text);
}

/// The icon with the number on it, where macOS puts its own.
pub fn picture(mtm: MainThreadMarker, text: &str) -> Option<Retained<NSImage>> {
    let icon = NSApplication::sharedApplication(mtm).applicationIconImage()?;
    // SAFETY: this static is a plain number that AppKit exports.
    let font = Font::system(26.0, unsafe { NSFontWeightMedium }, 0.0);
    let text = text.to_string();
    Some(draw::picture(SIDE, SIDE, move |pen| {
        let all = NSRect::new(NSPoint::ZERO, NSSize::new(SIDE, SIDE));
        // SAFETY: there are no hints that could have another type.
        unsafe { icon.drawInRect_fromRect_operation_fraction_respectFlipped_hints(all, NSRect::ZERO, NSCompositingOperation::SourceOver, 1.0, true, None) };
        let long = font.width(&text);
        let wide = (long + 22.0).max(HIGH);
        let ground = rect(SIDE - 2.0 - wide, 2.0, wide, HIGH);
        pen.round(ground, HIGH / 2.0, &rgb(0xff383c));
        pen.text(&font, &rgb(0xffffff), &text, ground.origin.x + (wide - long) / 2.0, ground.origin.y, HIGH, long + 1.0);
    }))
}
