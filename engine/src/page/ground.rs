//! Pictures and colour runs behind a box, as CSS writes them.
use super::style::{Color, Len, color};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Fit {
    #[default]
    Own,
    Cover,
    Contain,
    /// Its own size, or as `Contain` when that is less.
    Less,
    Size(Len, Len),
}

/// Where a run of colours goes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    /// In degrees, clockwise from upwards.
    Turned(f32),
    Corner { right: bool, down: bool },
}
impl Way {
    /// The degrees in a box of this size. On the way to a corner, the two corners beside it have the colour of the middle.
    pub fn degrees(self, wide: f32, high: f32) -> f32 {
        let (right, down) = match self {
            Way::Turned(way) => return way,
            Way::Corner { right, down } => (right, down),
        };
        let off = high.atan2(wide).to_degrees();
        match (right, down) {
            (true, false) => off,
            (true, true) => 180.0 - off,
            (false, true) => 180.0 + off,
            (false, false) => 360.0 - off,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Kind {
    None,
    /// The address, as the mail writes it.
    Picture(String),
    /// The colours have their places from 0 to 1.
    Run(Way, Vec<(f32, Color)>),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Ground {
    pub kind: Kind,
    pub repeat: (bool, bool),
    pub at: (Len, Len),
    pub fit: Fit,
}

impl Default for Ground {
    fn default() -> Self {
        Self { kind: Kind::None, repeat: (true, true), at: (Len::Mix(0.0, 0.0), Len::Mix(0.0, 0.0)), fit: Fit::Own }
    }
}

/// The parts of a value between spaces or commas that are in no bracket and no quote.
pub fn parts(value: &str, on: u8) -> Vec<&str> {
    let (mut from, mut deep, mut quote, mut out) = (0, 0, 0, vec![]);
    for (at, c) in value.bytes().enumerate() {
        match c {
            b'"' | b'\'' if quote == 0 => quote = c,
            _ if quote != 0 => quote = if c == quote { 0 } else { quote },
            b'(' => deep += 1,
            b')' => deep -= 1,
            _ if deep == 0 && c == on => {
                out.push(value[from..at].trim());
                from = at + 1;
            }
            _ => {}
        }
    }
    out.push(value[from..].trim());
    out.retain(|part| !part.is_empty());
    out
}

fn place(word: &str, len: &impl Fn(&str) -> Option<Len>) -> Option<(Len, Option<bool>)> {
    Some(match word {
        "left" => (Len::Mix(0.0, 0.0), Some(true)),
        "right" => (Len::Mix(1.0, 0.0), Some(true)),
        "top" => (Len::Mix(0.0, 0.0), Some(false)),
        "bottom" => (Len::Mix(1.0, 0.0), Some(false)),
        "center" => (Len::Mix(0.5, 0.0), None),
        word => (len(word).filter(|len| *len != Len::Auto)?, None),
    })
}

impl Ground {
    /// Takes one of the `background` properties. Says no to what only a browser can draw.
    pub fn set(&mut self, name: &str, value: &str, len: impl Fn(&str) -> Option<Len>) -> bool {
        match name {
            "background-image" => return self.image(value),
            "background-repeat" => self.repeats(value),
            "background-position" => self.places(&parts(value, b' '), &len),
            "background-size" => self.fits(&parts(value, b' '), &len),
            _ => {
                *self = Self::default();
                let mut layers = parts(value, b',');
                let last = layers.pop().unwrap_or("");
                let words = parts(last, b' ');
                let mut good = layers.is_empty();
                let mut at = vec![];
                let mut size = None;
                for word in words {
                    let small = word.to_ascii_lowercase();
                    if small.starts_with("url(") || small.contains("gradient(") {
                        good &= self.image(word);
                    } else if small.starts_with("repeat") || small == "no-repeat" {
                        self.repeats(&small);
                    } else if small.contains('/') {
                        let (a, b) = word.split_once('/').unwrap_or_default();
                        at.extend(Some(a).filter(|a| !a.is_empty()));
                        size = Some(vec![b]);
                    } else if let Some(size) = &mut size {
                        size.push(word);
                    } else if place(&small, &len).is_some() {
                        at.push(word);
                    }
                }
                self.places(&at, &len);
                if let Some(size) = size {
                    self.fits(&size, &len);
                }
                return good;
            }
        }
        true
    }

    fn repeats(&mut self, value: &str) {
        let one = |word: &str| word != "no-repeat";
        let words = value.to_ascii_lowercase();
        let words: Vec<_> = words.split_ascii_whitespace().collect();
        self.repeat = match words[..] {
            ["repeat-x"] => (true, false),
            ["repeat-y"] => (false, true),
            [a, b, ..] => (one(a), one(b)),
            [a] => (one(a), one(a)),
            [] => (true, true),
        };
    }

    fn places(&mut self, words: &[&str], len: &impl Fn(&str) -> Option<Len>) {
        let found: Vec<_> = words.iter().take(2).filter_map(|word| place(&word.to_ascii_lowercase(), len)).collect();
        let middle = Len::Mix(0.5, 0.0);
        self.at = match found[..] {
            [(a, Some(false)), (b, _)] | [(b, _), (a, Some(true))] if found.len() == 2 && !matches!(found[0].1, Some(true)) => {
                if found[0].1 == Some(false) { (b, a) } else { (a, b) }
            }
            [(a, _), (b, _)] => (a, b),
            [(a, Some(false))] => (middle, a),
            [(a, _)] => (a, middle),
            _ => return,
        };
    }

    fn fits(&mut self, words: &[&str], len: &impl Fn(&str) -> Option<Len>) {
        self.fit = match words {
            [one, ..] if one.eq_ignore_ascii_case("cover") => Fit::Cover,
            [one, ..] if one.eq_ignore_ascii_case("contain") => Fit::Contain,
            [a, rest @ ..] => Fit::Size(len(a).unwrap_or(Len::Auto), rest.first().and_then(|b| len(b)).unwrap_or(Len::Auto)),
            [] => return,
        };
    }

    fn image(&mut self, value: &str) -> bool {
        let layers = parts(value, b',');
        let Some(value) = layers.last() else { return true };
        let small = value.to_ascii_lowercase();
        self.kind = Kind::None;
        if small.starts_with("url(") {
            let address = value[4..].trim_end_matches(')').trim().trim_matches(['"', '\'']).trim();
            // A quote can also be written for HTML, inside an attribute.
            let address = address.trim_start_matches("&quot;").trim_end_matches("&quot;").trim_start_matches("&#39;").trim_end_matches("&#39;");
            if !address.is_empty() {
                self.kind = Kind::Picture(address.into());
            }
            return layers.len() == 1;
        }
        if small.contains("gradient(") {
            return layers.len() == 1 && self.run(&small).is_some();
        }
        true
    }

    fn run(&mut self, value: &str) -> Option<()> {
        let inside = value.strip_prefix("linear-gradient(")?.strip_suffix(')')?;
        let mut stops = parts(inside, b',');
        let degrees = |text: &str| text.strip_suffix("deg")?.trim().parse::<f32>().ok().filter(|value| value.is_finite());
        let first = *stops.first()?;
        let mut way = Way::Turned(180.0);
        if let Some(turned) = degrees(first) {
            way = Way::Turned(turned);
            stops.remove(0);
        } else if let Some(to) = first.strip_prefix("to ") {
            let has = |side: &str| to.contains(side);
            way = match (has("top"), has("right"), has("bottom"), has("left")) {
                (true, false, false, false) => Way::Turned(0.0),
                (false, true, false, false) => Way::Turned(90.0),
                (false, false, false, true) => Way::Turned(270.0),
                (up, right, down, left) if up != down && right != left => Way::Corner { right, down },
                _ => Way::Turned(180.0),
            };
            stops.remove(0);
        }
        let mut colors: Vec<(Option<f32>, Color)> = vec![];
        for stop in stops {
            let words = parts(stop, b' ');
            let paint = color(words.first()?)?;
            let at = words.get(1).map(|at| at.strip_suffix('%').and_then(|at| at.parse::<f32>().ok().filter(|value| value.is_finite())).map(|at| at / 100.0));
            // A place in pixels depends on the size of the box.
            colors.push((match at { None => None, Some(at) => Some(at?) }, paint));
        }
        if colors.len() < 2 {
            return None;
        }
        let last = colors.len() - 1;
        colors[0].0.get_or_insert(0.0);
        colors[last].0.get_or_insert(1.0);
        let mut done: Vec<(f32, Color)> = Vec::with_capacity(colors.len());
        for at in 0..colors.len() {
            let place = colors[at].0.unwrap_or_else(|| {
                let (next, to) = colors[at..].iter().enumerate().find_map(|(n, stop)| Some((n, stop.0?))).unwrap_or((1, 1.0));
                let from = done.last().map_or(0.0, |stop| stop.0);
                from + (to - from) / (next + 1) as f32
            });
            let place = place.max(done.last().map_or(0.0, |stop| stop.0)).min(1.0);
            done.push((place, colors[at].1));
        }
        self.kind = Kind::Run(way, done);
        Some(())
    }

    /// Where the first picture stands in a box, and how large it is, for a picture of `own` size.
    pub fn area(&self, wide: f32, high: f32, own: (f32, f32)) -> (f32, f32, f32, f32) {
        let ratio = if own.0 > 0.0 { own.1 / own.0 } else { 0.0 };
        let (w, h) = match self.fit {
            Fit::Own => own,
            Fit::Less if own.0 <= wide && own.1 <= high => own,
            Fit::Cover | Fit::Contain | Fit::Less => {
                let by = (wide / own.0, high / own.1);
                let by = if self.fit == Fit::Cover { by.0.max(by.1) } else { by.0.min(by.1) };
                (own.0 * by, own.1 * by)
            }
            Fit::Size(a, b) => match (a.px(wide), b.px(high)) {
                (Some(w), Some(h)) => (w, h),
                (Some(w), None) => (w, w * ratio),
                (None, Some(h)) => (if ratio > 0.0 { h / ratio } else { own.0 }, h),
                (None, None) => own,
            },
        };
        let on = |at: Len, room: f32, size: f32| match at {
            Len::Mix(part, more) => part * (room - size) + more,
            at => at.px(room).unwrap_or(0.0),
        };
        (on(self.at.0, wide, w), on(self.at.1, high, h), w, h)
    }
}
