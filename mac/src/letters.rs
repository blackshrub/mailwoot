//! The letters of macOS for the page engine: it asks how wide words are, on its own thread, and the window draws with the same typefaces.
use std::sync::{Mutex, PoisonError};

use engine::page::text::{FAMILIES, Face, Line, SYSTEM, Shape};
use objc2_core_foundation::{CFAttributedString, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, kCFBooleanTrue};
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

/// Measures for one thread.
#[derive(Default)]
pub struct Letters(Vec<CFRetained<CTFont>>);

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
        self.0.push(font);
        Line { upem: size, up, down, gap, x }
    }

    fn width(&mut self, face: usize, text: &str) -> f32 {
        // SAFETY: null pointers mean that these values are not wanted.
        shape(&self.0[face], text, 0.0).map_or(0.0, |line| unsafe { line.typographic_bounds(std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) as f32 })
    }

    fn clear(&mut self) {
        self.0.clear();
    }
}
