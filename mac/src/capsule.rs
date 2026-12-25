//! Recipients in a new message are capsules, as in the other fields of this system. AppKit still draws them as blue boxes, which look like chosen text.
//! It has no setting for that, so the one method that draws the box is changed. Where a version of macOS has no such method, its own box stays.
use std::cell::RefCell;
use std::sync::{Once, OnceLock};

use objc2::ffi::class_replaceMethod;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{msg_send, sel};
use objc2_app_kit::{NSBezierPath, NSColor, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

/// The line of a capsule is this much higher than its words, above and below. While somebody writes in the field, macOS draws each line into a picture that ends
/// with the words, so a capsule ends there too and has its air above them, where the capital letters leave less of it.
const MORE: f64 = 2.0;
const ABOVE: f64 = MORE - 1.0;
/// What is typed next, and the next capsule, stand this far from this one. AppKit keeps the width that it worked out for the name, so the capsule gives the room, and
/// the name moves with it, to have the same air at both ends.
const GAP: f64 = 6.0;
const LEFT: f64 = 4.0;

thread_local! {
    /// For the album: how AppKit asked, once for each way.
    static SEEN: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
}

/// Called by AppKit for each recipient.
extern "C-unwind" fn draw(this: &AnyObject, _: Sel, area: NSRect, _over: *mut NSView) {
    // SAFETY: both methods were asked for before this one took the place of another, and both give a colour.
    let (ground, words): (Option<Retained<NSColor>>, Option<Retained<NSColor>>) = unsafe { (msg_send![this, tokenBackgroundColor], msg_send![this, tokenForegroundColor]) };
    let area = NSRect::new(NSPoint::new(area.origin.x, area.origin.y - ABOVE), NSSize::new(area.size.width - GAP, area.size.height + ABOVE));
    let round = area.size.height / 2.0;
    // SAFETY: both methods were asked for as well, take nothing and give a yes or a no.
    let (lit, picked): (bool, bool) = unsafe { (msg_send![this, isHighlighted], msg_send![this, isSelected]) };
    if crate::option("--album").is_some() {
        SEEN.with_borrow_mut(|seen| {
            let now = format!("{} {area:?} ground {ground:?} words {words:?} lit {lit} picked {picked}", this.class().name().to_string_lossy());
            if !seen.contains(&now) {
                seen.push(now);
            }
        });
    }
    let dark = crate::draw::themed(|t| t.dark);
    NSColor::controlAccentColor().colorWithAlphaComponent(if lit || picked { 1.0 } else if dark { 0.3 } else { 0.15 }).setFill();
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(area, round, round).fill();
}

/// The words stand this much higher in their capsule than AppKit puts them, so that a capital letter has the same air above and below it. The capsule itself cannot
/// go further down, for the reason at `MORE`.
const LIFT: f64 = 1.0;
static WORDS: OnceLock<Imp> = OnceLock::new();

/// Called by AppKit for the name in each capsule.
extern "C-unwind" fn words(this: &AnyObject, name: Sel, area: NSRect, over: *mut NSView) {
    // SAFETY: AppKit gives the view that is drawn in, or none.
    let down = unsafe { over.as_ref() }.is_none_or(|over| over.isFlipped());
    let area = NSRect::new(NSPoint::new(area.origin.x - LEFT, area.origin.y + if down { -LIFT } else { LIFT }), area.size);
    // SAFETY: this is the method that stood here before, with its own types.
    WORDS.get().inspect(|was| unsafe { std::mem::transmute::<Imp, extern "C-unwind" fn(&AnyObject, Sel, NSRect, *mut NSView)>(**was)(this, name, area, over) });
}

/// What gave the size and the line of the words before.
static SIZE: OnceLock<Imp> = OnceLock::new();
static LINE: OnceLock<Imp> = OnceLock::new();

/// The capsule is higher than its words, and the line of the field grows with it, so that nothing of it is cut off.
extern "C-unwind" fn size(this: &AnyObject, name: Sel) -> NSSize {
    // SAFETY: this is the method that stood here before, with its own types.
    let was = SIZE.get().map_or(NSSize::ZERO, |was| unsafe { std::mem::transmute::<Imp, extern "C-unwind" fn(&AnyObject, Sel) -> NSSize>(*was)(this, name) });
    NSSize::new(was.width, was.height + 2.0 * MORE)
}

/// The words stay on the line of what is typed beside them.
extern "C-unwind" fn line(this: &AnyObject, name: Sel) -> NSPoint {
    // SAFETY: as in `size`.
    let was = LINE.get().map_or(NSPoint::ZERO, |was| unsafe { std::mem::transmute::<Imp, extern "C-unwind" fn(&AnyObject, Sel) -> NSPoint>(*was)(this, name) });
    NSPoint::new(was.x, was.y - MORE)
}

/// Does it once for the whole program.
pub fn round() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| _ = change());
}

/// Whether recipients are drawn here.
fn change() -> Option<()> {
    let class = AnyClass::get(c"NSTokenAttachmentCell")?;
    let method = class.instance_method(sel!(drawTokenWithFrame:inView:))?;
    class.instance_method(sel!(tokenBackgroundColor))?;
    class.instance_method(sel!(tokenForegroundColor))?;
    class.instance_method(sel!(isHighlighted))?;
    class.instance_method(sel!(isSelected))?;
    let (high, base) = (class.instance_method(sel!(cellSize))?, class.instance_method(sel!(cellBaselineOffset))?);
    let inside = class.instance_method(sel!(drawInteriorWithFrame:inView:))?;
    // SAFETY: the new function takes what the old one takes, whose types stay as they are.
    unsafe {
        let new: Imp = std::mem::transmute(draw as extern "C-unwind" fn(&AnyObject, Sel, NSRect, *mut NSView));
        let of = std::ptr::from_ref(class).cast_mut();
        class_replaceMethod(of, sel!(drawTokenWithFrame:inView:), new, objc2::ffi::method_getTypeEncoding(method));
        // The old ones are kept first, because the new ones ask them.
        _ = (SIZE.set(high.implementation()), LINE.set(base.implementation()), WORDS.set(inside.implementation()));
        class_replaceMethod(of, sel!(drawInteriorWithFrame:inView:), std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, NSRect, *mut NSView), Imp>(words), objc2::ffi::method_getTypeEncoding(inside));
        class_replaceMethod(of, sel!(cellSize), std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> NSSize, Imp>(size), objc2::ffi::method_getTypeEncoding(high));
        class_replaceMethod(of, sel!(cellBaselineOffset), std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> NSPoint, Imp>(line), objc2::ffi::method_getTypeEncoding(base));
    }
    Some(())
}

/// For the album: what AppKit draws a recipient with.
pub fn known() -> String {
    let names = |class: &AnyClass| class.instance_methods().iter().map(|method| method.name().name().to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ");
    let classes = AnyClass::classes();
    let all = classes.iter().filter(|class| class.name().to_string_lossy().contains("TokenAttachmentCell")).map(|class| format!("{}: {}", class.name().to_string_lossy(), names(class)));
    all.chain(SEEN.with_borrow(Clone::clone)).collect::<Vec<_>>().join("\n")
}
