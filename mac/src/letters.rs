//! The letters of macOS for the page engine: it asks how wide words are, on its own thread, and the window draws with the same typefaces.
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::{Mutex, PoisonError};

use engine::page::text::{FAMILIES, Face, Fonts, Line, SYSTEM, Shape, Trace};
use objc2::MainThreadMarker;
use objc2_app_kit::NSScreen;
use objc2_core_foundation::{CFAttributedString, CFBoolean, CFDictionary, CFLocale, CFNumber, CFRange, CFRetained, CFString, CFType, kCFBooleanTrue};
use objc2_core_graphics::{CGPath, CGPathElement, CGPathElementType};
use objc2_core_text::{
    CTFont, CTFontSymbolicTraits, CTFontUIFontType, CTLine, kCTFontAttributeName, kCTForegroundColorFromContextAttributeName, kCTKernAttributeName,
};

/// What macOS calls the names in `FAMILIES`.
const NAMES: [&str; FAMILIES.len()] = [
    "Helvetica", "Times", "Menlo", "", "Arial", "Helvetica Neue", "Verdana", "Georgia", "Tahoma", "Trebuchet MS", "Courier New", "Times New Roman",
    "Lucida Grande", "Palatino", "Menlo", "Monaco", "Avenir Next", "Avenir", "Gill Sans", "Futura", "Optima", "Arial Black", "Impact", "Comic Sans MS",
    "Baskerville", "Didot", "American Typewriter", "Arial Narrow", "Geneva",
];
/// Widths are measured at this size and scaled, except for the typeface of the system.
const SIZE: f32 = 100.0;

fn make(face: Face) -> CFRetained<CTFont> {
    let size = f64::from(face.size);
    let mut traits = CTFontSymbolicTraits::empty();
    traits.set(CTFontSymbolicTraits::TraitItalic, face.italic);
    // SAFETY: plain calls with valid names; null means no transform.
    unsafe {
        let plain = if face.family == SYSTEM {
            let kind = if face.bold { CTFontUIFontType::EmphasizedSystem } else { CTFontUIFontType::System };
            CTFont::new_ui_font_for_language(kind, size, None)
        } else {
            None
        };
        let plain = plain.unwrap_or_else(|| {
            traits.set(CTFontSymbolicTraits::TraitBold, face.bold);
            CTFont::with_name(&CFString::from_static_str(NAMES[face.family as usize]), size, std::ptr::null())
        });
        if traits.is_empty() {
            return plain;
        }
        plain.copy_with_symbolic_traits(size, std::ptr::null(), traits, traits).unwrap_or(plain)
    }
}

/// A typeface never changes, so every thread may use the same one.
struct Font(CFRetained<CTFont>);

// SAFETY: Apple's Core Text guide says that font objects may be used by several threads at once.
unsafe impl Send for Font {}

static FONTS: Mutex<Vec<(Face, Font)>> = Mutex::new(vec![]);

/// The typeface at the size that is drawn.
fn font(face: Face) -> CFRetained<CTFont> {
    let mut fonts = FONTS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, font)) = fonts.iter().find(|(one, _)| *one == face) {
        return font.0.clone();
    }
    if fonts.len() > 300 {
        fonts.clear();
    }
    let font = make(face);
    fonts.push((face, Font(font.clone())));
    font
}

fn shape(font: &CTFont, text: &str, spacing: f64) -> Option<CFRetained<CTLine>> {
    // SAFETY: the keys go with the types that Core Text asks for.
    unsafe {
        let yes: &CFBoolean = kCFBooleanTrue?;
        let kern = CFNumber::new_f64(spacing);
        let (keys, values): (&[&CFString], &[&CFType]) = (
            &[kCTFontAttributeName, kCTForegroundColorFromContextAttributeName, kCTKernAttributeName], &[font.as_ref(), yes.as_ref(), kern.as_ref()],
        );
        // Without a number for the space between letters, Core Text sets them as the typeface wants.
        let keep = if spacing == 0.0 { 2 } else { 3 };
        let how = CFDictionary::from_slices(&keys[..keep], &values[..keep]);
        let string = CFAttributedString::new(None, Some(&CFString::from_str(text)), Some(how.as_opaque()))?;
        Some(CTLine::with_attributed_string(&string))
    }
}

/// A run of a mail, ready to be drawn.
pub fn line(face: Face, text: &str, spacing: f32) -> Option<CFRetained<CTLine>> {
    shape(&font(face), text, f64::from(spacing))
}

/// Gives one piece of an outline to the `Trace` behind `to`.
unsafe extern "C-unwind" fn follow(to: *mut c_void, piece: NonNull<CGPathElement>) {
    // SAFETY: `outline` hands over a `Trace` that nothing else uses, and Core Graphics a piece with as many points as its kind has.
    unsafe {
        let (trace, piece) = (&mut *to.cast::<Trace>(), piece.as_ref());
        let at = |n: usize| {
            let point = piece.points.add(n).read();
            (point.x as f32, point.y as f32)
        };
        match piece.r#type {
            CGPathElementType::MoveToPoint => trace.go(at(0)),
            CGPathElementType::AddLineToPoint => trace.line(at(0)),
            CGPathElementType::AddQuadCurveToPoint => trace.bend(at(0), at(1)),
            CGPathElementType::AddCurveToPoint => trace.curve(at(0), at(1), at(2)),
            _ => trace.close(),
        }
    }
}

/// The letters for pages that stand on a screen. Lines keep half points where every screen of this Mac can show them.
pub fn fonts() -> Fonts {
    let mut fonts = Fonts::new(Box::new(Letters::default()));
    fonts.dots = MainThreadMarker::new().map_or(1.0, |mtm| NSScreen::screens(mtm).to_vec().iter().map(|screen| screen.backingScaleFactor() as f32).reduce(f32::min).unwrap_or(1.0));
    fonts
}

/// Measures for one thread.
#[derive(Default)]
pub struct Letters {
    faces: Vec<CFRetained<CTFont>>,
    /// The last language that was asked for, if macOS knows how to cut its words.
    language: Option<(String, Option<CFRetained<CFLocale>>)>,
}

impl Shape for Letters {
    fn face(&mut self, face: Face) -> Line {
        let size = if face.family == SYSTEM { face.size.clamp(1.0, 500.0) } else { SIZE };
        let font = make(Face { size, ..face });
        // SAFETY: the font is valid.
        let (mut up, down, gap, x) = unsafe { (font.ascent() as f32, font.descent() as f32, font.leading() as f32, font.x_height() as f32) };
        // Browsers on a Mac give these three more room above, because other systems have higher letters under the same names.
        if matches!(NAMES[face.family as usize], "Helvetica" | "Times" | "Courier") {
            up += (up + down) * 0.15;
        }
        self.faces.push(font);
        Line { upem: size, up, down, gap, x }
    }

    fn width(&mut self, face: usize, text: &str) -> f32 {
        // SAFETY: null pointers mean that these values are not wanted.
        shape(&self.faces[face], text, 0.0).map_or(0.0, |line| unsafe { line.typographic_bounds(std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) as f32 })
    }

    fn outline(&mut self, face: usize, letter: char, put: &mut dyn FnMut([f32; 4])) {
        let (mut units, mut glyphs) = ([0_u16; 2], [0_u16; 2]);
        let count = letter.encode_utf16(&mut units).len() as isize;
        let mut trace = Trace::new(put);
        // SAFETY: both lists hold as many as `count` says, null means no transform, and `follow` gets the `Trace` that it expects, which outlives the call.
        unsafe {
            if !self.faces[face].glyphs_for_characters(NonNull::from(&mut units).cast(), NonNull::from(&mut glyphs).cast(), count) {
                return;
            }
            let path = self.faces[face].path_for_glyph(glyphs[0], std::ptr::null());
            CGPath::apply(path.as_deref(), (&raw mut trace).cast(), Some(follow));
        }
    }

    fn cut(&mut self, word: &str, most: usize, lang: &str) -> Option<usize> {
        if self.language.as_ref().is_none_or(|(known, _)| known != lang) {
            let place = CFLocale::new(None, Some(&CFString::from_str(lang))).filter(|place| CFString::is_hyphenation_available_for_locale(Some(place)));
            self.language = Some((lang.to_owned(), place));
        }
        let place = self.language.as_ref()?.1.as_ref()?;
        let units = |text: &str| text.encode_utf16().count() as isize;
        let (all, before) = (units(word), units(&word[..most]) + 1);
        // SAFETY: the range is the whole word, and null means that the sign for the cut is not wanted.
        let at = unsafe { CFString::from_str(word).hyphenation_location_before_index(before.min(all), CFRange { location: 0, length: all }, 0, Some(place), std::ptr::null_mut()) };
        let mut count = 0;
        word.char_indices().find_map(|(byte, letter)| {
            let here = count;
            count += letter.len_utf16() as isize;
            (here == at && at > 0).then_some(byte)
        })
    }

    fn clear(&mut self) {
        self.faces.clear();
    }
}
