//! The CSS that mail uses, and the style of each node. What the engine does not know makes `unsure`, so that a browser can take over.
use super::beyond::{self, Odd};
use super::ground::{Ground, Kind};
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
    alone: false,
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
    pub fn apart(&self) -> bool {
        self.clip || self.alone
    }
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
    pub grounds: Vec<Ground>,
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
                    p.wrong |= name.is_empty();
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
            // A rule in a rule. Often only a bracket was forgotten, and a browser takes that for the same.
            let nested = body.contains('{');
            let began = self.rules.len();
            for sel in cut_top(head, b',') {
                let mut sel = sel.trim();
                while let Some(rest) = sel.strip_prefix("/*").and_then(|rest| rest.split_once("*/")) {
                    sel = rest.1.trim_start();
                }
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
fn font_size(v: &str, up: f32, vw: View) -> Option<f32> {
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
        "xxx-large" => 48.0,
        "inherit" | "unset" => up,
        "initial" => 16.0,
        _ => match len(v, up, vw)? {
            Len::Px(p) => p,
            Len::Mix(p, x) => p * up + x,
            Len::Auto => return None,
        },
    })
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
    n.starts_with("font") || n.starts_with("list-style") || matches!(n, "color" | "line-height" | "letter-spacing" | "word-spacing" | "text-align" | "text-transform" | "text-indent" | "white-space" | "direction" | "visibility" | "border-collapse" | "border-spacing" | "word-wrap" | "overflow-wrap" | "word-break")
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
        "margin" => same!(margin),
        "padding" => same!(pad),
        "background-color" => same!(bg),
        "background" => same!(bg, ground),
        "background-image" | "background-repeat" | "background-position" | "background-size" => same!(ground),
        "color" => same!(color),
        "font-family" => same!(family),
        "font-weight" => same!(bold),
        "font-style" => same!(italic),
        "line-height" => same!(lh),
        "font" => same!(family, bold, italic, lh),
        "text-align" => {
            same!(align);
            s.center = None;
        }
        "vertical-align" => same!(valign),
        "white-space" => same!(white),
        "text-transform" => same!(upper),
        "letter-spacing" => same!(spacing),
        "border-collapse" => same!(collapse),
        "border-spacing" => same!(gaps),
        "table-layout" => same!(fixed),
        "list-style" | "list-style-type" => same!(list, inside),
        "list-style-position" => same!(inside),
        "word-wrap" | "overflow-wrap" | "word-break" => same!(brk),
        "direction" => same!(rtl),
        "border-radius" => same!(radius),
        "border" => same!(border, solid, border_c),
        "border-color" => same!(border_c),
        "border-width" => same!(border),
        "border-style" => same!(solid),
        _ => match n.split_once('-').and_then(|(a, b)| Some((a, side(b.split('-').next()?)?, b.split_once('-').map_or("", |(_, what)| what)))) {
            Some(("margin", i, _)) => s.margin[i] = of.margin[i],
            Some(("padding", i, _)) => s.pad[i] = of.pad[i],
            Some(("border", i, what)) => {
                if matches!(what, "" | "width") {
                    s.border[i] = of.border[i];
                }
                if matches!(what, "" | "style") {
                    s.solid[i] = of.solid[i];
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
fn apply(s: &mut Style, up: &Style, d: &Decl, vw: View, odd: &mut Odd, grounds: &mut Vec<Ground>) {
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
        for (name, bit) in [("display", Odd::DISPLAY), ("position", Odd::OUT), ("background", Odd::GROUND), ("text-decoration", Odd::LINES), ("vertical-align", Odd::RISE)] {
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
        _ => len(v, em, vw).and_then(Len::fixed).map(|w| if w > 0.0 && w < 1.0 { 1.0 } else { w.floor() }),
    };
    let is_style =
        |t: &str| matches!(t.to_ascii_lowercase().as_str(), "solid" | "dashed" | "dotted" | "double" | "inset" | "outset" | "groove" | "ridge" | "none" | "hidden");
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
            odd.set(Odd::MOVED, eq(v, "relative") || eq(v, "sticky") || eq(v, "-webkit-sticky"));
        }
        "visibility" => set!(unseen, Some(!eq(v, "visible"))),
        "opacity" => {
            if let Some(o) = number(v) {
                s.opacity = o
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
                s.margin = m;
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
                    grounds.push(ground);
                    s.ground = grounds.len() as u32;
                }
            }
        }
        "background-image" | "background-repeat" | "background-position" | "background-size" => {
            // Kept even without a picture, because that can come later.
            let mut ground = s.ground.checked_sub(1).map_or_else(Ground::default, |at| grounds[at as usize].clone());
            let good = ground.set(n, v, |v| len(v, em, vw));
            if !good || n == "background-image" {
                odd.set(Odd::GROUND, !good);
            }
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
                        apply(s, up, &Decl { name: "line-height", value: l, important: false }, vw, odd, grounds);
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
            s.valign = match v.to_ascii_lowercase().as_str() {
                "top" | "text-top" => VAlign::Top,
                "middle" => VAlign::Middle,
                "bottom" | "text-bottom" => VAlign::Bottom,
                "sub" => VAlign::Sub,
                "super" => VAlign::Super,
                _ => VAlign::Baseline,
            };
            odd.set(Odd::RISE, len(v, em, vw).is_some_and(|len| !matches!(len, Len::Auto | Len::Px(0.0) | Len::Mix(0.0, 0.0))));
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
            odd.set(Odd::LINES, !has("none") && (["dotted", "dashed", "double", "wavy", "overline"].iter().any(|one| has(one)) || cut_top(v, b' ').any(|one| color(one).is_some_and(|c| c != s.color))));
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
                    return;
                }
                return odd.take(n, v);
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
    let mut vw = View { w: vw, rem: 16.0 };
    let counts = sheet.rules.iter().flat_map(|rule| &rule.parts).any(|(part, _)| !part.tests.is_empty());
    let places = if counts { Places::new(d) } else { Places::default() };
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
                apply(&mut s, &up, x, vw, &mut odd, &mut grounds);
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
        if n == 0 {
            vw.rem = s.size;
        }
        if s.display != Display::None {
            if s.h == Len::Auto && s.max_h == Len::Auto {
                odd.set(Odd::ROLLS, false);
            }
            unsure |= strange || odd.shows(s.clip, s.display == Display::Cell);
        }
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
    if a("hidden").is_some() || beyond::tag(d, n).is_none() {
        s.display = Display::None;
    }
    match t {
        Mark => (s.bg, s.color) = ([255, 255, 0, 255], ROOT.color),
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
