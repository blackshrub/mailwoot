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
/// Follows the outline of a letter and gives it as straight pieces.
pub struct Trace<'a> {
    put: &'a mut dyn FnMut([f32; 4]),
    at: (f32, f32),
    start: (f32, f32),
}

impl<'a> Trace<'a> {
    pub fn new(put: &'a mut dyn FnMut([f32; 4])) -> Self {
        Self { put, at: (0.0, 0.0), start: (0.0, 0.0) }
    }

    pub fn go(&mut self, to: (f32, f32)) {
        (self.at, self.start) = (to, to);
    }

    pub fn line(&mut self, to: (f32, f32)) {
        (self.put)([self.at.0, self.at.1, to.0, to.1]);
        self.at = to;
    }

    pub fn curve(&mut self, a: (f32, f32), b: (f32, f32), to: (f32, f32)) {
        let from = self.at;
        for step in 1..=8 {
            let t = step as f32 / 8.0;
            let on = |p: f32, a: f32, b: f32, q: f32| p * (1.0 - t).powi(3) + 3.0 * a * t * (1.0 - t).powi(2) + 3.0 * b * t * t * (1.0 - t) + q * t.powi(3);
            self.line((on(from.0, a.0, b.0, to.0), on(from.1, a.1, b.1, to.1)));
        }
    }

    /// A curve with one point beside it.
    pub fn bend(&mut self, by: (f32, f32), to: (f32, f32)) {
        let near = |p: (f32, f32)| (p.0 + (by.0 - p.0) * 2.0 / 3.0, p.1 + (by.1 - p.1) * 2.0 / 3.0);
        self.curve(near(self.at), near(to), to);
    }

    pub fn close(&mut self) {
        self.line(self.start);
    }
}

pub trait Shape {
    /// Gets a typeface ready. From then on it is known by its number: the first one is 0, the next one 1, and so on.
    fn face(&mut self, face: Face) -> Line;
    /// How wide the text is, in units of the typeface.
    fn width(&mut self, face: usize, text: &str) -> f32;
    /// The outline of a letter in units of the typeface, counted upwards from the line that it stands on, as straight pieces from one place to the next.
    fn outline(&mut self, face: usize, letter: char, put: &mut dyn FnMut([f32; 4]));
    /// The last place in the first `most` bytes of a word where its language cuts it.
    fn cut(&mut self, _word: &str, _most: usize, _lang: &str) -> Option<usize> {
        None
    }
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
type Gaps = HashMap<Box<str>, Box<[(f32, f32, u32)]>, FixedState>;

pub struct Fonts {
    pub faces: Vec<Line>,
    keys: Vec<Face>,
    words: Vec<Words>,
    spaces: Vec<f32>,
    /// The outlines of the letters that go below the line, for the line under them.
    low: HashMap<(usize, char), Box<[[f32; 4]]>, FixedState>,
    /// Where the letters of a word cross such a line, by typeface and place of the line, and which letter it is.
    gaps: Vec<((usize, u32, u32), Gaps)>,
    last: usize,
    shape: Box<dyn Shape>,
    /// How many dots the screen has for each point: 2 on a Retina display. What is drawn begins and ends on a dot.
    pub dots: f32,
}

impl Fonts {
    pub fn new(shape: Box<dyn Shape>) -> Self {
        Self { faces: vec![], keys: vec![], words: vec![], spaces: vec![], low: HashMap::default(), gaps: vec![], last: 0, shape, dots: 1.0 }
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

    pub fn cut(&mut self, word: &str, most: usize, lang: &str) -> Option<usize> {
        self.shape.cut(word, most, lang).filter(|at| (1..=most).contains(at) && word.is_char_boundary(*at))
    }

    /// Where letters cross a line that begins so far below them and is so thick. Each letter crosses it once, from its first to its last place.
    pub fn crossed(&mut self, face: usize, size: f32, spacing: f32, text: &str, (down, thick): (f32, f32), put: &mut Vec<(f32, f32)>) {
        let k = size / self.faces[face].upem;
        let (high, low) = (-down / k, -(down + thick) / k);
        // Most letters end on the line, or go a little below it as an o does.
        let deep = |c: char| !c.is_ascii() || matches!(c, 'g' | 'j' | 'p' | 'q' | 'y' | 'Q' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '@' | '$' | '/' | '\\' | 'J' | 'f' | '_');
        if high > self.faces[face].up * 0.5 || !text.chars().any(deep) && down > 0.0 && down >= size * 0.04 {
            return;
        }
        let key = (face, high.to_bits(), low.to_bits());
        let place = self.gaps.iter().rposition(|(one, _)| *one == key).unwrap_or_else(|| {
            self.gaps.push((key, Gaps::default()));
            self.gaps.len() - 1
        });
        if !self.gaps[place].1.contains_key(text) {
            let all = self.crossing(face, text, high, low);
            self.gaps[place].1.insert(text.into(), all);
        }
        put.extend(self.gaps[place].1[text].iter().map(|(a, b, n)| (a * k + spacing * *n as f32, b * k + spacing * *n as f32)));
    }

    /// The same for one word, in the measure of the typeface.
    fn crossing(&mut self, face: usize, text: &str, high: f32, low: f32) -> Box<[(f32, f32, u32)]> {
        let mut out = vec![];
        for (n, (at, letter)) in text.char_indices().enumerate().filter(|(_, (_, letter))| !letter.is_whitespace()) {
            let shape = &mut self.shape;
            let lines = self.low.entry((face, letter)).or_insert_with(|| {
                let mut all = vec![];
                shape.outline(face, letter, &mut |line| all.push(line));
                all.into()
            });
            let (mut a, mut b) = (f32::MAX, f32::MIN);
            for [x0, y0, x1, y1] in lines.iter() {
                if y0.max(*y1) < low || y0.min(*y1) > high {
                    continue;
                }
                let on = |y: f32| if y0 == y1 { *x0 } else { x0 + (x1 - x0) * ((y - y0) / (y1 - y0)).clamp(0.0, 1.0) };
                for x in [on(low), on(high)] {
                    (a, b) = (a.min(x), b.max(x));
                }
            }
            if a <= b {
                let left = if at == 0 { 0.0 } else { self.shape.width(face, &text[..at]) };
                out.push((left + a, left + b, n as u32));
            }
        }
        out.into()
    }

    pub fn space(&self, face: usize) -> f32 {
        self.spaces[face]
    }

    /// Between two mails: forgets everything once it is more than a few megabytes, as after a mail made to fill the memory.
    pub fn tidy(&mut self) {
        if self.keys.len() > 200 || self.gaps.len() > 1000 || self.words.iter().map(Words::len).sum::<usize>() + self.gaps.iter().map(|(_, words)| words.len()).sum::<usize>() > 100_000 {
            self.shape.clear();
            self.low.clear();
            self.gaps.clear();
            (self.last, self.faces, self.keys, self.words, self.spaces) = (0, vec![], vec![], vec![], vec![]);
        }
    }
}
