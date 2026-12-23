//! Lengths that are worked out and colours in all the ways that CSS writes them.
use super::style::{Color, Len, number};

/// What `calc()` and its family give: a plain number, or a length with a share of the space around it.
#[derive(Clone, Copy, Debug)]
enum Worth {
    Plain(f32),
    Long(f32, f32),
}
use Worth::{Long, Plain};

struct Sum<'a> {
    left: &'a str,
    unit: &'a dyn Fn(&str) -> Option<Len>,
    deep: u8,
}

/// Works out `calc()`, `min()`, `max()` and `clamp()`. `unit` reads a single length.
pub fn sum(text: &str, unit: &dyn Fn(&str) -> Option<Len>) -> Option<Len> {
    let mut sum = Sum { left: text.trim(), unit, deep: 0 };
    let worth = sum.factor()?;
    match worth {
        _ if !sum.left.trim().is_empty() => None,
        Plain(n) => (n == 0.0).then_some(Len::Px(0.0)),
        Long(0.0, x) if !text.contains('%') => Some(Len::Px(x)),
        Long(share, x) => Some(Len::Mix(share, x)),
    }
}

impl Sum<'_> {
    fn skip(&mut self) {
        self.left = self.left.trim_start();
    }

    fn take(&mut self, sign: char) -> bool {
        self.skip();
        let rest = self.left.strip_prefix(sign);
        self.left = rest.unwrap_or(self.left);
        rest.is_some()
    }

    fn terms(&mut self) -> Option<Worth> {
        let mut all = self.term()?;
        loop {
            let sign = if self.take('+') { 1.0 } else if self.take('-') { -1.0 } else { return Some(all) };
            all = match (all, self.term()?) {
                (Plain(a), Plain(b)) => Plain(a + sign * b),
                (Long(p, x), Long(q, y)) => Long(p + sign * q, x + sign * y),
                _ => return None,
            };
        }
    }

    fn term(&mut self) -> Option<Worth> {
        let mut all = self.factor()?;
        loop {
            let times = self.take('*');
            if !times && !self.take('/') {
                return Some(all);
            }
            all = match (all, self.factor()?) {
                (Plain(a), Plain(b)) if times => Plain(a * b),
                (Long(p, x), Plain(n)) | (Plain(n), Long(p, x)) if times => Long(p * n, x * n),
                (Plain(a), Plain(b)) if b != 0.0 => Plain(a / b),
                (Long(p, x), Plain(n)) if n != 0.0 => Long(p / n, x / n),
                _ => return None,
            };
        }
    }

    fn factor(&mut self) -> Option<Worth> {
        self.skip();
        // A mail that opens brackets without end must not use up the stack.
        self.deep += 1;
        if self.deep > 32 {
            return None;
        }
        let end = self.left.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '%' | '-' | '+'))).unwrap_or(self.left.len());
        let (mut word, mut rest) = self.left.split_at(end);
        if let Some(open) = rest.strip_prefix('(') {
            self.left = open;
            let name = word.to_ascii_lowercase();
            let mut all = vec![self.terms()?];
            while self.take(',') {
                all.push(self.terms()?);
            }
            if !self.take(')') {
                return None;
            }
            self.deep -= 1;
            return match (name.as_str(), &all[..]) {
                ("" | "calc" | "-webkit-calc", [one]) => Some(*one),
                ("min", _) => all.into_iter().try_reduce_by(|a, b| Some(if is_less(a, b)? { a } else { b })),
                ("max", _) => all.into_iter().try_reduce_by(|a, b| Some(if is_less(a, b)? { b } else { a })),
                ("clamp", [low, mid, high]) => {
                    let mid = if is_less(*high, *mid)? { *high } else { *mid };
                    Some(if is_less(mid, *low)? { *low } else { mid })
                }
                _ => None,
            };
        }
        // `10px-2px` is no sum in CSS, and `1e3` is a number.
        if let Some(at) = word.char_indices().skip(1).find(|(at, c)| matches!(c, '+' | '-') && !word[..*at].ends_with(['e', 'E'])).map(|(at, _)| at) {
            (word, rest) = self.left.split_at(at);
        }
        self.left = rest;
        self.deep -= 1;
        match number(word) {
            Some(n) => Some(Plain(n)),
            None => match (self.unit)(word)? {
                Len::Px(x) => Some(Long(0.0, x)),
                Len::Mix(p, x) => Some(Long(p, x)),
                Len::Auto => None,
            },
        }
    }
}

/// Only what has the same share of the space around it can be compared before that is known.
fn is_less(a: Worth, b: Worth) -> Option<bool> {
    match (a, b) {
        (Plain(a), Plain(b)) => Some(a < b),
        (Long(p, x), Long(q, y)) if p == q => Some(x < y),
        (Long(p, x), Long(q, y)) if x == y => Some(p < q),
        _ => None,
    }
}

trait Reduce: Iterator<Item = Worth> + Sized {
    fn try_reduce_by(mut self, step: impl Fn(Worth, Worth) -> Option<Worth>) -> Option<Worth> {
        let first = self.next()?;
        self.try_fold(first, step)
    }
}
impl<I: Iterator<Item = Worth>> Reduce for I {}

/// The names of CSS, by their letters.
const NAMES: [(&str, u32); 148] = [
    ("aliceblue", 0xf0f8ff), ("antiquewhite", 0xfaebd7), ("aqua", 0x00ffff), ("aquamarine", 0x7fffd4), ("azure", 0xf0ffff), ("beige", 0xf5f5dc), ("bisque", 0xffe4c4), ("black", 0x000000),
    ("blanchedalmond", 0xffebcd), ("blue", 0x0000ff), ("blueviolet", 0x8a2be2), ("brown", 0xa52a2a), ("burlywood", 0xdeb887), ("cadetblue", 0x5f9ea0), ("chartreuse", 0x7fff00),
    ("chocolate", 0xd2691e), ("coral", 0xff7f50), ("cornflowerblue", 0x6495ed), ("cornsilk", 0xfff8dc), ("crimson", 0xdc143c), ("cyan", 0x00ffff), ("darkblue", 0x00008b),
    ("darkcyan", 0x008b8b), ("darkgoldenrod", 0xb8860b), ("darkgray", 0xa9a9a9), ("darkgreen", 0x006400), ("darkgrey", 0xa9a9a9), ("darkkhaki", 0xbdb76b), ("darkmagenta", 0x8b008b),
    ("darkolivegreen", 0x556b2f), ("darkorange", 0xff8c00), ("darkorchid", 0x9932cc), ("darkred", 0x8b0000), ("darksalmon", 0xe9967a), ("darkseagreen", 0x8fbc8f),
    ("darkslateblue", 0x483d8b), ("darkslategray", 0x2f4f4f), ("darkslategrey", 0x2f4f4f), ("darkturquoise", 0x00ced1), ("darkviolet", 0x9400d3), ("deeppink", 0xff1493),
    ("deepskyblue", 0x00bfff), ("dimgray", 0x696969), ("dimgrey", 0x696969), ("dodgerblue", 0x1e90ff), ("firebrick", 0xb22222), ("floralwhite", 0xfffaf0), ("forestgreen", 0x228b22),
    ("fuchsia", 0xff00ff), ("gainsboro", 0xdcdcdc), ("ghostwhite", 0xf8f8ff), ("gold", 0xffd700), ("goldenrod", 0xdaa520), ("gray", 0x808080), ("green", 0x008000),
    ("greenyellow", 0xadff2f), ("grey", 0x808080), ("honeydew", 0xf0fff0), ("hotpink", 0xff69b4), ("indianred", 0xcd5c5c), ("indigo", 0x4b0082), ("ivory", 0xfffff0), ("khaki", 0xf0e68c),
    ("lavender", 0xe6e6fa), ("lavenderblush", 0xfff0f5), ("lawngreen", 0x7cfc00), ("lemonchiffon", 0xfffacd), ("lightblue", 0xadd8e6), ("lightcoral", 0xf08080), ("lightcyan", 0xe0ffff),
    ("lightgoldenrodyellow", 0xfafad2), ("lightgray", 0xd3d3d3), ("lightgreen", 0x90ee90), ("lightgrey", 0xd3d3d3), ("lightpink", 0xffb6c1), ("lightsalmon", 0xffa07a),
    ("lightseagreen", 0x20b2aa), ("lightskyblue", 0x87cefa), ("lightslategray", 0x778899), ("lightslategrey", 0x778899), ("lightsteelblue", 0xb0c4de), ("lightyellow", 0xffffe0),
    ("lime", 0x00ff00), ("limegreen", 0x32cd32), ("linen", 0xfaf0e6), ("magenta", 0xff00ff), ("maroon", 0x800000), ("mediumaquamarine", 0x66cdaa), ("mediumblue", 0x0000cd),
    ("mediumorchid", 0xba55d3), ("mediumpurple", 0x9370db), ("mediumseagreen", 0x3cb371), ("mediumslateblue", 0x7b68ee), ("mediumspringgreen", 0x00fa9a), ("mediumturquoise", 0x48d1cc),
    ("mediumvioletred", 0xc71585), ("midnightblue", 0x191970), ("mintcream", 0xf5fffa), ("mistyrose", 0xffe4e1), ("moccasin", 0xffe4b5), ("navajowhite", 0xffdead), ("navy", 0x000080),
    ("oldlace", 0xfdf5e6), ("olive", 0x808000), ("olivedrab", 0x6b8e23), ("orange", 0xffa500), ("orangered", 0xff4500), ("orchid", 0xda70d6), ("palegoldenrod", 0xeee8aa),
    ("palegreen", 0x98fb98), ("paleturquoise", 0xafeeee), ("palevioletred", 0xdb7093), ("papayawhip", 0xffefd5), ("peachpuff", 0xffdab9), ("peru", 0xcd853f), ("pink", 0xffc0cb),
    ("plum", 0xdda0dd), ("powderblue", 0xb0e0e6), ("purple", 0x800080), ("rebeccapurple", 0x663399), ("red", 0xff0000), ("rosybrown", 0xbc8f8f), ("royalblue", 0x4169e1),
    ("saddlebrown", 0x8b4513), ("salmon", 0xfa8072), ("sandybrown", 0xf4a460), ("seagreen", 0x2e8b57), ("seashell", 0xfff5ee), ("sienna", 0xa0522d), ("silver", 0xc0c0c0),
    ("skyblue", 0x87ceeb), ("slateblue", 0x6a5acd), ("slategray", 0x708090), ("slategrey", 0x708090), ("snow", 0xfffafa), ("springgreen", 0x00ff7f), ("steelblue", 0x4682b4),
    ("tan", 0xd2b48c), ("teal", 0x008080), ("thistle", 0xd8bfd8), ("tomato", 0xff6347), ("turquoise", 0x40e0d0), ("violet", 0xee82ee), ("wheat", 0xf5deb3), ("white", 0xffffff),
    ("whitesmoke", 0xf5f5f5), ("yellow", 0xffff00), ("yellowgreen", 0x9acd32),
];

pub fn color(v: &str) -> Option<Color> {
    let v = v.trim();
    if let Some(h) = v.strip_prefix('#') {
        let x = |i: usize, n: usize| u8::from_str_radix(h.get(i..i + n)?, 16).ok().map(|c| if n == 1 { c * 17 } else { c });
        return match h.len() {
            3 | 4 => Some([x(0, 1)?, x(1, 1)?, x(2, 1)?, if h.len() == 4 { x(3, 1)? } else { 255 }]),
            6 | 8 => Some([x(0, 2)?, x(2, 2)?, x(4, 2)?, if h.len() == 8 { x(6, 2)? } else { 255 }]),
            _ => None,
        };
    }
    // The longest name has twenty letters, and no other word of a style has to be made small.
    let mut small = [0; 20];
    if let Some(name) = small.get_mut(..v.len()) {
        name.copy_from_slice(v.as_bytes());
        name.make_ascii_lowercase();
        if let Ok(at) = NAMES.binary_search_by(|(one, _)| one.as_bytes().cmp(name)) {
            let [_, r, g, b] = NAMES[at].1.to_be_bytes();
            return Some([r, g, b, 255]);
        }
        if name == b"transparent" {
            return Some([0; 4]);
        }
    }
    let (name, inside) = v.split_once('(')?;
    let inside = inside.trim_end().strip_suffix(')').unwrap_or(inside);
    if name.eq_ignore_ascii_case("light-dark") {
        // A mail is drawn as for a light window. The dark theme makes its own colours from that.
        return color(super::style::cut_top(inside, b',').next()?);
    }
    let words: Vec<&str> = inside.split([',', ' ', '/', '\t', '\n']).filter(|word| !word.is_empty()).collect();
    let name = name.trim().to_ascii_lowercase();
    let (space, words) = if name == "color" { words.split_first().map(|(space, rest)| (space.to_ascii_lowercase(), rest))? } else { (String::new(), &words[..]) };
    // `whole` is what 100% stands for.
    let read = |at: usize, whole: f32| -> Option<f32> {
        let word = words.get(at)?;
        match word.strip_suffix('%') {
            _ if word.eq_ignore_ascii_case("none") => Some(0.0),
            Some(share) => Some(number(share)? * whole / 100.0),
            None => number(word),
        }
    };
    let turn = || {
        let word = words.first()?.to_ascii_lowercase();
        let (n, whole) = [("deg", 360.0), ("grad", 400.0), ("rad", std::f32::consts::TAU), ("turn", 1.0)].iter().find_map(|(unit, whole)| Some((word.strip_suffix(unit)?, *whole))).unwrap_or((&word, 360.0));
        if n == "none" { Some(0.0) } else { Some((number(n)? / whole).rem_euclid(1.0) * 360.0) }
    };
    let [r, g, b] = match name.as_str() {
        "rgb" | "rgba" => [read(0, 255.0)? / 255.0, read(1, 255.0)? / 255.0, read(2, 255.0)? / 255.0],
        "hsl" | "hsla" => {
            let (h, s, l) = (turn()?, read(1, 100.0)?.clamp(0.0, 100.0) / 100.0, read(2, 100.0)?.clamp(0.0, 100.0) / 100.0);
            hue(h).map(|c| l + s * (c - 0.5) * (1.0 - (2.0 * l - 1.0).abs()))
        }
        "hwb" => {
            let (h, w, b) = (turn()?, read(1, 100.0)? / 100.0, read(2, 100.0)? / 100.0);
            if w + b >= 1.0 { [w / (w + b); 3] } else { hue(h).map(|c| c * (1.0 - w - b) + w) }
        }
        "lab" => lab(read(0, 100.0)?, read(1, 125.0)?, read(2, 125.0)?),
        "lch" => {
            let (c, h) = (read(1, 150.0)?, angle(words, 2)?);
            lab(read(0, 100.0)?, c * h.cos(), c * h.sin())
        }
        "oklab" => oklab(read(0, 1.0)?, read(1, 0.4)?, read(2, 0.4)?),
        "oklch" => {
            let (c, h) = (read(1, 0.4)?, angle(words, 2)?);
            oklab(read(0, 1.0)?, c * h.cos(), c * h.sin())
        }
        "color" => {
            let own = [read(0, 1.0)?, read(1, 1.0)?, read(2, 1.0)?];
            match space.as_str() {
                "srgb" => own,
                "srgb-linear" => own.map(curve),
                "display-p3" => {
                    let [r, g, b] = own.map(straight);
                    [1.224_94 * r - 0.224_94 * g, -0.042_06 * r + 1.042_06 * g, -0.019_64 * r - 0.078_64 * g + 1.098_28 * b].map(curve)
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    let part = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    let through = if words.len() > 3 { read(3, 1.0)? } else { 1.0 };
    Some([part(r), part(g), part(b), part(through)])
}

fn angle(words: &[&str], at: usize) -> Option<f32> {
    let word = words.get(at)?.to_ascii_lowercase();
    if word == "none" {
        return Some(0.0);
    }
    match word.strip_suffix("turn") {
        Some(n) => Some(number(n)? * std::f32::consts::TAU),
        None => Some(number(word.trim_end_matches("deg"))?.to_radians()),
    }
}

fn hue(h: f32) -> [f32; 3] {
    [0.0, 240.0, 120.0].map(|from| (((h + from) % 360.0 / 60.0 - 3.0).abs() - 1.0).clamp(0.0, 1.0))
}

/// From light to the numbers of sRGB, and back.
fn curve(x: f32) -> f32 {
    if x <= 0.003_130_8 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }
}
fn straight(x: f32) -> f32 {
    if x <= 0.040_45 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
}

fn oklab(l: f32, a: f32, b: f32) -> [f32; 3] {
    let [l, m, s] = [l + 0.396_337_78 * a + 0.215_803_76 * b, l - 0.105_561_346 * a - 0.063_854_17 * b, l - 0.089_484_18 * a - 1.291_485_5 * b].map(|x| x * x * x);
    [4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s, -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s, -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s].map(curve)
}

fn lab(l: f32, a: f32, b: f32) -> [f32; 3] {
    let y = (l + 16.0) / 116.0;
    let back = |t: f32| if t > 6.0 / 29.0 { t * t * t } else { (116.0 * t - 16.0) * 27.0 / 24_389.0 };
    // White as it is in print, brought to the white of a screen.
    let (x, y, z) = (0.964_22 * back(y + a / 500.0), back(y), 0.825_21 * back(y - b / 200.0));
    [3.134_136 * x - 1.617_386 * y - 0.490_662_2 * z, -0.978_795_5 * x + 1.916_254_3 * y + 0.033_442_87 * z, 0.071_955_4 * x - 0.228_976_8 * y + 1.405_386 * z].map(curve)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums() {
        let unit = |word: &str| {
            let end = word.find(|c: char| c.is_ascii_alphabetic() || c == '%')?;
            let n = number(&word[..end])?;
            Some(if &word[end..] == "%" { Len::Mix(n / 100.0, 0.0) } else { Len::Px(n) })
        };
        let sum = |text| sum(text, &unit);
        assert_eq!(sum("calc(100% - 2 * (10px + 5px))"), Some(Len::Mix(1.0, -30.0)));
        assert_eq!(sum("calc(100px/4 + 1px)"), Some(Len::Px(26.0)));
        assert_eq!(sum("clamp(10px, 50px, calc(20px + 5px))"), Some(Len::Px(25.0)));
        assert_eq!(sum("max(1px, 2px, 3px)"), Some(Len::Px(3.0)));
        assert_eq!(sum("min(50%, 20%)"), Some(Len::Mix(0.2, 0.0)));
        // How wide the space is does not stand here, and nonsense stays nonsense.
        for bad in ["min(100%, 600px)", "calc(1px + 2)", "calc(1px", "calc(1px) 2px", "calc()", "calc(1px * 2px)", "blur(2px)"] {
            assert_eq!(sum(bad), None, "{bad}");
        }
        assert_eq!(sum(&"calc(".repeat(100_000)), None);
    }

    #[test]
    fn colors() {
        assert!(NAMES.is_sorted_by(|a, b| a.0 < b.0));
        for (text, is) in [
            ("RebeccaPurple", [102, 51, 153, 255]), ("transparent", [0; 4]), ("#0f08", [0, 255, 0, 136]), ("rgb(255 0 0 / 50%)", [255, 0, 0, 128]), ("rgba(1,2,3,.5)", [1, 2, 3, 128]),
            ("hsl(120, 100%, 25%)", [0, 128, 0, 255]), ("hsl(.5turn 100% 50%)", [0, 255, 255, 255]), ("hwb(0 0% 0%)", [255, 0, 0, 255]), ("oklch(0.628 0.2577 29.23)", [255, 0, 0, 255]),
            ("oklab(1 0 0)", [255; 4]), ("lab(100 0 0)", [255; 4]), ("color(srgb 0 0.5 1)", [0, 128, 255, 255]), ("light-dark(rgb(1, 2, 3), white)", [1, 2, 3, 255]),
        ] {
            let found = color(text).unwrap_or_else(|| panic!("{text}"));
            assert!(found.iter().zip(is).all(|(a, b): (&u8, u8)| a.abs_diff(b) <= 1), "{text} is {found:?}");
        }
        for bad in ["", "solid", "#12", "rgb(1,2)", "color-mix(in srgb, red, blue)", "a name that is longer than all"] {
            assert_eq!(color(bad), None, "{bad}");
        }
    }
}
