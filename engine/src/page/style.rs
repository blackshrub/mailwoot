//! The CSS that mail uses, and the style of each node. What the engine does not know makes `unsure`, so that a browser can take over.
use super::ground::{Ground, Kind};
use super::html::{Dom, NONE, Tag};
use super::text::family;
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
impl Len {
    pub fn px(self, of: f32) -> Option<f32> {
        match self {
            Len::Auto => None,
            Len::Px(v) => Some(v),
            Len::Mix(p, v) => Some(most(p * of + v)),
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
    pub opacity: f32,
    pub w: Len,
    pub h: Len,
    pub min_w: Len,
    pub max_w: Len,
    pub min_h: Len,
    pub max_h: Len,
    pub margin: [Len; 4],
    pub pad: [Len; 4],
    pub border: [f32; 4],
    pub solid: [bool; 4],
    pub border_c: [Option<Color>; 4],
    pub radius: [f32; 4],
    pub bg: Color,
    /// Where in `Sheet::grounds` the picture behind the box is, counted from 1.
    pub ground: u32,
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
    pub italic: bool,
    pub lh: LineH,
    pub align: Align,
    pub center: Option<Align>,
    pub white: White,
    pub upper: u8,
    pub under: bool,
    pub strike: bool,
    pub spacing: f32,
    pub collapse: bool,
    pub gaps: (f32, f32),
    pub list: u8,
    /// The mark of a list item is the first word of its text.
    pub inside: bool,
    pub brk: bool,
    pub unseen: bool,
    pub rtl: bool,
}
pub const ROOT: Style = Style {
    display: Display::Block,
    float: 0,
    clear: 0,
    out: false,
    hidden: false,
    border_box: false,
    clip: false,
    opacity: 1.0,
    w: Len::Auto,
    h: Len::Auto,
    min_w: Len::Auto,
    max_w: Len::Auto,
    min_h: Len::Auto,
    max_h: Len::Auto,
    margin: [Len::Px(0.0); 4],
    pad: [Len::Px(0.0); 4],
    border: [3.0; 4],
    solid: [false; 4],
    border_c: [None; 4],
    radius: [0.0; 4],
    bg: [0; 4],
    ground: 0,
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
    italic: false,
    lh: LineH::Normal,
    align: Align::Start,
    center: None,
    white: White::Normal,
    upper: 0,
    under: false,
    strike: false,
    spacing: 0.0,
    collapse: false,
    gaps: (0.0, 0.0),
    list: 1,
    inside: false,
    brk: false,
    unseen: false,
    rtl: false,
};
impl Style {
    pub fn b(&self, i: usize) -> f32 {
        if self.solid[i] { self.border[i] } else { 0.0 }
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
#[derive(Debug, Default)]
struct Part<'a> {
    tag: Option<(Tag, &'a str)>,
    id: &'a str,
    classes: Vec<&'a str>,
    attrs: Vec<(&'a str, u8, &'a str)>,
    first: bool,
    last: bool,
    nth: Option<(i32, i32)>,
    never: bool,
    root: bool,
}
struct Rule<'a> {
    parts: Vec<(Part<'a>, Join)>,
    spec: u32,
    decls: (u32, u32),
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
    pub grounds: Vec<Ground>,
    pub unsure: bool,
}

/// Whether the `;` after this belongs to a sign as HTML writes it, such as `&quot;`.
fn entity(before: &[u8]) -> bool {
    let name = before.iter().rev().take(8).take_while(|c| c.is_ascii_alphanumeric() || **c == b'#').count();
    name > 1 && before.iter().rev().nth(name) == Some(&b'&')
}

fn cut_top(s: &str, on: u8) -> impl Iterator<Item = &str> {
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
        let (name, mut value) = (one[..colon].trim(), one[colon + 1..].trim());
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
fn media(q: &str, w: f32) -> bool {
    // Any of the comma parts may fit.
    cut_top(q, b',').any(|one| {
        let one = one.trim().to_ascii_lowercase();
        let mut ok = true;
        let mut not = false;
        for part in one.split(" and ") {
            let part = part.trim().trim_start_matches("only ").trim();
            let part = if let Some(r) = part.strip_prefix("not ") {
                not = true;
                r.trim()
            } else {
                part
            };
            ok &= match part {
                "" | "screen" | "all" => true,
                "print" | "speech" => false,
                p => {
                    let p = p.trim_matches(['(', ')', ' ']);
                    let (n, v) = p.split_once(':').unwrap_or((p, ""));
                    let v = v.trim();
                    let px = number(v.trim_end_matches("px").trim_end_matches("em").trim()).unwrap_or(0.0) * if v.ends_with("em") { 16.0 } else { 1.0 };
                    match n.trim() {
                        "max-width" | "max-device-width" => w <= px,
                        "min-width" | "min-device-width" => w >= px,
                        "prefers-color-scheme" => v == "light",
                        "orientation" => v == "portrait",
                        _ => false,
                    }
                }
            }
        }
        ok != not
    })
}
impl<'a> Part<'a> {
    fn read(s: &'a str) -> Part<'a> {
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
                b'.' => {
                    let (f, t) = word(i + 1);
                    p.classes.push(&s[f..t]);
                    i = t;
                }
                b'#' => {
                    let (f, t) = word(i + 1);
                    p.id = &s[f..t];
                    i = t;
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
                            (&inner[..if how == 1 { e } else { e - 1 }], how, inner[e + 1..].trim().trim_matches(['"', '\'']))
                        }
                    };
                    p.attrs.push((n.trim(), how, v));
                    i = end + 1;
                }
                b':' => {
                    let two = b.get(i + 1) == Some(&b':');
                    let mut e = i + 1 + two as usize;
                    while e < b.len() && (b[e].is_ascii_alphanumeric() || b[e] == b'-') {
                        e += 1;
                    }
                    let name = &s[i + 1 + two as usize..e];
                    let mut arg = "";
                    if b.get(e) == Some(&b'(') {
                        let end = s[e..].find(')').map_or(b.len(), |x| e + x);
                        arg = &s[(e + 1).min(end)..end];
                        e = (end + 1).min(b.len());
                    }
                    match name {
                        "first-child" => p.first = true,
                        "last-child" => p.last = true,
                        "root" => p.root = true,
                        "link" | "any-link" => {}
                        "nth-child" => {
                            p.nth = Some(match arg.trim() {
                                "odd" | "2n+1" => (2, 1),
                                "even" | "2n" => (2, 0),
                                a => {
                                    if let Ok(v) = a.parse() {
                                        (0, v)
                                    } else {
                                        p.never = true;
                                        (0, 0)
                                    }
                                }
                            })
                        }
                        _ => p.never = true,
                    }
                    if two {
                        p.never = true;
                    }
                    i = e;
                }
                _ => {
                    let (f, t) = word(i);
                    if t == f {
                        i += 1;
                    } else {
                        let n = &s[f..t];
                        p.tag = Some((Tag::of(n.as_bytes()), n));
                        i = t;
                    }
                }
            }
        }
        p
    }
}
impl<'a> Sheet<'a> {
    pub fn read(css: &[&'a str], w: f32) -> Sheet<'a> {
        let mut s = Sheet::default();
        for c in css {
            s.block(c, w);
        }
        for (i, r) in s.rules.iter().enumerate() {
            let i = i as u32;
            let p = &r.parts[0].0;
            if p.never {
                continue;
            }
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
            if css[i.min(b.len())..].starts_with("/*") {
                i = css[i..].find("*/").map_or(b.len(), |e| i + e + 2);
                continue;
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
                if media(q, w) {
                    self.block(body, w);
                }
                continue;
            }
            if head.starts_with('@') {
                if head.starts_with("@supports") || head.starts_with("@layer") {
                    self.unsure = true;
                }
                continue;
            }
            let from = self.decls.len() as u32;
            if body.contains("/*") {
                let mut rest = body;
                while let Some(o) = rest.find("/*") {
                    decls(&rest[..o], &mut self.decls);
                    rest = rest[o..].find("*/").map_or("", |c| &rest[o + c + 2..]);
                }
                decls(rest, &mut self.decls);
            } else {
                decls(body, &mut self.decls);
            }
            let range = (from, self.decls.len() as u32);
            if range.0 == range.1 {
                continue;
            }
            for sel in cut_top(head, b',') {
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
                            list.push((Part::read(&sel[s..at]), join));
                            join = Join::None;
                        }
                    }
                }
                if list.is_empty() || list.iter().any(|p| p.0.never) {
                    continue;
                }
                let spec = list
                    .iter()
                    .map(|(p, _)| {
                        (!p.id.is_empty()) as u32 * 65536
                            + (p.classes.len() + p.attrs.len() + p.first as usize + p.last as usize + p.nth.is_some() as usize + p.root as usize) as u32 * 256
                            + p.tag.is_some() as u32
                    })
                    .sum();
                while let Some(p) = list.pop() {
                    parts.push(p);
                }
                self.rules.push(Rule { parts, spec, decls: range });
            }
        }
    }
}
fn fits(d: &Dom, n: u32, p: &Part) -> bool {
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
    for (name, how, v) in &p.attrs {
        let Some(a) = d.attr(n, name) else { return false };
        if !match how {
            0 => true,
            1 => a == *v,
            2 => a.split_ascii_whitespace().any(|x| x == *v),
            3 => a.starts_with(v),
            4 => a.ends_with(v),
            5 => a.contains(v),
            _ => a == *v || a.starts_with(&format!("{v}-")),
        } {
            return false;
        }
    }
    let step = |mut m: u32, back: bool| {
        let mut k = 0;
        loop {
            m = if back { d.nodes[m as usize].prev } else { d.nodes[m as usize].next };
            if m == NONE {
                return k;
            }
            if d.nodes[m as usize].tag != Tag::Text {
                k += 1;
            }
        }
    };
    (!p.first || step(n, true) == 0)
        && (!p.last || step(n, false) == 0)
        && p.nth.is_none_or(|(a, b)| {
            let i = step(n, true) + 1;
            if a == 0 { i == b } else { i % a == b }
        })
        && (!p.root || n == 0)
}
fn matches(d: &Dom, n: u32, r: &Rule, from: usize) -> bool {
    if !fits(d, n, &r.parts[from].0) {
        return false;
    }
    if from + 1 == r.parts.len() {
        return true;
    }
    let node = |m: u32| &d.nodes[m as usize];
    match r.parts[from].1 {
        Join::Child => {
            let p = node(n).parent;
            p != NONE && matches(d, p, r, from + 1)
        }
        Join::Inside | Join::None => {
            let mut p = node(n).parent;
            while p != NONE {
                if matches(d, p, r, from + 1) {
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
                    if matches(d, p, r, from + 1) {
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
    let l = v.to_ascii_lowercase();
    if let Some(r) = l.strip_prefix("rgb") {
        let r = r.trim_start_matches('a').trim().trim_matches(['(', ')']);
        let n: Vec<f32> = r
            .split([',', ' ', '/'])
            .filter(|s| !s.is_empty())
            .filter_map(|s| if let Some(p) = s.strip_suffix('%') { p.parse::<f32>().ok().map(|v| v * 2.55) } else { s.parse().ok() })
            .collect();
        return (n.len() >= 3).then(|| [n[0] as u8, n[1] as u8, n[2] as u8, n.get(3).map_or(255, |a| (a * 255.0).round() as u8)]);
    }
    let h = match l.as_str() {
        "transparent" => return Some([0; 4]),
        "white" => 0xffffff,
        "black" => 0,
        "red" => 0xff0000,
        "green" => 0x8000,
        "blue" => 0xff,
        "gray" | "grey" => 0x808080,
        "silver" => 0xc0c0c0,
        "navy" => 0x80,
        "yellow" => 0xffff00,
        "orange" => 0xffa500,
        "purple" => 0x800080,
        "maroon" => 0x800000,
        "teal" => 0x8080,
        "lime" => 0xff00,
        "aqua" | "cyan" => 0xffff,
        "fuchsia" | "magenta" => 0xff00ff,
        "olive" => 0x808000,
        "pink" => 0xffc0cb,
        "brown" => 0xa52a2a,
        "gold" => 0xffd700,
        "tomato" => 0xff6347,
        "crimson" => 0xdc143c,
        "whitesmoke" => 0xf5f5f5,
        "lightgray" | "lightgrey" => 0xd3d3d3,
        "darkgray" | "darkgrey" => 0xa9a9a9,
        "dimgray" => 0x696969,
        "gainsboro" => 0xdcdcdc,
        "steelblue" => 0x4682b4,
        "lightblue" => 0xadd8e6,
        "darkblue" => 0x8b,
        "darkred" => 0x8b0000,
        "darkgreen" => 0x6400,
        "beige" => 0xf5f5dc,
        "ivory" => 0xfffff0,
        "coral" => 0xff7f50,
        "salmon" => 0xfa8072,
        "indigo" => 0x4b0082,
        "violet" => 0xee82ee,
        "skyblue" => 0x87ceeb,
        "slategray" => 0x708090,
        "lightyellow" => 0xffffe0,
        "snow" => 0xfffafa,
        _ => return None,
    };
    Some([(h >> 16) as u8, (h >> 8) as u8, h as u8, 255])
}
fn len(v: &str, em: f32, vw: f32) -> Option<Len> {
    let v = v.trim();
    if v.eq_ignore_ascii_case("auto") {
        return Some(Len::Auto);
    }
    let end = v.bytes().position(|c| !(c.is_ascii_digit() || matches!(c, b'.' | b'-' | b'+'))).unwrap_or(v.len());
    let n = match number(&v[..end]) {
        Some(n) => n,
        None => {
            let inner = v.strip_prefix("calc(")?.strip_suffix(')')?;
            let (mut p, mut x) = (0.0, 0.0);
            let mut sign = 1.0;
            for t in inner.split_ascii_whitespace() {
                match t {
                    "+" => sign = 1.0,
                    "-" => sign = -1.0,
                    t => match len(t, em, vw)? {
                        Len::Px(a) => x += sign * a,
                        Len::Mix(a, b) => {
                            p += sign * a;
                            x += sign * b
                        }
                        _ => return None,
                    },
                }
            }
            return Some(Len::Mix(most(p), most(x)));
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
                "rem" => 16.0,
                "pt" => 4.0 / 3.0,
                "vw" => vw / 100.0,
                "vh" => 9.0,
                "ex" | "ch" => em / 2.0,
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
fn font_size(v: &str, up: f32, vw: f32) -> Option<f32> {
    Some(match v.to_ascii_lowercase().as_str() {
        "xx-small" => 9.0,
        "x-small" => 10.0,
        "small" => 13.0,
        "medium" => 16.0,
        "large" => 18.0,
        "x-large" => 24.0,
        "xx-large" => 32.0,
        "smaller" => up / 1.2,
        "larger" => up * 1.2,
        "inherit" => up,
        _ => match len(v, up, vw)? {
            Len::Px(p) => p,
            Len::Mix(p, x) => p * up + x,
            Len::Auto => return None,
        },
    })
}
fn apply(s: &mut Style, up: &Style, d: &Decl, vw: f32, unsure: &mut bool, grounds: &mut Vec<Ground>) {
    let (n, v) = (d.name, d.value);
    let em = s.size;
    let inherit = eq(v, "inherit");
    let side = |x: &str| match x {
        "top" => Some(0),
        "right" => Some(1),
        "bottom" => Some(2),
        "left" => Some(3),
        _ => None,
    };
    let lower;
    let n = if n.bytes().any(|c| c.is_ascii_uppercase()) {
        lower = n.to_ascii_lowercase();
        lower.as_str()
    } else {
        n
    };
    macro_rules! set {
        ($f:ident, $v:expr) => {
            if inherit {
                s.$f = up.$f
            } else if let Some(x) = $v {
                s.$f = x
            }
        };
    }
    let width = |v: &str| match v {
        "thin" => Some(1.0),
        "medium" => Some(3.0),
        "thick" => Some(5.0),
        _ => len(v, em, vw).and_then(Len::fixed).map(|w| if w > 0.0 && w < 1.0 { 1.0 } else { w.floor() }),
    };
    let is_style =
        |t: &str| matches!(t.to_ascii_lowercase().as_str(), "solid" | "dashed" | "dotted" | "double" | "inset" | "outset" | "groove" | "ridge" | "none" | "hidden");
    match n {
        "display" => set!(
            display,
            Some(match v.to_ascii_lowercase().as_str() {
                "none" => Display::None,
                "inline" => Display::Inline,
                "block" | "flow-root" => Display::Block,
                "inline-block" => Display::InlineBlock,
                "table" => Display::Table,
                "inline-table" => Display::InlineTable,
                "table-row" => Display::Row,
                "table-cell" => Display::Cell,
                "table-row-group" | "table-header-group" | "table-footer-group" => Display::Group,
                "table-caption" => Display::Caption,
                "flex" | "-webkit-flex" => Display::Flex,
                "inline-flex" => Display::InlineFlex,
                "list-item" => Display::ListItem,
                "grid" => {
                    *unsure = true;
                    Display::Block
                }
                _ => return,
            })
        ),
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
            s.out = matches!(v, "absolute" | "fixed");
            if s.out {
                *unsure = true;
            }
        }
        "visibility" => set!(unseen, Some(!eq(v, "visible"))),
        "opacity" => {
            if let Some(o) = number(v) {
                s.opacity = o
            }
        }
        "overflow" | "overflow-x" | "overflow-y" => s.clip = !eq(v, "visible"),
        "box-sizing" => set!(border_box, Some(eq(v, "border-box"))),
        "width" => set!(w, len(v, em, vw)),
        "height" => set!(h, len(v, em, vw)),
        "min-width" => set!(min_w, len(v, em, vw)),
        "min-height" => set!(min_h, len(v, em, vw)),
        "max-width" => set!(max_w, if eq(v, "none") { Some(Len::Auto) } else { len(v, em, vw) }),
        "max-height" => set!(max_h, if eq(v, "none") { Some(Len::Auto) } else { len(v, em, vw) }),
        "margin" => {
            if inherit {
                s.margin = up.margin
            } else if let Some(m) = cut_top(v, b' ').filter(|x| !x.is_empty()).map(|x| len(x, em, vw)).collect::<Option<Vec<_>>>().and_then(four) {
                s.margin = m;
            }
        }
        "padding" => {
            if let Some(m) = cut_top(v, b' ').filter(|x| !x.is_empty()).map(|x| len(x, em, vw)).collect::<Option<Vec<_>>>().and_then(four) {
                s.pad = m;
            }
        }
        "background-color" => {
            if inherit {
                s.bg = up.bg
            } else if let Some(c) = color(v) {
                s.bg = c
            }
        }
        "background" => {
            s.bg = cut_top(v, b' ').find_map(color).unwrap_or([0; 4]);
            s.ground = 0;
            if v.contains('(') {
                let mut ground = Ground::default();
                *unsure |= !ground.set(n, v, |v| len(v, em, vw));
                if ground.kind != Kind::None {
                    grounds.push(ground);
                    s.ground = grounds.len() as u32;
                }
            }
        }
        "background-image" | "background-repeat" | "background-position" | "background-size" => {
            // Kept even without a picture, because that can come later.
            let mut ground = s.ground.checked_sub(1).map_or_else(Ground::default, |at| grounds[at as usize].clone());
            *unsure |= !ground.set(n, v, |v| len(v, em, vw));
            grounds.push(ground);
            s.ground = grounds.len() as u32;
        }
        "color" => set!(color, color(v)),
        "font-family" => set!(family, family(v)),
        // A word that is no weight, such as "regular", changes nothing.
        "font-weight" => set!(
            bold,
            match v.parse::<u32>() {
                Ok(w) => Some(w >= 600),
                _ if eq(v, "bold") || eq(v, "bolder") => Some(true),
                _ if eq(v, "normal") || eq(v, "lighter") => Some(false),
                _ => None,
            }
        ),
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
            let mut rest = v;
            s.bold = false;
            s.italic = false;
            s.lh = LineH::Normal;
            while let Some((t, r)) = rest.split_once(' ') {
                if eq(t, "bold") || t.parse::<u32>().is_ok_and(|w| w >= 600) {
                    s.bold = true
                } else if eq(t, "italic") {
                    s.italic = true
                } else if t.starts_with(|c: char| c.is_ascii_digit()) && t.parse::<u32>().is_err() {
                    if let Some((_, l)) = t.split_once('/') {
                        apply(s, up, &Decl { name: "line-height", value: l, important: false }, vw, unsure, grounds);
                    }
                    s.family = family(r).unwrap_or(s.family);
                    break;
                }
                rest = r;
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
            if inherit {
                s.valign = up.valign
            } else {
                s.valign = match v.to_ascii_lowercase().as_str() {
                    "top" | "text-top" => VAlign::Top,
                    "middle" => VAlign::Middle,
                    "bottom" | "text-bottom" => VAlign::Bottom,
                    "sub" => VAlign::Sub,
                    "super" => VAlign::Super,
                    _ => VAlign::Baseline,
                }
            }
        }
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
        "text-decoration" | "text-decoration-line" => {
            let has = |x: &str| v.to_ascii_lowercase().contains(x);
            if has("none") {
                s.under = up.under;
                s.strike = up.strike;
            } else {
                s.under |= has("underline");
                s.strike |= has("line-through");
            }
        }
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
            s.list = if l.contains("none") {
                0
            } else if l.contains("decimal") {
                2
            } else if l.contains("circle") {
                3
            } else if l.contains("square") {
                4
            } else {
                1
            };
        }
        "word-wrap" | "overflow-wrap" | "word-break" => {
            if v.contains("break") {
                s.brk = true
            }
        }
        "direction" => {
            s.rtl = eq(v, "rtl");
        }
        "transform" | "animation" | "animation-name" | "column-count" | "columns" | "clip-path" | "filter" => {
            if !eq(v, "none") {
                *unsure = true
            }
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
        "border-radius" | "-webkit-border-radius" => {
            if let Some(r) = v
                .split('/')
                .next()
                .unwrap()
                .split_ascii_whitespace()
                .map(|x| {
                    len(x, em, vw).map(|l| match l {
                        Len::Mix(p, x) => p * 1000.0 + x,
                        l => l.or0(0.0),
                    })
                })
                .collect::<Option<Vec<_>>>()
                .and_then(four)
            {
                s.radius = r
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
            if let Some(c) = four(v.split_ascii_whitespace().map(|x| !eq(x, "none") && !eq(x, "hidden")).collect()) {
                s.solid = c
            }
        }
        _ => {
            let Some((a, b)) = n.split_once('-') else {
                if n == "border" {
                    for i in 0..4 {
                        border(s, i, v, &width, &is_style);
                    }
                }
                return;
            };
            match a {
                "margin" => {
                    if let (Some(i), Some(l)) = (side(b), len(v, em, vw)) {
                        s.margin[i] = l
                    }
                }
                "padding" => {
                    if let (Some(i), Some(l)) = (side(b), len(v, em, vw)) {
                        s.pad[i] = l
                    }
                }
                "border" => {
                    if let Some(i) = side(b) {
                        border(s, i, v, &width, &is_style)
                    } else if let Some((x, what)) = b.split_once('-') {
                        if let Some(i) = side(x) {
                            match what {
                                "width" => {
                                    if let Some(w) = width(v) {
                                        s.border[i] = w
                                    }
                                }
                                "color" => s.border_c[i] = color(v),
                                "style" => s.solid[i] = !eq(v, "none") && !eq(v, "hidden"),
                                "left-radius" => s.radius[if i == 0 { 0 } else { 3 }] = len(v, em, vw).map_or(0.0, |l| l.or0(1000.0)),
                                "right-radius" => s.radius[if i == 0 { 1 } else { 2 }] = len(v, em, vw).map_or(0.0, |l| l.or0(1000.0)),
                                _ => {}
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
fn border(s: &mut Style, i: usize, v: &str, width: &dyn Fn(&str) -> Option<f32>, is_style: &dyn Fn(&str) -> bool) {
    s.solid[i] = false;
    s.border[i] = 3.0;
    s.border_c[i] = None;
    for t in cut_top(v, b' ').filter(|t| !t.is_empty()) {
        if is_style(t) {
            s.solid[i] = !eq(t, "none") && !eq(t, "hidden")
        } else if let Some(w) = width(t) {
            s.border[i] = w
        } else if let Some(c) = color(t) {
            s.border_c[i] = Some(c)
        }
    }
}
fn attr_len(v: &str) -> Option<Len> {
    let v = v.trim();
    let end = v.bytes().position(|c| !c.is_ascii_digit() && c != b'.').unwrap_or(v.len());
    let n = number(&v[..end])?;
    Some(if v[end..].starts_with('%') { Len::Mix(n / 100.0, 0.0) } else { Len::Px(n) })
}

/// The style of every node. A text has the style of the element around it.
pub fn styles<'a>(d: &Dom<'a>, sheet: &mut Sheet<'a>, vw: f32) -> Vec<Style> {
    let mut out: Vec<Style> = Vec::with_capacity(d.nodes.len());
    let mut hits: Vec<(u32, u32)> = vec![];
    let mut own: Vec<Decl<'a>> = vec![];
    let mut unsure = false;
    let mut grounds = vec![];
    for n in 0..d.nodes.len() as u32 {
        let node = &d.nodes[n as usize];
        let up = if node.parent == NONE { ROOT } else { out[node.parent as usize] };
        if node.tag == Tag::Text {
            out.push(Style { display: Display::Inline, ..up });
            continue;
        }
        let mut s = Style {
            color: up.color,
            size: up.size,
            family: up.family,
            bold: up.bold,
            italic: up.italic,
            lh: up.lh,
            align: up.align,
            center: up.center,
            white: up.white,
            upper: up.upper,
            under: up.under,
            strike: up.strike,
            spacing: up.spacing,
            collapse: up.collapse,
            gaps: up.gaps,
            list: up.list,
            inside: up.inside,
            brk: up.brk,
            unseen: up.unseen,
            rtl: up.rtl,
            ..ROOT
        };
        usual(d, n, &mut s, &up, &out);
        if matches!(node.tag, Tag::Body | Tag::Table | Tag::Td | Tag::Th | Tag::Tr)
            && let Some(address) = d.attr(n, "background").map(str::trim).filter(|address| !address.is_empty())
        {
            grounds.push(Ground { kind: Kind::Picture(address.into()), ..Ground::default() });
            s.ground = grounds.len() as u32;
        }
        hits.clear();
        if !sheet.rules.is_empty() {
            let mut take = |list: &[u32]| {
                for i in list {
                    let r = &sheet.rules[*i as usize];
                    if matches(d, n, r, 0) {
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
        own.clear();
        if let Some(t) = d.attr(n, "style") {
            decls(t, &mut own);
        }
        if !hits.is_empty() || !own.is_empty() {
            let all = |important: bool| {
                hits.iter()
                    .flat_map(|(_, i)| {
                        let (a, b) = sheet.rules[*i as usize].decls;
                        &sheet.decls[a as usize..b as usize]
                    })
                    .chain(own.iter())
                    .filter(move |x| x.important == important)
            };
            let before = s.size;
            for x in all(false).chain(all(true)) {
                if eq(x.name, "font-size") {
                    if let Some(z) = font_size(x.value, up.size, vw) {
                        s.size = z;
                    }
                } else if eq(x.name, "font")
                    && let Some(z) = x
                        .value
                        .split_ascii_whitespace()
                        .find(|t| t.starts_with(|c: char| c.is_ascii_digit()) && t.parse::<u32>().is_err())
                        .and_then(|t| font_size(t.split('/').next().unwrap(), up.size, vw))
                {
                    s.size = z;
                }
            }
            // The space above and below that browsers give is counted in letters, so it grows with them.
            if s.size != before && before > 0.0 && matches!(node.tag, Tag::H1 | Tag::H2 | Tag::H3 | Tag::H4 | Tag::H5 | Tag::H6 | Tag::P | Tag::Ul | Tag::Ol | Tag::Dl | Tag::Pre | Tag::Blockquote) {
                for side in [0, 2] {
                    if let Len::Px(px) = s.margin[side] {
                        s.margin[side] = Len::Px(px * s.size / before);
                    }
                }
            }
            for x in all(false).chain(all(true)) {
                apply(&mut s, &up, x, vw, &mut unsure, &mut grounds);
            }
        }
        if node.tag == Tag::Img && s.display == Display::Inline {
            s.display = Display::InlineBlock;
        }
        if s.float != 0 {
            s.display = match s.display {
                Display::Inline | Display::InlineBlock => Display::Block,
                Display::InlineTable => Display::Table,
                x => x,
            };
        }
        if s.out {
            s.hidden = false;
        }
        if up.display == Display::None {
            s.display = Display::None;
        }
        if matches!(up.display, Display::Flex | Display::InlineFlex) {
            s.float = 0;
            s.display = match s.display {
                Display::Inline | Display::InlineBlock => Display::Block,
                Display::InlineTable => Display::Table,
                x => x,
            };
        }
        s.size = s.size.clamp(0.0, TALLEST);
        out.push(s);
    }
    sheet.unsure |= unsure;
    sheet.grounds = grounds;
    out
}
/// What browsers give an element before any CSS, with the old attributes.
type Look = Style;
fn usual(d: &Dom, n: u32, s: &mut Look, up: &Look, out: &[Look]) {
    use Tag::*;
    let t = d.nodes[n as usize].tag;
    let a = |x: &str| d.attr(n, x);
    let em = s.size;
    let head = |s: &mut Look, k: f32, m: f32| {
        s.size = em * k;
        s.bold = true;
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
    match t {
        Body => s.margin = [Len::Px(8.0); 4],
        P | Dl => {
            s.margin[0] = Len::Px(em);
            s.margin[2] = Len::Px(em);
        }
        Ul | Ol => {
            let deep = {
                let mut p = d.nodes[n as usize].parent;
                loop {
                    if p == NONE {
                        break false;
                    }
                    if matches!(d.nodes[p as usize].tag, Ul | Ol) {
                        break true;
                    }
                    p = d.nodes[p as usize].parent;
                }
            };
            if !deep {
                s.margin[0] = Len::Px(em);
                s.margin[2] = Len::Px(em);
            }
            s.pad[3] = Len::Px(40.0);
            s.list = if t == Ol {
                2
            } else if deep {
                3
            } else {
                1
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
        B | Strong => s.bold = true,
        I | Em | Cite | Var | Dfn | Address => s.italic = true,
        U | Ins => s.under = true,
        S | Strike | Del => s.strike = true,
        Pre | Code | Tt | Kbd | Samp => {
            s.family = 2;
            if up.family != 2 {
                s.size = em * 0.8125;
            }
            if t == Pre {
                s.white = White::Pre;
                s.margin[0] = Len::Px(s.size);
                s.margin[2] = Len::Px(s.size);
            }
        }
        Small => s.size = em / 1.2,
        Big => s.size = em * 1.2,
        Sub => {
            s.valign = VAlign::Sub;
            s.size = em / 1.2;
        }
        Sup => {
            s.valign = VAlign::Super;
            s.size = em / 1.2;
        }
        A => {
            if a("href").is_some() {
                s.color = [0, 0, 238, 255];
                s.under = true;
            }
        }
        Center => {
            s.align = Align::Center;
            s.center = Some(Align::Center);
        }
        Hr => {
            s.margin = [Len::Px(em / 2.0), Len::Auto, Len::Px(em / 2.0), Len::Auto];
            s.solid = [true; 4];
            s.border = [1.0; 4];
            s.border_c = [Some([128, 128, 128, 255]); 4];
        }
        Font => {
            if let Some(c) = a("color").and_then(|c| color(c).or_else(|| color(&format!("#{c}")))) {
                s.color = c;
            }
            if let Some(f) = a("face") {
                s.family = family(f).unwrap_or(s.family);
            }
            if let Some(z) = a("size") {
                let k = if let Some(p) = z.strip_prefix('+') {
                    3 + p.parse::<i32>().unwrap_or(0)
                } else if z.starts_with('-') {
                    3 + z.parse::<i32>().unwrap_or(0)
                } else {
                    z.parse().unwrap_or(3)
                };
                s.size = [10.0, 13.0, 16.0, 18.0, 24.0, 32.0, 48.0][(k.clamp(1, 7) - 1) as usize];
            }
        }
        Table => {
            s.gaps = (2.0, 2.0);
            s.border_box = true;
            s.center = None;
            if d.quirks {
                s.size = 16.0;
                s.bold = false;
                s.italic = false;
                s.lh = LineH::Normal;
                s.color = ROOT.color;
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
            if let Some(b) = a("border")
                && b.trim() != "0"
            {
                s.solid = [true; 4];
                s.border = [number(b.trim()).unwrap_or(1.0); 4];
                s.border_c = [Some([128, 128, 128, 255]); 4];
            }
        }
        Td | Th => {
            s.pad = [Len::Px(1.0); 4];
            s.valign = VAlign::Middle;
            if t == Th {
                s.bold = true;
                if up.align == Align::Start {
                    s.align = Align::Center;
                }
            }
            let mut p = d.nodes[n as usize].parent;
            while p != NONE && d.nodes[p as usize].tag != Table {
                if let Some(v) = d.attr(p, "valign") {
                    s.valign = valign(v);
                }
                p = d.nodes[p as usize].parent;
            }
            if p != NONE {
                if let Some(c) = d.attr(p, "cellpadding").and_then(attr_len) {
                    s.pad = [c; 4];
                }
                if d.attr(p, "border").is_some_and(|b| b.trim() != "0") {
                    s.solid = [true; 4];
                    s.border = [1.0; 4];
                    s.border_c = [Some([128, 128, 128, 255]); 4];
                }
                let _ = out;
            }
            if a("nowrap").is_some() {
                s.white = White::Nowrap;
            }
        }
        Img => {
            s.border = [0.0; 4];
            if let Some(b) = a("border").and_then(|b| number(b.trim())).filter(|b| *b > 0.0) {
                s.solid = [true; 4];
                s.border = [b; 4];
            }
            match a("align").map(str::to_ascii_lowercase).as_deref() {
                Some("left") => s.float = -1,
                Some("right") => s.float = 1,
                Some("middle" | "absmiddle" | "center") => s.valign = VAlign::Middle,
                Some("top" | "texttop") => s.valign = VAlign::Top,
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
        && let Some(c) = a("bgcolor").and_then(|c| color(c).or_else(|| color(&format!("#{c}"))))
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
    if matches!(t, Td | Th)
        && let Some(v) = a("valign")
    {
        s.valign = valign(v);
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
        if own == None || d.nodes[n as usize].first == NONE {
            n += 1;
            continue;
        }
        // What does not belong right under `n`, and the box that must come between.
        let wrap = match own {
            Row => Cell,
            Table | InlineTable | Group => Row,
            _ => Table,
        };
        let odd = |x: Display| match own {
            Row => x != Cell,
            Table | InlineTable => !matches!(x, Row | Group | Caption | Column),
            Group => x != Row,
            _ => is_part(x),
        };
        let mut c = d.nodes[n as usize].first;
        while c != NONE {
            let next = d.nodes[c as usize].next;
            let st = &s[c as usize];
            if st.display == None || st.out || !odd(st.display) || blank(d, c) {
                c = next;
                continue;
            }
            let id = d.nodes.len() as u32;
            let up = s[n as usize];
            let (mut last, mut e) = (c, next);
            while e != NONE && (blank(d, e) || s[e as usize].display == None || odd(s[e as usize].display)) {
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
            s.push(Style {
                display: wrap,
                color: up.color,
                size: up.size,
                family: up.family,
                bold: up.bold,
                italic: up.italic,
                lh: up.lh,
                align: up.align,
                center: up.center,
                white: up.white,
                upper: up.upper,
                under: up.under,
                strike: up.strike,
                spacing: up.spacing,
                collapse: up.collapse,
                gaps: up.gaps,
                list: up.list,
                inside: up.inside,
                brk: up.brk,
                unseen: up.unseen,
                rtl: up.rtl,
                ..ROOT
            });
            c = after;
        }
        n += 1;
    }
}
