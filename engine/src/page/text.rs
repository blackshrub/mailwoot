//! Widths of words, kept for good, so that a word is measured once however many mails use it.
use foldhash::fast::FixedState;
use hashbrown::HashMap;

/// The typefaces that a Mac has and that mails name, with what stands in for them elsewhere: 0 without serifs, 1 with them, 2 with equally wide letters.
pub const FAMILIES: [(&str, u8); 29] = [
    ("sans-serif", 0), ("serif", 1), ("monospace", 2), ("-apple-system", 0), ("arial", 0), ("helvetica neue", 0), ("verdana", 0), ("georgia", 1),
    ("tahoma", 0), ("trebuchet ms", 0), ("courier new", 2), ("times new roman", 1), ("lucida grande", 0), ("palatino", 1), ("menlo", 2),
    ("monaco", 2), ("avenir next", 0), ("avenir", 0), ("gill sans", 0), ("futura", 0), ("optima", 0), ("arial black", 0), ("impact", 0),
    ("comic sans ms", 0), ("baskerville", 1), ("didot", 1), ("american typewriter", 1), ("arial narrow", 0), ("geneva", 0),
];
/// The typeface of the system itself, the only one whose letters have another shape at every size.
pub const SYSTEM: u8 = 3;

/// The number in `FAMILIES` of the first name that a Mac knows.
pub fn family(names: &str) -> Option<u8> {
    let names = names.to_ascii_lowercase();
    let each = || names.split(',').map(|name| name.trim().trim_start_matches("&quot;").trim_end_matches("&quot;").trim_start_matches("&#39;").trim_end_matches("&#39;").trim_matches(['"', '\'']).trim());
    let known = each().find_map(|name| {
        let name = match name {
            "helvetica" => "sans-serif",
            "times" => "serif",
            "courier" => "monospace",
            "blinkmacsystemfont" | "system-ui" | "ui-sans-serif" | ".sfnstext-regular" | "san francisco" | "sf pro text" | "sf pro display" => "-apple-system",
            "palatino linotype" | "book antiqua" => "palatino",
            "lucida sans unicode" | "lucida sans" => "lucida grande",
            "sfmono-regular" | "ui-monospace" | "consolas" | "sf mono" => "menlo",
            "ui-serif" | "cambria" => "georgia",
            name => name,
        };
        FAMILIES.iter().position(|(one, _)| *one == name).map(|at| at as u8)
    });
    // None of them is on a Mac, but a name often says what kind of letters it has.
    known.or_else(|| {
        let first = each().next()?;
        ["mono", "sans", "serif"].iter().zip([2, 0, 1]).find(|(kind, _)| first.contains(**kind)).map(|(_, at)| at)
    })
}

/// The measures of a typeface, in its own units.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub upem: f32,
    pub up: f32,
    pub down: f32,
    pub gap: f32,
    /// The height of the letter x.
    pub x: f32,
}

/// The letters of the system.
pub trait Shape {
    /// Gets a typeface ready. From then on it is known by its number: the first one is 0, the next one 1, and so on.
    fn face(&mut self, face: Face) -> Line;
    /// How wide the text is, in units of the typeface.
    fn width(&mut self, face: usize, text: &str) -> f32;
    /// Every typeface is given up, and numbers begin at 0 again.
    fn clear(&mut self);
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Face {
    pub family: u8,
    pub bold: bool,
    pub italic: bool,
    /// Only for `SYSTEM`. For the others one typeface serves all sizes.
    pub size: f32,
}

type Words = HashMap<Box<str>, f32, FixedState>;

pub struct Fonts {
    pub faces: Vec<Line>,
    keys: Vec<Face>,
    words: Vec<Words>,
    spaces: Vec<f32>,
    last: usize,
    shape: Box<dyn Shape>,
}

impl Fonts {
    pub fn new(shape: Box<dyn Shape>) -> Self {
        Self { faces: vec![], keys: vec![], words: vec![], spaces: vec![], last: 0, shape }
    }

    #[inline]
    pub fn find(&mut self, family: u8, bold: bool, italic: bool, size: f32) -> usize {
        let face = Face { family, bold, italic, size: if family == SYSTEM { size } else { 0.0 } };
        if self.keys.get(self.last) != Some(&face) {
            self.last = self.keys.iter().position(|one| *one == face).unwrap_or_else(|| {
                self.faces.push(self.shape.face(face));
                self.keys.push(face);
                self.words.push(Words::default());
                self.spaces.push(self.shape.width(self.keys.len() - 1, " "));
                self.keys.len() - 1
            });
        }
        self.last
    }

    #[inline]
    pub fn width(&mut self, face: usize, text: &str) -> f32 {
        if let Some(width) = self.words[face].get(text) {
            return *width;
        }
        let width = self.shape.width(face, text);
        self.words[face].insert(text.into(), width);
        width
    }

    pub fn space(&self, face: usize) -> f32 {
        self.spaces[face]
    }

    /// Between two mails: forgets everything once it is more than a few megabytes, as after a mail made to fill the memory.
    pub fn tidy(&mut self) {
        if self.keys.len() > 200 || self.words.iter().map(Words::len).sum::<usize>() > 100_000 {
            self.shape.clear();
            (self.last, self.faces, self.keys, self.words, self.spaces) = (0, vec![], vec![], vec![], vec![]);
        }
    }
}
