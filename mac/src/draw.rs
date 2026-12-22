//! Colours, fonts and drawing with Core Graphics and Core Text. Every view that uses this has its y axis pointing down.
use std::ptr::null;

use objc2::rc::Retained;
use objc2_app_kit::{NSFont, NSFontWeightBold, NSFontWeightRegular, NSFontWeightSemibold, NSGraphicsContext};
use objc2_core_foundation::{
    CFAttributedString, CFDictionary, CFNumber, CFRange, CFRetained, CFString, CFType, CGAffineTransform, CGPoint, CGRect, CGSize, kCFBooleanTrue,
};
use objc2_core_graphics::{CGColor, CGColorSpace, CGContext, CGGradient, CGGradientDrawingOptions, CGPath};
use objc2_core_text::{
    CTLine, CTLineTruncationType, CTTypesetter, kCTFontAttributeName, kCTForegroundColorFromContextAttributeName, kCTKernAttributeName,
};

use engine::words::marked;

use crate::icons::{Icon, Icons};

pub type Color = CFRetained<CGColor>;

pub fn rgba(hex: u32, alpha: f64) -> Color {
    let part = |shift: u32| f64::from(hex >> shift & 255) / 255.0;
    CGColor::new_srgb(part(16), part(8), part(0), alpha)
}

pub fn rgb(hex: u32) -> Color {
    rgba(hex, 1.0)
}

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
    CGRect::new(CGPoint::new(x, y), CGSize::new(w, h))
}

/// The light theme. Values come from Edison's style sheets and from the measurements in docs/edison-look.md.
pub struct Theme {
    pub white: Color,
    pub text: Color,
    pub accent: Color,
    pub on_accent: Color,
    /// For AppKit's own views.
    pub text_hex: u32,
    pub accent_hex: u32,
    pub grey: Color,
    pub light: Color,
    pub line: Color,
    pub selected: Color,
    pub mark: Color,
    /// Behind text that the person has chosen.
    pub chosen_text: Color,
    /// Names, previews and dates of the older mails of a conversation.
    pub older: Color,
    pub oldest: Color,
    pub pill: Color,
    /// Behind the word that some mails of a conversation are not shown.
    pub band: Color,
    pub flagged: Color,
    pub draft: Color,
    pub field: Color,
    pub place: Color,
    /// Behind a control under the pointer, and behind one that is held down.
    pub over: Color,
    pub down: Color,
    pub file: Color,
    /// A word at the bottom of the window, what is written on it, and its shadow.
    pub toast: Color,
    pub on_toast: Color,
    pub shade: Color,
    pub title: Font,
    pub strong: Font,
    pub plain: Font,
    pub preview: Font,
    pub side: Font,
    pub chosen: Font,
    pub swipe: Font,
    pub compose: Font,
    pub time: Font,
    pub count: Font,
    pub initial: Font,
    pub subject: Font,
    pub answer: Font,
    pub tag: Font,
    pub note: Font,
    /// What stands before a field.
    pub label: Font,
    pub icons: Icons,
}

thread_local! {
    static THEME: Theme = Theme::light();
}

pub fn themed<R>(f: impl FnOnce(&Theme) -> R) -> R {
    THEME.with(f)
}

impl Theme {
    fn light() -> Self {
        // SAFETY: these statics are plain numbers that AppKit exports.
        let (regular, half, bold) = unsafe { (NSFontWeightRegular, NSFontWeightSemibold, NSFontWeightBold) };
        Self {
            white: rgb(0xffffff),
            text: rgb(0x000000),
            accent: rgb(0x1293fd),
            on_accent: rgb(0xffffff),
            text_hex: 0x000000,
            accent_hex: 0x1293fd,
            grey: rgb(0x797d80),
            light: rgb(0xb6bdc2),
            line: rgb(0xe8ebed),
            selected: rgb(0xdfedf9),
            mark: rgb(0xffd41a),
            chosen_text: rgb(0xb3d7ff),
            older: rgb(0x656565),
            oldest: rgb(0xaeb0b2),
            pill: rgb(0xe7e7e7),
            band: rgb(0xe6f4ff),
            flagged: rgb(0xfd7e31),
            draft: rgb(0xff485f),
            field: rgb(0xf8f8fa),
            place: rgb(0x59656f),
            over: rgb(0xf3f4f5),
            down: rgb(0xe3e6e8),
            file: rgb(0x606060),
            toast: rgb(0x2b3034),
            on_toast: rgb(0xffffff),
            shade: rgba(0x000000, 0.25),
            title: Font::system(32.0, bold, 0.0),
            strong: Font::system(15.0, bold, 0.25),
            plain: Font::system(15.0, regular, 0.24),
            preview: Font::system(14.0, regular, 0.18),
            side: Font::system(14.0, regular, -0.25),
            chosen: Font::system(14.0, half, -0.25),
            swipe: Font::system(12.0, regular, 0.0),
            compose: Font::system(13.0, bold, -0.44),
            time: Font::system(12.0, regular, 0.0),
            count: Font::system(11.0, regular, 0.0),
            initial: Font::system(20.0, regular, 0.0),
            subject: Font::system(18.0, bold, -0.3),
            answer: Font::system(15.0, bold, -0.2),
            tag: Font::system(10.0, regular, -0.1),
            note: Font::system(14.0, regular, 0.0),
            label: Font::system(13.0, half, 0.0),
            icons: Icons::load(),
        }
    }
}

pub struct Font {
    attributes: CFRetained<CFDictionary<CFString, CFType>>,
    ascent: f64,
    descent: f64,
}

impl Font {
    /// Edison ships an older cut of the system font. `kern` is what makes a line as wide here as it is there.
    fn system(size: f64, weight: f64, kern: f64) -> Self {
        let font = NSFont::systemFontOfSize_weight(size, weight);
        // SAFETY: NSFont is toll-free bridged to CTFont, and every such object is a CFType.
        let as_cf: &CFType = unsafe { &*Retained::as_ptr(&font).cast() };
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
pub struct Pen(pub CFRetained<CGContext>, pub Vec<String>);

impl Pen {
    pub fn current() -> Option<Self> {
        Some(Self::on(NSGraphicsContext::currentContext()?.CGContext().into()))
    }

    /// Draws into any context whose y axis points down.
    pub fn on(to: CFRetained<CGContext>) -> Self {
        CGContext::set_text_matrix(Some(&to), CGAffineTransform { a: 1.0, b: 0.0, c: 0.0, d: -1.0, tx: 0.0, ty: 0.0 });
        Self(to, vec![])
    }

    fn color(&self, color: &CGColor) {
        CGContext::set_fill_color_with_color(Some(&self.0), Some(color));
    }

    pub fn fill(&self, area: CGRect, color: &CGColor) {
        self.color(color);
        CGContext::fill_rect(Some(&self.0), area);
    }

    pub fn disc(&self, area: CGRect, color: &CGColor) {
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
        self.color(color);
        self.shape(area, radius);
        CGContext::fill_path(Some(&self.0));
    }

    pub fn border(&self, area: CGRect, radius: f64, color: &CGColor) {
        CGContext::set_stroke_color_with_color(Some(&self.0), Some(color));
        CGContext::set_line_width(Some(&self.0), 1.0);
        self.shape(rect(area.origin.x + 0.5, area.origin.y + 0.5, area.size.width - 1.0, area.size.height - 1.0), radius);
        CGContext::stroke_path(Some(&self.0));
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
    fn mark(&self, line: &CTLine, text: &str, color: &CGColor, x: f64, y: f64, height: f64) {
        if self.1.is_empty() {
            return;
        }
        // SAFETY: the line is valid, and a null pointer means that the second offset is not wanted.
        let (shown, at) = unsafe { (line.string_range(), |n: isize| x + line.offset_for_string_index(n, std::ptr::null_mut())) };
        for (from, to) in marked(text, &self.1) {
            let (from, to) = ((from as isize).max(shown.location), (to as isize).min(shown.location + shown.length));
            if from < to {
                themed(|t| self.round(rect(at(from), y, at(to) - at(from), height), 3.0, &t.mark));
            }
        }
        self.color(color);
    }

    fn put(&self, line: &CTLine, font: &Font, x: f64, y: f64, height: f64) {
        CGContext::set_text_position(Some(&self.0), x, y + (height - font.ascent - font.descent) / 2.0 + font.ascent);
        // SAFETY: the context is the one of the view being drawn.
        unsafe { line.draw(&self.0) };
    }

    /// One line in a box `height` high from `y`, cut with "…" at `max`. Returns its width.
    #[expect(clippy::too_many_arguments)]
    pub fn text(&self, font: &Font, color: &CGColor, s: &str, x: f64, y: f64, height: f64, max: f64) -> f64 {
        self.color(color);
        let line = font.shape(s);
        let wide = width(&line);
        if wide <= max {
            self.mark(&line, s, color, x, y, height);
            self.put(&line, font, x, y, height);
            return wide;
        }
        // SAFETY: both lines are valid. None comes back when not even the mark fits.
        if let Some(cut) = unsafe { line.truncated_line(max, CTLineTruncationType::End, Some(&font.shape("\u{2026}"))) } {
            self.mark(&cut, s, color, x, y, height);
            self.put(&cut, font, x, y, height);
        }
        max
    }

    pub fn text_right(&self, font: &Font, color: &CGColor, s: &str, right: f64, y: f64, height: f64) -> f64 {
        self.color(color);
        let line = font.shape(s);
        let wide = width(&line);
        self.put(&line, font, right - wide, y, height);
        wide
    }

    /// Up to `count` lines, `step` apart, the last one cut with "…".
    #[expect(clippy::too_many_arguments)]
    pub fn paragraph(&self, font: &Font, color: &CGColor, s: &str, x: f64, y: f64, step: f64, wide: f64, count: usize) {
        self.color(color);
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
                    self.mark(&line, s, color, x, top, step);
                    self.put(&line, font, x, top, step);
                    start += fits;
                } else {
                    let rest = setter.line(CFRange { location: start, length: end - start });
                    if let Some(cut) = rest.truncated_line(wide, CTLineTruncationType::End, Some(&font.shape("\u{2026}"))) {
                        self.mark(&cut, s, color, x, top, step);
                        self.put(&cut, font, x, top, step);
                    }
                }
            }
        }
    }

    /// How many lines the text takes at this width.
    pub fn lines(font: &Font, s: &str, wide: f64) -> usize {
        let end = s.encode_utf16().count() as isize;
        // SAFETY: the string outlives the typesetter, and every place lies inside it.
        unsafe {
            let setter = CTTypesetter::with_attributed_string(&font.string(s));
            let (mut at, mut lines) = (0, 0);
            while at < end {
                at += setter.suggest_line_break(at, wide).max(1);
                lines += 1;
            }
            lines.max(1)
        }
    }

    pub fn icon(&self, icon: &Icon, x: f64, y: f64, size: f64, color: &CGColor) {
        CGContext::save_g_state(Some(&self.0));
        CGContext::translate_ctm(Some(&self.0), x, y);
        CGContext::scale_ctm(Some(&self.0), size / Icon::BOX, size / Icon::BOX);
        self.color(color);
        CGContext::add_path(Some(&self.0), Some(&icon.0));
        CGContext::fill_path(Some(&self.0));
        CGContext::restore_g_state(Some(&self.0));
    }
}
