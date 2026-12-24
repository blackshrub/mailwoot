//! The CSS that mail uses, and the style of each node. What the engine does not know makes `unsure`, so that a browser can take over.
use super::beyond::{self, Odd};
use super::frame::{Shadow, Stroke};
use super::ground::{Fit, Ground, Kind};
use super::html::{Dom, NONE, Tag};
use super::text::family;
pub use super::values::color;
use foldhash::fast::FixedState;
use hashbrown::HashMap;

/// No length is larger, as in a browser. A mail that asks for more would otherwise end up endlessly high, and no window can hold that.
pub const MOST: f32 = 33_554_432.0;
/// The same for letters.
const TALLEST: f32 = 10_000.0;

fn most(value: f32) -> f32 {
    value.clamp(-MOST, MOST)
}

/// A number as a mail may write it. `inf` and `nan` are words there.
pub(super) fn number(text: &str) -> Option<f32> {
    text.parse::<f32>().ok().filter(|value| value.is_finite()).map(most)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Len {
    Auto,
    Px(f32),
    Mix(f32, f32),
}
/// WebKit counts lengths in parts of 1/64, and what is left over falls away.
fn steps(v: f32) -> f32 {
    (v * 64.0).trunc() / 64.0
}
impl Len {
    pub fn px(self, of: f32) -> Option<f32> {
        match self {
            Len::Auto => None,
            Len::Px(v) => Some(steps(v)),
            Len::Mix(p, v) => Some(steps(most(p * of + v))),
        }
    }
    pub fn or0(self, of: f32) -> f32 {
        self.px(of).unwrap_or(0.0)
    }
    pub fn fixed(self) -> Option<f32> {
        if let Len::Px(v) = self { Some(v) } else { None }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Display {
    None,
    Inline,
    Block,
    InlineBlock,
    Table,
    InlineTable,
    Group,
    Row,
    Cell,
    Flex,
    InlineFlex,
    ListItem,
    Caption,
    Column,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    Start,
    Left,
    Right,
    Center,
    Justify,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VAlign {
    Baseline,
    Top,
    Middle,
    Bottom,
    Sub,
    Super,
    TextTop,
    TextBottom,
    /// The middle stands on the line of the letters.
    Half,
    /// Higher than the others by `Style::rise`.
    Rise,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum White {
    Normal,
    Nowrap,
    Pre,
    PreWrap,
    PreLine,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LineH {
    Normal,
    Num(f32),
    Px(f32),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Just {
    Start,
    End,
    Center,
    Between,
    Around,
    Evenly,
    Stretch,
    Auto,
}
pub type Color = [u8; 4];
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub display: Display,
    pub float: i8,
    pub clear: u8,
    pub out: bool,
    pub hidden: bool,
    pub border_box: bool,
    pub clip: bool,
    /// Floats inside stay inside, and margins too.
    pub alone: bool,
    pub opacity: f32,
    pub w: Len,
    pub h: Len,
    pub min_w: Len,
    pub max_w: Len,
    pub min_h: Len,
    pub max_h: Len,
    pub margin: [Len; 4],
    /// Which of the margins above (1) and below (4) come from the browser and not from the mail, in a page of old.
    pub usual: u8,
    pub pad: [Len; 4],
    pub border: [f32; 4],
    pub line: [Stroke; 4],
    pub border_c: [Option<Color>; 4],
    /// In pixels, or as a part of the sides when it is less than nothing.
    pub radius: [f32; 4],
    pub bg: Color,
    /// Where in `Sheet::grounds` the picture behind the box is, counted from 1.
    pub ground: u32,
    /// Where in `Sheet::rares` it has what few elements have, counted from 1.
    pub rare: u32,
    pub rise: f32,
    pub valign: VAlign,
    pub fixed: bool,
    pub dir_col: bool,
    pub reverse: bool,
    pub wrap: bool,
    pub grow: f32,
    pub shrink: f32,
    pub basis: Len,
    pub justify: Just,
    pub items: Just,
    pub own: Just,
    pub gap: (f32, f32),
    pub order: i32,
    // From here on children get the value of their parent.
    pub color: Color,
    pub size: f32,
    pub family: u8,
    pub bold: bool,
    /// Whether the letters are so light that `bolder` only makes them regular.
    pub thin: bool,
    pub italic: bool,
    pub lh: LineH,
    pub align: Align,
    pub center: Option<Align>,
    pub white: White,
    pub upper: u8,
    /// Where in `Sheet::lines` the lines along its words are, counted from 1.
    pub lines: u32,
    /// Where in `Sheet::glows` the shadows of its letters are, counted from 1.
    pub glow: u32,
    /// Whether the typeface is the common one with equally wide letters, for which browsers have a smaller size of their own.
    pub mono: bool,
    /// Whether the size was written as a number and so is meant for every typeface.
    pub exact: bool,
    /// The size as a word, from 1 for the smallest one. 0 is none.
    pub word: u8,
    pub spacing: f32,
    /// What each space gets besides its own width.
    pub apart: f32,
    /// How far a tab goes: a number of spaces, or points as a negative number.
    pub tab: f32,
    pub indent: Len,
    pub collapse: bool,
    pub gaps: (f32, f32),
    pub list: u8,
    /// The mark of a list item is the first word of its text.
    pub inside: bool,
    /// `overflow-wrap`: 0, 1 when a word that is too long is cut, and 2 when the least width counts that too.
    pub brk: u8,
    /// `word-break`: 0, 1 when a line ends anywhere, 2 when it never ends between signs, and 3 is the old name of `overflow-wrap: anywhere`.
    pub cuts: u8,
    /// Where words may be cut: 0 where the mail says so, 1 nowhere, 2 also as their language does it.
    pub hyphens: u8,
    pub unseen: bool,
    pub rtl: bool,
    /// Whether the words that belong to a table stand under it.
    pub under: bool,
}
pub const ROOT: Style = Style {
    display: Display::Block,
    float: 0,
    clear: 0,
    out: false,
    hidden: false,
    border_box: false,
    clip: false,
    alone: false,
    opacity: 1.0,
    w: Len::Auto,
    h: Len::Auto,
    min_w: Len::Auto,
    max_w: Len::Auto,
    min_h: Len::Auto,
    max_h: Len::Auto,
    margin: [Len::Px(0.0); 4],
    usual: 0,
    pad: [Len::Px(0.0); 4],
    border: [3.0; 4],
    line: [Stroke::None; 4],
    border_c: [None; 4],
    radius: [0.0; 4],
    bg: [0; 4],
    ground: 0,
    rare: 0,
    rise: 0.0,
    valign: VAlign::Baseline,
    fixed: false,
    dir_col: false,
    reverse: false,
    wrap: false,
    grow: 0.0,
    shrink: 1.0,
    basis: Len::Auto,
    justify: Just::Start,
    items: Just::Stretch,
    own: Just::Auto,
    gap: (0.0, 0.0),
    order: 0,
    color: [0, 0, 0, 255],
    size: 16.0,
    family: 1,
    bold: false,
    thin: false,
    italic: false,
    lh: LineH::Normal,
    align: Align::Start,
    center: None,
    white: White::Normal,
    upper: 0,
    lines: 0,
    glow: 0,
    mono: false,
    exact: false,
    word: 4,
    spacing: 0.0,
    apart: 0.0,
    tab: 8.0,
    indent: Len::Px(0.0),
    collapse: false,
    gaps: (0.0, 0.0),
    list: 1,
    inside: false,
    brk: 0,
    cuts: 0,
    hyphens: 0,
    unseen: false,
    rtl: false,
    under: false,
};
impl Style {
    pub fn apart(&self) -> bool {
        self.clip || self.alone
    }
    pub fn b(&self, i: usize) -> f32 {
        if self.line[i] > Stroke::Hidden { self.border[i] } else { 0.0 }
    }
    /// What a child without rules of its own gets.
    fn child(&self) -> Style {
        Style {
            color: self.color,
            size: self.size,
            family: self.family,
            bold: self.bold,
            thin: self.thin,
            italic: self.italic,
            lh: self.lh,
            align: self.align,
            center: self.center,
            white: self.white,
            upper: self.upper,
            lines: self.lines,
            glow: self.glow,
            mono: self.mono,
            exact: self.exact,
            word: self.word,
            spacing: self.spacing,
            apart: self.apart,
            tab: self.tab,
            indent: self.indent,
            collapse: self.collapse,
            gaps: self.gaps,
            list: self.list,
            inside: self.inside,
            brk: self.brk,
            cuts: self.cuts,
            hyphens: self.hyphens,
            unseen: self.unseen,
            rtl: self.rtl,
            under: self.under,
            ..ROOT
        }
    }
}
/// A line under, through or over words.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Line {
    pub color: Color,
    pub how: Stroke,
    /// Nothing is what the size of the letters gives.
    pub thick: Option<f32>,
    pub gap: Option<f32>,
    /// The letters of the element that asked for it, and that element.
    pub size: f32,
    pub node: u32,
}
/// The lines along the words of an element: under, through and over them.
#[derive(Default)]
pub struct Lines {
    pub own: [Option<Line>; 3],
    /// Lines of elements around it that show beside its own, as a place in `More::lines` counted from 1.
    pub behind: u32,
}
/// What few elements have.
#[derive(Clone, Debug)]
pub struct Rare {
    pub shadows: Vec<Shadow>,
    /// The other radius of each corner, when they are not round but longer to one side.
    pub tall: Option<[f32; 4]>,
    pub outline: (f32, Stroke, Option<Color>, f32),
    /// Whether the ground ends inside the frame.
    pub inner: bool,
    pub fit: Option<Fit>,
    /// Whether it moves from its place by the four numbers after this.
    pub moves: bool,
    pub at: [Len; 4],
}
impl Default for Rare {
    fn default() -> Self {
        Self { shadows: vec![], tall: None, outline: (3.0, Stroke::None, None, 0.0), inner: false, fit: None, moves: false, at: [Len::Auto; 4] }
    }
}
/// What stands beside the styles, because few elements have it.
#[derive(Default)]
pub struct More {
    pub grounds: Vec<Ground>,
    pub rares: Vec<Rare>,
    pub lines: Vec<Lines>,
    pub glows: Vec<Vec<Shadow>>,
    /// Whether any element moves from its place.
    pub moves: bool,
    /// Whether one can be seen through.
    pub fades: bool,
    /// The lines that the element which is read now asks for itself.
    own: Own,
    /// The typefaces of each list of names. A mail writes the same few on every element.
    faces: HashMap<Box<str>, Option<u8>, FixedState>,
}
#[derive(Clone, Copy, Default)]
struct Own {
    on: [bool; 3],
    how: Option<Stroke>,
    color: Option<Color>,
    thick: Option<f32>,
    gap: Option<f32>,
}
impl More {
    fn family(&mut self, names: &str) -> Option<u8> {
        if let Some(face) = self.faces.get(names) {
            return *face;
        }
        let face = family(names);
        self.faces.insert(names.into(), face);
        face
    }
    fn rare(&mut self, s: &mut Style) -> &mut Rare {
        if s.rare == 0 {
            self.rares.push(Rare::default());
            s.rare = self.rares.len() as u32;
        }
        &mut self.rares[s.rare as usize - 1]
    }
}

#[derive(Clone, Copy, Debug)]
struct Decl<'a> {
    name: &'a str,
    value: &'a str,
    important: bool,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Join {
    None,
    Inside,
    Child,
    After,
    Sibling,
}
/// The numbers `a` and `b` of `an+b`, counted from the end, and counted among elements of the same kind.
#[derive(Clone, Copy, Debug)]
struct Nth(i32, i32, bool, bool);
#[derive(Debug)]
enum Test<'a> {
    Nth(Nth),
    Empty,
    Root,
    Link,
    /// A class or name that is written with signs in it.
    Class(String),
    Id(String),
    Not(Vec<Part<'a>>),
    /// Any of these. Without weight as `:where`.
    Is(Vec<Part<'a>>, bool),
}
#[derive(Debug, Default)]
struct Part<'a> {
    tag: Option<(Tag, &'a str)>,
    id: &'a str,
    classes: Vec<&'a str>,
    /// Name, how to compare, value, and whether large and small letters are the same.
    attrs: Vec<(&'a str, u8, &'a str, bool)>,
    tests: Vec<Test<'a>>,
    /// Nothing is like this while nobody touches the page.
    never: bool,
    /// Whether it is like this, only a browser can tell.
    odd: bool,
    /// Browsers do not know it either, and leave out every selector beside it.
    wrong: bool,
    /// Not the element but a place in it, such as `before`.
    place: &'a str,
}
impl Part<'_> {
    fn weight(&self) -> u32 {
        let most = |all: &[Part]| all.iter().map(Part::weight).max().unwrap_or(0);
        let tests: u32 = self.tests.iter().map(|test| match test {
            Test::Id(_) => 65536,
            Test::Not(all) | Test::Is(all, true) => most(all),
            Test::Is(_, false) => 0,
            _ => 256,
        }).sum();
        (!self.id.is_empty()) as u32 * 65536 + (self.classes.len() + self.attrs.len()) as u32 * 256 + tests + (self.tag.is_some() || !self.place.is_empty()) as u32
    }
}
/// What a rule does with an element that it is for.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    Style,
    /// Something that only a browser shows.
    Odd,
    /// Keeps the floats inside, as the empty box does that many put at the end for this.
    Holds,
}
struct Rule<'a> {
    parts: Vec<(Part<'a>, Join)>,
    spec: u32,
    decls: (u32, u32),
    does: Does,
}
type Map<'a> = HashMap<&'a str, Vec<u32>, FixedState>;
#[derive(Default)]
pub struct Sheet<'a> {
    rules: Vec<Rule<'a>>,
    decls: Vec<Decl<'a>>,
    by_class: Map<'a>,
    by_id: Map<'a>,
    by_tag: Vec<(Tag, u32)>,
    any: Vec<u32>,
    pub more: More,
    pub unsure: bool,
}

/// Whether the `;` after this belongs to a sign as HTML writes it, such as `&quot;`.
fn entity(before: &[u8]) -> bool {
    let name = before.iter().rev().take(8).take_while(|c| c.is_ascii_alphanumeric() || **c == b'#').count();
    name > 1 && before.iter().rev().nth(name) == Some(&b'&')
}

pub(super) fn cut_top(s: &str, on: u8) -> impl Iterator<Item = &str> {
    // Splits where no bracket is open.
    let mut from = 0;
    let mut done = false;
    let b = s.as_bytes();
    std::iter::from_fn(move || {
        if done {
            return None;
        }
        let (mut depth, mut i) = (0i32, from);
        let mut quote = 0u8;
        while i < b.len() {
            let c = b[i];
            if quote != 0 {
                if c == quote {
                    quote = 0
                }
            } else {
                match c {
                    b'(' | b'[' => depth += 1,
                    b')' | b']' => depth -= 1,
                    b'"' | b'\'' => quote = c,
                    _ => {}
                }
                if c == on && depth <= 0 && !(on == b';' && entity(&b[from..i])) {
                    let out = &s[from..i];
                    from = i + 1;
                    return Some(out);
                }
            }
            i += 1;
        }
        done = true;
        Some(&s[from..])
    })
}
fn decls<'a>(body: &'a str, into: &mut Vec<Decl<'a>>) {
    for one in cut_top(body, b';') {
        let Some(colon) = one.find(':') else { continue };
        let (mut name, mut value) = (one[..colon].trim(), one[colon + 1..].trim());
        // Only a `style` attribute still has comments here.
        while let Some((_, rest)) = name.strip_prefix("/*").and_then(|rest| rest.split_once("*/")) {
            name = rest.trim_start();
        }
        let mut important = false;
        if let Some(i) = value.rfind('!')
            && value[i + 1..].trim().eq_ignore_ascii_case("important")
        {
            important = true;
            value = value[..i].trim();
        }
        if !name.is_empty() && !value.is_empty() {
            into.push(Decl { name, value, important });
        }
    }
}
/// Rules without their comments, which can stand anywhere: in a selector, in a value and with brackets in them. `None` when there are none.
pub fn bare(css: &str) -> Option<String> {
    let mut at = memchr::memmem::find(css.as_bytes(), b"/*")?;
    let (mut out, mut rest) = (String::with_capacity(css.len()), css);
    loop {
        out.push_str(&rest[..at]);
        // Without a space the words at both sides would become one.
        out.push(' ');
        rest = rest[at + 2..].split_once("*/").map_or("", |(_, rest)| rest);
        match rest.find("/*") {
            Some(next) => at = next,
            None => return Some(out + rest),
        }
    }
}
/// `odd`, `3`, `2n+1`, `-n + 3`.
fn nth(text: &str) -> Option<(i32, i32)> {
    let text: String = text.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
    match text.as_str() {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    let number = |text: &str| text.strip_prefix('+').unwrap_or(text).parse::<i32>().ok();
    let Some((step, start)) = text.split_once('n') else { return Some((0, number(&text)?)) };
    let step = match step {
        "" | "+" => 1,
        "-" => -1,
        step => number(step)?,
    };
    Some((step, if start.is_empty() { 0 } else { number(start)? }))
}
/// A name in a selector without the signs that keep its own signs from meaning something: `sm\:wide`.
fn plain(name: &str) -> String {
    let (mut out, mut all) = (String::new(), name.chars().peekable());
    while let Some(c) = all.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let mut code = String::new();
        while code.len() < 6 && let Some(c) = all.next_if(char::is_ascii_hexdigit) {
            code.push(c);
        }
        if code.is_empty() {
            out.extend(all.next());
        } else {
            out.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
            _ = all.next_if(|c| c.is_ascii_whitespace());
        }
    }
    out
}
/// Whether a class or an id can be called this in a selector: `.1` and `.a&b` make browsers leave out the whole rule.
fn is_name(name: &str) -> bool {
    let (b, mut at) = (name.as_bytes(), usize::from(name.starts_with('-')));
    if b.get(at).is_none_or(u8::is_ascii_digit) {
        return false;
    }
    while at < b.len() {
        if !(b[at].is_ascii_alphanumeric() || matches!(b[at], b'-' | b'_' | b'\\') || b[at] > 127) {
            return false;
        }
        at += if b[at] == b'\\' { 2 } else { 1 };
    }
    true
}
impl<'a> Part<'a> {
    /// `deep` counts the brackets around it.
    fn read(s: &'a str, deep: u8) -> Part<'a> {
        let b = s.as_bytes();
        let mut p = Part::default();
        let mut i = 0;
        let word = |mut i: usize| {
            let s = i;
            while i < b.len() && !matches!(b[i], b'.' | b'#' | b'[' | b':' | b'*') {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            (s, i.min(b.len()))
        };
        while i < b.len() {
            match b[i] {
                sign @ (b'.' | b'#') => {
                    let (f, t) = word(i + 1);
                    let name = s.get(f..t).unwrap_or("");
                    p.wrong |= !is_name(name);
                    match (sign, name.contains('\\')) {
                        (b'.', false) => p.classes.push(name),
                        (b'.', true) => p.tests.push(Test::Class(plain(name))),
                        (_, false) if p.id.is_empty() => p.id = name,
                        _ => p.tests.push(Test::Id(plain(name))),
                    }
                    i = t.max(i + 1);
                }
                b'*' => i += 1,
                b'[' => {
                    let end = s[i..].find(']').map_or(b.len(), |e| i + e);
                    let inner = &s[i + 1..end];
                    let (n, how, v) = match inner.find('=') {
                        None => (inner, 0, ""),
                        Some(e) => {
                            let how = match inner.as_bytes()[e.max(1) - 1] {
                                b'~' => 2,
                                b'^' => 3,
                                b'$' => 4,
                                b'*' => 5,
                                b'|' => 6,
                                _ => 1,
                            };
                            (&inner[..if how == 1 { e } else { e - 1 }], how, inner[e + 1..].trim())
                        }
                    };
                    let any = v.strip_suffix([' ', '"', '\'']).is_none() && v.ends_with(['i', 'I']) && v[..v.len() - 1].ends_with([' ', '"', '\'']);
                    let v = if any { v[..v.len() - 1].trim_end() } else { v };
                    p.attrs.push((n.trim(), how, v.trim_matches(['"', '\'']), any));
                    i = end + 1;
                }
                b':' => {
                    let two = b.get(i + 1) == Some(&b':');
                    let from = i + 1 + two as usize;
                    let mut e = from;
                    while e < b.len() && (b[e].is_ascii_alphanumeric() || b[e] == b'-') {
                        e += 1;
                    }
                    let name = &s[from..e];
                    let mut arg = "";
                    if b.get(e) == Some(&b'(') {
                        let mut open = 0;
                        let end = b[e..].iter().position(|c| {
                            open += (*c == b'(') as i32 - (*c == b')') as i32;
                            open == 0
                        }).map_or(b.len(), |x| e + x);
                        arg = &s[(e + 1).min(end)..end];
                        e = (end + 1).min(b.len());
                    }
                    p.state(name, arg, two, deep);
                    i = e;
                }
                _ => {
                    let (f, t) = word(i);
                    let n = s.get(f..t).unwrap_or("");
                    p.wrong |= !n.starts_with(|c: char| c.is_ascii_alphabetic());
                    p.tag = Some((Tag::of(n.as_bytes()), n));
                    i = t.max(i + 1);
                }
            }
        }
        p
    }
    /// What stands after a colon.
    fn state(&mut self, name: &'a str, arg: &'a str, two: bool, deep: u8) {
        let small = name.to_ascii_lowercase();
        let inner = || cut_top(arg, b',').map(|one| Part::read(one.trim(), deep + 1)).collect::<Vec<_>>();
        // These take whole paths too, which mails do not use.
        let is_path = || deep > 8 || cut_top(arg, b',').any(|one| one.trim().contains([' ', '>', '+', '~']) && !one.contains(['(', '[']));
        let count = |last: bool, same: bool| nth(arg).map(|(a, b)| Nth(a, b, last, same));
        let first = |last: bool, same: bool| Test::Nth(Nth(0, 1, last, same));
        match small.as_str() {
            "before" | "after" => self.place = name,
            "first-line" | "first-letter" => self.odd = true,
            "marker" if two => self.odd = true,
            _ if two => {
                // Fields, scroll bars and what is chosen: none of it is in a mail that is only read.
                self.never = true;
                self.wrong |= small.starts_with("-moz-") || small.starts_with("-ms-");
            }
            "first-child" => self.tests.push(first(false, false)),
            "last-child" => self.tests.push(first(true, false)),
            "first-of-type" => self.tests.push(first(false, true)),
            "last-of-type" => self.tests.push(first(true, true)),
            "only-child" => self.tests.extend([first(false, false), first(true, false)]),
            "only-of-type" => self.tests.extend([first(false, true), first(true, true)]),
            "nth-child" | "nth-last-child" if arg.contains(" of ") => self.odd = true,
            "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => match count(small.contains("last"), small.ends_with("type")) {
                Some(nth) => self.tests.push(Test::Nth(nth)),
                None => self.wrong = true,
            },
            "root" => self.tests.push(Test::Root),
            "empty" => self.tests.push(Test::Empty),
            "link" | "any-link" | "-webkit-any-link" => self.tests.push(Test::Link),
            "not" | "is" | "where" | "matches" | "-webkit-any" if arg.trim().is_empty() || is_path() => self.odd = true,
            "not" => {
                let mut all = inner();
                self.wrong |= all.iter().any(|one| one.wrong);
                self.odd |= all.iter().any(|one| one.odd || !one.place.is_empty());
                all.retain(|one| !one.never);
                self.tests.push(Test::Not(all));
            }
            "is" | "where" | "matches" | "-webkit-any" => {
                let mut all = inner();
                self.odd |= all.iter().any(|one| one.odd || !one.place.is_empty());
                all.retain(|one| !one.never && !one.wrong);
                self.never |= all.is_empty();
                self.tests.push(Test::Is(all, small != "where"));
            }
            "hover" | "active" | "focus" | "focus-visible" | "focus-within" | "visited" | "target" | "target-within" | "fullscreen" | "-webkit-full-screen" | "playing" | "modal" | "popover-open" | "autofill"
            | "-webkit-autofill" | "user-invalid" | "user-valid" => self.never = true,
            "has" | "lang" | "dir" | "checked" | "default" | "indeterminate" | "enabled" | "disabled" | "required" | "optional" | "valid" | "invalid" | "in-range" | "out-of-range" | "read-only" | "read-write" | "placeholder-shown"
            | "defined" | "scope" | "open" | "host" => self.odd = true,
            _ => self.wrong = true,
        }
    }
}
impl<'a> Sheet<'a> {
    pub fn read(css: &[(&'a str, &'a str)], w: f32) -> Sheet<'a> {
        let mut s = Sheet::default();
        for (_, c) in css.iter().filter(|(screens, _)| beyond::media(screens, w)) {
            s.block(c, w);
        }
        for (i, r) in s.rules.iter().enumerate() {
            let i = i as u32;
            let p = &r.parts[0].0;
            if !p.id.is_empty() {
                s.by_id.entry(p.id).or_default().push(i)
            } else if let Some(c) = p.classes.first() {
                s.by_class.entry(c).or_default().push(i)
            } else if let Some((t, _)) = p.tag {
                s.by_tag.push((t, i))
            } else {
                s.any.push(i)
            }
        }
        s
    }
    fn block(&mut self, css: &'a str, w: f32) {
        let b = css.as_bytes();
        let mut i = 0;
        while i < b.len() {
            while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'}' || b[i] == b';') {
                i += 1;
            }
            if css[i.min(b.len())..].starts_with("<!--") {
                i += 4;
                continue;
            }
            if css[i.min(b.len())..].starts_with("-->") {
                i += 3;
                continue;
            }
            let Some(open) = memchr::memchr2(b'{', b';', &b[i.min(b.len())..]).map(|e| i + e) else { break };
            if b[open] == b';' {
                i = open + 1;
                continue;
            }
            let head = css[i..open].trim();
            let mut depth = 1;
            let mut e = open + 1;
            while e < b.len() && depth > 0 {
                match b[e] {
                    b'{' => depth += 1,
                    b'}' => depth -= 1,
                    _ => {}
                }
                e += 1;
            }
            let body = &css[open + 1..if depth == 0 { e - 1 } else { e }];
            i = e;
            if let Some(q) = head.strip_prefix("@media") {
                if beyond::media(q, w) {
                    self.block(body, w);
                }
                continue;
            }
            if let Some(q) = head.strip_prefix("@supports") {
                match beyond::supports(q) {
                    Some(true) => self.block(body, w),
                    Some(false) => {}
                    None => self.unsure |= !body.trim().is_empty(),
                }
                continue;
            }
            if head.starts_with('@') {
                self.unsure |= ["@layer", "@container", "@scope", "@starting-style"].iter().any(|name| head.starts_with(name)) && !body.trim().is_empty();
                continue;
            }
            let from = self.decls.len() as u32;
            decls(body, &mut self.decls);
            let range = (from, self.decls.len() as u32);
            if range.0 == range.1 {
                continue;
            }
            // A rule in a rule. Often only a bracket was forgotten, and a browser takes that for the same.
            let nested = body.contains('{');
            let began = self.rules.len();
            for sel in cut_top(head, b',') {
                let sel = sel.trim();
                let mut parts = vec![];
                let mut join = Join::None;
                let sb = sel.as_bytes();
                let mut at = 0;
                let mut list = vec![];
                while at < sb.len() {
                    match sb[at] {
                        c if c.is_ascii_whitespace() => {
                            if join == Join::None && !list.is_empty() {
                                join = Join::Inside;
                            }
                            at += 1;
                        }
                        b'>' => {
                            join = Join::Child;
                            at += 1;
                        }
                        b'+' => {
                            join = Join::After;
                            at += 1;
                        }
                        b'~' => {
                            join = Join::Sibling;
                            at += 1;
                        }
                        _ => {
                            let s = at;
                            let mut dep = 0;
                            while at < sb.len() && (dep > 0 || !(sb[at].is_ascii_whitespace() || matches!(sb[at], b'>' | b'+' | b'~'))) {
                                match sb[at] {
                                    b'[' | b'(' => dep += 1,
                                    b']' | b')' => dep -= 1,
                                    _ => {}
                                }
                                at += 1;
                            }
                            list.push((Part::read(&sel[s..at], 0), join));
                            join = Join::None;
                        }
                    }
                }
                if list.is_empty() || list.iter().any(|p| p.0.wrong) {
                    // One that no browser knows takes the others with it.
                    self.rules.truncate(began);
                    break;
                }
                if list.iter().any(|p| p.0.never) {
                    continue;
                }
                let mut does = if nested || list.iter().any(|p| p.0.odd) { Does::Odd } else { Does::Style };
                if list.iter().any(|p| !p.0.place.is_empty()) {
                    match around(&self.decls[from as usize..]) {
                        Some(around) if does == Does::Style => does = around,
                        Some(_) => {}
                        None => continue,
                    }
                }
                let spec = list.iter().map(|(p, _)| p.weight()).sum();
                while let Some(p) = list.pop() {
                    parts.push(p);
                }
                self.rules.push(Rule { parts, spec, decls: range, does });
            }
        }
    }
}
/// What a box before or after the content of an element does: nothing without `content`.
fn around(decls: &[Decl]) -> Option<Does> {
    let last = |name: &str| decls.iter().rev().find(|one| eq(one.name, name)).map(|one| one.value);
    let content = last("content")?;
    if eq(content, "none") || eq(content, "normal") || last("display").is_some_and(|value| eq(value, "none")) {
        return None;
    }
    if !content.trim_matches(['"', '\'', ' ']).is_empty() {
        return Some(Does::Odd);
    }
    if last("clear").is_some() {
        return Some(Does::Holds);
    }
    let shows = ["background", "background-color", "background-image", "border", "border-top", "border-bottom", "border-left", "border-right", "height", "width", "padding", "margin", "box-shadow", "min-height"];
    shows.iter().any(|name| last(name).is_some()).then_some(Does::Odd)
}
/// Which child of its parent each element is, from the start and from the end.
#[derive(Default)]
struct Places(Vec<[i32; 2]>);
impl Places {
    fn new(d: &Dom) -> Self {
        let mut all = vec![[0; 2]; d.nodes.len()];
        for (side, turn) in [(0, false), (1, true)] {
            for at in 0..all.len() {
                let n = if turn { all.len() - 1 - at } else { at };
                let beside = if turn { d.nodes[n].next } else { d.nodes[n].prev };
                let before = if beside == NONE { 0 } else { all[beside as usize][side] };
                all[n][side] = before + (d.nodes[n].tag != Tag::Text) as i32;
            }
        }
        Self(all)
    }
}
fn passes(d: &Dom, places: &Places, n: u32, test: &Test) -> bool {
    let node = &d.nodes[n as usize];
    match test {
        Test::Nth(Nth(a, b, last, same)) => {
            let at = if *same {
                let (mut at, mut m) = (1, n);
                loop {
                    m = if *last { d.nodes[m as usize].next } else { d.nodes[m as usize].prev };
                    // Nobody has so many beside each other but somebody who wants to keep the program busy.
                    if m == NONE || at > 5_000 {
                        break at;
                    }
                    let other = &d.nodes[m as usize];
                    at += (other.tag == node.tag && (node.tag != Tag::Other || other.text.eq_ignore_ascii_case(node.text))) as i32;
                }
            } else {
                places.0[n as usize][*last as usize]
            };
            let (a, over) = (i64::from(*a), i64::from(at) - i64::from(*b));
            if a == 0 { over == 0 } else { over % a == 0 && over / a >= 0 }
        }
        Test::Empty => node.first == NONE,
        Test::Root => n == 0,
        Test::Link => node.tag == Tag::A && d.attr(n, "href").is_some(),
        Test::Class(name) => d.attr(n, "class").is_some_and(|all| all.split_ascii_whitespace().any(|one| one == name)),
        Test::Id(name) => d.attr(n, "id") == Some(name),
        Test::Not(all) => !all.iter().any(|one| fits(d, places, n, one)),
        Test::Is(all, _) => all.iter().any(|one| fits(d, places, n, one)),
    }
}
fn fits(d: &Dom, places: &Places, n: u32, p: &Part) -> bool {
    let node = &d.nodes[n as usize];
    if let Some((t, name)) = p.tag
        && (node.tag != t || t == Tag::Other && !node.text.eq_ignore_ascii_case(name))
    {
        return false;
    }
    if !p.id.is_empty() && d.attr(n, "id") != Some(p.id) {
        return false;
    }
    if !p.classes.is_empty() {
        let Some(c) = d.attr(n, "class") else { return false };
        if !p.classes.iter().all(|w| c.split_ascii_whitespace().any(|x| x == *w)) {
            return false;
        }
    }
    for (name, how, v, any) in &p.attrs {
        let Some(a) = d.attr(n, name) else { return false };
        let small;
        let (a, v) = if *any {
            small = (a.to_ascii_lowercase(), v.to_ascii_lowercase());
            (small.0.as_str(), small.1.as_str())
        } else {
            (a, *v)
        };
        // An empty value is in nothing.
        if !match how {
            0 => true,
            1 => a == v,
            2 => a.split_ascii_whitespace().any(|x| x == v),
            3 => !v.is_empty() && a.starts_with(v),
            4 => !v.is_empty() && a.ends_with(v),
            5 => !v.is_empty() && a.contains(v),
            _ => a.strip_prefix(v).is_some_and(|rest| rest.is_empty() || rest.starts_with('-')),
        } {
            return false;
        }
    }
    p.tests.iter().all(|test| passes(d, places, n, test))
}
fn matches(d: &Dom, places: &Places, n: u32, r: &Rule, from: usize) -> bool {
    if !fits(d, places, n, &r.parts[from].0) {
        return false;
    }
    if from + 1 == r.parts.len() {
        return true;
    }
    let node = |m: u32| &d.nodes[m as usize];
    match r.parts[from].1 {
        Join::Child => {
            let p = node(n).parent;
            p != NONE && matches(d, places, p, r, from + 1)
        }
        Join::Inside | Join::None => {
            let mut p = node(n).parent;
            while p != NONE {
                if matches(d, places, p, r, from + 1) {
                    return true;
                }
                p = node(p).parent;
            }
            false
        }
        how => {
            let mut p = node(n).prev;
            while p != NONE {
                if node(p).tag != Tag::Text {
                    if matches(d, places, p, r, from + 1) {
                        return true;
                    }
                    if how == Join::After {
                        return false;
                    }
                }
                p = node(p).prev;
            }
            false
        }
    }
}

/// What a length can be counted in besides the letters of its element.
#[derive(Clone, Copy)]
struct View {
    w: f32,
    /// The letters of the whole page.
    rem: f32,
}
/// A mail is as high as it is. This stands for the height of the window that a browser would have.
const HIGH: f32 = 900.0;
fn len(v: &str, em: f32, vw: View) -> Option<Len> {
    let v = v.trim();
    if v.eq_ignore_ascii_case("auto") {
        return Some(Len::Auto);
    }
    let end = v.bytes().position(|c| !(c.is_ascii_digit() || matches!(c, b'.' | b'-' | b'+'))).unwrap_or(v.len());
    let n = match number(&v[..end]) {
        Some(n) => n,
        None => {
            // A sum can grow without end too.
            let sure = |x: f32| x.is_finite().then(|| most(x));
            return match v.contains('(').then(|| super::values::sum(v, &|one| len(one, em, vw)))?? {
                Len::Px(x) => Some(Len::Px(sure(x)?)),
                Len::Mix(p, x) => Some(Len::Mix(sure(p)?, sure(x)?)),
                Len::Auto => None,
            };
        }
    };
    Some(match v[end..].trim() {
        "" => {
            if n == 0.0 {
                Len::Px(0.0)
            } else {
                return None;
            }
        }
        "%" => Len::Mix(n / 100.0, 0.0),
        u => Len::Px(
            most(n * match u.to_ascii_lowercase().as_str() {
                "px" => 1.0,
                "em" => em,
                "rem" => vw.rem,
                "pt" => 4.0 / 3.0,
                "vw" => vw.w / 100.0,
                "vh" | "svh" | "lvh" | "dvh" => HIGH / 100.0,
                "vmin" => vw.w.min(HIGH) / 100.0,
                "vmax" => vw.w.max(HIGH) / 100.0,
                // As wide as a 0, and as high as an x, in the letters that most mails have.
                "ch" => em * 0.556,
                "ex" => em * 0.519,
                "in" => 96.0,
                "cm" => 37.8,
                "mm" => 3.78,
                "pc" => 16.0,
                _ => return None,
            }),
        ),
    })
}
fn four<T: Copy>(v: Vec<T>) -> Option<[T; 4]> {
    Some(match v[..] {
        [a] => [a; 4],
        [a, b] => [a, b, a, b],
        [a, b, c] => [a, b, c, b],
        [a, b, c, d, ..] => [a, b, c, d],
        _ => return None,
    })
}
fn eq(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}
/// The sizes that have a word in CSS, for most typefaces and for the common one with equally wide letters.
const WORDS: [(&str, f32, f32); 8] = [("xx-small", 9.0, 9.0), ("x-small", 10.0, 10.0), ("small", 13.0, 12.0), ("medium", 16.0, 13.0), ("large", 18.0, 16.0), ("x-large", 24.0, 20.0), ("xx-large", 32.0, 26.0), ("xxx-large", 48.0, 39.0)];
fn font_size(s: &mut Style, up: &Style, v: &str, vw: View) {
    if let Some(at) = WORDS.iter().position(|one| eq(one.0, v)) {
        (s.size, s.word, s.exact) = (WORDS[at].1, at as u8 + 1, false);
        return;
    }
    let (size, exact) = match v.to_ascii_lowercase().as_str() {
        "smaller" => (up.size / 1.2, up.exact),
        "larger" => (up.size * 1.2, up.exact),
        "inherit" | "unset" => return (s.size, s.word, s.exact) = (up.size, up.word, up.exact),
        "initial" => return (s.size, s.word, s.exact) = (16.0, 4, false),
        small => match len(v, up.size, vw) {
            Some(Len::Px(px)) => (px, up.exact || small.ends_with("rem") || !["em", "ex", "ch"].iter().any(|unit| small.ends_with(unit))),
            Some(Len::Mix(part, more)) => (part * up.size + more, up.exact),
            _ => return,
        },
    };
    if size >= 0.0 {
        (s.size, s.word, s.exact) = (size, 0, exact);
    }
}
/// Browsers show the common typeface with equally wide letters smaller, unless the size is written as a number.
fn fit_mono(s: &mut Style, up: &Style) {
    if s.word > 0 {
        let (_, most, mono) = WORDS[s.word as usize - 1];
        s.size = if s.mono { mono } else { most };
    } else if s.mono != up.mono && !s.exact {
        s.size *= if s.mono { 0.8125 } else { 1.0 / 0.8125 };
    }
}
/// Whether letters of this weight are bold, and whether they are light.
fn weight(v: &str, up: &Style) -> Option<(bool, bool)> {
    Some(match v.parse::<u32>() {
        Ok(w) => (w >= 600, w < 350),
        _ if eq(v, "bold") => (true, false),
        _ if eq(v, "normal") => (false, false),
        _ if eq(v, "bolder") => (!up.thin, false),
        _ if eq(v, "lighter") => (false, !up.bold),
        _ => return None,
    })
}
/// The parts of `font`. Without a size and a typeface it is none, and browsers leave it out.
struct Font<'a> {
    weight: &'a str,
    italic: bool,
    size: &'a str,
    lh: Option<&'a str>,
    family: &'a str,
}
fn font(v: &str) -> Option<Font<'_>> {
    let v = v.trim();
    for (names, size) in [(&["caption", "icon", "menu", "message-box"][..], "13px"), (&["small-caption", "status-bar"], "11px")] {
        if names.iter().any(|name| eq(name, v)) {
            return Some(Font { weight: "normal", italic: false, size, lh: None, family: "-apple-system" });
        }
    }
    let (mut weight, mut italic, mut at) = ("normal", false, 0);
    loop {
        let rest = &v[at..];
        let word = &rest[..rest.find(|c: char| c.is_ascii_whitespace()).unwrap_or(rest.len())];
        if word.is_empty() {
            return None;
        }
        let known = ["normal", "oblique", "small-caps", "condensed", "expanded", "semi-condensed", "semi-expanded", "extra-condensed", "extra-expanded", "ultra-condensed", "ultra-expanded"];
        if ["bold", "bolder", "lighter"].iter().any(|one| eq(one, word)) || word.parse::<u32>().is_ok_and(|weight| weight > 0) {
            weight = word;
        } else if eq(word, "italic") {
            italic = true;
        } else if !known.iter().any(|one| eq(one, word)) {
            break;
        } else if eq(word, "oblique") {
            italic = true;
        }
        at += word.len() + rest[word.len()..].bytes().take_while(u8::is_ascii_whitespace).count();
    }
    // `12px/1.5 Arial`, also with spaces around the line.
    let rest = &v[at..];
    let mut deep = 0;
    let end = rest.bytes().position(|c| {
        deep += (c == b'(') as i32 - (c == b')') as i32;
        deep == 0 && (c == b'/' || c.is_ascii_whitespace())
    })?;
    let (size, rest) = (&rest[..end], rest[end..].trim_start());
    let (lh, family) = match rest.strip_prefix('/') {
        Some(rest) => {
            let rest = rest.trim_start();
            let end = rest.find(|c: char| c.is_ascii_whitespace())?;
            (Some(&rest[..end]), rest[end..].trim_start())
        }
        None => (None, rest),
    };
    let good = WORDS.iter().any(|one| eq(one.0, size)) || eq(size, "smaller") || eq(size, "larger") || size.contains('(') || size.starts_with(|c: char| c.is_ascii_digit() || c == '.') && (size.ends_with('%') || size.ends_with(|c: char| c.is_ascii_alphabetic()) || number(size) == Some(0.0));
    (good && !family.is_empty()).then_some(Font { weight, italic, size, lh, family })
}
fn side(x: &str) -> Option<usize> {
    match x {
        "top" => Some(0),
        "right" => Some(1),
        "bottom" => Some(2),
        "left" => Some(3),
        _ => None,
    }
}
/// Whether children get it from their parent without being told.
fn passes_on(n: &str) -> bool {
    n.starts_with("font") || n.starts_with("list-style") || matches!(n, "color" | "line-height" | "letter-spacing" | "word-spacing" | "text-align" | "text-transform" | "text-indent" | "text-shadow" | "text-underline-offset" | "white-space" | "direction" | "visibility" | "border-collapse" | "border-spacing" | "word-wrap" | "overflow-wrap" | "word-break" | "tab-size" | "caption-side")
}
/// Gives an element what another one has in this property.
fn copy(s: &mut Style, of: &Style, n: &str) {
    macro_rules! same { ($($f:ident),*) => { { $(s.$f = of.$f;)* } } }
    match n {
        "display" => same!(display),
        "float" => same!(float),
        "clear" => same!(clear),
        "position" => same!(out),
        "visibility" => same!(unseen),
        "opacity" => same!(opacity),
        "overflow" | "overflow-x" | "overflow-y" => same!(clip),
        "box-sizing" => same!(border_box),
        "width" => same!(w),
        "height" => same!(h),
        "min-width" => same!(min_w),
        "min-height" => same!(min_h),
        "max-width" => same!(max_w),
        "max-height" => same!(max_h),
        "margin" => same!(margin, usual),
        "padding" => same!(pad),
        "background-color" => same!(bg),
        "background" => same!(bg, ground),
        "background-image" | "background-repeat" | "background-position" | "background-size" => same!(ground),
        "color" => same!(color),
        "font-family" => same!(family, mono),
        "font-weight" => same!(bold, thin),
        "font-style" => same!(italic),
        "line-height" => same!(lh),
        "font" => same!(family, mono, bold, italic, lh),
        "text-align" => {
            same!(align);
            s.center = None;
        }
        "vertical-align" => same!(valign, rise),
        "white-space" => same!(white),
        "text-transform" => same!(upper),
        "letter-spacing" => same!(spacing),
        "word-spacing" => same!(apart),
        "tab-size" => same!(tab),
        "caption-side" => same!(under),
        "text-indent" => same!(indent),
        "text-shadow" => same!(glow),
        "border-collapse" => same!(collapse),
        "border-spacing" => same!(gaps),
        "table-layout" => same!(fixed),
        "list-style" | "list-style-type" => same!(list, inside),
        "list-style-position" => same!(inside),
        "word-wrap" | "overflow-wrap" => same!(brk),
        "word-break" => same!(cuts),
        "direction" => same!(rtl),
        "border-radius" => same!(radius),
        "border" => same!(border, line, border_c),
        "border-color" => same!(border_c),
        "border-width" => same!(border),
        "border-style" => same!(line),
        _ => match n.split_once('-').and_then(|(a, b)| Some((a, side(b.split('-').next()?)?, b.split_once('-').map_or("", |(_, what)| what)))) {
            Some(("margin", i, _)) => {
                s.margin[i] = of.margin[i];
                s.usual &= !(1 << i);
            }
            Some(("padding", i, _)) => s.pad[i] = of.pad[i],
            Some(("border", i, what)) => {
                if matches!(what, "" | "width") {
                    s.border[i] = of.border[i];
                }
                if matches!(what, "" | "style") {
                    s.line[i] = of.line[i];
                }
                if matches!(what, "" | "color") {
                    s.border_c[i] = of.border_c[i];
                }
            }
            _ => {}
        },
    }
}
/// Whether a value needs more than the mail to work it out, or is a sum that is beyond us.
fn is_lost(n: &str, v: &str, em: f32, vw: View) -> bool {
    let has = |word: &str| v.as_bytes().windows(word.len()).any(|one| one.eq_ignore_ascii_case(word.as_bytes()));
    ["var(", "env(", "attr(", "color-mix("].iter().any(|word| has(word))
        || !n.starts_with("background") && ["calc(", "min(", "max(", "clamp("].iter().any(|word| has(word)) && cut_top(v, b' ').any(|one| one.contains('(') && len(one, em, vw).is_none() && color(one).is_none())
}
fn apply(s: &mut Style, up: &Style, d: &Decl, vw: View, odd: &mut Odd, more: &mut More) {
    let (n, v) = (d.name, d.value);
    let em = s.size;
    let lower;
    let n = if n.bytes().any(|c| c.is_ascii_uppercase()) {
        lower = n.to_ascii_lowercase();
        lower.as_str()
    } else {
        n
    };
    let n = match n.strip_prefix("-webkit-").unwrap_or(n) {
        "margin-inline-start" => "margin-left",
        "margin-inline-end" => "margin-right",
        "margin-block-start" => "margin-top",
        "margin-block-end" => "margin-bottom",
        "padding-inline-start" => "padding-left",
        "padding-inline-end" => "padding-right",
        "padding-block-start" => "padding-top",
        "padding-block-end" => "padding-bottom",
        "border-inline-start" => "border-left",
        "border-inline-end" => "border-right",
        "border-block-start" => "border-top",
        "border-block-end" => "border-bottom",
        "border-inline-start-width" => "border-left-width",
        "border-inline-start-style" => "border-left-style",
        "border-inline-start-color" => "border-left-color",
        "border-inline-end-width" => "border-right-width",
        "border-inline-end-style" => "border-right-style",
        "border-inline-end-color" => "border-right-color",
        "border-block-start-width" => "border-top-width",
        "border-block-start-style" => "border-top-style",
        "border-block-start-color" => "border-top-color",
        "border-block-end-width" => "border-bottom-width",
        "border-block-end-style" => "border-bottom-style",
        "border-block-end-color" => "border-bottom-color",
        "border-start-start-radius" => "border-top-left-radius",
        "border-start-end-radius" => "border-top-right-radius",
        "border-end-start-radius" => "border-bottom-left-radius",
        "border-end-end-radius" => "border-bottom-right-radius",
        "inline-size" => "width",
        "block-size" => "height",
        "max-inline-size" => "max-width",
        "max-block-size" => "max-height",
        "min-inline-size" => "min-width",
        "min-block-size" => "min-height",
        n if n.starts_with("--") => return,
        n => n,
    };
    let whole = match v.as_bytes()[0] | 32 {
        b'i' if eq(v, "inherit") => Some(up),
        b'i' if eq(v, "initial") => Some(&ROOT),
        b'u' if eq(v, "unset") => Some(if passes_on(n) { up } else { &ROOT }),
        b'r' if eq(v, "revert") || eq(v, "revert-layer") => return,
        _ => None,
    };
    if let Some(of) = whole {
        copy(s, of, n);
        if n == "display" && !eq(v, "inherit") {
            s.display = Display::Inline;
        }
        if n.starts_with("text-decoration") {
            more.own = Own::default();
        } else if n == "box-shadow" || n.starts_with("outline") || n == "object-fit" {
            s.rare = 0;
        }
        for (name, bit) in [("display", Odd::DISPLAY), ("position", Odd::OUT), ("background", Odd::GROUND), ("text-decoration", Odd::LINES)] {
            if n == name {
                odd.set(bit, false);
            }
        }
        return odd.take(n, "initial");
    }
    if v.contains('(') && is_lost(n, v, em, vw) {
        odd.set(Odd::VALUE, true);
    }
    macro_rules! set {
        ($f:ident, $v:expr) => {
            if let Some(x) = $v {
                s.$f = x
            }
        };
    }
    let width = |v: &str| match v {
        "thin" => Some(1.0),
        "medium" => Some(3.0),
        "thick" => Some(5.0),
        _ => len(v, em, vw).and_then(Len::fixed).filter(|w| *w >= 0.0).map(|w| if w > 0.0 && w < 1.0 { 1.0 } else { w.floor() }),
    };
    match n {
        "display" => {
            let small = v.to_ascii_lowercase();
            s.alone = small == "flow-root";
            s.display = match small.as_str() {
                "none" => Display::None,
                "inline" => Display::Inline,
                "block" | "flow-root" => Display::Block,
                "inline-block" => Display::InlineBlock,
                "table" => Display::Table,
                "inline-table" => Display::InlineTable,
                "table-row" => Display::Row,
                "table-cell" => Display::Cell,
                "table-row-group" | "table-header-group" | "table-footer-group" => Display::Group,
                "table-column" | "table-column-group" => Display::Column,
                "table-caption" => Display::Caption,
                "flex" | "-webkit-flex" => Display::Flex,
                "inline-flex" | "-webkit-inline-flex" => Display::InlineFlex,
                "list-item" => Display::ListItem,
                "grid" | "inline-grid" | "contents" | "-webkit-box" | "-webkit-inline-box" | "ruby" | "math" => return odd.set(Odd::DISPLAY, true),
                _ => return,
            };
            odd.set(Odd::DISPLAY, false);
        }
        "float" => set!(
            float,
            Some(match v {
                "left" => -1,
                "right" => 1,
                _ => 0,
            })
        ),
        "clear" => set!(
            clear,
            Some(match v {
                "left" => 1,
                "right" => 2,
                "both" => 3,
                _ => 0,
            })
        ),
        "position" => {
            s.out = eq(v, "absolute") || eq(v, "fixed");
            odd.set(Odd::OUT, s.out);
            if eq(v, "relative") || s.rare > 0 {
                more.rare(s).moves = eq(v, "relative");
                more.moves = true;
            }
        }
        "visibility" => {
            // A row or a column that is folded away gives its room to the others.
            odd.set(Odd::VALUE, eq(v, "collapse"));
            set!(unseen, Some(!eq(v, "visible")))
        }
        "opacity" => {
            if let Some(o) = number(v) {
                s.opacity = o;
                more.fades |= o < 1.0;
            }
        }
        "overflow" | "overflow-x" | "overflow-y" => {
            s.clip = !v.split_ascii_whitespace().all(|one| eq(one, "visible"));
            odd.set(Odd::ROLLS, v.split_ascii_whitespace().any(|one| eq(one, "auto") || eq(one, "scroll")));
        }
        "width" | "min-width" | "max-width" | "flex-basis" if ["fit-content", "min-content", "max-content", "intrinsic", "min-intrinsic"].iter().any(|one| eq(v, one)) => odd.set(Odd::VALUE, true),
        "box-sizing" => set!(border_box, Some(eq(v, "border-box"))),
        "width" => set!(w, len(v, em, vw)),
        "height" => set!(h, len(v, em, vw)),
        "min-width" => set!(min_w, len(v, em, vw)),
        "min-height" => set!(min_h, len(v, em, vw)),
        "max-width" => set!(max_w, if eq(v, "none") { Some(Len::Auto) } else { len(v, em, vw) }),
        "max-height" => set!(max_h, if eq(v, "none") { Some(Len::Auto) } else { len(v, em, vw) }),
        "margin" => {
            if let Some(m) = cut_top(v, b' ').filter(|x| !x.is_empty()).map(|x| len(x, em, vw)).collect::<Option<Vec<_>>>().and_then(four) {
                (s.margin, s.usual) = (m, 0);
            }
        }
        "padding" => {
            if let Some(m) = cut_top(v, b' ').filter(|x| !x.is_empty()).map(|x| len(x, em, vw)).collect::<Option<Vec<_>>>().and_then(four) {
                s.pad = m;
            }
        }
        "margin-inline" | "margin-block" | "padding-inline" | "padding-block" => {
            let two: Option<Vec<Len>> = cut_top(v, b' ').filter(|x| !x.is_empty()).map(|x| len(x, em, vw)).collect();
            if let Some((a, b)) = two.and_then(|two| Some((*two.first()?, *two.last()?))) {
                if n == "margin-block" {
                    s.usual = 0;
                }
                let of = if n.starts_with('m') { &mut s.margin } else { &mut s.pad };
                if n.ends_with("inline") { (of[3], of[1]) = (a, b) } else { (of[0], of[2]) = (a, b) }
            }
        }
        "background-color" => {
            if let Some(c) = color(v) {
                s.bg = c
            }
        }
        "background" => {
            s.bg = cut_top(v, b' ').find_map(color).unwrap_or([0; 4]);
            s.ground = 0;
            odd.set(Odd::GROUND, false);
            if v.contains('(') {
                let mut ground = Ground::default();
                odd.set(Odd::GROUND, !ground.set(n, v, |v| len(v, em, vw)));
                if ground.kind != Kind::None {
                    more.grounds.push(ground);
                    s.ground = more.grounds.len() as u32;
                }
            }
        }
        "background-image" | "background-repeat" | "background-position" | "background-size" => {
            // Kept even without a picture, because that can come later.
            let mut ground = s.ground.checked_sub(1).map_or_else(Ground::default, |at| more.grounds[at as usize].clone());
            let good = ground.set(n, v, |v| len(v, em, vw));
            if !good || n == "background-image" {
                odd.set(Odd::GROUND, !good);
            }
            more.grounds.push(ground);
            s.ground = more.grounds.len() as u32;
        }
        "color" => set!(color, color(v)),
        "font-family" => {
            s.mono = eq(v, "monospace");
            set!(family, more.family(v));
        }
        // A word that is no weight, such as "regular", changes nothing.
        "font-weight" => {
            if let Some(weight) = weight(v, up) {
                (s.bold, s.thin) = weight;
            }
        }
        "font-style" => set!(italic, Some(eq(v, "italic") || eq(v, "oblique"))),
        "line-height" => set!(
            lh,
            if eq(v, "normal") {
                Some(LineH::Normal)
            } else if let Some(x) = number(v) {
                Some(LineH::Num(x))
            } else {
                match len(v, em, vw) {
                    Some(Len::Px(p)) => Some(LineH::Px(p)),
                    Some(Len::Mix(p, x)) => Some(LineH::Px(p * em + x)),
                    _ => None,
                }
            }
        ),
        "font" => {
            if let Some(font) = font(v) {
                (s.bold, s.thin) = weight(font.weight, up).unwrap_or_default();
                (s.italic, s.lh, s.mono) = (font.italic, LineH::Normal, eq(font.family, "monospace"));
                s.family = more.family(font.family).unwrap_or(s.family);
                if let Some(high) = font.lh {
                    apply(s, up, &Decl { name: "line-height", value: high, important: false }, vw, odd, more);
                }
            }
        }
        "text-align" => {
            s.center = None;
            set!(
                align,
                Some(match v.to_ascii_lowercase().as_str() {
                    "left" => Align::Left,
                    "right" | "end" => Align::Right,
                    "center" => Align::Center,
                    "justify" => Align::Justify,
                    "start" => Align::Start,
                    _ => return,
                })
            )
        }
        "vertical-align" => {
            s.valign = match v.to_ascii_lowercase().as_str() {
                "top" => VAlign::Top,
                "text-top" => VAlign::TextTop,
                "middle" => VAlign::Middle,
                "bottom" => VAlign::Bottom,
                "text-bottom" => VAlign::TextBottom,
                "sub" => VAlign::Sub,
                "super" => VAlign::Super,
                "baseline" => VAlign::Baseline,
                "-webkit-baseline-middle" => VAlign::Half,
                _ => {
                    // A part is one of the height of the line.
                    let line = match s.lh {
                        LineH::Normal => em * 1.15,
                        LineH::Num(x) => x * em,
                        LineH::Px(px) => px,
                    };
                    let Some(rise) = len(v, em, vw).and_then(|len| len.px(line)) else { return };
                    s.rise = rise;
                    if rise == 0.0 { VAlign::Baseline } else { VAlign::Rise }
                }
            };
        }
        "hyphens" => s.hyphens = if eq(v, "none") { 1 } else { 2 * u8::from(eq(v, "auto")) },
        "white-space" => set!(
            white,
            Some(match v.to_ascii_lowercase().as_str() {
                "nowrap" => White::Nowrap,
                "pre" => White::Pre,
                "pre-wrap" | "break-spaces" => White::PreWrap,
                "pre-line" => White::PreLine,
                _ => White::Normal,
            })
        ),
        "text-transform" => set!(
            upper,
            Some(match v.to_ascii_lowercase().as_str() {
                "uppercase" => 1,
                "lowercase" => 2,
                "capitalize" => 3,
                _ => 0,
            })
        ),
        "text-decoration" | "text-decoration-line" | "text-decoration-style" | "text-decoration-color" | "text-decoration-thickness" | "text-underline-offset" => {
            let own = &mut more.own;
            match n {
                "text-decoration" => *own = Own { gap: own.gap, ..Own::default() },
                "text-decoration-line" => own.on = [false; 3],
                _ => {}
            }
            for word in cut_top(v, b' ').filter(|word| !word.is_empty()) {
                match word.to_ascii_lowercase().as_str() {
                    "underline" => own.on[0] = true,
                    "line-through" => own.on[1] = true,
                    "overline" => own.on[2] = true,
                    "wavy" => own.how = Some(Stroke::Wavy),
                    "none" | "auto" | "from-font" => {
                        if n == "text-underline-offset" {
                            own.gap = None;
                        } else if n == "text-decoration-thickness" {
                            own.thick = None;
                        }
                    }
                    word => {
                        if let Some(how) = Stroke::of(word) {
                            own.how = Some(how);
                        } else if let Some(color) = color(word) {
                            own.color = Some(color);
                        } else if let Some(size) = len(word, em, vw).and_then(|len| len.px(em)) {
                            if n == "text-underline-offset" { own.gap = Some(size) } else { own.thick = Some(size) }
                        }
                    }
                }
            }
        }
        "text-shadow" => {
            if let Some(all) = shadows(v, em, vw) {
                s.glow = 0;
                if !all.is_empty() {
                    more.glows.push(all);
                    s.glow = more.glows.len() as u32;
                }
            }
        }
        "background-clip" => {
            let inner = eq(v, "padding-box");
            if s.rare > 0 || inner {
                more.rare(s).inner = inner;
            }
            odd.take(n, v)
        }
        "box-shadow" => {
            if let Some(all) = shadows(v, em, vw)
                && (s.rare > 0 || !all.is_empty())
            {
                more.rare(s).shadows = all;
            }
        }
        "outline" | "outline-style" | "outline-width" | "outline-color" | "outline-offset" => {
            let line = &mut more.rare(s).outline;
            if n == "outline" {
                *line = (3.0, Stroke::None, None, line.3);
            }
            if n == "outline-offset" {
                line.3 = len(v, em, vw).and_then(Len::fixed).unwrap_or(0.0);
                return;
            }
            for word in cut_top(v, b' ').filter(|word| !word.is_empty()) {
                if let Some(how) = Stroke::of(word) {
                    line.1 = how;
                } else if let Some(wide) = width(word) {
                    line.0 = wide;
                } else if let Some(color) = color(word) {
                    line.2 = Some(color);
                }
            }
        }
        "object-fit" => {
            let fit = match v.to_ascii_lowercase().as_str() {
                "contain" => Some(Fit::Contain),
                "cover" => Some(Fit::Cover),
                "none" => Some(Fit::Own),
                "scale-down" => Some(Fit::Less),
                "fill" => None,
                _ => return,
            };
            if fit.is_some() || s.rare > 0 {
                more.rare(s).fit = fit;
            }
        }
        "top" | "right" | "bottom" | "left" => {
            if let (Some(i), Some(l)) = (side(n), len(v, em, vw)) {
                more.rare(s).at[i] = l;
            }
        }
        "inset" => {
            if let Some(all) = cut_top(v, b' ').filter(|x| !x.is_empty()).map(|x| len(x, em, vw)).collect::<Option<Vec<_>>>().and_then(four) {
                more.rare(s).at = all;
            }
        }
        "text-indent" => set!(indent, cut_top(v, b' ').find_map(|word| len(word, em, vw)).filter(|len| *len != Len::Auto)),
        "word-spacing" => set!(apart, if eq(v, "normal") { Some(0.0) } else { len(v, em, vw).and_then(|len| len.px(em)) }),
        "tab-size" => set!(tab, v.parse().ok().or_else(|| len(v, em, vw).and_then(Len::fixed).map(|far| -far)).filter(|_| !v.starts_with('-'))),
        "caption-side" => set!(under, if eq(v, "bottom") { Some(true) } else { eq(v, "top").then_some(false) }),
        "letter-spacing" => set!(spacing, if eq(v, "normal") { Some(0.0) } else { len(v, em, vw).and_then(Len::fixed) }),
        "border-collapse" => set!(collapse, Some(eq(v, "collapse"))),
        "border-spacing" => {
            let x: Vec<f32> = v.split_ascii_whitespace().filter_map(|x| len(x, em, vw)?.fixed()).collect();
            if let Some(a) = x.first() {
                s.gaps = (*a, *x.last().unwrap());
            }
        }
        "table-layout" => s.fixed = eq(v, "fixed"),
        "list-style-position" => s.inside = eq(v, "inside"),
        "list-style" | "list-style-type" => {
            let l = v.to_ascii_lowercase();
            if n == "list-style" {
                s.inside = l.contains("inside");
            }
            s.list = l.split_ascii_whitespace().find_map(list).unwrap_or(1);
        }
        "word-wrap" | "overflow-wrap" => set!(
            brk,
            match v.to_ascii_lowercase().as_str() {
                "normal" => Some(0),
                "break-word" => Some(1),
                "anywhere" => Some(2),
                _ => None,
            }
        ),
        "word-break" => set!(
            cuts,
            match v.to_ascii_lowercase().as_str() {
                "normal" => Some(0),
                "break-all" => Some(1),
                "keep-all" => Some(2),
                "break-word" => Some(3),
                _ => None,
            }
        ),
        "direction" => {
            s.rtl = eq(v, "rtl");
        }
        "flex-direction" => {
            s.dir_col = v.starts_with("column");
            s.reverse = v.ends_with("reverse");
        }
        "flex-wrap" => s.wrap = v.starts_with("wrap"),
        "flex-flow" => {
            s.dir_col = v.contains("column");
            s.wrap = v.contains("wrap") && !v.contains("nowrap");
        }
        "flex-grow" => s.grow = number(v).unwrap_or(0.0),
        "flex-shrink" => s.shrink = number(v).unwrap_or(1.0),
        "flex-basis" => s.basis = len(v, em, vw).unwrap_or(Len::Auto),
        "order" => s.order = v.parse().unwrap_or(0),
        "flex" => {
            let t: Vec<&str> = v.split_ascii_whitespace().collect();
            match t[..] {
                ["none"] => (s.grow, s.shrink, s.basis) = (0.0, 0.0, Len::Auto),
                ["auto"] => (s.grow, s.shrink, s.basis) = (1.0, 1.0, Len::Auto),
                _ => {
                    let nums: Vec<f32> = t.iter().filter_map(|x| number(x)).collect();
                    s.grow = *nums.first().unwrap_or(&1.0);
                    s.shrink = *nums.get(1).unwrap_or(&1.0);
                    s.basis = t.iter().find_map(|x| if x.parse::<f32>().is_ok() { None } else { len(x, em, vw) }).unwrap_or(Len::Px(0.0));
                }
            }
        }
        "justify-content" | "align-items" | "align-self" => {
            let j = match v {
                "center" => Just::Center,
                "flex-end" | "end" | "right" => Just::End,
                "space-between" => Just::Between,
                "space-around" => Just::Around,
                "space-evenly" => Just::Evenly,
                "stretch" | "normal" => Just::Stretch,
                "auto" => Just::Auto,
                _ => Just::Start,
            };
            match n {
                "justify-content" => s.justify = j,
                "align-items" => s.items = j,
                _ => s.own = j,
            }
        }
        "gap" | "grid-gap" => {
            let x: Vec<f32> = v.split_ascii_whitespace().filter_map(|x| len(x, em, vw)?.fixed()).collect();
            if let Some(a) = x.first() {
                s.gap = (*a, *x.last().unwrap());
            }
        }
        "column-gap" => s.gap.1 = len(v, em, vw).and_then(Len::fixed).unwrap_or(0.0),
        "row-gap" => s.gap.0 = len(v, em, vw).and_then(Len::fixed).unwrap_or(0.0),
        "border-radius" => {
            let read = |v: &str| v.split_ascii_whitespace().map(|x| radius(x, em, vw)).collect::<Option<Vec<_>>>().and_then(four);
            let (wide, tall) = v.split_once('/').map_or((v, None), |(wide, tall)| (wide, Some(tall)));
            let (Some(wide), tall) = (read(wide), tall.map(read)) else { return };
            if tall == Some(None) {
                return;
            }
            s.radius = wide;
            if tall.is_some() || s.rare > 0 {
                more.rare(s).tall = tall.flatten();
            }
        }
        "border-color" => {
            if let Some(c) = cut_top(v, b' ').filter(|x| !x.is_empty()).map(|x| Some(color(x))).collect::<Option<Vec<_>>>().and_then(four) {
                s.border_c = c
            }
        }
        "border-width" => {
            if let Some(c) = v.split_ascii_whitespace().map(width).collect::<Option<Vec<_>>>().and_then(four) {
                s.border = c
            }
        }
        "border-style" => {
            if let Some(c) = v.split_ascii_whitespace().map(Stroke::of).collect::<Option<Vec<_>>>().and_then(four) {
                s.line = c
            }
        }
        "border-inline" | "border-block" => {
            for i in if n.ends_with("inline") { [1, 3] } else { [0, 2] } {
                border(s, i, v, &width);
            }
        }
        "border-inline-width" | "border-inline-style" | "border-inline-color" | "border-block-width" | "border-block-style" | "border-block-color" => {
            let words: Vec<&str> = cut_top(v, b' ').filter(|word| !word.is_empty()).collect();
            let (Some(first), Some(last)) = (words.first(), words.last()) else { return };
            let sides = if n.contains("inline") { [(3, first), (1, last)] } else { [(0, first), (2, last)] };
            for (i, word) in sides {
                if n.ends_with("width") {
                    s.border[i] = width(word).unwrap_or(s.border[i]);
                } else if n.ends_with("style") {
                    s.line[i] = Stroke::of(word).unwrap_or(s.line[i]);
                } else {
                    s.border_c[i] = color(word);
                }
            }
        }
        _ => {
            let Some((a, b)) = n.split_once('-') else {
                if n == "border" {
                    for i in 0..4 {
                        border(s, i, v, &width);
                    }
                    return;
                }
                return odd.take(n, v);
            };
            match a {
                "margin" => {
                    if let (Some(i), Some(l)) = (side(b), len(v, em, vw)) {
                        s.margin[i] = l;
                        s.usual &= !(1 << i);
                    }
                }
                "padding" => {
                    if let (Some(i), Some(l)) = (side(b), len(v, em, vw)) {
                        s.pad[i] = l
                    }
                }
                "border" => {
                    if let Some(i) = side(b) {
                        border(s, i, v, &width)
                    } else if let Some((x, what)) = b.split_once('-') {
                        if let Some(i) = side(x) {
                            match what {
                                "width" => {
                                    if let Some(w) = width(v) {
                                        s.border[i] = w
                                    }
                                }
                                "color" => {
                                    if let Some(c) = color(v) {
                                        s.border_c[i] = Some(c)
                                    } else if eq(v, "currentcolor") {
                                        s.border_c[i] = None
                                    }
                                }
                                "style" => s.line[i] = Stroke::of(v).unwrap_or(s.line[i]),
                                "left-radius" | "right-radius" => {
                                    let at = match (i == 0, what.starts_with('l')) {
                                        (true, true) => 0,
                                        (true, false) => 1,
                                        (false, false) => 2,
                                        (false, true) => 3,
                                    };
                                    let all: Vec<f32> = v.split_ascii_whitespace().filter_map(|x| radius(x, em, vw)).collect();
                                    let (Some(wide), Some(tall)) = (all.first(), all.last()) else { return };
                                    if wide != tall || s.rare > 0 && more.rares[s.rare as usize - 1].tall.is_some() {
                                        let had = s.radius;
                                        more.rare(s).tall.get_or_insert(had)[at] = *tall;
                                    }
                                    s.radius[at] = *wide;
                                }
                                _ => {}
                            }
                        } else {
                            odd.take(n, v);
                        }
                    } else {
                        odd.take(n, v);
                    }
                }
                _ => odd.take(n, v),
            }
        }
    }
}
/// A corner in pixels, or as a part of the sides, which is written as less than nothing.
fn radius(v: &str, em: f32, vw: View) -> Option<f32> {
    match len(v, em, vw)? {
        Len::Px(px) if px >= 0.0 => Some(px),
        Len::Mix(part, more) if part > 0.0 && more == 0.0 => Some(-part),
        Len::Mix(_, more) => Some(more.max(0.0)),
        _ => None,
    }
}
/// The shadows of a box or of letters, the first one on top. One that cannot be read makes browsers leave out all.
fn shadows(v: &str, em: f32, vw: View) -> Option<Vec<Shadow>> {
    if eq(v, "none") {
        return Some(vec![]);
    }
    cut_top(v, b',')
        .map(|one| {
            let (mut sizes, mut paint, mut inside) = (vec![], None, false);
            for word in cut_top(one, b' ').map(str::trim).filter(|word| !word.is_empty()) {
                if eq(word, "inset") {
                    inside = true;
                } else if let Some(size) = len(word, em, vw) {
                    sizes.push(size.fixed()?);
                } else if !eq(word, "currentcolor") {
                    paint = Some(color(word)?);
                }
            }
            let at = |at: usize| sizes.get(at).copied().unwrap_or(0.0);
            ((2..=4).contains(&sizes.len()) && at(2) >= 0.0).then(|| Shadow { x: at(0), y: at(1), blur: at(2).min(300.0), spread: at(3), color: paint, inside })
        })
        .collect()
}
fn border(s: &mut Style, i: usize, v: &str, width: &dyn Fn(&str) -> Option<f32>) {
    let (mut wide, mut line, mut paint) = (3.0, Stroke::None, None);
    for t in cut_top(v, b' ').filter(|t| !t.is_empty()) {
        if let Some(how) = Stroke::of(t) {
            line = how
        } else if let Some(w) = width(t) {
            wide = w
        } else if let Some(c) = color(t) {
            paint = Some(c)
        }
    }
    (s.border[i], s.line[i], s.border_c[i]) = (wide, line, paint);
}
/// The number of a kind of mark: 0 for none, 1, 3 and 4 for signs, and the others for ways to count.
fn list(word: &str) -> Option<u8> {
    Some(match word {
        "none" => 0,
        "disc" => 1,
        "decimal" => 2,
        "circle" => 3,
        "square" => 4,
        "lower-alpha" | "lower-latin" => 5,
        "upper-alpha" | "upper-latin" => 6,
        "lower-roman" => 7,
        "upper-roman" => 8,
        "decimal-leading-zero" => 9,
        _ => return None,
    })
}
fn attr_len(v: &str) -> Option<Len> {
    let v = v.trim();
    let end = v.bytes().position(|c| !c.is_ascii_digit() && c != b'.').unwrap_or(v.len());
    let n = number(&v[..end])?;
    Some(if v[end..].starts_with('%') { Len::Mix(n / 100.0, 0.0) } else { Len::Px(n) })
}

/// What an element is when it floats or stands in a flexible box. Then a cell is no part of a table any more.
fn alone(display: Display) -> Display {
    use Display::*;
    match display {
        Inline | InlineBlock | Cell | Row | Group | Caption | Column => Block,
        InlineTable => Table,
        InlineFlex => Flex,
        x => x,
    }
}
/// The style of every node. A text has the style of the element around it.
pub fn styles<'a>(d: &Dom<'a>, sheet: &mut Sheet<'a>, vw: f32) -> Vec<Style> {
    let mut out: Vec<Style> = Vec::with_capacity(d.nodes.len());
    let mut hits: Vec<(u32, u32)> = vec![];
    let mut own: Vec<Decl<'a>> = vec![];
    let mut unsure = false;
    let mut more = More::default();
    let mut link = [0, 0, 238, 255];
    let mut vw = View { w: vw, rem: 16.0 };
    let counts = sheet.rules.iter().flat_map(|rule| &rule.parts).any(|(part, _)| !part.tests.is_empty());
    let places = if counts { Places::new(d) } else { Places::default() };
    for n in 0..d.nodes.len() as u32 {
        let node = &d.nodes[n as usize];
        let up = if node.parent == NONE { ROOT } else { out[node.parent as usize] };
        if node.tag == Tag::Text {
            out.push(Style { display: Display::Inline, float: 0, clear: 0, ..up });
            continue;
        }
        let mut s = up.child();
        more.own = Own::default();
        usual(d, n, &mut s, &up, &mut more.own, &mut link);
        if d.quirks && node.tag == Tag::Table {
            // In a page of old a table does not take the colour of what is around it, but that of the page.
            s.color = out.get(1).map_or(ROOT.color, |body| body.color);
        }
        if matches!(node.tag, Tag::Body | Tag::Table | Tag::Td | Tag::Th | Tag::Tr)
            && let Some(address) = d.attr(n, "background").map(str::trim).filter(|address| !address.is_empty())
        {
            more.grounds.push(Ground { kind: Kind::Picture(address.into()), ..Ground::default() });
            s.ground = more.grounds.len() as u32;
        }
        hits.clear();
        if !sheet.rules.is_empty() {
            let mut take = |list: &[u32]| {
                for i in list {
                    let r = &sheet.rules[*i as usize];
                    if matches(d, &places, n, r, 0) {
                        hits.push((r.spec, *i));
                    }
                }
            };
            if let Some(c) = d.attr(n, "class") {
                for c in c.split_ascii_whitespace() {
                    if let Some(l) = sheet.by_class.get(c) {
                        take(l);
                    }
                }
            }
            if let Some(l) = d.attr(n, "id").and_then(|i| sheet.by_id.get(i)) {
                take(l);
            }
            for (t, i) in &sheet.by_tag {
                if *t == node.tag {
                    take(&[*i]);
                }
            }
            take(&sheet.any);
            hits.sort_unstable();
            hits.dedup();
        }
        let mut odd = Odd::default();
        let mut strange = beyond::tag(d, n) == Some(true);
        if !hits.is_empty() {
            hits.retain(|(_, i)| match sheet.rules[*i as usize].does {
                Does::Style => true,
                Does::Odd => {
                    strange = true;
                    false
                }
                Does::Holds => {
                    s.alone = true;
                    false
                }
            });
        }
        own.clear();
        if let Some(t) = d.attr(n, "style") {
            decls(t, &mut own);
        }
        let before = s.size;
        let all = |important: bool| {
            hits.iter()
                .flat_map(|(_, i)| {
                    let (a, b) = sheet.rules[*i as usize].decls;
                    &sheet.decls[a as usize..b as usize]
                })
                .chain(own.iter())
                .filter(move |x| x.important == important)
        };
        for x in all(false).chain(all(true)) {
            if eq(x.name, "font-size") {
                font_size(&mut s, &up, x.value, vw);
            } else if eq(x.name, "font-family") {
                s.mono = if eq(x.value, "inherit") { up.mono } else { eq(x.value, "monospace") };
            } else if eq(x.name, "font")
                && let Some(font) = font(x.value)
            {
                font_size(&mut s, &up, font.size, vw);
                s.mono = eq(font.family, "monospace");
            }
        }
        fit_mono(&mut s, &up);
        // The space above and below that browsers give is counted in letters, so it grows with them.
        if s.size != before && before > 0.0 && matches!(node.tag, Tag::H1 | Tag::H2 | Tag::H3 | Tag::H4 | Tag::H5 | Tag::H6 | Tag::P | Tag::Ul | Tag::Ol | Tag::Dl | Tag::Pre | Tag::Blockquote | Tag::Figure | Tag::Hr) {
            for side in [0, 2] {
                if let Len::Px(px) = s.margin[side] {
                    s.margin[side] = Len::Px(px * s.size / before);
                }
            }
        }
        for x in all(false).chain(all(true)) {
            apply(&mut s, &up, x, vw, &mut odd, &mut more);
        }
        if node.tag == Tag::Img && s.display == Display::Inline {
            s.display = Display::InlineBlock;
        }
        if s.float != 0 {
            s.display = alone(s.display);
        }
        if s.out {
            s.hidden = false;
        }
        if up.display == Display::None {
            s.display = Display::None;
        }
        if matches!(up.display, Display::Flex | Display::InlineFlex) {
            s.float = 0;
            s.display = alone(s.display);
        }
        s.size = s.size.clamp(0.0, TALLEST);
        if n == 0 {
            vw.rem = s.size;
        }
        if s.lines > 0 && (s.float != 0 || s.out || matches!(s.display, Display::InlineBlock | Display::InlineTable | Display::InlineFlex)) {
            s.lines = 0;
        }
        if more.own.on.contains(&true) {
            let set = |at: u32| at.checked_sub(1).map(|at| &more.lines[at as usize]);
            let (mut all, mut behind) = set(s.lines).map_or(([None; 3], 0), |lines| (lines.own, lines.behind));
            let mut hidden = [None; 3];
            let Own { on, how, color, thick, gap } = more.own;
            let how = how.unwrap_or(Stroke::Solid);
            strange |= how == Stroke::Wavy;
            for ((line, before), _) in all.iter_mut().zip(&mut hidden).zip(on).filter(|(_, on)| *on) {
                let new = Line { color: color.unwrap_or(s.color), how, thick, gap, size: s.size, node: n };
                // A second line on the same place covers the first one, unless it has holes.
                let old = line.replace(new).filter(|old: &Line| how != Stroke::Solid || (old.thick, old.gap, old.size) != (thick, gap, s.size));
                *before = old;
            }
            // No mail means more than a few of them on one word.
            if hidden.iter().any(Option::is_some) && std::iter::successors(set(behind), |lines| set(lines.behind)).count() < 3 {
                more.lines.push(Lines { own: hidden, behind });
                behind = more.lines.len() as u32;
            }
            more.lines.push(Lines { own: all, behind });
            s.lines = more.lines.len() as u32;
        }
        if s.display != Display::None {
            if s.h == Len::Auto && s.max_h == Len::Auto {
                odd.set(Odd::ROLLS, false);
            }
            unsure |= strange || odd.shows(s.clip);
        }
        out.push(s);
    }
    sheet.unsure |= unsure;
    sheet.more = more;
    out
}
/// A colour as old attributes write it, where the sign in front was often forgotten.
fn attr_color(v: &str) -> Option<Color> {
    let v = v.trim();
    color(v).or_else(|| color(&format!("#{v}")))
}
/// What browsers give an element before any CSS, with the old attributes. `link` is the colour that the mail gives to links.
fn usual(d: &Dom, n: u32, s: &mut Style, up: &Style, own: &mut Own, link: &mut Color) {
    use Tag::*;
    let t = d.nodes[n as usize].tag;
    let a = |x: &str| d.attr(n, x);
    let em = s.size;
    let head = |s: &mut super::style::Style, k: f32, m: f32| {
        (s.size, s.word) = (em * k, 0);
        (s.bold, s.thin) = (true, false);
        s.margin[0] = Len::Px(s.size * m);
        s.margin[2] = s.margin[0];
    };
    s.display = match t {
        Table => Display::Table,
        Tr => Display::Row,
        Td | Th => Display::Cell,
        Tbody | Thead | Tfoot => Display::Group,
        Caption => Display::Caption,
        Colgroup | Col => Display::Column,
        Li => Display::ListItem,
        Html | Body | Div | P | Center | Ul | Ol | Dl | Dt | Dd | H1 | H2 | H3 | H4 | H5 | H6 | Blockquote | Pre | Hr | Section | Article | Header | Footer | Main
        | Nav | Aside | Address | Figure | Figcaption | Form | Fieldset | Details | Summary => Display::Block,
        Img | Input | Button => Display::InlineBlock,
        Style | Script | Title | Head => Display::None,
        _ => Display::Inline,
    };
    if a("hidden").is_some() || beyond::tag(d, n).is_none() {
        s.display = Display::None;
    }
    if d.quirks {
        match t {
            P | Pre => s.usual = 5,
            Dl | Ul | Ol | H1 | H2 | H3 | H4 | H5 | H6 | Blockquote => s.usual = 1,
            Form => s.margin[2] = Len::Px(em),
            Li => s.inside = !std::iter::successors(Some(n), |n| Some(d.nodes[*n as usize].parent).filter(|up| *up != NONE)).any(|n| matches!(d.nodes[n as usize].tag, Ul | Ol)),
            Img => match a("align") {
                Some(side) if side.eq_ignore_ascii_case("left") => s.margin[1] = Len::Px(3.0),
                Some(side) if side.eq_ignore_ascii_case("right") => s.margin[3] = Len::Px(3.0),
                _ => {}
            },
            _ => {}
        }
    }
    match t {
        Mark => (s.bg, s.color) = ([255, 255, 0, 255], ROOT.color),
        Body => {
            s.margin = [Len::Px(8.0); 4];
            s.color = a("text").and_then(attr_color).unwrap_or(s.color);
            *link = a("link").and_then(attr_color).unwrap_or(*link);
        }
        P | Dl => {
            s.margin[0] = Len::Px(em);
            s.margin[2] = Len::Px(em);
        }
        Ul | Ol => {
            let (mut deep, mut p) = (0, d.nodes[n as usize].parent);
            while p != NONE {
                deep += matches!(d.nodes[p as usize].tag, Ul | Ol) as u8;
                p = d.nodes[p as usize].parent;
            }
            if deep == 0 {
                s.margin[0] = Len::Px(em);
                s.margin[2] = Len::Px(em);
            }
            s.pad[3] = Len::Px(40.0);
            s.list = match deep {
                _ if t == Ol => 2,
                0 => 1,
                1 => 3,
                _ => 4,
            };
        }
        H1 => head(s, 2.0, 0.67),
        H2 => head(s, 1.5, 0.83),
        H3 => head(s, 1.17, 1.0),
        H4 => head(s, 1.0, 1.33),
        H5 => head(s, 0.83, 1.67),
        H6 => head(s, 0.67, 2.33),
        Blockquote | Figure => s.margin = [Len::Px(em), Len::Px(40.0), Len::Px(em), Len::Px(40.0)],
        Dd => s.margin[3] = Len::Px(40.0),
        B | Strong => (s.bold, s.thin) = (!up.thin, false),
        Caption => {
            (s.align, s.center) = (Align::Center, Some(Align::Center));
            s.under |= a("align").or_else(|| a("valign")).is_some_and(|side| eq(side, "bottom"));
        }
        I | Em | Cite | Var | Dfn | Address => s.italic = true,
        U | Ins => own.on[0] = true,
        S | Strike | Del => own.on[1] = true,
        Abbr | Acronym if a("title").is_some() => (own.on[0], own.how) = (true, Some(Stroke::Dotted)),
        Nobr => s.white = White::Nowrap,
        Br => {
            s.clear = match a("clear").map(str::to_ascii_lowercase).as_deref() {
                Some("left") => 1,
                Some("right") => 2,
                Some("all" | "both") => 3,
                _ => 0,
            }
        }
        Pre | Code | Tt | Kbd | Samp => {
            (s.family, s.mono) = (2, true);
            if t == Pre {
                s.white = White::Pre;
                s.margin[0] = Len::Px(s.size);
                s.margin[2] = Len::Px(s.size);
            }
        }
        Small => (s.size, s.word) = (em / 1.2, 0),
        Big => (s.size, s.word) = (em * 1.2, 0),
        Sub => {
            s.valign = VAlign::Sub;
            (s.size, s.word) = (em / 1.2, 0);
        }
        Sup => {
            s.valign = VAlign::Super;
            (s.size, s.word) = (em / 1.2, 0);
        }
        A => {
            if a("href").is_some() {
                s.color = *link;
                own.on[0] = true;
            }
        }
        Center => {
            s.align = Align::Center;
            s.center = Some(Align::Center);
        }
        Hr => {
            s.margin = [Len::Px(em / 2.0), Len::Auto, Len::Px(em / 2.0), Len::Auto];
            s.clip = true;
            s.line = [Stroke::Inset; 4];
            s.border = [1.0; 4];
            let grey = [128, 128, 128, 255];
            s.border_c = [Some(grey); 4];
            if let Some(paint) = a("color").and_then(attr_color).or(a("noshade").map(|_| grey)) {
                (s.line, s.border_c, s.bg) = ([Stroke::Solid; 4], [Some(paint); 4], paint);
            }
            match a("size").and_then(|size| size.trim().parse::<f32>().ok()) {
                Some(size) if size > 1.0 => s.h = Len::Px(most(size - 2.0)),
                Some(_) => s.border[2] = 0.0,
                None => {}
            }
            match a("align").map(str::to_ascii_lowercase).as_deref() {
                Some("left") => s.margin[3] = Len::Px(0.0),
                Some("right") => s.margin[1] = Len::Px(0.0),
                _ => {}
            }
        }
        Font => {
            if let Some(c) = a("color").and_then(attr_color) {
                s.color = c;
            }
            if let Some(f) = a("face") {
                s.family = family(f).unwrap_or(s.family);
                s.mono = eq(f, "monospace");
            }
            if let Some(z) = a("size") {
                let k = if let Some(p) = z.strip_prefix('+') {
                    3 + p.parse::<i32>().unwrap_or(0)
                } else if z.starts_with('-') {
                    3 + z.parse::<i32>().unwrap_or(0)
                } else {
                    z.parse().unwrap_or(3)
                };
                // The smallest word for a size has no number.
                (s.word, s.exact) = (k.clamp(1, 7) as u8 + 1, false);
            }
        }
        Table => {
            s.gaps = (2.0, 2.0);
            s.collapse = false;
            s.indent = Len::Px(0.0);
            s.border_box = true;
            s.center = None;
            if d.quirks {
                (s.size, s.word, s.exact) = (16.0, 4, false);
                s.bold = false;
                s.italic = false;
                s.lh = LineH::Normal;
                s.align = Align::Start;
                s.white = White::Normal;
            } else if up.center.is_some() {
                s.align = Align::Start;
            }
            if let Some(g) = a("cellspacing").and_then(attr_len) {
                s.gaps = (g.or0(0.0), g.or0(0.0));
            }
            match a("align").map(str::to_ascii_lowercase).as_deref() {
                Some("center") => {
                    s.margin[1] = Len::Auto;
                    s.margin[3] = Len::Auto;
                }
                Some("left") => s.float = -1,
                Some("right") => s.float = 1,
                _ => {}
            }
            let (rules, frame) = (a("rules"), a("frame"));
            let wide = a("border").map_or(rules.or(frame).map_or(0.0, |_| 1.0), |b| b.trim().trim_end_matches("px").parse::<f32>().unwrap_or(1.0));
            if wide > 0.0 {
                s.border = [most(wide); 4];
                s.border_c = [a("bordercolor").and_then(attr_color); 4];
                s.line = [if rules.is_some() { Stroke::Solid } else { Stroke::Outset }; 4];
                let shown = match frame.map(str::to_ascii_lowercase).as_deref() {
                    Some("void") => [false; 4],
                    Some("above") => [true, false, false, false],
                    Some("below") => [false, false, true, false],
                    Some("hsides") => [true, false, true, false],
                    Some("vsides") => [false, true, false, true],
                    Some("lhs") => [false, false, false, true],
                    Some("rhs") => [false, true, false, false],
                    _ => [rules.is_none() || a("border").is_some() || frame.is_some(); 4],
                };
                for (line, _) in s.line.iter_mut().zip(shown).filter(|(_, shown)| !shown) {
                    *line = Stroke::Hidden;
                }
            }
            s.collapse = rules.is_some();
        }
        Tbody | Thead | Tfoot | Tr => {
            s.border_c = up.border_c;
            s.valign = if t == Tr { up.valign } else { VAlign::Middle };
            let rules = |table: u32| d.attr(table, "rules").map(str::to_ascii_lowercase);
            let mut p = d.nodes[n as usize].parent;
            if t == Tr {
                p = d.nodes[p as usize].parent;
            }
            if p != NONE && rules(p).as_deref() == Some(if t == Tr { "rows" } else { "groups" }) {
                (s.line, s.border) = ([Stroke::Solid, Stroke::None, Stroke::Solid, Stroke::None], [1.0; 4]);
            }
        }
        Td | Th => {
            s.pad = [Len::Px(1.0); 4];
            (s.valign, s.rise, s.border_c) = (up.valign, up.rise, up.border_c);
            if t == Th {
                s.bold = true;
                if up.align == Align::Start {
                    s.align = Align::Center;
                }
            }
            let mut p = d.nodes[n as usize].parent;
            while p != NONE && d.nodes[p as usize].tag != Table {
                p = d.nodes[p as usize].parent;
            }
            if p != NONE {
                if let Some(c) = d.attr(p, "cellpadding").and_then(attr_len) {
                    s.pad = [c; 4];
                }
                let line = match d.attr(p, "rules").map(str::to_ascii_lowercase).as_deref() {
                    Some("all") => [Stroke::Solid; 4],
                    Some("cols") => [Stroke::None, Stroke::Solid, Stroke::None, Stroke::Solid],
                    None if d.attr(p, "border").is_some_and(|b| number(b.trim()) != Some(0.0)) => [Stroke::Inset; 4],
                    _ => [Stroke::None; 4],
                };
                if line != [Stroke::None; 4] {
                    (s.line, s.border) = (line, [1.0; 4]);
                }
            }
            if a("nowrap").is_some() {
                s.white = White::Nowrap;
            }
        }
        Img => {
            s.border = [0.0; 4];
            if let Some(b) = a("border").and_then(|b| number(b.trim())).filter(|b| *b > 0.0) {
                s.line = [Stroke::Solid; 4];
                s.border = [most(b); 4];
            }
            match a("align").map(str::to_ascii_lowercase).as_deref() {
                Some("left") => s.float = -1,
                Some("right") => s.float = 1,
                Some("middle" | "center") => s.valign = VAlign::Half,
                Some("absmiddle") => s.valign = VAlign::Middle,
                Some("top") => s.valign = VAlign::Top,
                Some("texttop") => s.valign = VAlign::TextTop,
                Some("absbottom") => s.valign = VAlign::Bottom,
                _ => {}
            }
            for (name, sides) in [("hspace", [1, 3]), ("vspace", [0, 2])] {
                if let Some(space) = a(name).and_then(attr_len) {
                    for side in sides {
                        s.margin[side] = space;
                    }
                }
            }
        }
        Button | Input => {}
        _ => {}
    }
    if matches!(t, Table | Td | Th | Img | Hr | Col)
        && let Some(w) = a("width").and_then(attr_len)
        && w != Len::Px(0.0)
    {
        s.w = w;
    }
    if matches!(t, Table | Td | Th | Img | Tr)
        && let Some(h) = a("height").and_then(attr_len)
    {
        s.h = h;
    }
    if matches!(t, Table | Td | Th | Tr | Body | Tbody)
        && let Some(c) = a("bgcolor").and_then(attr_color)
    {
        s.bg = c;
    }
    if matches!(t, Td | Th | Tr | Div | P | Tbody | H1 | H2 | H3 | H4)
        && let Some(v) = a("align")
    {
        let al = match v.to_ascii_lowercase().as_str() {
            "center" | "middle" => Some(Align::Center),
            "right" => Some(Align::Right),
            "left" => Some(Align::Left),
            "justify" => Some(Align::Justify),
            _ => None,
        };
        if let Some(al) = al {
            s.align = al;
            if matches!(t, Td | Th | Tr | Div | Tbody) {
                s.center = Some(al);
            }
        }
    }
    if matches!(t, Td | Th | Tr | Tbody | Thead | Tfoot)
        && let Some(v) = a("valign")
    {
        s.valign = valign(v);
    }
    if matches!(t, Ul | Ol | Li)
        && let Some(kind) = a("type")
    {
        s.list = match kind.trim() {
            "1" => 2,
            "a" => 5,
            "A" => 6,
            "i" => 7,
            "I" => 8,
            word => list(&word.to_ascii_lowercase()).unwrap_or(s.list),
        };
    }
    if let Some(way) = a("dir") {
        s.rtl = eq(way, "rtl");
    }
}
fn valign(v: &str) -> VAlign {
    match v.to_ascii_lowercase().as_str() {
        "top" => VAlign::Top,
        "bottom" => VAlign::Bottom,
        "baseline" => VAlign::Baseline,
        _ => VAlign::Middle,
    }
}

/// Browsers put boxes without a name around what a table lacks, as for a cell that is shown as a block.
pub fn complete(d: &mut Dom, s: &mut Vec<Style>) {
    use Display::*;
    let is_part = |x: Display| matches!(x, Row | Group | Cell | Caption | Column);
    let blank = |d: &Dom, n: u32| d.nodes[n as usize].tag == Tag::Text && d.nodes[n as usize].text.bytes().all(|c| c.is_ascii_whitespace());
    let mut n = 0;
    while n < d.nodes.len() as u32 {
        let own = s[n as usize].display;
        if matches!(own, None | Column) || d.nodes[n as usize].first == NONE {
            n += 1;
            continue;
        }
        // What does not belong right under `n`, and the box that must come between.
        let wrap = match own {
            Row => Cell,
            Table | InlineTable | Group => Row,
            Flex | InlineFlex => Block,
            Inline => InlineTable,
            _ => Table,
        };
        let odd = |d: &Dom, s: &[Style], n: u32| {
            let x = s[n as usize].display;
            match own {
                Row => x != Cell,
                Table | InlineTable => !matches!(x, Row | Group | Caption | Column),
                Group => x != Row,
                // Words between the elements of a flexible box are an element too.
                Flex | InlineFlex => d.nodes[n as usize].tag == Tag::Text,
                _ => is_part(x),
            }
        };
        let mut c = d.nodes[n as usize].first;
        while c != NONE {
            let next = d.nodes[c as usize].next;
            let st = &s[c as usize];
            if st.display == None || st.out || !odd(d, s, c) || blank(d, c) {
                c = next;
                continue;
            }
            let id = d.nodes.len() as u32;
            let up = s[n as usize];
            let (mut last, mut e) = (c, next);
            while e != NONE && (blank(d, e) || s[e as usize].display == None || odd(d, s, e)) {
                if !blank(d, e) {
                    last = e;
                }
                e = d.nodes[e as usize].next;
            }
            let prev = d.nodes[c as usize].prev;
            let after = d.nodes[last as usize].next;
            d.nodes.push(super::html::Node { tag: if wrap == Cell { Tag::Td } else { Tag::Div }, parent: n, first: c, last, next: after, prev, attrs: (0, 0), text: "" });
            if prev == NONE {
                d.nodes[n as usize].first = id
            } else {
                d.nodes[prev as usize].next = id
            }
            if after == NONE {
                d.nodes[n as usize].last = id
            } else {
                d.nodes[after as usize].prev = id
            }
            d.nodes[c as usize].prev = NONE;
            d.nodes[last as usize].next = NONE;
            let mut k = c;
            while k != NONE {
                d.nodes[k as usize].parent = id;
                k = d.nodes[k as usize].next;
            }
            s.push(Style { display: wrap, ..up.child() });
            c = after;
        }
        n += 1;
    }
}
