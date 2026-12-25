//! Colours, fonts and drawing with Core Graphics and Core Text. Every view that uses this has its y axis pointing down.
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSColor, NSColorSpace, NSFont, NSFontDescriptorSystemDesignSerif, NSFontWeightBold, NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold, NSGraphicsContext, NSImage, NSImageSymbolConfiguration, NSWorkspace,
};
use objc2_foundation::{NSArray, NSRect, NSSize, NSString};
use objc2_core_foundation::{
    CFAttributedString, CFDictionary, CFNumber, CFRange, CFRetained, CFString, CFType, CGAffineTransform, CGPoint, CGRect, CGSize, kCFBooleanTrue,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGColor, CGColorSpace, CGContext, CGGradient, CGGradientDrawingOptions, CGImage, CGImageAlphaInfo, CGPath, kCGColorSpaceSRGB,
};
use objc2_core_text::{
    CTLine, CTLineTruncationType, CTTypesetter, kCTFontAttributeName, kCTForegroundColorFromContextAttributeName, kCTKernAttributeName,
};

use engine::words::marked;

use crate::icons::{Icon, Icons};
use crate::notes::{Kept, Line, Notes, Outline};

pub type Color = CFRetained<CGColor>;

pub fn rgba(hex: u32, alpha: f64) -> Color {
    let part = |shift: u32| f64::from(hex >> shift & 255) / 255.0;
    CGColor::new_srgb(part(16), part(8), part(0), alpha)
}

pub fn rgb(hex: u32) -> Color {
    rgba(hex, 1.0)
}

/// The colour of an account. The dark ones that a person can choose would sink into a dark ground, so there they get lighter.
pub fn account(hex: u32, dark: bool) -> Color {
    let part = |shift: u32| f64::from(hex >> shift & 255);
    let light = (0.299 * part(16) + 0.587 * part(8) + 0.114 * part(0)) / 255.0;
    let up = if dark { ((0.55 - light) / (1.0 - light)).max(0.0) } else { 0.0 };
    CGColor::new_srgb((part(16) + (255.0 - part(16)) * up) / 255.0, (part(8) + (255.0 - part(8)) * up) / 255.0, (part(0) + (255.0 - part(0)) * up) / 255.0, 1.0)
}

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
    CGRect::new(CGPoint::new(x, y), CGSize::new(w, h))
}

/// What everything looks like, light or dark. Values come from Edison's style sheets and from the measurements in docs/edison-look.md.
pub struct Theme {
    pub dark: bool,
    /// Mails take on the colours of a dark window.
    pub adapts: bool,
    /// The look of paper: the mail is a sheet, and the chosen row of the list a card of the same paper.
    pub paper: bool,
    /// What the window with the mail is made of. In the classic look it is as white as the rest.
    pub canvas: Color,
    canvas_hex: u32,
    pub card: Color,
    /// Behind everything: white, or nearly black in the dark theme.
    pub white: Color,
    pub text: Color,
    pub accent: Color,
    pub on_accent: Color,
    /// For AppKit's own views.
    pub text_hex: u32,
    pub accent_hex: u32,
    pub white_hex: u32,
    /// What matters less, and what only tells apart.
    pub grey: Color,
    pub faint: Color,
    pub line: Color,
    /// Behind the chosen row of the list while it has the keyboard.
    pub select: Color,
    pub selected: Color,
    /// The chosen row of the list while another part of the window has the keyboard, and the chosen place beside it.
    pub idle: Color,
    pub mark: Color,
    /// What Gmail thinks matters.
    pub important: Color,
    /// Behind text that the person has chosen.
    pub chosen_text: Color,
    pub pill: Color,
    /// Behind the word that some mails of a conversation are not shown.
    pub band: Color,
    /// Behind a warning.
    pub warn: Color,
    /// Behind what went wrong.
    pub alarm: Color,
    pub flagged: Color,
    pub draft: Color,
    pub field: Color,
    /// Behind a control under the pointer, and behind one that is held down.
    pub over: Color,
    pub down: Color,
    /// Under what floats over the mail where macOS has no glass yet.
    pub shade: Color,
    look: Look,
    pub strong: Font,
    pub plain: Font,
    /// Only on paper: a sender, and in letters with feet the names of the list and of the conversation.
    pub name: Font,
    pub title: Font,
    pub letter: Font,
    pub preview: Font,
    /// Beside the controls of AppKit, and as large as their own words.
    pub plain_small: Font,
    pub side: Font,
    pub chosen: Font,
    pub swipe: Font,
    pub time: Font,
    pub count: Font,
    pub initial: Font,
    pub subject: Font,
    pub answer: Font,
    /// Over the accounts, and over a part of a page in Settings.
    pub tag: Font,
    pub heading: Font,
    pub note: Font,
    /// What stands before a field.
    pub label: Font,
    /// In the word about what was just done.
    pub said: Font,
    pub icons: Icons,
}

// SAFETY: a theme never changes once it is made, and what it holds of macOS are plain values that never change either: colours, outlines and
// typefaces, which Apple allows on several threads at once.
unsafe impl Send for Theme {}
unsafe impl Sync for Theme {}

/// A theme that goes to another thread together with what is to be drawn. Two are equal when they are the same one.
#[derive(Clone)]
pub struct Worn(Arc<Theme>);

impl Worn {
    pub fn now() -> Self {
        Self(THEME.with_borrow(Arc::clone))
    }

    /// From now on this thread draws like this.
    pub fn wear(&self) -> &Theme {
        THEME.set(self.0.clone());
        &self.0
    }
}

impl PartialEq for Worn {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

thread_local! {
    static THEME: RefCell<Arc<Theme>> = RefCell::new(Arc::new(Theme::new(false, false, false)));
    /// Something could not be drawn, because only the window's thread may ask macOS for it.
    static MISSED: Cell<bool> = const { Cell::new(false) };
}

/// Whether what this thread has drawn since the last question lacks something.
pub fn missed() -> bool {
    MISSED.replace(false)
}

pub fn themed<R>(f: impl FnOnce(&Theme) -> R) -> R {
    let theme = THEME.with_borrow(Arc::clone);
    f(&theme)
}

/// From now on everything is drawn like this. Says whether that is a change.
pub fn dress(dark: bool, adapts: bool, paper: bool) -> bool {
    let other = themed(|t| (t.dark, t.adapts, t.paper, t.look) != (dark, adapts, paper, look(dark)));
    if other {
        THEME.set(Arc::new(Theme::new(dark, adapts, paper)));
    }
    other
}

/// Draws for paper, which is white whatever the window looks like.
pub fn on_paper<R>(f: impl FnOnce() -> R) -> R {
    let theme = THEME.with_borrow(Arc::clone);
    if !theme.dark {
        return f();
    }
    THEME.set(Arc::new(Theme::new(false, false, theme.paper)));
    let out = f();
    THEME.set(theme);
    out
}

/// Colours as macOS has them, each with how much it covers: the accent, a chosen row, words, lesser words, the least, lines, the ground, chosen
/// text, red, orange and yellow.
type Look = [(u32, f64); 11];

/// They follow the accent colour, the theme and the contrast that the person has chosen for their Mac.
fn look(dark: bool) -> Look {
    // SAFETY: the names live as long as the program.
    let both = unsafe { [NSAppearanceNameAqua, NSAppearanceNameDarkAqua] };
    let name = both[usize::from(dark)];
    // The one of the app also knows whether more contrast is wanted. Paper is light in a dark app, and then it does not count.
    let now = MainThreadMarker::new().map(|mtm| NSApplication::sharedApplication(mtm).effectiveAppearance());
    let fits = |now: &Retained<NSAppearance>| now.bestMatchFromAppearancesWithNames(&NSArray::from_slice(&both)).is_some_and(|best| &*best == name);
    let found = Rc::new(Cell::new(Look::default()));
    let out = found.clone();
    let read = RcBlock::new(move || {
        let part = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
        out.set([
            NSColor::controlAccentColor(), NSColor::selectedContentBackgroundColor(), NSColor::labelColor(), NSColor::secondaryLabelColor(), NSColor::tertiaryLabelColor(),
            NSColor::separatorColor(), NSColor::textBackgroundColor(), NSColor::selectedTextBackgroundColor(), NSColor::systemRedColor(), NSColor::systemOrangeColor(),
            NSColor::systemYellowColor(),
        ].map(|color| color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()).map_or((0x80_80_80, 1.0), |color| {
            (part(color.redComponent()) << 16 | part(color.greenComponent()) << 8 | part(color.blueComponent()), color.alphaComponent())
        })));
    });
    if let Some(look) = now.filter(fits).or_else(|| NSAppearance::appearanceNamed(name)) {
        look.performAsCurrentDrawingAppearance(&read);
    }
    found.get()
}

/// One of the colours above for AppKit's own views.
pub fn native(hex: u32) -> Retained<NSColor> {
    let part = |shift: u32| f64::from(hex >> shift & 255) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), 1.0)
}

impl Theme {
    /// Behind everything in a window.
    pub fn ground(&self) -> Retained<NSColor> {
        native(self.white_hex)
    }

    /// The same for the window with the mail.
    pub fn table(&self) -> Retained<NSColor> {
        native(self.canvas_hex)
    }

    fn new(dark: bool, adapts: bool, paper: bool) -> Self {
        let pick = |light: u32, night: u32| if dark { night } else { light };
        let look = look(dark);
        let [accent, select, text, grey, faint, line, white, chosen_text, red, orange, yellow] = look.map(|(hex, alpha)| rgba(hex, alpha));
        let (accent_hex, white_hex) = (look[0].0, look[6].0);
        // The ground of the system with some black or white in it.
        let mixed = |with: f64, part: f64| (0..3).fold(0, |all, n| all | ((f64::from(white_hex >> (8 * n) & 255) * (1.0 - part) + with * part).round() as u32) << (8 * n));
        let canvas_hex = if !paper { white_hex } else { mixed(0.0, if dark { 0.4 } else { 0.045 }) };
        let card = if paper && dark { mixed(255.0, 0.07) } else { white_hex };
        let rgb = |light: u32, night: u32| rgb(pick(light, night));
        // SAFETY: the method exists since macOS 10.10.
        let contrast: bool = unsafe { msg_send![&NSWorkspace::sharedWorkspace(), accessibilityDisplayShouldIncreaseContrast] };
        let more = if contrast { 2.0 } else { 1.0 };
        let veil = |light: f64, night: f64| if dark { rgba(0xffffff, night * more) } else { rgba(0x000000, light * more) };
        // SAFETY: these statics are plain numbers that AppKit exports.
        let (regular, medium, half, bold) = unsafe { (NSFontWeightRegular, NSFontWeightMedium, NSFontWeightSemibold, NSFontWeightBold) };
        Self {
            dark,
            adapts,
            paper,
            canvas: rgba(canvas_hex, 1.0),
            canvas_hex,
            card: rgba(card, 1.0),
            white,
            text,
            accent,
            on_accent: rgb(0xffffff, 0xffffff),
            text_hex: pick(0x000000, 0xffffff),
            accent_hex,
            white_hex,
            grey,
            faint,
            line,
            select,
            selected: rgba(accent_hex, if dark { 0.3 } else { 0.15 }),
            idle: veil(0.08, 0.13),
            mark: rgb(0xffd41a, 0x7a6200),
            important: yellow,
            chosen_text,
            pill: veil(0.08, 0.14),
            band: if paper { veil(0.035, 0.06) } else { rgba(accent_hex, if dark { 0.2 } else { 0.1 }) },
            warn: rgba(look[9].0, if dark { 0.22 } else { 0.13 }),
            alarm: rgba(look[8].0, if dark { 0.22 } else { 0.12 }),
            flagged: orange,
            draft: red,
            field: veil(0.035, 0.05),
            over: veil(0.045, 0.06),
            down: veil(0.1, 0.13),
            shade: rgba(0x000000, match (paper, dark) { (false, false) => 0.25, (false, true) => 0.6, (true, false) => 0.13, (true, true) => 0.5 }),
            look,
            strong: Font::system(14.0, half, 0.0),
            plain: Font::system(14.0, regular, 0.0),
            name: Font::system(13.0, medium, 0.0),
            title: Font::of(&serif(20.0, half), -0.2),
            letter: Font::of(&serif(26.0, half), -0.2),
            plain_small: Font::system(13.0, regular, 0.0),
            preview: Font::system(13.0, regular, 0.0),
            side: Font::system(13.0, regular, 0.0),
            chosen: Font::system(13.0, half, 0.0),
            swipe: Font::system(12.0, regular, 0.0),
            time: Font::system(12.0, regular, 0.0),
            count: Font::system(12.0, regular, 0.0),
            initial: Font::system(17.0, half, 0.0),
            subject: Font::system(20.0, bold, 0.0),
            answer: Font::system(13.0, half, 0.0),
            tag: Font::system(11.0, half, 0.0),
            heading: Font::system(13.0, bold, 0.0),
            note: Font::system(13.0, regular, 0.0),
            label: Font::system(13.0, half, 0.0),
            said: Font::system(15.0, half, 0.0),
            icons: Icons::load(),
        }
    }
}

/// Draws the letters of the first picture, as large and as heavy as they are in it.
pub fn letters(pen: &Pen) {
    // SAFETY: these statics are plain numbers that AppKit exports.
    let (regular, half, bold) = unsafe { (NSFontWeightRegular, NSFontWeightSemibold, NSFontWeightBold) };
    let color = rgb(0x000000);
    for (n, (size, weight)) in [(14.0, half), (14.0, regular), (13.0, regular), (13.0, half), (13.0, bold), (12.0, regular), (11.0, half)].into_iter().enumerate() {
        let letters = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.,:-";
        pen.text(&Font::system(size, weight, 0.0), &color, letters, 0.0, 18.0 * n as f64, 18.0, 900.0);
    }
}

/// The system font with feet on its letters, as far as this macOS has it.
pub fn serif(size: f64, weight: f64) -> Retained<NSFont> {
    let plain = NSFont::systemFontOfSize_weight(size, weight);
    // SAFETY: the name lives as long as the program.
    let feet = plain.fontDescriptor().fontDescriptorWithDesign(unsafe { NSFontDescriptorSystemDesignSerif });
    feet.and_then(|feet| NSFont::fontWithDescriptor_size(&feet, size)).unwrap_or(plain)
}

pub struct Font {
    attributes: CFRetained<CFDictionary<CFString, CFType>>,
    ascent: f64,
    descent: f64,
}

impl Font {
    /// Edison ships an older cut of the system font. `kern` is what makes a line as wide here as it is there.
    pub fn system(size: f64, weight: f64, kern: f64) -> Self {
        Self::of(&NSFont::systemFontOfSize_weight(size, weight), kern)
    }

    /// The words of a button that signs in at another service.
    pub fn sign_in() -> Self {
        // SAFETY: a constant that AppKit has had since macOS 10.11.
        Self::system(14.0, unsafe { objc2_app_kit::NSFontWeightMedium }, 0.0)
    }

    fn of(font: &NSFont, kern: f64) -> Self {
        // SAFETY: NSFont is toll-free bridged to CTFont, and every such object is a CFType.
        let as_cf: &CFType = unsafe { &*std::ptr::from_ref(font).cast() };
        // SAFETY: constants exported by Core Text and Core Foundation.
        let (font_key, color_key, kern_key, yes) = unsafe {
            (kCTFontAttributeName, kCTForegroundColorFromContextAttributeName, kCTKernAttributeName, kCFBooleanTrue.expect("Core Foundation has it"))
        };
        let kern = CFNumber::new_f64(kern);
        let attributes = CFDictionary::from_slices(&[font_key, color_key, kern_key], &[as_cf, yes.as_ref(), kern.as_ref()]);
        Self { attributes, ascent: font.ascender(), descent: -font.descender() }
    }

    fn string(&self, s: &str) -> CFRetained<CFAttributedString> {
        // SAFETY: the dictionary holds the types that Core Text expects for its keys.
        unsafe { CFAttributedString::new(None, Some(&CFString::from_str(s)), Some(self.attributes.as_opaque())) }
            .expect("Core Foundation makes a string")
    }

    pub fn width(&self, s: &str) -> f64 {
        width(&self.shape(s))
    }

    fn shape(&self, s: &str) -> CFRetained<CTLine> {
        // SAFETY: the string is valid for the call.
        unsafe { CTLine::with_attributed_string(&self.string(s)) }
    }
}

fn width(line: &CTLine) -> f64 {
    // SAFETY: null pointers mean that the caller does not want these values.
    unsafe { line.typographic_bounds(std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) }
}

/// Draws into the view that is being drawn now. Words that begin like one of the marks get a yellow ground.
pub struct Pen(pub CFRetained<CGContext>, pub Vec<String>, Option<Notes>);

/// The least width, but never less than half of `wide`, that still `fits`.
pub fn narrowest(wide: f64, fits: impl Fn(f64) -> bool) -> f64 {
    let (mut less, mut enough) = (wide / 2.0, wide);
    while enough - less > 4.0 {
        let middle = ((less + enough) / 2.0).ceil();
        if fits(middle) { enough = middle } else { less = middle }
    }
    enough
}

impl Pen {
    pub fn current() -> Option<Self> {
        Some(Self::on(NSGraphicsContext::currentContext()?.CGContext().into()))
    }

    /// Draws into any context whose y axis points down.
    pub fn on(to: CFRetained<CGContext>) -> Self {
        CGContext::set_text_matrix(Some(&to), CGAffineTransform { a: 1.0, b: 0.0, c: 0.0, d: -1.0, tx: 0.0, ty: 0.0 });
        Self(to, vec![], None)
    }

    /// Goes through a drawing without drawing it. What comes back can be drawn by any thread, as often as it is needed.
    pub fn noted(draw: impl FnOnce(&Self)) -> Option<Kept> {
        // Nothing is drawn into this one. It is there because every pen has one.
        // SAFETY: without memory from us, Core Graphics takes its own for the one point.
        let to = unsafe { CGBitmapContextCreate(null_mut(), 1, 1, 8, 4, CGColorSpace::with_name(Some(kCGColorSpaceSRGB)).as_deref(), CGImageAlphaInfo::PremultipliedLast.0) }?;
        let mut pen = Self::on(to);
        pen.2 = Some(Notes::default());
        draw(&pen);
        pen.2.map(Notes::done)
    }

    /// Whether this pen only takes notes.
    pub fn notes(&self) -> bool {
        self.2.is_some()
    }

    /// Where this pen only takes notes, `step` becomes one of them, and there is nothing to draw now.
    pub fn later(&self, area: CGRect, step: impl FnOnce() -> Box<dyn Fn(&Self, CGRect) + Send + Sync>) -> bool {
        self.2.as_ref().inspect(|notes| notes.keep(area, step())).is_some()
    }

    fn color(&self, color: &CGColor) {
        CGContext::set_fill_color_with_color(Some(&self.0), Some(color));
    }

    pub fn fill(&self, area: CGRect, color: &CGColor) {
        if self.later(area, || { let color = kept(color); Box::new(move |pen, _| pen.fill(area, &color)) }) {
            return;
        }
        self.color(color);
        CGContext::fill_rect(Some(&self.0), area);
    }

    /// A part of a circle, from its top and with the clock.
    pub fn ring(&self, area: CGRect, line: f64, share: f64, color: &CGColor) {
        if self.later(area, || { let color = kept(color); Box::new(move |pen, _| pen.ring(area, line, share, &color)) }) {
            return;
        }
        use std::f64::consts::{FRAC_PI_2, TAU};
        let to = Some(&*self.0);
        CGContext::set_stroke_color_with_color(to, Some(color));
        CGContext::set_line_width(to, line);
        CGContext::begin_path(to);
        let (half, x, y) = (area.size.width / 2.0, area.origin.x, area.origin.y);
        CGContext::add_arc(to, x + half, y + half, half - line / 2.0, -FRAC_PI_2, TAU * share.clamp(0.0, 1.0) - FRAC_PI_2, 0);
        CGContext::stroke_path(to);
    }

    /// How far a file is on its way.
    pub fn going(&self, t: &Theme, area: CGRect, percent: u8, color: &CGColor) {
        self.ring(area, 2.5, 1.0, &t.down);
        // A little of it shows from the start, so that it is seen as something that fills.
        self.ring(area, 2.5, f64::from(percent.max(4)) / 100.0, color);
    }

    pub fn disc(&self, area: CGRect, color: &CGColor) {
        if self.later(area, || { let color = kept(color); Box::new(move |pen, _| pen.disc(area, &color)) }) {
            return;
        }
        self.color(color);
        CGContext::fill_ellipse_in_rect(Some(&self.0), area);
    }

    fn shape(&self, area: CGRect, radius: f64) {
        let radius = radius.min(area.size.width / 2.0).min(area.size.height / 2.0);
        // SAFETY: a null transform means none.
        let path = unsafe { CGPath::with_rounded_rect(area, radius, radius, null()) };
        CGContext::add_path(Some(&self.0), Some(&path));
    }

    pub fn round(&self, area: CGRect, radius: f64, color: &CGColor) {
        if self.later(area, || { let color = kept(color); Box::new(move |pen, _| pen.round(area, radius, &color)) }) {
            return;
        }
        self.color(color);
        self.shape(area, radius);
        CGContext::fill_path(Some(&self.0));
    }

    /// The middle of a photo, so large that it fills the area.
    pub fn photo(&self, photo: &CGImage, area: CGRect, radius: f64) {
        // SAFETY: the reference is valid, and this counts one more that keeps it.
        if self.later(area, || { let photo = unsafe { CFRetained::retain(photo.into()) }; Box::new(move |pen, _| pen.photo(&photo, area, radius)) }) {
            return;
        }
        let (wide, high) = (CGImage::width(Some(photo)) as f64, CGImage::height(Some(photo)) as f64);
        let scale = (area.size.width / wide.max(1.0)).max(area.size.height / high.max(1.0));
        let (wide, high) = (wide * scale, high * scale);
        CGContext::save_g_state(Some(&self.0));
        self.shape(area, radius);
        CGContext::clip(Some(&self.0));
        crate::scenes::image(&self.0, photo, rect(area.origin.x + (area.size.width - wide) / 2.0, area.origin.y + (area.size.height - high) / 2.0, wide, high));
        CGContext::restore_g_state(Some(&self.0));
    }

    /// The picture of a sender in its disc. The ring holds a white logo together on a white ground.
    pub fn face(&self, face: &CGImage, area: CGRect, ring: &CGColor) {
        self.photo(face, area, area.size.width / 2.0);
        self.border(area, area.size.width / 2.0, ring);
    }

    pub fn border(&self, area: CGRect, radius: f64, color: &CGColor) {
        if self.later(area, || { let color = kept(color); Box::new(move |pen, _| pen.border(area, radius, &color)) }) {
            return;
        }
        CGContext::set_stroke_color_with_color(Some(&self.0), Some(color));
        CGContext::set_line_width(Some(&self.0), 1.0);
        self.shape(rect(area.origin.x + 0.5, area.origin.y + 0.5, area.size.width - 1.0, area.size.height - 1.0), radius);
        CGContext::stroke_path(Some(&self.0));
    }

    /// Runs `draw` so that every edge falls between two dots of the screen.
    pub fn sharp(&self, draw: impl FnOnce()) {
        CGContext::save_g_state(Some(&self.0));
        CGContext::set_should_antialias(Some(&self.0), false);
        draw();
        CGContext::restore_g_state(Some(&self.0));
    }

    /// Runs `draw` with a soft shadow under everything it draws. Core Graphics counts the offset upwards, and both in points of light.
    pub fn shadowed(&self, down: f64, blur: f64, color: &CGColor, draw: impl FnOnce()) {
        CGContext::save_g_state(Some(&self.0));
        let scale = CGContext::ctm(Some(&self.0)).a;
        CGContext::set_shadow_with_color(Some(&self.0), CGSize::new(0.0, -down * scale), blur * scale, Some(color));
        draw();
        CGContext::restore_g_state(Some(&self.0));
    }

    /// From `from` to `to`, downwards or to the right, inside a disc or a rectangle.
    pub fn gradient(&self, area: CGRect, from: u32, to: (u32, f64), disc: bool, sideways: bool, alpha: f64) {
        if self.later(area, || Box::new(move |pen, _| pen.gradient(area, from, to, disc, sideways, alpha))) {
            return;
        }
        let part = |hex: u32, shift: u32| f64::from(hex >> shift & 255) / 255.0;
        let parts = [
            part(from, 16), part(from, 8), part(from, 0), alpha,
            part(to.0, 16), part(to.0, 8), part(to.0, 0), to.1,
        ];
        let Some(space) = CGColorSpace::new_device_rgb() else { return };
        // SAFETY: two colours with four parts each; a null pointer spreads them evenly.
        let Some(gradient) = (unsafe { CGGradient::with_color_components(Some(&space), parts.as_ptr(), null(), 2) }) else { return };
        CGContext::save_g_state(Some(&self.0));
        if disc {
            CGContext::add_ellipse_in_rect(Some(&self.0), area);
        } else {
            self.shape(area, 0.0);
        }
        CGContext::clip(Some(&self.0));
        let end = if sideways {
            CGPoint::new(area.origin.x + area.size.width, area.origin.y)
        } else {
            CGPoint::new(area.origin.x, area.origin.y + area.size.height)
        };
        CGContext::draw_linear_gradient(Some(&self.0), Some(&gradient), area.origin, end, CGGradientDrawingOptions(0));
        CGContext::restore_g_state(Some(&self.0));
    }

    /// Paints the ground of what is marked in `line`, which shows a part of `text` or all of it.
    fn mark(&self, marks: &[String], line: &CTLine, text: &str, x: f64, y: f64, height: f64) {
        if marks.is_empty() {
            return;
        }
        // SAFETY: the line is valid, and a null pointer means that the second offset is not wanted.
        let (shown, at) = unsafe { (line.string_range(), |n: isize| x + line.offset_for_string_index(n, std::ptr::null_mut())) };
        for (from, to) in marked(text, marks) {
            let (from, to) = ((from as isize).max(shown.location), (to as isize).min(shown.location + shown.length));
            if from < to {
                themed(|t| self.round(rect(at(from), y, at(to) - at(from), height), 3.0, &t.mark));
            }
        }
    }

    fn put(&self, line: &CTLine, font: &Font, color: &CGColor, x: f64, y: f64, height: f64) {
        self.set(line, color, x, y + (height - font.ascent - font.descent) / 2.0 + font.ascent, rect(x, y, 0.0, height));
    }

    /// `base` is the height that its letters stand on.
    fn set(&self, line: &CTLine, color: &CGColor, x: f64, base: f64, area: CGRect) {
        if self.later(area, || {
            let (line, color) = (Line::new(line), kept(color));
            Box::new(move |pen, _| line.with(|line| pen.set(line, &color, x, base, area)))
        }) {
            return;
        }
        self.color(color);
        CGContext::set_text_position(Some(&self.0), x, base);
        // SAFETY: the context is the one of the view being drawn.
        unsafe { line.draw(&self.0) };
    }

    /// One line in a box `height` high from `y`, cut with "…" at `max`. Returns its width.
    #[expect(clippy::too_many_arguments)]
    pub fn text(&self, font: &Font, color: &CGColor, s: &str, x: f64, y: f64, height: f64, max: f64) -> f64 {
        self.text_with(&self.1, font, color, s, x, y, height, max)
    }

    /// The same with marks of its own.
    #[allow(clippy::too_many_arguments)]
    pub fn text_with(&self, marks: &[String], font: &Font, color: &CGColor, s: &str, x: f64, y: f64, height: f64, max: f64) -> f64 {
        let line = font.shape(s);
        let wide = width(&line);
        if wide <= max {
            self.mark(marks, &line, s, x, y, height);
            self.put(&line, font, color, x, y, height);
            return wide;
        }
        // SAFETY: both lines are valid. None comes back when not even the mark fits.
        if let Some(cut) = unsafe { line.truncated_line(max, CTLineTruncationType::End, Some(&font.shape("\u{2026}"))) } {
            self.mark(marks, &cut, s, x, y, height);
            self.put(&cut, font, color, x, y, height);
        }
        max
    }

    /// One line that loses its middle when it is too long, so that the end of a file name can still be read.
    #[expect(clippy::too_many_arguments)]
    pub fn middle(&self, font: &Font, color: &CGColor, s: &str, x: f64, y: f64, height: f64, max: f64) {
        let line = font.shape(s);
        // SAFETY: both lines are valid. None comes back when it fits, or when not even the mark does.
        let cut = unsafe { line.truncated_line(max, CTLineTruncationType::Middle, Some(&font.shape("\u{2026}"))) };
        self.put(if width(&line) > max { cut.as_ref().unwrap_or(&line) } else { &line }, font, color, x, y, height);
    }

    pub fn text_right(&self, font: &Font, color: &CGColor, s: &str, right: f64, y: f64, height: f64) -> f64 {
        let line = font.shape(s);
        let wide = width(&line);
        self.put(&line, font, color, right - wide, y, height);
        wide
    }

    /// Up to `count` lines, `step` apart, the last one cut with "…".
    #[expect(clippy::too_many_arguments)]
    pub fn paragraph(&self, font: &Font, color: &CGColor, s: &str, x: f64, y: f64, step: f64, wide: f64, count: usize) {
        let string = font.string(s);
        let end = s.encode_utf16().count() as isize;
        // SAFETY: the string outlives the typesetter, and every range below lies inside it.
        unsafe {
            let setter = CTTypesetter::with_attributed_string(&string);
            let mut start = 0;
            for n in 0..count {
                if start >= end {
                    break;
                }
                let top = y + step * n as f64;
                let fits = setter.suggest_line_break(start, wide);
                if n + 1 < count || start + fits >= end {
                    let line = setter.line(CFRange { location: start, length: fits });
                    self.mark(&self.1, &line, s, x, top, step);
                    self.put(&line, font, color, x, top, step);
                    start += fits;
                } else {
                    let rest = setter.line(CFRange { location: start, length: end - start });
                    if let Some(cut) = rest.truncated_line(wide, CTLineTruncationType::End, Some(&font.shape("\u{2026}"))) {
                        self.mark(&self.1, &cut, s, x, top, step);
                        self.put(&cut, font, color, x, top, step);
                    }
                }
            }
        }
    }

    /// How many lines the text takes at this width.
    pub fn lines(font: &Font, s: &str, wide: f64) -> usize {
        Self::end(font, s, wide).0
    }

    /// The least width with as many lines, so that no word stands alone in the last one.
    pub fn even(font: &Font, s: &str, wide: f64) -> f64 {
        let lines = Self::lines(font, s, wide);
        if lines < 2 { wide } else { narrowest(wide, |wide| Self::lines(font, s, wide) == lines) }
    }

    /// The same, and how wide the last of them is.
    pub fn end(font: &Font, s: &str, wide: f64) -> (usize, f64) {
        let end = s.encode_utf16().count() as isize;
        // SAFETY: the string outlives the typesetter, and every place lies inside it.
        unsafe {
            let setter = CTTypesetter::with_attributed_string(&font.string(s));
            let (mut at, mut lines, mut last) = (0, 0, 0.0);
            while at < end {
                let fits = setter.suggest_line_break(at, wide).max(1);
                if at + fits >= end {
                    last = width(&setter.line(CFRange { location: at, length: end - at }));
                }
                at += fits;
                lines += 1;
            }
            (lines.max(1), last)
        }
    }

    /// The symbol in the middle of this square, or the outline that fills it.
    pub fn icon(&self, icon: &Icon, x: f64, y: f64, size: f64, color: &CGColor) {
        let mask = symbol(icon.symbol, size);
        if self.later(rect(x, y, size, size), || {
            let (path, color, mask) = (Outline::new(&icon.path), kept(color), mask.clone());
            Box::new(move |pen, _| pen.stamp(mask.as_ref(), path.path(), x, y, size, &color))
        }) {
            return;
        }
        self.stamp(mask.as_ref(), &icon.path, x, y, size, color);
    }

    fn stamp(&self, mask: Option<&Mask>, path: &CGPath, x: f64, y: f64, size: f64, color: &CGColor) {
        if let Some((mask, wide, high)) = mask {
            // On whole points of light, or its lines would blur.
            let whole = |at: f64| (at * 2.0).round() / 2.0;
            CGContext::save_g_state(Some(&self.0));
            CGContext::translate_ctm(Some(&self.0), whole(x + (size - wide) / 2.0), whole(y + (size - high) / 2.0) + high);
            CGContext::scale_ctm(Some(&self.0), 1.0, -1.0);
            CGContext::clip_to_mask(Some(&self.0), rect(0.0, 0.0, *wide, *high), Some(mask));
            self.fill(rect(0.0, 0.0, *wide, *high), color);
            return CGContext::restore_g_state(Some(&self.0));
        }
        CGContext::save_g_state(Some(&self.0));
        CGContext::translate_ctm(Some(&self.0), x, y);
        CGContext::scale_ctm(Some(&self.0), size / Icon::BOX, size / Icon::BOX);
        self.color(color);
        CGContext::add_path(Some(&self.0), Some(path));
        CGContext::fill_path(Some(&self.0));
        CGContext::restore_g_state(Some(&self.0));
    }
}

fn kept(color: &CGColor) -> Color {
    // SAFETY: the reference is valid, and this counts one more that keeps it.
    unsafe { CFRetained::retain(color.into()) }
}

/// How much of each point a symbol covers, and its size.
type Mask = (CFRetained<CGImage>, f64, f64);

/// A symbol of macOS at this size. It is drawn once and then only coloured, because the system takes far longer for it than we do for a row.
fn symbol(name: &'static str, size: f64) -> Option<Mask> {
    struct Drawn(BTreeMap<(&'static str, u64), Option<Mask>>);
    // SAFETY: a picture never changes once it is made, and Apple allows it on several threads at once.
    unsafe impl Send for Drawn {}
    static DRAWN: Mutex<Drawn> = Mutex::new(Drawn(BTreeMap::new()));
    if name.is_empty() {
        return None;
    }
    let key = (name, size.to_bits());
    let known = DRAWN.lock().unwrap_or_else(PoisonError::into_inner).0.get(&key).cloned();
    known.unwrap_or_else(|| {
        if MainThreadMarker::new().is_none() {
            MISSED.set(true);
            return None;
        }
        let new = draw_symbol(name, size);
        DRAWN.lock().unwrap_or_else(PoisonError::into_inner).0.insert(key, new.clone());
        new
    })
}

fn draw_symbol(name: &str, size: f64) -> Option<Mask> {
    // SAFETY: a plain number that AppKit exports.
    let how = NSImageSymbolConfiguration::configurationWithPointSize_weight(size * 0.8, unsafe { NSFontWeightRegular });
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)?.imageWithSymbolConfiguration(&how)?;
    let (wide, high) = ((image.size().width * 2.0).ceil() as usize, (image.size().height * 2.0).ceil() as usize);
    let mut pixels = vec![0_u8; wide * high * 4];
    // SAFETY: the memory is as large as the numbers say and outlives the context.
    let to = unsafe {
        CGBitmapContextCreate(pixels.as_mut_ptr().cast(), wide, high, 8, wide * 4, CGColorSpace::with_name(Some(kCGColorSpaceSRGB)).as_deref(), CGImageAlphaInfo::PremultipliedLast.0)
    }?;
    CGContext::scale_ctm(Some(&to), 2.0, 2.0);
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&NSGraphicsContext::graphicsContextWithCGContext_flipped(&to, false)));
    image.drawInRect(rect(0.0, 0.0, image.size().width, image.size().height));
    NSGraphicsContext::restoreGraphicsState_class();
    drop(to);
    let mut cover: Vec<u8> = pixels.iter().skip(3).step_by(4).copied().collect();
    // SAFETY: as above. The picture made from it has a copy of its own.
    let mask = unsafe {
        CGBitmapContextCreate(cover.as_mut_ptr().cast(), wide, high, 8, wide, CGColorSpace::new_device_gray().as_deref(), CGImageAlphaInfo::None.0)
    }?;
    Some((CGBitmapContextCreateImage(Some(&mask))?, wide as f64 / 2.0, high as f64 / 2.0))
}

/// A picture of one's own, for whatever AppKit wants one for. It is drawn when it is shown, sharp on every screen.
pub fn picture(wide: f64, high: f64, paint: impl Fn(&Pen) + 'static) -> Retained<NSImage> {
    let draw = RcBlock::new(move |_area: NSRect| {
        if let Some(pen) = Pen::current() {
            paint(&pen);
        }
        Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(wide, high), true, &draw)
}
