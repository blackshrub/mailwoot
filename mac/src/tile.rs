//! The number on the icon in the Dock, drawn by us for as long as macOS does not show its own.
use std::cell::RefCell;
use std::ptr::null_mut;

use objc2::rc::{Retained, autoreleasepool};
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSFontWeightMedium, NSImage, NSImageView, NSWorkspace};
use objc2_core_graphics::{CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext, CGImageAlphaInfo, kCGColorSpaceSRGB};
use objc2_foundation::{NSSize, NSString};

use crate::draw::{Font, Pen, rect, rgb};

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
    let view = text.as_deref().and_then(picture).map(|picture| NSImageView::imageViewWithImage(&picture, mtm));
    tile.setContentView(view.as_deref().map(|view| &***view));
    tile.display();
    DRAWN.set(text);
}

/// The icon with the number on it, where macOS puts its own. The icon that AppKit holds for the app comes in every size, which takes megabytes. The one
/// of its file comes in the size that is asked for, and only what is drawn here stays.
pub fn picture(text: &str) -> Option<Retained<NSImage>> {
    let app = crate::update::bundle()?;
    let dots = 2.0 * SIDE;
    // SAFETY: without memory from us, Core Graphics takes its own.
    let to = unsafe { CGBitmapContextCreate(null_mut(), dots as usize, dots as usize, 8, 0, CGColorSpace::with_name(Some(kCGColorSpaceSRGB)).as_deref(), CGImageAlphaInfo::PremultipliedFirst.0 | 2 << 12) }?;
    autoreleasepool(|_| {
        let mut all = rect(0.0, 0.0, dots, dots);
        let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&app.to_string_lossy()));
        // SAFETY: the area lives longer than the call, and there are no hints that could have another type.
        let icon = unsafe { icon.CGImageForProposedRect_context_hints(&mut all, None, None) };
        CGContext::draw_image(Some(&to), rect(0.0, 0.0, dots, dots), icon.as_deref());
    });
    CGContext::translate_ctm(Some(&to), 0.0, dots);
    CGContext::scale_ctm(Some(&to), 2.0, -2.0);
    let pen = Pen::on(to.clone());
    // SAFETY: this static is a plain number that AppKit exports.
    let font = Font::system(26.0, unsafe { NSFontWeightMedium }, 0.0);
    let long = font.width(text);
    let wide = (long + 22.0).max(HIGH);
    let ground = rect(SIDE - 2.0 - wide, 2.0, wide, HIGH);
    pen.round(ground, HIGH / 2.0, &rgb(0xff383c));
    pen.text(&font, &rgb(0xffffff), text, ground.origin.x + (wide - long) / 2.0, ground.origin.y, HIGH, long + 1.0);
    let image = CGBitmapContextCreateImage(Some(&to))?;
    Some(NSImage::initWithCGImage_size(NSImage::alloc(), &image, NSSize::new(SIDE, SIDE)))
}
