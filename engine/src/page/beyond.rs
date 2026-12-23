//! What WebKit knows and this engine does not draw. A mail that shows some of it goes to a browser, and is not shown wrong.
//! Here also stand the questions that a style sheet asks about whoever shows it, answered as WebKit on a Mac does.
use super::html::{Dom, Tag};
use super::style::number;

/// Properties that change what is seen, in the order of the alphabet and without `-webkit-`. The place of a name is its bit.
/// Shadows are not here yet, although we do not draw them: mails have them often, and one without its shadow still reads the same. They will be drawn.
const NAMES: [&str; 72] = [
    "all", "animation", "animation-name", "aspect-ratio", "backdrop-filter", "background-blend-mode", "background-clip", "background-origin", "border-image", "border-image-source", "bottom", "box-decoration-break",
    "box-reflect", "caption-side", "clip-path", "color-scheme", "column-count", "column-width", "columns", "content", "content-visibility", "empty-cells", "filter", "font-kerning", "font-size-adjust",
    "font-stretch", "font-variant", "font-variant-caps", "hyphens", "inset", "inset-block", "inset-block-end", "inset-block-start", "inset-inline", "inset-inline-end", "inset-inline-start", "left", "line-clamp",
    "list-style-image", "mask", "mask-image", "mix-blend-mode", "object-fit", "outline", "outline-style", "perspective", "right", "rotate", "scale", "shape-outside", "tab-size", "text-align-last", "text-emphasis",
    "text-emphasis-style", "text-fill-color", "text-indent", "text-justify", "text-overflow", "text-stroke", "text-stroke-width", "text-underline-offset", "text-underline-position", "text-wrap",
    "text-wrap-style", "top", "transform", "translate", "unicode-bidi", "white-space-collapse", "word-spacing", "writing-mode", "zoom",
];

/// What an element has that only a browser can draw, one bit for each property, so that a later rule can take it back.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Odd(u128);

impl Odd {
    /// A value that the engine cannot work out, in a property that it knows.
    pub const VALUE: u8 = 127;
    pub const DISPLAY: u8 = 126;
    pub const OUT: u8 = 125;
    /// Stands where it would stand anyway, and moved from there by `top` and the like.
    pub const MOVED: u8 = 124;
    pub const GROUND: u8 = 123;
    pub const LINES: u8 = 122;
    pub const RISE: u8 = 121;
    /// Can be moved about by hand when its content does not fit.
    pub const ROLLS: u8 = 120;

    pub fn set(&mut self, bit: u8, on: bool) {
        self.0 = self.0 & !(1 << bit) | (on as u128) << bit;
    }

    fn has(self, name: &str) -> bool {
        NAMES.binary_search(&name).is_ok_and(|at| self.0 >> at & 1 == 1)
    }

    /// Takes a property that the engine does not know. `name` has small letters and no `-webkit-`.
    pub fn take(&mut self, name: &str, value: &str) {
        if let Ok(at) = NAMES.binary_search(&name) {
            self.set(at as u8, is_seen(name, &value.to_ascii_lowercase()));
        }
    }

    /// Whether it shows. `clip` is whether what sticks out of the box is cut off, `cell` whether the box is one of a table.
    pub fn shows(mut self, clip: bool, cell: bool) -> bool {
        const SIDES: [&str; 11] = ["bottom", "inset", "inset-block", "inset-block-end", "inset-block-start", "inset-inline", "inset-inline-end", "inset-inline-start", "left", "right", "top"];
        if self.0 == 0 {
            return false;
        }
        let moved = self.0 >> Self::MOVED & 1 == 1 && SIDES.iter().any(|side| self.has(side));
        for name in SIDES.iter().chain(if clip { &[][..] } else { &["text-overflow"][..] }) {
            self.0 &= !(1 << NAMES.binary_search(name).unwrap_or(127));
        }
        self.set(Self::MOVED, moved);
        if cell {
            self.set(Self::RISE, false);
        }
        self.0 != 0
    }
}

fn is_seen(name: &str, value: &str) -> bool {
    if matches!(value, "none" | "normal" | "auto" | "initial" | "unset" | "revert" | "inherit" | "revert-layer") && name != "all" {
        return false;
    }
    let is_nothing = |word: &str| number(word.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%')) == Some(0.0);
    match name {
        "background-clip" => matches!(value, "text" | "content-box"),
        "background-origin" => value != "padding-box",
        "caption-side" => value == "bottom",
        "color-scheme" => value.contains("dark") && !value.contains("light"),
        "content-visibility" => value == "hidden",
        "empty-cells" => value == "hide",
        "font-kerning" => value == "none",
        "font-stretch" => value != "100%",
        "font-variant" | "font-variant-caps" => value.contains("caps"),
        "hyphens" => value == "auto",
        "object-fit" => value != "fill",
        // Without a kind of line there is none.
        "outline" | "outline-style" => ["solid", "dashed", "dotted", "double", "groove", "ridge", "inset", "outset"].iter().any(|kind| value.contains(kind)) && !value.split_ascii_whitespace().any(is_nothing),
        "tab-size" => value != "8",
        "text-overflow" => value.contains("ellipsis"),
        "text-wrap" | "text-wrap-style" => matches!(value, "balance" | "pretty" | "nowrap"),
        "unicode-bidi" => value.contains("override"),
        "white-space-collapse" => value != "collapse",
        "writing-mode" => !matches!(value, "horizontal-tb" | "lr-tb" | "lr" | "rl" | "rl-tb"),
        "zoom" => !matches!(value, "1" | "100%" | "1.0"),
        "box-decoration-break" => value == "clone",
        "bottom" | "left" | "right" | "top" | "text-indent" | "text-stroke-width" | "word-spacing" => !is_nothing(value),
        _ if name.starts_with("inset") => !value.split_ascii_whitespace().all(is_nothing),
        _ => true,
    }
}

/// Elements that only a browser draws. `None` is one that stands in no page before somebody opens it.
pub fn tag(d: &Dom, n: u32) -> Option<bool> {
    let a = |name: &str| d.attr(n, name);
    Some(match d.nodes[n as usize].tag {
        Tag::Input => return if a("type").is_some_and(|kind| kind.trim().eq_ignore_ascii_case("hidden")) { None } else { Some(true) },
        Tag::Dialog => return a("open").map(|_| true),
        Tag::Datalist | Tag::Rp => return None,
        Tag::Svg | Tag::Textarea | Tag::Button | Tag::Select | Tag::Progress | Tag::Meter | Tag::Marquee | Tag::Math | Tag::Ruby | Tag::Rt | Tag::Details | Tag::Fieldset | Tag::Bdo | Tag::Q => true,
        Tag::Img => a("usemap").is_some(),
        _ => false,
    })
}

/// Works out `and`, `or`, `not` and brackets. `leaf` answers one question, and says nothing when it does not know it.
fn judge(text: &str, deep: u8, leaf: &dyn Fn(&str) -> Option<bool>) -> Option<bool> {
    let text = text.trim();
    if deep > 16 {
        return None;
    }
    for (word, end) in [("and", false), ("or", true)] {
        let parts = split(text, word);
        if parts.len() > 1 {
            let all: Vec<_> = parts.iter().map(|part| judge(part, deep + 1, leaf)).collect();
            return if all.contains(&Some(end)) { Some(end) } else { all.into_iter().collect::<Option<Vec<_>>>().map(|_| !end) };
        }
    }
    if let Some(rest) = text.strip_prefix("not").filter(|rest| rest.starts_with([' ', '(', '\n', '\t'])) {
        return judge(rest, deep + 1, leaf).map(|is| !is);
    }
    match text.strip_prefix('(').and_then(|rest| rest.strip_suffix(')')) {
        Some(inside) if inside.trim_start().starts_with('(') || inside.trim_start().starts_with("not") => judge(inside, deep + 1, leaf),
        Some(inside) => leaf(inside.trim()),
        None => leaf(text),
    }
}

/// The parts between a word that stands in no bracket.
fn split<'a>(text: &'a str, word: &str) -> Vec<&'a str> {
    let (b, mut deep, mut from, mut out, mut at) = (text.as_bytes(), 0i32, 0, vec![], 0);
    while at < b.len() {
        match b[at] {
            b'(' => deep += 1,
            b')' => deep -= 1,
            _ if deep == 0
                && b[at..].starts_with(word.as_bytes())
                && at > 0
                && (b[at - 1].is_ascii_whitespace() || b[at - 1] == b')')
                && b.get(at + word.len()).is_some_and(|c| c.is_ascii_whitespace() || *c == b'(') =>
            {
                out.push(&text[from..at]);
                from = at + word.len();
                at = from;
                continue;
            }
            _ => {}
        }
        at += 1;
    }
    out.push(&text[from..]);
    out
}

/// Whether a style sheet for these screens is for a window that is `w` wide.
pub fn media(question: &str, w: f32) -> bool {
    let question = question.trim().to_ascii_lowercase();
    if question.is_empty() {
        return true;
    }
    super::style::cut_top(&question, b',').any(|one| {
        let one = one.trim();
        // In front of a kind of screen it turns the whole question around, and in front of a bracket only that.
        let (not, one) = one.strip_prefix("not ").filter(|rest| !rest.trim_start().starts_with('(')).map_or((false, one), |rest| (true, rest));
        judge(one.strip_prefix("only ").unwrap_or(one), 0, &|leaf| feature(leaf, w)).is_some_and(|is| is != not)
    })
}

fn feature(leaf: &str, w: f32) -> Option<bool> {
    // The window has no fixed height, because the mail is as high as it is. This stands for a common one.
    const HIGH: f32 = 900.0;
    const DOTS: f32 = 2.0;
    let size = |text: &str| {
        let text = text.trim();
        let end = text.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(text.len());
        let n = match text[..end].split_once('/') {
            Some((a, b)) => number(a.trim())? / number(b.trim())?,
            None => number(text[..end].trim())?,
        };
        Some(n * match &text[end..] {
            "" | "px" | "dppx" | "x" => 1.0,
            "em" | "rem" => 16.0,
            "pt" => 4.0 / 3.0,
            "in" => 96.0,
            "cm" => 96.0 / 2.54,
            "dpi" => 1.0 / 96.0,
            "dpcm" => 2.54 / 96.0,
            _ => return None,
        })
    };
    let own = |name: &str| {
        Some(match name {
            "width" | "device-width" => w,
            "height" | "device-height" => HIGH,
            "aspect-ratio" | "device-aspect-ratio" => w / HIGH,
            "resolution" | "device-pixel-ratio" => DOTS,
            "color" => 8.0,
            "color-index" | "monochrome" | "grid" => 0.0,
            _ => return None,
        })
    };
    if let Some(at) = leaf.find(['<', '>', '=']) {
        // `width <= 600px`, and `400px < width <= 600px`.
        let mut from = 0;
        let mut words = vec![];
        let mut signs = vec![];
        let mut sign = Some(at);
        while let Some(at) = sign {
            let long = leaf[at + 1..].starts_with('=') as usize;
            words.push(leaf[from..at].trim());
            signs.push(&leaf[at..=at + long]);
            from = at + 1 + long;
            sign = leaf[from..].find(['<', '>', '=']).map(|next| from + next);
        }
        words.push(leaf[from..].trim());
        let worth: Option<Vec<f32>> = words.iter().map(|word| own(word).or_else(|| size(word))).collect();
        let worth = worth?;
        return Some(signs.iter().enumerate().all(|(at, sign)| {
            let (a, b) = (worth[at], worth[at + 1]);
            match *sign {
                "<" => a < b,
                "<=" => a <= b,
                ">" => a > b,
                ">=" => a >= b,
                _ => a == b,
            }
        }));
    }
    let (name, value) = leaf.split_once(':').map_or((leaf, None), |(name, value)| (name.trim(), Some(value.trim())));
    let name = name.strip_prefix("-webkit-").unwrap_or(name);
    if let Some(value) = value {
        for (start, at_least) in [("min-", true), ("max-", false)] {
            if let Some(mine) = name.strip_prefix(start).and_then(own) {
                let asked = size(value)?;
                return Some(if at_least { mine >= asked } else { mine <= asked });
            }
        }
    }
    let is = |mine: &str| Some(value.map_or(!matches!(mine, "none" | "no-preference"), |value| value == mine));
    match name {
        "screen" | "all" => Some(true),
        "print" | "speech" | "tty" | "tv" | "handheld" | "projection" | "braille" | "embossed" | "aural" => Some(false),
        "prefers-color-scheme" => is("light"),
        "prefers-reduced-motion" | "prefers-contrast" | "prefers-reduced-transparency" => is("no-preference"),
        "hover" | "any-hover" => is("hover"),
        "pointer" | "any-pointer" => is("fine"),
        "forced-colors" | "inverted-colors" | "scripting" => is("none"),
        "color-gamut" => Some(value.is_none_or(|value| matches!(value, "srgb" | "p3"))),
        "orientation" => is("portrait"),
        "transform-3d" | "transform-2d" | "animation" | "transition" => Some(value.is_none_or(|value| value != "0")),
        "min--moz-device-pixel-ratio" => None,
        _ => {
            let mine = own(name)?;
            Some(match value {
                Some(value) => size(value)? == mine,
                None => mine != 0.0,
            })
        }
    }
}

/// Whether WebKit draws what an `@supports` asks for. Says nothing when only a browser can tell.
pub fn supports(question: &str) -> Option<bool> {
    judge(&question.trim().to_ascii_lowercase(), 0, &|leaf| {
        let (name, value) = leaf.split_once(':')?;
        let (name, value) = (name.trim(), value.trim());
        if name.contains('(') {
            return None;
        }
        let others = ["-ms-", "-moz-", "-o-", "mso-", "-khtml-"].iter().any(|start| name.starts_with(start) || value.starts_with(start));
        // Only on a phone.
        Some(!others && !value.is_empty() && !matches!(name, "-webkit-touch-callout" | "-webkit-overflow-scrolling"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_found() {
        assert!(NAMES.is_sorted() && NAMES.len() < Odd::ROLLS as usize);
        let shows = |list: &[(&str, &str)], moved: bool, clip: bool| {
            let mut odd = Odd::default();
            list.iter().for_each(|(name, value)| odd.take(name, value));
            odd.set(Odd::MOVED, moved);
            odd.shows(clip, false)
        };
        assert!(shows(&[("transform", "rotate(3deg)")], false, false));
        assert!(!shows(&[("transform", "rotate(3deg)"), ("transform", "None")], false, false));
        assert!(!shows(&[("outline", "0"), ("text-indent", "0px"), ("cursor", "pointer")], false, false));
        assert_eq!([shows(&[("top", "3px")], false, false), shows(&[("top", "3px")], true, false), shows(&[("top", "0")], true, false)], [false, true, false]);
        assert_eq!([shows(&[("text-overflow", "ellipsis")], false, false), shows(&[("text-overflow", "ellipsis")], false, true)], [false, true]);
    }

    #[test]
    fn questions_are_answered_as_webkit_does() {
        for (question, is) in [
            ("", true), ("screen", true), ("only screen and (max-width: 700px)", true), ("only screen and (max-width:699px)", false), ("print, (min-width:43em)", true), ("not print", true),
            ("not screen and (min-width:1px)", false), ("(width <= 700px)", true), ("(400px < width < 700px)", false), ("screen and (-webkit-min-device-pixel-ratio:0)", true), ("(-ms-high-contrast: none)", false),
            ("(min-width:1px) and (hover:hover)", true), ("(prefers-reduced-motion)", false), ("(prefers-reduced-motion: no-preference)", true), ("(prefers-color-scheme: dark)", false), ("not all and (monochrome)", true),
            ("(min-resolution: 192dpi)", true), ("not (unheard: of)", false),
        ] {
            assert_eq!(media(question, 700.0), is, "{question}");
        }
        for (question, is) in [
            ("(display: grid)", Some(true)), ("not (display:grid)", Some(false)), ("(-ms-ime-align:auto)", Some(false)), ("(display:grid) and (not (-moz-appearance:none))", Some(true)), ("selector(a > b)", None),
            ("((color:red) or (-ms-a:b))", Some(true)),
        ] {
            assert_eq!(supports(question), is, "{question}");
        }
        assert_eq!(supports(&"(".repeat(100_000)), None);
        assert_eq!(supports(&"not ".repeat(100_000)), None);
    }
}
