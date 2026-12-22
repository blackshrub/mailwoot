//! Widths of words, kept for good, so that a word is measured once however many mails use it.
use foldhash::fast::FixedState;
use hashbrown::HashMap;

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

/// The letters of the system. `face` comes from `face()`.
pub trait Shape {
    fn line(&self, face: usize) -> Line;
    /// How wide the text is, in units of the typeface.
    fn width(&mut self, face: usize, text: &str) -> f32;
}

const FACES: usize = 12;

pub struct Fonts {
    pub faces: [Line; FACES],
    words: [HashMap<Box<str>, f32, FixedState>; FACES],
    spaces: [f32; FACES],
    shape: Box<dyn Shape>,
}

/// Family 0 has no serifs, 1 has them, and in 2 all letters are equally wide.
pub fn face(family: u8, bold: bool, italic: bool) -> usize {
    usize::from(family) * 4 + usize::from(bold) + usize::from(italic) * 2
}

impl Fonts {
    pub fn new(mut shape: Box<dyn Shape>) -> Self {
        Self { faces: std::array::from_fn(|face| shape.line(face)), words: Default::default(), spaces: std::array::from_fn(|face| shape.width(face, " ")), shape }
    }

    // shortcut: words are never forgotten, about 50 bytes each. Forget the older half once a mailbox shows this to matter.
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
}
