//! Recipients in a new message are capsules, as in the other fields of this system. AppKit still draws them as blue boxes, which look like chosen text.
//! It has no setting for that, so the one method that draws the box is changed. Where a version of macOS has no such method, its own box stays.
use std::cell::RefCell;
use std::ffi::CStr;
use std::sync::{Once, OnceLock};
use std::time::{Duration, Instant};

use objc2::ffi::{class_replaceMethod, method_getTypeEncoding};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, Message, msg_send, sel};
use objc2_app_kit::{NSApplication, NSBezierPath, NSColor, NSControl, NSEventType, NSTextMovement, NSView};
use objc2_foundation::{NSPoint, NSRange, NSRect, NSSize, NSString};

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
    ONCE.call_once(|| _ = (change(), keep()));
}

/// The window that AppKit shows the suggestions in.
const LIST: &CStr = c"NSTextViewCompletionWindow";

type Put = extern "C-unwind" fn(&AnyObject, Sel, &NSString, NSRange, isize, Bool);
type Hide = extern "C-unwind" fn(&AnyObject, Sel);
/// What puts a suggestion into the field, and what closes the list without one.
static PUT: OnceLock<Imp> = OnceLock::new();
static HIDE: OnceLock<Imp> = OnceLock::new();

thread_local! {
    /// The text that the list was last shown for, what it said, and when that was.
    static SHOWN: RefCell<Option<(Weak<AnyObject>, String, Instant)>> = const { RefCell::new(None) };
}

/// Called by AppKit for each suggestion that is only marked in the list as well, and then it would stand in the place of what the person has typed: "fields" became
/// "Nields" on its way to Nora Fields. Only the one that the person takes comes into the field.
extern "C-unwind" fn put(this: &AnyObject, name: Sel, word: &NSString, over: NSRange, how: isize, taken: Bool) {
    if !taken.as_bool() {
        SHOWN.replace(Some((Weak::from(this), said(this), Instant::now())));
        // The list is there a moment later.
        return crate::later(0, click_takes);
    }
    if takes(how) {
        // SAFETY: this is the method that stood here before, with its own types.
        PUT.get().inspect(|was| unsafe { std::mem::transmute::<Imp, Put>(**was)(this, name, word, over, how, taken) });
    }
    if clicked() {
        // Return makes a capsule of it at once, and a click does the same.
        // SAFETY: every text view has this method, and the argument may be nothing.
        unsafe { msg_send![this, performSelector: sel!(insertNewline:), withObject: None::<&AnyObject>, afterDelay: 0.0] }
    }
}

/// Once in each window AppKit closes the list by itself, a fifth of a second after the first letter. As long as the field says the same, nobody has asked for that.
extern "C-unwind" fn hide(this: &AnyObject, name: Sel) {
    let same = SHOWN.with_borrow(|shown| shown.as_ref().is_some_and(|(text, was, at)| at.elapsed() < Duration::from_millis(600) && text.load().is_some_and(|text| said(&text) == *was)));
    if !same {
        // SAFETY: this is the method that stood here before, with its own types.
        HIDE.get().inspect(|was| unsafe { std::mem::transmute::<Imp, Hide>(**was)(this, name) });
    }
}

fn said(text: &AnyObject) -> String {
    // SAFETY: only text views come here, and each of them has a string.
    let text: Retained<NSString> = unsafe { msg_send![text, string] };
    text.to_string()
}

/// One click takes a suggestion, as in every menu. AppKit only marks it at the first click and waits for a second one.
fn click_takes() {
    fn table(view: &NSView) -> Option<Retained<NSControl>> {
        let is = view.class().name() == c"NSTextViewCompletionTableView";
        view.subviews().to_vec().iter().find_map(|view| table(view)).or_else(|| view.retain().downcast::<NSControl>().ok().filter(|_| is))
    }
    let Some(main) = MainThreadMarker::new() else { return };
    let list = NSApplication::sharedApplication(main).windows().to_vec().into_iter().find(|window| window.class().name() == LIST);
    // SAFETY: the target of this table answers to the method, which AppKit has set for two clicks.
    list.and_then(|list| table(&*list.contentView()?)).inspect(|table| unsafe { table.setAction(Some(sel!(tableAction:))) });
}

/// Whether what happens now comes from the mouse on a suggestion.
fn clicked() -> bool {
    let Some(main) = MainThreadMarker::new() else { return false };
    let event = NSApplication::sharedApplication(main).currentEvent().filter(|event| matches!(event.r#type(), NSEventType::LeftMouseDown | NSEventType::LeftMouseUp));
    event.and_then(|event| event.window(main)).is_some_and(|window| window.class().name() == LIST)
}

/// Whether the person takes it: with Return, with Tab, or with a click on it. AppKit also calls it taken at a comma and when the field or the window is left.
fn takes(how: isize) -> bool {
    how == NSTextMovement::Return.0 || how == NSTextMovement::Tab.0 || clicked()
}

/// Only the text of recipients and AppKit's list get this. Every other text keeps the methods of its class.
fn keep() -> Option<()> {
    let change = |class: &CStr, name: Sel, was: &OnceLock<Imp>, new: Imp| {
        let class = AnyClass::get(class)?;
        let method = class.instance_method(name)?;
        was.set(method.implementation()).ok()?;
        // SAFETY: the new function takes what the old one takes, whose types stay as they are.
        unsafe { class_replaceMethod(std::ptr::from_ref(class).cast_mut(), name, new, method_getTypeEncoding(method)) };
        Some(())
    };
    // SAFETY: a method is a function of any kind for the runtime.
    let (put, hide) = unsafe { (std::mem::transmute::<Put, Imp>(put), std::mem::transmute::<Hide, Imp>(hide)) };
    change(c"NSTokenTextView", sel!(insertCompletion:forPartialWordRange:movement:isFinal:), &PUT, put)?;
    change(c"NSTextViewCompletionController", sel!(endDisplayNoComplete), &HIDE, hide)
}

/// Whether a suggestion can be marked in the list while the field keeps what was typed.
pub fn keeps() -> bool {
    PUT.get().is_some()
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
        class_replaceMethod(of, sel!(drawTokenWithFrame:inView:), new, method_getTypeEncoding(method));
        // The old ones are kept first, because the new ones ask them.
        _ = (SIZE.set(high.implementation()), LINE.set(base.implementation()), WORDS.set(inside.implementation()));
        class_replaceMethod(of, sel!(drawInteriorWithFrame:inView:), std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, NSRect, *mut NSView), Imp>(words), method_getTypeEncoding(inside));
        class_replaceMethod(of, sel!(cellSize), std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> NSSize, Imp>(size), method_getTypeEncoding(high));
        class_replaceMethod(of, sel!(cellBaselineOffset), std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> NSPoint, Imp>(line), method_getTypeEncoding(base));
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
