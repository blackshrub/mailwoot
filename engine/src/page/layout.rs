//! Places everything. Positions are relative to the box around, so that a cell or a block moves without touching what is in it.
use foldhash::fast::FixedState;
use hashbrown::HashMap;

use super::{
    frame::Stroke,
    html::{Dom, NONE, Tag, decode, decode_attr},
    style::*,
    text::Fonts,
};
#[derive(Clone, Copy, Default, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
/// A word, or the ground behind an inline element, in the box of its container.
#[derive(Clone, Copy, Debug)]
pub struct Frag {
    pub node: u32,
    pub text: (u32, u32),
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub next: u32,
}
#[derive(Clone, Copy, Debug)]
enum Kind {
    Word(u32, u32),
    /// Where a word may be cut, and gets a hyphen then.
    Soft,
    Space,
    Break,
    Box,
    Open,
    Close,
}
#[derive(Clone, Copy, Debug)]
struct Item {
    kind: Kind,
    node: u32,
    w: f32,
    up: f32,
    down: f32,
    split: bool,
}
#[derive(Clone, Copy)]
struct Float {
    side: i8,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}
#[derive(Default)]
pub struct Floats(Vec<Float>);
impl Floats {
    fn free(&self, y: f32, h: f32, l: f32, r: f32) -> (f32, f32) {
        let (mut a, mut b) = (l, r);
        for f in &self.0 {
            if f.y < y + h.max(0.01) && f.y + f.h > y {
                if f.side < 0 { a = a.max(f.x + f.w) } else { b = b.min(f.x) }
            }
        }
        (a, b.max(a))
    }
    fn below(&self, y: f32) -> Option<f32> {
        self.0.iter().map(|f| f.y + f.h).filter(|e| *e > y + 0.01).min_by(f32::total_cmp)
    }
    /// Where the floats end that this `clear` does not want beside it.
    fn end_of(&self, clear: u8) -> f32 {
        if clear == 0 { f32::MIN } else { self.end(clear) }
    }
    fn end(&self, side: u8) -> f32 {
        self.0.iter().filter(|f| side == 3 || (side == 1) == (f.side < 0)).map(|f| f.y + f.h).fold(0.0, f32::max)
    }
}
pub struct Page<'a, 'f> {
    pub d: &'a Dom<'a>,
    pub s: Vec<Style>,
    pub r: Vec<Rect>,
    pub frags: Vec<Frag>,
    pub head: Vec<(u32, u32)>,
    pub buf: String,
    pub fonts: &'f mut Fonts,
    wide: Vec<(f32, f32)>,
    tail: Vec<f32>,
    base: Vec<f32>,
    blocky: Vec<u8>,
    items: Vec<Vec<Item>>,
    /// Room for the places where a word may break, so that not every word asks for its own.
    cuts: Vec<(usize, bool)>,
    almost: bool,
    /// The own size of each picture. Zero as long as nobody knows it.
    own: HashMap<u32, (f32, f32), FixedState>,
    /// What each item of a list that counts has in front.
    nums: HashMap<u32, i32, FixedState>,
    /// The lines between the cells of a table, where cells share them.
    pub seams: HashMap<u32, Seams, FixedState>,
    /// The inline elements with a ground or a frame that the line before this one did not end.
    still: Vec<u32>,
    /// Where the letters of the first line of a block stand.
    begin: Vec<f32>,
    /// How high the captions over and under a table are.
    pub beside: HashMap<u32, (f32, f32), FixedState>,
    /// The columns of tables that were measured and are not laid out yet.
    ready: HashMap<u32, (Grid, Vec<Col>, f32), FixedState>,
    /// Whether something in it is better drawn by a browser.
    pub unsure: bool,
}
/// Where the columns and rows of a table begin and end, and the lines that stand there.
#[derive(Default)]
pub struct Seams {
    pub xs: Vec<f32>,
    pub ys: Vec<f32>,
    pub edges: Vec<Edge>,
}
/// The lines on the four sides of a cell. Half of each stands in the cell.
pub struct Edge {
    pub from: (u32, u32),
    pub to: (u32, u32),
    pub sides: [Side; 4],
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Side {
    pub wide: f32,
    pub line: Stroke,
    pub color: Color,
}
/// How far a line that two boxes share goes into the one at its right or below, and into the other one.
pub fn halves(wide: f32) -> (f32, f32) {
    (((wide + 1.0) / 2.0).floor(), (wide / 2.0).floor())
}
/// How many elements end right here, and how much room their edges take.
fn closing(it: &[Item]) -> (usize, f32) {
    it.iter().take_while(|t| matches!(t.kind, Kind::Close)).fold((0, 0.0), |(n, w), t| (n + 1, w + t.w))
}
/// What a cell asks for that wants no width at all: it is as narrow as its longest word, and still counts as one with a width.
const LEAST: f32 = 0.001;
/// Marks a space that is a tab.
const TAB: f32 = -8.0;
/// Whether white space is written as a sign in this text, such as `&#9;` or `&#13;`. It counts like any other white space.
fn has_blank(t: &str) -> bool {
    memchr::memmem::find_iter(t.as_bytes(), b"&#").any(|at| {
        let sign = &t[at + 2..];
        let (sign, base) = sign.strip_prefix(['x', 'X']).map_or((sign, 10), |sign| (sign, 16));
        let end = sign.bytes().take_while(u8::is_ascii_hexdigit).count();
        matches!(u32::from_str_radix(&sign[..end], base), Ok(9 | 10 | 12 | 13 | 32))
    }) || t.contains("&Tab;")
        || t.contains("&NewLine;")
}

pub type Sizes = HashMap<String, (f32, f32), FixedState>;

fn join(a: f32, b: f32) -> f32 {
    a.max(b).max(0.0) + a.min(b).min(0.0)
}
fn outer(v: f32, s: &Style, f: f32) -> f32 {
    if s.border_box { v.max(f) } else { v + f }
}
const FAR: f32 = 1e6;
/// Browsers count in parts of 64.
fn whole(x: f32) -> f32 {
    (x * 64.0).floor() / 64.0
}

/// Whether a line may end between `c` and `next`, as WebKit does it. `last` stands before them. `keep` is `word-break: keep-all`.
fn ends(last: Option<char>, c: char, next: char, keep: bool) -> bool {
    let wide = |c: char| matches!(c, '\u{2e80}'..='\u{d7ff}' | '\u{f900}'..='\u{faff}' | '\u{ff01}'..='\u{ffee}' | '\u{1f000}'..='\u{1faff}' | '\u{20000}'..='\u{3ffff}');
    if c == '\u{200b}' {
        return true;
    }
    if wide(c) || wide(next) {
        let shut = matches!(next, '、' | '。' | '，' | '．' | '」' | '』' | '）' | '】' | '》' | '！' | '？' | '：' | '；' | 'ー' | '!' | '"' | '\'' | ')' | ',' | '.' | ':' | ';' | '?' | ']' | '}' | '%' | '\u{a0}' | '\u{200d}' | '\u{fe0f}' | '\u{2019}' | '\u{201d}' | '\u{2026}' | '\u{1f3fb}'..='\u{1f3ff}');
        let open = matches!(c, '「' | '『' | '（' | '【' | '《' | '(' | '[' | '{' | '"' | '\'' | '$' | '\u{a0}' | '\u{200d}' | '\u{2018}' | '\u{201c}');
        // Two letters of a flag belong together.
        let flag = matches!((c, next), ('\u{1f1e6}'..='\u{1f1ff}', '\u{1f1e6}'..='\u{1f1ff}'));
        return !shut && !open && !flag && !(keep && c.is_alphanumeric() && next.is_alphanumeric());
    }
    let word = |c: char| c.is_alphanumeric() || matches!(c, '•' | '€');
    match c {
        // Between two numbers it can be a minus.
        '-' if next.is_ascii_digit() => last.is_some_and(|last| last.is_ascii_alphanumeric()),
        '-' => !matches!(next, ',' | '-' | '.') && (next.is_ascii() || word(next) || next == '\u{a0}'),
        '?' | '–' | '—' | '…' => !matches!(next, '!' | '"' | '\'' | ')' | ',' | '-' | '.' | '/' | ':' | ';' | '?' | ']' | '}') && (next.is_ascii() || word(next)),
        '/' => !next.is_ascii() && word(next),
        '!' | '"' | '#' | '%' | '&' | ')' | '*' | '+' | ',' | '.' | ':' | ';' | '=' | '>' | '\\' | ']' | '|' | '}' | '~' => matches!(next, '(' | '<' | '[' | '{'),
        _ => false,
    }
}
/// The number of a list item, as its kind of list writes it.
fn count(k: i32, kind: u8) -> String {
    let small = match kind {
        5 | 6 if k > 0 => {
            let (mut left, mut out) = (k, vec![]);
            while left > 0 {
                out.push(b'a' + ((left - 1) % 26) as u8);
                left = (left - 1) / 26;
            }
            out.iter().rev().map(|c| char::from(*c)).collect()
        }
        7 | 8 if (1..4000).contains(&k) => {
            let (mut left, mut out) = (k, String::new());
            for (value, sign) in [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
                while left >= value {
                    out.push_str(sign);
                    left -= value;
                }
            }
            out
        }
        9 => format!("{k:02}"),
        _ => k.to_string(),
    };
    if matches!(kind, 6 | 8) { small.to_uppercase() } else { small }
}

impl<'a, 'f> Page<'a, 'f> {
    /// `sizes` are the own sizes of the pictures that are there already, by the address that the mail gives them.
    pub fn new(d: &'a Dom<'a>, s: Vec<Style>, fonts: &'f mut Fonts, sizes: &Sizes) -> Self {
        let n = d.nodes.len();
        let mut p = Page {
            d,
            s,
            r: vec![Rect::default(); n],
            frags: Vec::with_capacity(n),
            head: vec![(NONE, NONE); n],
            buf: String::with_capacity(8192),
            fonts,
            wide: vec![(-1.0, 0.0); n],
            tail: vec![0.0; n],
            base: vec![f32::NAN; n],
            blocky: vec![0; n],
            items: vec![],
            cuts: vec![],
            almost: d.almost,
            own: HashMap::default(),
            nums: HashMap::default(),
            seams: HashMap::default(),
            still: vec![],
            begin: vec![f32::NAN; n],
            beside: HashMap::default(),
            ready: HashMap::default(),
            unsure: false,
        };
        let mut edged = vec![];
        for i in (1..n).rev() {
            if d.nodes[i].tag == Tag::Img {
                let mut address = String::new();
                decode_attr(d.attr(i as u32, "src").unwrap_or("").trim(), &mut address);
                let written = |name| d.attr(i as u32, name).and_then(|size| size.trim().trim_end_matches("px").parse::<f32>().ok()).unwrap_or(0.0).clamp(0.0, 20_000.0);
                let own = sizes.get(&address).copied().unwrap_or_else(|| (written("width"), written("height")));
                p.own.insert(i as u32, if own.0 > 0.0 && own.1 > 0.0 { own } else { (0.0, 0.0) });
            }
            let st = &p.s[i];
            let own = st.display != Display::None
                && st.float == 0
                && !st.out
                && matches!(st.display, Display::Block | Display::Table | Display::ListItem | Display::Flex | Display::Row | Display::Cell | Display::Group);
            let up = d.nodes[i].parent as usize;
            if matches!(st.display, Display::Cell | Display::Row | Display::Group | Display::Table | Display::InlineTable) && (0..4).any(|side| st.b(side) > 0.0) {
                let mut table = i as u32;
                while table != NONE && !matches!(p.s[table as usize].display, Display::Table | Display::InlineTable) {
                    table = d.nodes[table as usize].parent;
                }
                if table != NONE && p.s[table as usize].collapse && !edged.contains(&table) {
                    edged.push(table);
                }
            }
            if (own || p.blocky[i] == 1 && st.display == Display::Inline) && d.nodes[i].tag != Tag::Text {
                p.blocky[up] = 1;
            }
        }
        for table in edged {
            p.seam(table);
        }
        let mut last: HashMap<u32, i32, FixedState> = HashMap::default();
        for i in 1..n {
            if p.blocky[i] == 1 && p.s[i].display == Display::Inline {
                // What stands in an inline element with a block in it, is placed by the block around that element.
                let up = p.s[d.nodes[i].parent as usize];
                (p.s[i].align, p.s[i].center, p.s[i].indent) = (up.align, up.center, up.indent);
                // Its ground and frame are only around the words that stand in it directly, and its size counts for nothing.
                let s = p.s[i];
                let wide = [1, 3].iter().any(|side| s.b(*side) > 0.0 || s.pad[*side] != Len::Px(0.0) || !matches!(s.margin[*side], Len::Auto | Len::Px(0.0)));
                let seen = s.bg[3] > 0 || s.ground > 0 || s.b(0) + s.b(2) > 0.0;
                let words = p.kids(i as u32).any(|kid| !p.gone(kid) && p.is_inline(kid) && !p.empty_text(kid));
                p.unsure |= wide || seen && words;
                let none = Len::Px(0.0);
                p.s[i] = Style { bg: [0; 4], ground: 0, border: [0.0; 4], pad: [none; 4], margin: [none; 4], w: Len::Auto, h: Len::Auto, min_w: Len::Auto, max_w: Len::Auto, min_h: Len::Auto, max_h: Len::Auto, ..s };
            }
            if p.s[i].display == Display::ListItem && !matches!(p.s[i].list, 0 | 1 | 3 | 4) {
                let up = d.nodes[i].parent;
                let number = |n: u32, name| d.attr(n, name).and_then(|value| value.trim().parse::<i32>().ok());
                let back = d.attr(up, "reversed").is_some();
                let next = last.get(&up).map(|last| last.saturating_add(if back { -1 } else { 1 }));
                let value = number(i as u32, "value").or(next).or_else(|| number(up, "start")).unwrap_or_else(|| if back { p.kids(up).filter(|kid| p.st(*kid).display == Display::ListItem).count() as i32 } else { 1 });
                last.insert(up, value);
                p.nums.insert(i as u32, value);
            }
        }
        p
    }
    /// Works out which line stands on each side of each cell, where cells share them. The wider one wins, then the kind, and then what is further inside.
    fn seam(&mut self, table: u32) {
        let g = self.grid(table);
        let mut at: Vec<Option<usize>> = vec![None; g.cols * g.rows.len()];
        for (i, c) in g.cells.iter().enumerate() {
            for y in c.y..c.y + c.rs {
                for x in c.x..c.x + c.cs {
                    at[y as usize * g.cols + x as usize] = Some(i);
                }
            }
        }
        let side = |n: u32, i: usize| {
            let s = self.st(n);
            Side { wide: s.b(i), line: s.line[i], color: s.border_c[i].unwrap_or(s.color) }
        };
        let beats = |a: Side, b: Side| a.line == Stroke::Hidden || b.line != Stroke::Hidden && (a.wide, a.line) > (b.wide, b.line);
        let (rows, cols) = (g.rows.len() as u32, g.cols as u32);
        let edges: Vec<Edge> = g
            .cells
            .iter()
            .map(|c| {
                let sides = std::array::from_fn(|i| {
                    // The cell on the other side of the line, if there is one.
                    let other = match i {
                        0 => c.y.checked_sub(1).map(|y| (c.x, y)),
                        1 => Some((c.x + c.cs, c.y)).filter(|to| to.0 < cols),
                        2 => Some((c.x, c.y + c.rs)).filter(|to| to.1 < rows),
                        _ => c.x.checked_sub(1).map(|x| (x, c.y)),
                    };
                    let mine = side(c.node, i);
                    let (group, row) = (self.d.nodes[g.rows[c.y as usize] as usize].parent, g.rows[if i == 2 { c.y + c.rs - 1 } else { c.y } as usize]);
                    let mut all = vec![];
                    // The one at the left or above comes first, because it wins when both are the same.
                    if let Some((x, y)) = other {
                        let theirs = at[y as usize * g.cols + x as usize].map(|at| side(g.cells[at].node, (i + 2) % 4));
                        if i == 0 || i == 3 { all.extend(theirs.into_iter().chain([mine])) } else { all.extend([mine].into_iter().chain(theirs)) }
                        if i % 2 == 0 {
                            all.extend([side(row, i), side(g.rows[y as usize], (i + 2) % 4)]);
                        }
                    } else {
                        all.extend([mine, side(row, i)]);
                        if group != table {
                            all.push(side(group, i));
                        }
                        all.push(side(table, i));
                    }
                    let best = all.iter().skip(1).fold(all[0], |best, one| if beats(*one, best) { *one } else { best });
                    if best.line <= Stroke::Hidden { Side { wide: 0.0, ..best } } else { best }
                });
                Edge { from: (c.x, c.y), to: (c.x + c.cs, c.y + c.rs), sides }
            })
            .collect();
        let most = |i: usize, is: &dyn Fn(&Edge) -> bool| edges.iter().filter(|edge| is(edge)).map(|edge| edge.sides[i].wide).fold(0.0, f32::max);
        let around = [
            halves(most(0, &|edge| edge.from.1 == 0)).1,
            halves(most(1, &|edge| edge.to.0 == cols && edge.from.1 == 0)).0,
            halves(most(2, &|edge| edge.to.1 == rows)).0,
            halves(most(3, &|edge| edge.from == (0, 0))).1,
        ];
        let mut give = |n: u32, sides: [f32; 4]| (self.s[n as usize].border, self.s[n as usize].line) = (sides, [Stroke::Held; 4]);
        for (c, edge) in g.cells.iter().zip(&edges) {
            give(c.node, std::array::from_fn(|i| if i == 0 || i == 3 { halves(edge.sides[i].wide).0 } else { halves(edge.sides[i].wide).1 }));
        }
        give(table, around);
        if !g.cells.is_empty() {
            self.seams.insert(table, Seams { edges, ..Seams::default() });
        }
    }
    pub fn tail(&self, n: u32) -> f32 {
        self.tail[n as usize]
    }
    fn st(&self, n: u32) -> &Style {
        &self.s[n as usize]
    }
    fn kids(&self, n: u32) -> impl Iterator<Item = u32> + use<'a> {
        let d = self.d;
        let mut c = d.nodes[n as usize].first;
        std::iter::from_fn(move || {
            if c == NONE {
                return None;
            }
            let x = c;
            c = d.nodes[c as usize].next;
            Some(x)
        })
    }
    fn gone(&self, n: u32) -> bool {
        let s = self.st(n);
        s.display == Display::None || s.out || s.display == Display::Column
    }
    fn is_inline(&self, n: u32) -> bool {
        let s = self.st(n);
        s.float == 0
            && match s.display {
                Display::InlineBlock | Display::InlineTable | Display::InlineFlex => true,
                Display::Inline => self.blocky[n as usize] == 0,
                _ => false,
            }
    }
    /// Whether `n` is an inline element with a block in it. It is no box of its own: what it holds counts as children of the block around it.
    fn open(&self, n: u32) -> bool {
        self.blocky[n as usize] == 1 && self.st(n).display == Display::Inline && !self.st(n).out
    }
    /// The first child that counts from `c` on, which is a child of `n`, and the next one after `c`.
    fn from(&self, mut c: u32, n: u32) -> u32 {
        while c != NONE && self.open(c) {
            match self.d.nodes[c as usize].first {
                NONE => return self.after(c, n),
                first => c = first,
            }
        }
        c
    }
    fn after(&self, mut c: u32, n: u32) -> u32 {
        loop {
            let node = &self.d.nodes[c as usize];
            if node.next != NONE {
                return self.from(node.next, n);
            }
            c = node.parent;
            if c == n || c == NONE {
                return NONE;
            }
        }
    }
    /// The inline elements around a child of the block `n` that hold blocks as well, from the outer one on.
    fn around(&self, c: u32, n: u32) -> Vec<u32> {
        let mut all = vec![];
        let mut up = if c == NONE { n } else { self.d.nodes[c as usize].parent };
        while up != n && up != NONE {
            all.push(up);
            up = self.d.nodes[up as usize].parent;
        }
        all.reverse();
        all
    }
    /// Notes which of those elements end and which begin between two children. They make the line as high as their own words would be.
    fn between(&self, a: &[u32], b: &[u32], out: &mut Vec<Item>) {
        let same = a.iter().zip(b).take_while(|(a, b)| a == b).count();
        for (kind, list) in [(Kind::Close, &a[same..]), (Kind::Open, &b[same..])] {
            out.extend(list.iter().map(|node| Item { kind, node: *node, w: 0.0, up: 0.0, down: 0.0, split: false }));
        }
    }
    fn frame(&self, n: u32, of: f32) -> [f32; 4] {
        let s = self.st(n);
        std::array::from_fn(|i| s.pad[i].or0(of) + s.b(i))
    }
    fn outer(&self, v: f32, s: &Style, f: f32) -> f32 {
        outer(v, s, f)
    }
    fn metrics(&mut self, s: &Style) -> (f32, f32) {
        let f = self.fonts.find(s.family, s.bold, s.italic, s.size);
        let f = &self.fonts.faces[f];
        let k = s.size / f.upem;
        let (u, d) = ((f.up * k).round(), (f.down * k).round());
        let lh = match s.lh {
            LineH::Normal => u + d + (f.gap * k).round(),
            LineH::Num(x) => whole(x * s.size),
            LineH::Px(p) => whole(p),
        };
        let up = u + (lh - u - d) / 2.0;
        (up, lh - up)
    }

    pub fn run(&mut self, w: f32) -> f32 {
        let body = 1;
        // What the mail puts around the whole page, on `html`.
        let around: [f32; 4] = std::array::from_fn(|side| self.st(0).margin[side].or0(w));
        let edge = self.frame(0, w);
        let whole = (w - around[1] - around[3]).max(0.0);
        let inner = (whole - edge[1] - edge[3]).max(0.0);
        let m = self.st(body).margin;
        let mut fl = Floats::default();
        let (l, r) = (edge[3] + m[3].or0(inner), m[1].or0(inner));
        let open = edge[0] > 0.0;
        let above = if open { around[0] } else { 0.0 };
        let top = edge[0] + if open { self.top(body, inner) } else { join(self.top(body, inner), around[0]) };
        let h = self.any(body, (whole - edge[1] - l - r, inner), &mut fl, around[3] + l, above + top, None);
        self.r[body as usize].x = l;
        self.r[body as usize].y = top;
        let tail = join(self.tail[body as usize], m[2].or0(inner));
        self.r[0] = Rect { x: around[3], y: above, w: whole, h: top + h + tail + edge[2] };
        self.r[0].h = self.r[0].h.max(fl.end(3) - above + edge[2]);
        above + self.r[0].h + around[2]
    }

    /// The margin above a block, with those of the first blocks in it.
    fn top(&self, n: u32, w: f32) -> f32 {
        let s = self.st(n);
        let mut m = s.margin[0].or0(w);
        if !matches!(s.display, Display::Block | Display::ListItem | Display::Inline) || s.pad[0].or0(w) + s.b(0) > 0.0 || s.apart() || s.float != 0 {
            return m;
        }
        for c in self.kids(n) {
            if self.gone(c) || self.st(c).float != 0 {
                continue;
            }
            if self.is_inline(c) {
                if self.empty_text(c) {
                    continue;
                }
                return m;
            }
            let hollow = self.hollow(c);
            if !(self.d.quirks && self.d.nodes[n as usize].tag == Tag::Body && self.usual(c, 0)) {
                m = join(m, self.top(c, w));
                if hollow {
                    m = join(m, self.st(c).margin[2].or0(w));
                }
            }
            if !hollow {
                return m;
            }
        }
        m
    }
    /// Whether a block holds nothing and has no height, so that the margins above and below it are one.
    fn hollow(&self, n: u32) -> bool {
        let s = self.st(n);
        matches!(s.display, Display::Block | Display::Inline)
            && !s.apart()
            && s.h.fixed().is_none_or(|h| h == 0.0)
            && s.min_h.fixed().is_none_or(|h| h == 0.0)
            && [0, 2].iter().all(|side| s.pad[*side].or0(0.0) + s.b(*side) == 0.0)
            && self.vacant(n, true)
    }
    /// Whether the margin above (0) or below (2) a block is only the one that browsers give. In a page of old it does not count at the edge of a cell or of the page.
    fn usual(&self, n: u32, side: usize) -> bool {
        let s = self.st(n);
        let own = s.margin[side] != Len::Px(0.0);
        if own && s.usual & 1 << side == 0 {
            return false;
        }
        if !matches!(s.display, Display::Block | Display::ListItem | Display::Inline) || s.pad[side].or0(0.0) + s.b(side) > 0.0 || s.apart() || s.float != 0 {
            return own;
        }
        let mut c = if side == 0 { self.d.nodes[n as usize].first } else { self.d.nodes[n as usize].last };
        while c != NONE {
            if !self.gone(c) && self.st(c).float == 0 && !(self.is_inline(c) && self.empty_text(c)) {
                return if self.is_inline(c) { own } else { self.usual(c, side) || own && self.st(c).margin[side] == Len::Px(0.0) };
            }
            c = if side == 0 { self.d.nodes[c as usize].next } else { self.d.nodes[c as usize].prev };
        }
        own
    }
    fn empty_text(&self, n: u32) -> bool {
        let x = &self.d.nodes[n as usize];
        (x.tag == Tag::Text && !matches!(self.st(n).white, White::Pre | White::PreWrap) && x.text.bytes().all(|c| c.is_ascii_whitespace()))
            || (x.tag != Tag::Text
                && self.st(n).display == Display::Inline
                && x.tag != Tag::Br
                && self.frame(n, 0.0).iter().sum::<f32>() == 0.0
                && self.kids(n).all(|c| self.gone(c) || self.empty_text(c)))
    }

    /// The block whose first line has the mark of the list item `n`. Without one the mark has a line of its own.
    fn marked(&self, n: u32) -> Option<u32> {
        let mut next = self.from(self.d.nodes[n as usize].first, n);
        while next != NONE {
            let c = next;
            next = self.after(c, n);
            if self.gone(c) || self.st(c).float != 0 {
                continue;
            }
            if self.is_inline(c) {
                if self.empty_text(c) {
                    continue;
                }
                return Some(n);
            }
            let list = matches!(self.d.nodes[c as usize].tag, Tag::Ul | Tag::Ol);
            if !matches!(self.st(c).display, Display::Block | Display::ListItem) || self.d.quirks && list && self.st(n).display == Display::ListItem {
                return None;
            }
            let found = self.marked(c);
            if found.is_some() {
                return found;
            }
        }
        None
    }
    /// Whether nothing stands in it, or with `blocks` nothing but blocks that are empty too.
    fn vacant(&self, n: u32, blocks: bool) -> bool {
        self.kids(n).all(|c| self.gone(c) || if self.is_inline(c) { self.empty_text(c) } else { blocks && self.st(c).float == 0 && self.hollow(c) })
    }
    /// The mark of a list item, how wide it is, and whether it counts.
    fn mark(&mut self, n: u32, s: &Style) -> ((u32, u32), f32, bool) {
        let at = self.buf.len() as u32;
        let counts = !matches!(s.list, 1 | 3 | 4);
        if counts {
            let k = self.nums.get(&n).copied().unwrap_or(1);
            self.buf.push_str(&format!("{}.", count(k, s.list)));
        } else {
            self.buf.push_str(match s.list {
                3 => "◦",
                4 => "▪",
                _ => "•",
            });
        }
        let f = self.fonts.find(s.family, s.bold, s.italic, s.size);
        let w = self.fonts.width(f, &self.buf[at as usize..]) * s.size / self.fonts.faces[f].upem;
        ((at, self.buf.len() as u32), w, counts)
    }
    /// Puts the mark in front of a list item. The letters beside it stand on `base`.
    fn put_mark(&mut self, n: u32, s: &Style, x0: f32, base: f32) {
        let (text, w, counts) = self.mark(n, s);
        let f = self.fonts.find(s.family, s.bold, s.italic, s.size);
        let gap = if counts { self.fonts.space(f) * s.size / self.fonts.faces[f].upem } else { s.size * 0.5 };
        self.put(n, Frag { node: n, text, x: x0 - w - gap, y: base, w, h: 0.0, next: NONE });
    }

    /// How wide a box is that has to be `force` wide, or may take `avail`. One that shrinks takes no more than it needs.
    fn width(&mut self, n: u32, s: &Style, (avail, of): (f32, f32), force: Option<f32>, shrink: bool) -> f32 {
        let f = self.frame(n, of);
        let fx = f[1] + f[3];
        let limit = |w: f32| {
            let w = s.max_w.px(of).map_or(w, |m| w.min(outer(m, s, fx)));
            s.min_w.px(of).map_or(w, |m| w.max(outer(m, s, fx)))
        };
        if let Some(w) = force {
            return w;
        }
        if shrink && s.w == Len::Auto {
            let (a, b) = self.intrinsic(n);
            // What is counted in parts of the box around it is not in there.
            let f = self.frame(n, 0.0);
            let more = fx - f[1] - f[3];
            return limit((b + more).min(avail.max(a + more)).max(a + more));
        }
        limit(s.w.px(of).map_or(if shrink { avail.max(0.0) } else { avail }, |w| outer(w, s, fx)))
    }
    /// How wide `any` makes a box that shrinks, without placing what is in it.
    fn takes(&mut self, n: u32, (avail, of): (f32, f32)) -> f32 {
        let s = *self.st(n);
        if self.own.contains_key(&n) {
            self.picture(n, Some(of), None).0
        } else if matches!(s.display, Display::Table | Display::InlineTable) {
            let (a, b) = self.intrinsic(n);
            let w = s.w.px(of).unwrap_or(b.min(avail));
            let w = s.max_w.px(of).map_or(w, |m| w.min(m));
            s.min_w.px(of).map_or(w, |m| w.max(m)).max(a)
        } else {
            self.width(n, &s, (avail, of), None, true)
        }
    }

    /// The size of a picture with its frame, for a box around it that is `of` wide.
    fn picture(&self, n: u32, of: Option<f32>, force: Option<f32>) -> (f32, f32) {
        let (own, s) = (self.own[&n], self.st(n));
        let f = self.frame(n, of.unwrap_or(0.0));
        let (fx, fy) = (f[1] + f[3], f[0] + f[2]);
        let inner = |v: f32, f: f32| if s.border_box { (v - f).max(0.0) } else { v };
        let wide = |len: Len| of.map_or_else(|| len.fixed(), |of| len.px(of)).map(|v| inner(v, fx));
        let high = |len: Len| len.fixed().map(|v| inner(v, fy));
        let w_in = |w: f32| wide(s.max_w).map_or(w, |m| w.min(m)).max(wide(s.min_w).unwrap_or(0.0));
        let h_in = |h: f32| high(s.max_h).map_or(h, |m| h.min(m)).max(high(s.min_h).unwrap_or(0.0));
        let ratio = if own.0 > 0.0 { own.1 / own.0 } else { 0.0 };
        let (w, h) = match (force.map(|w| (w - fx).max(0.0)).or(wide(s.w)), high(s.h)) {
            (Some(w), Some(h)) => (w_in(w), h_in(h)),
            (Some(w), None) => (w_in(w), h_in(w_in(w) * ratio)),
            (None, Some(h)) => (w_in(if ratio > 0.0 { h_in(h) / ratio } else { 0.0 }), h_in(h)),
            (None, None) => {
                let w = w_in(own.0);
                let h = h_in(w * ratio);
                if ratio > 0.0 && (h - w * ratio).abs() > 0.01 { (w_in(h / ratio), h) } else { (w, h) }
            }
        };
        (w + fx, h + fy)
    }

    /// Lays a box out in the width it may take and gives its height. `force` is a width that its container has worked out.
    fn any(&mut self, n: u32, (avail, of): (f32, f32), fl: &mut Floats, ox: f32, oy: f32, force: Option<f32>) -> f32 {
        if self.own.contains_key(&n) {
            // From here on nobody knows how wide the box around it is.
            let f = self.frame(n, of);
            for side in 0..4 {
                self.s[n as usize].pad[side] = Len::Px(f[side] - self.st(n).b(side));
            }
            let (w, h) = self.picture(n, Some(of), force);
            (self.r[n as usize].w, self.r[n as usize].h) = (w, h);
            return h;
        }
        let s = *self.st(n);
        let f = self.frame(n, of);
        let (fx, fy) = (f[1] + f[3], f[0] + f[2]);
        if matches!(s.display, Display::Table | Display::InlineTable) {
            return self.table(n, (avail, of), force);
        }
        let shrink = s.float != 0 || matches!(s.display, Display::InlineBlock | Display::InlineFlex);
        let w = self.width(n, &s, (avail, of), force, shrink);
        let inner = (w - fx).max(0.0);
        self.head[n as usize] = (NONE, NONE);
        (self.base[n as usize], self.begin[n as usize]) = (f32::NAN, f32::NAN);
        self.tail[n as usize] = 0.0;
        let h = if matches!(s.display, Display::Flex | Display::InlineFlex) {
            self.flex(n, inner, f[3], f[0], s.h.fixed().map(|h| self.outer(h, &s, fy) - fy))
        } else {
            let alone = shrink || s.apart() || s.display == Display::Cell || force.is_some();
            let mut own = Floats::default();
            let c = if alone {
                self.flow(n, inner, f[3], f[0], &mut own, f[3], f[0], true, true)
            } else {
                self.flow(n, inner, f[3], f[0], fl, ox + f[3], oy + f[0], f[0] > 0.0, f[2] > 0.0 || s.h.fixed().is_some())
            };
            if alone { c.max(own.end(3) - f[0]) } else { c }
        };
        let mut h = h + fy;
        if let Some(x) = s.h.fixed()
            && s.display != Display::Cell
        {
            h = self.outer(x, &s, fy);
        }
        // Cells do not listen to these two.
        if let Some(x) = s.max_h.fixed().filter(|_| s.display != Display::Cell) {
            h = h.min(self.outer(x, &s, fy));
        }
        if let Some(x) = s.min_h.fixed().filter(|_| s.display != Display::Cell) {
            let least = self.outer(x, &s, fy);
            if least > h {
                // The margin of the last one in it has room inside.
                (h, self.tail[n as usize]) = (least, 0.0);
            }
        }
        self.r[n as usize].w = w;
        self.r[n as usize].h = h;
        h
    }

    /// Blocks below each other, with runs of text between them. `x0, y0` is where the content begins in the box; `ox, oy` where in the space of the floats.
    #[allow(clippy::too_many_arguments)]
    fn flow(&mut self, n: u32, w: f32, x0: f32, y0: f32, fl: &mut Floats, ox: f32, oy: f32, wall: bool, floor: bool) -> f32 {
        let mut y = 0.0;
        let mut m = 0.0;
        let mut first = true;
        let mut c = self.from(self.d.nodes[n as usize].first, n);
        let s = *self.st(n);
        // Whether nothing stands in it yet.
        let mut lead = true;
        // Whether the margins of the browser count for nothing at the edge, whether that edge is still open, and whether `m` is such a margin.
        let edge = self.d.quirks && (s.display == Display::Cell || self.d.nodes[n as usize].tag == Tag::Body);
        let (mut open, mut usual) = (edge, false);
        let marked = if s.display == Display::ListItem && s.list != 0 { self.marked(n) } else { Some(n) };
        if marked.is_none() || s.inside && marked != Some(n) {
            let (up, down) = self.metrics(&s);
            if s.inside {
                let (text, w, _) = self.mark(n, &s);
                self.put(n, Frag { node: n, text, x: x0, y: y0 + up, w, h: 0.0, next: NONE });
            } else {
                self.put_mark(n, &s, x0, y0 + up);
            }
            // A mark in front takes room only where there is nothing beside it.
            if s.inside || self.vacant(n, false) {
                (y, first) = (up + down, false);
            }
        }
        while c != NONE {
            let next = self.after(c, n);
            if self.gone(c) {
                c = next;
                continue;
            }
            if self.is_inline(c) {
                let mut e = next;
                while e != NONE && (self.is_inline(e) || self.gone(e) || self.st(e).float != 0) {
                    e = self.after(e, n);
                }
                let mut k = c;
                let mut empty = true;
                while k != e {
                    if self.st(k).float != 0 || !self.gone(k) && !self.empty_text(k) {
                        empty = false;
                        break;
                    }
                    k = self.after(k, n);
                }
                if !empty {
                    let at = y + m;
                    if let Some(h) = self.lines(n, (c, e), lead, w, x0, y0 + at, fl, ox, oy + at) {
                        lead = false;
                        y = at + h;
                        m = 0.0;
                        first = false;
                        (open, usual) = (false, false);
                    }
                }
                c = e;
                continue;
            }
            let cs = *self.st(c);
            let (ml, mr) = (cs.margin[3].or0(w), cs.margin[1].or0(w));
            if cs.float != 0 {
                let y1 = y + m;
                self.float(c, w, x0, y0 - oy, fl, ox, oy + y1);
                c = next;
                continue;
            }
            lead = false;
            let drop = open && self.usual(c, 0);
            let mt = if drop { 0.0 } else { self.top(c, w) };
            let mut at = if first && !wall { y } else { y + join(m, mt) };
            // Those of an empty block at the top are a part of the margin of this box already.
            let drop = drop || first && !wall && self.hollow(c);
            first = first && drop && !wall;
            if cs.clear != 0 {
                at = at.max(fl.end(cs.clear) - oy);
            }
            let root = matches!(cs.display, Display::Table | Display::Flex) || cs.apart();
            let (mut l, mut r) = (0.0, w);
            if root && !fl.0.is_empty() {
                let need = self.intrinsic(c).0.max(cs.w.px(w).unwrap_or(0.0));
                loop {
                    let (a, b) = fl.free(oy + at, 1.0, ox, ox + w);
                    if b - a >= need.min(w) - 0.5 {
                        l = a - ox;
                        r = b - ox;
                        break;
                    }
                    match fl.below(oy + at) {
                        Some(e) => at = e - oy,
                        None => break,
                    }
                }
            }
            let h = self.any(c, (r - l - ml - mr, w), fl, ox + l + ml, oy + at, None);
            let cw = self.r[c as usize].w;
            let room = r - l - cw;
            let auto = (cs.margin[3] == Len::Auto, cs.margin[1] == Len::Auto);
            let x = match auto {
                (true, true) => (room / 2.0).max(0.0),
                (true, false) => (room - mr).max(0.0),
                _ => match s.center {
                    Some(Align::Center) if !auto.1 => (ml + (room - ml - mr) / 2.0).max(0.0),
                    Some(Align::Right) => (room - mr).max(0.0),
                    _ => ml,
                },
            };
            self.r[c as usize].x = x0 + l + x;
            self.r[c as usize].y = y0 + at;
            // The last line in it is the last line of this box, but the first one is that of a cell.
            let base = y0 + at + self.base[c as usize];
            if !base.is_nan() && if s.display == Display::Cell { self.base[n as usize].is_nan() } else { cs.display != Display::Table } {
                self.base[n as usize] = base;
            }
            let mb = cs.margin[2].or0(w);
            let t = self.tail[c as usize];
            if h == 0.0 && matches!(cs.display, Display::Block | Display::Inline) && (cs.apart() || self.hollow(c)) {
                if !drop {
                    if edge && (mt != 0.0 || mb != 0.0) {
                        usual = (usual || m == 0.0) && self.usual(c, 2);
                    }
                    m = join(join(m, mt), mb);
                }
            } else {
                y = at + h;
                m = join(mb, t);
                open = false;
                first = false;
                usual = edge && self.usual(c, 2);
            }
            c = next;
        }
        if usual {
            m = 0.0;
        }
        if let Some(of) = marked.filter(|_| !s.inside && s.display == Display::ListItem && s.list != 0) {
            let (mut base, mut up) = (self.begin[of as usize], of);
            while up != n {
                base += self.r[up as usize].y;
                up = self.d.nodes[up as usize].parent;
            }
            if !base.is_nan() {
                self.put_mark(n, &s, x0, base);
            }
        }
        if floor {
            (y + m).max(0.0)
        } else {
            self.tail[n as usize] = m;
            y
        }
    }
    /// `up` is what turns a height among the floats into one in the box.
    #[allow(clippy::too_many_arguments)]
    fn float(&mut self, c: u32, w: f32, x0: f32, up: f32, fl: &mut Floats, ox: f32, y: f32) {
        let s = *self.st(c);
        let m: [f32; 4] = std::array::from_fn(|i| s.margin[i].or0(w));
        let h = self.any(c, (w - m[1] - m[3], w), &mut Floats::default(), 0.0, 0.0, None) + m[0] + m[2];
        let cw = self.r[c as usize].w + m[1] + m[3];
        let mut y = y.max(fl.0.last().map_or(0.0, |f| f.y));
        if s.clear != 0 {
            y = y.max(fl.end(s.clear));
        }
        let x = loop {
            let (a, b) = fl.free(y, h, ox, ox + w);
            if b - a >= cw - 0.01 || fl.below(y).is_none() {
                break if s.float < 0 { a } else { b - cw };
            }
            y = fl.below(y).unwrap();
        };
        fl.0.push(Float { side: s.float, x, y, w: cw, h });
        self.r[c as usize].x = x - ox + x0 + m[3];
        self.r[c as usize].y = y + up + m[0];
    }

    fn gather(&mut self, n: u32, w: f32, out: &mut Vec<Item>, space: &mut bool, measure: bool) {
        if self.gone(n) {
            return;
        }
        let s = *self.st(n);
        let node = self.d.nodes[n as usize];
        if s.float != 0 {
            let (mut most, mut least) = (0.0, -1.0);
            if measure {
                let m = s.margin[1].or0(0.0) + s.margin[3].or0(0.0);
                let (a, b) = self.intrinsic(n);
                (most, least) = (b + m, a + m);
            }
            out.push(Item { kind: Kind::Box, node: n, w: most, up: least, down: 0.0, split: true });
            return;
        }
        if node.tag == Tag::Text {
            self.words(n, node.text, &s, out, space);
            return;
        }
        if node.tag == Tag::Br {
            out.push(Item { kind: Kind::Break, node: n, w: 0.0, up: 0.0, down: 0.0, split: false });
            *space = true;
            return;
        }
        if node.tag == Tag::Wbr {
            out.push(Item { kind: Kind::Space, node: n, w: 0.0, up: 0.0, down: 0.0, split: false });
            return;
        }
        if s.display == Display::Inline {
            let f = self.frame(n, w);
            let (ml, mr) = (s.margin[3].or0(w), s.margin[1].or0(w));
            let mark = f.iter().sum::<f32>() > 0.0 || ml != 0.0 || mr != 0.0 || s.bg[3] > 0 || s.ground > 0 || s.rare > 0 || !measure && !self.almost && {
                let up = self.st(node.parent);
                s.valign != VAlign::Baseline || (s.size, s.lh, s.family, s.bold, s.italic) != (up.size, up.lh, up.family, up.bold, up.italic)
            };
            if mark {
                out.push(Item { kind: Kind::Open, node: n, w: ml + f[3], up: 0.0, down: 0.0, split: false });
            }
            for c in self.kids(n) {
                self.gather(c, w, out, space, measure);
            }
            if mark {
                out.push(Item { kind: Kind::Close, node: n, w: mr + f[1], up: 0.0, down: 0.0, split: false });
            }
            return;
        }
        let m: [f32; 4] = std::array::from_fn(|i| s.margin[i].or0(w));
        *space = false;
        if measure {
            let (a, b) = self.intrinsic(n);
            out.push(Item { kind: Kind::Box, node: n, w: b + m[1] + m[3], up: a + m[1] + m[3], down: 0.0, split: true });
            return;
        }
        let h = self.any(n, (w - m[1] - m[3], w), &mut Floats::default(), 0.0, 0.0, None);
        let bw = self.r[n as usize].w;
        let b = if s.clip || self.base[n as usize].is_nan() { h + m[2] } else { self.base[n as usize] };
        out.push(Item { kind: Kind::Box, node: n, w: bw + m[1] + m[3], up: b + m[0], down: h + m[2] - b, split: true });
    }
    fn words(&mut self, n: u32, t: &str, s: &Style, out: &mut Vec<Item>, space: &mut bool) {
        let f = self.fonts.find(s.family, s.bold, s.italic, s.size);
        let k = s.size / self.fonts.faces[f].upem;
        let keep = matches!(s.white, White::Pre | White::PreWrap);
        let lines = keep || s.white == White::PreLine;
        let sp = self.fonts.space(f) * k + s.spacing + s.apart;
        // A line may also break between a picture and the word that touches it.
        let mut split = *space || out.last().is_some_and(|item| matches!(item.kind, Kind::Box));
        let mut at_start = true;
        let mut signs = memchr::memchr(b'&', t.as_bytes()).is_some();
        let read;
        let t = if signs && has_blank(t) {
            let mut all = String::with_capacity(t.len());
            decode(t, &mut all);
            (signs, read) = (false, all);
            &*read
        } else {
            t
        };
        let bytes = t.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let c = bytes[i];
            if c.is_ascii_whitespace() {
                at_start = false;
                if lines && c == b'\n' {
                    out.push(Item { kind: Kind::Break, node: n, w: 0.0, up: 0.0, down: 0.0, split: false });
                    *space = true;
                    i += 1;
                    continue;
                }
                if keep || !*space {
                    // How far a tab goes is known when its place in the line is.
                    let up = if keep && c == b'\t' { TAB } else { 0.0 };
                    out.push(Item { kind: Kind::Space, node: n, w: sp, up, down: sp, split: false });
                    if !keep {
                        *space = true;
                    }
                }
                split = true;
                i += 1;
                continue;
            }
            let e = memchr::memchr3(b' ', b'\n', b'\t', &bytes[i..]).map_or(bytes.len(), |e| i + e);
            let e = bytes[i..e].iter().position(|c| *c == b'\r').map_or(e, |x| i + x.max(1));
            let at = self.buf.len();
            if signs { decode(&t[i..e], &mut self.buf) } else { self.buf.push_str(&t[i..e]) }
            match s.upper {
                1 => {
                    let u = self.buf[at..].to_uppercase();
                    self.buf.truncate(at);
                    self.buf.push_str(&u);
                }
                2 => {
                    let u = self.buf[at..].to_lowercase();
                    self.buf.truncate(at);
                    self.buf.push_str(&u);
                }
                3 => {
                    let word = self.buf.split_off(at);
                    // Whether the letters go on from the element before, and what stood before the last sign.
                    let (mut within, mut joined) = (at_start && !*space, false);
                    for c in word.chars() {
                        let letter = c.is_alphanumeric();
                        if letter && !within && !joined { self.buf.extend(c.to_uppercase()) } else { self.buf.push(c) }
                        // These do not end a word when a letter follows: "don't", "e.g".
                        joined = within && matches!(c, '\'' | '\u{2019}' | '.' | '\u{b7}' | '\u{ad}');
                        within = letter || c == '_';
                    }
                }
                _ => {}
            }
            let mut from = at;
            // Nothing breaks after a letter or a number, and nothing follows the last sign.
            let plain = self.buf.as_bytes()[at..].split_last().is_none_or(|(last, rest)| last.is_ascii() && rest.iter().all(u8::is_ascii_alphanumeric));
            // Where a line may break inside, and whether a hyphen shows there then.
            let mut cuts = std::mem::take(&mut self.cuts);
            if !plain {
                let (mut last, mut before) = (None, None);
                for (p, next) in self.buf[at..].char_indices() {
                    if next == '\u{ad}' {
                        cuts.push((at + p, true));
                    } else if let Some(c) = before
                        && ends(last, c, next, s.cuts == 2)
                    {
                        cuts.push((at + p, false));
                    }
                    (last, before) = (before, Some(next));
                }
            }
            if at_start && !split && let Some(Kind::Word(a, b)) = out.iter().rev().map(|item| item.kind).find(|kind| !matches!(kind, Kind::Open | Kind::Close)) {
                // The word goes on in another element, and a line may break there as well.
                let mut back = self.buf[a as usize..b as usize].chars().rev();
                split = back.next().zip(self.buf[at..].chars().next()).is_some_and(|(c, next)| ends(back.next(), c, next, s.cuts == 2));
            }
            cuts.push((self.buf.len(), false));
            for (to, soft) in cuts.drain(..) {
                // The sign that says where a word may be cut has no width.
                if self.buf[from..].starts_with('\u{ad}') {
                    from += 2;
                }
                if to > from {
                    let word = &self.buf[from..to];
                    let mut w = self.fonts.width(f, word) * k;
                    if s.spacing != 0.0 {
                        w += s.spacing * word.chars().count() as f32;
                    }
                    out.push(Item { kind: Kind::Word(from as u32, to as u32), node: n, w, up: 0.0, down: 0.0, split });
                    from = to;
                }
                split = !soft;
                if soft && s.hyphens != 1 {
                    let w = self.fonts.width(f, "-") * k;
                    out.push(Item { kind: Kind::Soft, node: n, w: 0.0, up: w, down: 0.0, split: false });
                }
            }
            self.cuts = cuts;
            at_start = false;
            split = false;
            *space = false;
            i = e;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn lines(&mut self, n: u32, (a, e): (u32, u32), lead: bool, w: f32, x0: f32, y0: f32, fl: &mut Floats, ox: f32, oy: f32) -> Option<f32> {
        let mut it = self.items.pop().unwrap_or_default();
        it.clear();
        let mut space = true;
        let mut c = a;
        // In old mails only words make a line high.
        let mixed = !self.almost && self.d.nodes[n as usize].first != NONE && self.kids(n).any(|c| self.open(c));
        let mut inside = vec![];
        if mixed {
            // What ends right before the first word is still on this line.
            let before = self.kids(n).take_while(|c| *c != a).last().filter(|c| self.open(*c));
            inside = before.map_or(vec![], |c| vec![c]);
            it.extend(inside.iter().map(|node| Item { kind: Kind::Open, node: *node, w: 0.0, up: 0.0, down: 0.0, split: false }));
        }
        while c != e {
            if mixed {
                let now = self.around(c, n);
                self.between(&inside, &now, &mut it);
                inside = now;
            }
            self.gather(c, w, &mut it, &mut space, false);
            c = self.after(c, n);
        }
        if mixed && e != NONE {
            let now = self.around(e, n);
            self.between(&inside, &now, &mut it);
        }
        let s = *self.st(n);
        let nowrap = matches!(s.white, White::Nowrap | White::Pre);
        let (su, sd) = self.metrics(&s);
        let mut indent = if lead { s.indent.or0(w) } else { 0.0 };
        let mut y = 0.0;
        let mut i = 0;
        let mut waiting: Vec<u32> = vec![];
        let outer = std::mem::take(&mut self.still);
        if s.display == Display::ListItem && s.list != 0 && s.inside && lead && self.marked(n) == Some(n) {
            let ((at, to), wide, counts) = self.mark(n, &s);
            let f = self.fonts.find(s.family, s.bold, s.italic, s.size);
            let face = &self.fonts.faces[f];
            let w = if counts { wide + s.size / 4.0 } else { (face.up * s.size / face.upem).round() };
            it.insert(0, Item { kind: Kind::Word(at, to), node: n, w, up: 0.0, down: 0.0, split: false });
        }
        let mut real = false;
        while i < it.len() {
            let (l, r) = if fl.0.is_empty() {
                (0.0, w)
            } else {
                let (l, r) = fl.free(oy + y, su + sd, ox, ox + w);
                (l - ox, r - ox)
            };
            // The first line begins further in.
            let l = l + indent;
            let room = r - l;
            let start = i;
            let mut x = 0.0;
            let mut good = None;
            let mut end = it.len();
            let (mut hard, mut broke) = (false, 0);
            let mut j = i;
            let mut any = false;
            while j < it.len() {
                let t = it[j];
                match t.kind {
                    Kind::Break => {
                        // What ends right after it stays on this line.
                        end = j + 1 + closing(&it[j + 1..]).0;
                        (hard, broke) = (true, t.node);
                        break;
                    }
                    Kind::Box if t.up == -1.0 && self.st(t.node).float != 0 => {
                        // One that has room beside the words before it stands in this line, and moves them. Any other comes below.
                        let fits = !any || {
                            let m = self.st(t.node).margin.map(|m| m.or0(w));
                            let wide = self.takes(t.node, (w - m[1] - m[3], w)) + m[1] + m[3];
                            let end = if matches!(it[j - 1].kind, Kind::Space) { it[j - 1].w } else { 0.0 };
                            self.st(t.node).clear == 0 && x - end + wide <= room + 0.05
                        };
                        if fits {
                            let mut tmp = Floats(std::mem::take(&mut fl.0));
                            self.float(t.node, w, x0, y0 - oy, &mut tmp, ox, oy + y);
                            fl.0 = tmp.0;
                        } else {
                            waiting.push(t.node);
                        }
                        it[j].kind = Kind::Close;
                        it[j].w = 0.0;
                        it[j].node = NONE;
                        if fits {
                            end = usize::MAX;
                            break;
                        }
                    }
                    Kind::Space => {
                        let own = self.st(t.node).white;
                        if t.up == TAB {
                            it[j].w = self.tab(t.node, x);
                        }
                        if !any && !matches!(own, White::Pre | White::PreWrap) {
                            it[j].w = 0.0;
                        }
                        x += it[j].w;
                        if !matches!(own, White::Nowrap | White::Pre) || self.d.nodes[t.node as usize].tag == Tag::Wbr && any {
                            // What ends after the space stays on this line.
                            good = Some(j + 1 + closing(&it[j + 1..]).0);
                        }
                    }
                    Kind::Soft => {
                        if any && x + t.up <= room + 0.05 && !matches!(self.st(t.node).white, White::Nowrap | White::Pre) {
                            good = Some(j + 1);
                        }
                    }
                    _ => {
                        let wrap = !nowrap && (j == start || !matches!(self.st(t.node.min(self.s.len() as u32 - 1)).white, White::Nowrap | White::Pre));
                        if t.split && any && wrap && (matches!(t.kind, Kind::Box) || matches!(t.kind, Kind::Word(..)) && !matches!(it[j - 1].kind, Kind::Space | Kind::Soft)) {
                            // An element that begins here goes to the next line with what is in it.
                            good = Some(j - it[start..j].iter().rev().take_while(|t| matches!(t.kind, Kind::Open)).count());
                        }
                        // The end of an element stays with its last word.
                        let end_of = closing(&it[j + 1..]).1;
                        if x + t.w + end_of > room + 0.05 && !matches!(t.kind, Kind::Close | Kind::Open) {
                            if wrap && x + t.w > room + 0.05 && let Some((cut, w)) = self.hyphen(&t, room - x) {
                                let Kind::Word(a, b) = t.kind else { unreachable!("only words are cut") };
                                let own = *self.st(t.node);
                                let f = self.fonts.find(own.family, own.bold, own.italic, own.size);
                                let k = own.size / self.fonts.faces[f].upem;
                                let at = self.buf.len() as u32;
                                self.buf.push('-');
                                let rest = self.fonts.width(f, &self.buf[cut as usize..b as usize]) * k + own.spacing * self.buf[cut as usize..b as usize].chars().count() as f32;
                                let sign = self.fonts.width(f, "-") * k;
                                it[j] = Item { kind: Kind::Word(a, cut), w, ..t };
                                it.insert(j + 1, Item { kind: Kind::Word(at, at + 1), w: sign, split: false, ..t });
                                it.insert(j + 2, Item { kind: Kind::Word(cut, b), w: rest, split: true, ..t });
                                end = j + 2;
                                break;
                            }
                            let all = self.st(t.node).cuts == 1 && wrap && matches!(t.kind, Kind::Word(..));
                            if !all && let Some(g) = good.filter(|g| *g > start && any) {
                                end = g;
                                break;
                            }
                            if let Kind::Word(a, b) = t.kind
                                && (all || !any && wrap && (self.st(t.node).brk > 0 || self.st(t.node).cuts == 3))
                            {
                                let ws = *self.st(t.node);
                                let f = self.fonts.find(ws.family, ws.bold, ws.italic, ws.size);
                                let k = ws.size / self.fonts.faces[f].upem;
                                let text = self.buf[a as usize..b as usize].to_string();
                                let mut cw = 0.0;
                                let mut cut = 0;
                                for (p, c) in text.char_indices() {
                                    let mut q = [0; 4];
                                    let g = self.fonts.width(f, c.encode_utf8(&mut q)) * k + ws.spacing;
                                    if (cut > 0 || any) && x + cw + g > room {
                                        break;
                                    }
                                    cw += g;
                                    cut = p + c.len_utf8();
                                }
                                if cut == 0 {
                                    end = good.filter(|g| *g > start).unwrap_or(j);
                                    break;
                                }
                                if cut < text.len() {
                                    let rest = self.fonts.width(f, &text[cut..]) * k;
                                    it[j] = Item { kind: Kind::Word(a, a + cut as u32), w: cw, ..t };
                                    it.insert(j + 1, Item { kind: Kind::Word(a + cut as u32, b), w: rest, split: true, ..t });
                                    end = j + 1;
                                    break;
                                }
                            }
                            if !any
                                && !fl.0.is_empty()
                                && room < w - 0.5
                                && let Some(e) = fl.below(oy + y)
                            {
                                y = e - oy;
                                end = usize::MAX;
                                break;
                            }
                        }
                        x += t.w;
                        if !matches!(t.kind, Kind::Open | Kind::Close) {
                            any = true;
                        }
                    }
                }
                j += 1;
            }
            if end == usize::MAX {
                continue;
            }
            let all = it.len();
            if let Some(last) = it[start..end].last_mut().filter(|last| matches!(last.kind, Kind::Soft) && end < all) {
                let at = self.buf.len() as u32;
                self.buf.push('-');
                *last = Item { kind: Kind::Word(at, at + 1), w: last.up, up: 0.0, ..*last };
            }
            if let Some(h) = self.line(n, &s, &mut it[start..end], (l, room), x0, y0 + y, (su, sd), hard, end == all) {
                (y, real) = (y + h, true);
            }
            indent = 0.0;
            if hard && self.d.nodes[broke as usize].tag == Tag::Br {
                y = y.max(fl.end_of(self.st(broke).clear) - oy);
            }
            i = end;
            for f in waiting.drain(..) {
                let mut tmp = Floats(std::mem::take(&mut fl.0));
                self.float(f, w, x0, y0 - oy, &mut tmp, ox, oy + y);
                fl.0 = tmp.0;
            }
        }
        self.items.push(it);
        self.still = outer;
        (real || y > 0.0).then_some(y)
    }
    /// Where a word that does not fit in `room` is cut with a hyphen, and how wide the part before it is.
    fn hyphen(&mut self, t: &Item, room: f32) -> Option<(u32, f32)> {
        let Kind::Word(a, b) = t.kind else { return None };
        let s = *self.st(t.node);
        if s.hyphens != 2 || room <= s.size * 1.25 || b - a < 4 || b - a > 200 {
            return None;
        }
        let lang = std::iter::successors(Some(t.node), |n| Some(self.d.nodes[*n as usize].parent).filter(|up| *up != NONE)).find_map(|n| self.d.attr(n, "lang"))?.trim();
        let f = self.fonts.find(s.family, s.bold, s.italic, s.size);
        let k = s.size / self.fonts.faces[f].upem;
        let room = room - self.fonts.width(f, "-") * k;
        // WebKit does not begin a word where so little room is left.
        if room <= s.size * 1.25 {
            return None;
        }
        let word = &self.buf[a as usize..b as usize];
        let wide = |fonts: &mut Fonts, to: usize| fonts.width(f, &word[..to]) * k + s.spacing * word[..to].chars().count() as f32;
        let mut most = 0;
        for (at, letter) in word.char_indices() {
            if wide(self.fonts, at + letter.len_utf8()) > room {
                break;
            }
            most = at + letter.len_utf8();
        }
        let cut = self.fonts.cut(word, most, lang)?;
        Some((a + cut as u32, wide(self.fonts, cut)))
    }
    fn put(&mut self, n: u32, f: Frag) {
        let id = self.frags.len() as u32;
        self.frags.push(f);
        let h = &mut self.head[n as usize];
        if h.0 == NONE {
            h.0 = id
        } else {
            self.frags[h.1 as usize].next = id
        }
        self.head[n as usize].1 = id;
    }
    #[allow(clippy::too_many_arguments)]
    fn line(&mut self, n: u32, s: &Style, it: &mut [Item], (l, room): (f32, f32), x0: f32, y: f32, (su, sd): (f32, f32), hard: bool, last: bool) -> Option<f32> {
        // Spaces that the mail wants to keep count as words do.
        let kept = |t: &Item| matches!(t.kind, Kind::Space) && t.w > 0.0 && matches!(self.st(t.node).white, White::Pre | White::PreWrap);
        // A space at the end takes no room, also when an element with an edge ends after it.
        let after = it.iter().rposition(|t| !matches!(t.kind, Kind::Space | Kind::Break | Kind::Close) || kept(t)).map_or(0, |at| at + 1);
        it[after..].iter_mut().filter(|t| matches!(t.kind, Kind::Space)).for_each(|t| t.w = 0.0);
        let end = it
            .iter()
            .rposition(|t| !matches!(t.kind, Kind::Space | Kind::Break | Kind::Close) || matches!(t.kind, Kind::Close) && t.w > 0.0 || (hard || last) && kept(t))
            .map_or(0, |i| i + 1);
        let used: f32 = it[..end].iter().map(|t| t.w).sum();
        let seen = it.iter().any(|t| matches!(t.kind, Kind::Word(..) | Kind::Box) || matches!(t.kind, Kind::Open | Kind::Close) && t.w != 0.0 || kept(t));
        if !seen && !hard {
            for t in it.iter() {
                match t.kind {
                    Kind::Open => self.still.push(t.node),
                    Kind::Close if t.node != NONE => drop(self.still.pop()),
                    _ => {}
                }
            }
            return None;
        }
        let direct = |t: &Item| self.d.nodes[t.node as usize].parent == n;
        // In old mails a <br> after a word or a picture does not make the line higher.
        let br = !self.almost || !it.iter().any(|t| matches!(t.kind, Kind::Word(..) | Kind::Box));
        // Nor does a space at the end of the line.
        let line = &it[..end.max(hard as usize * it.len())];
        let content = line.iter().rposition(|t| !matches!(t.kind, Kind::Space | Kind::Break | Kind::Close)).map_or(0, |at| at + 1);
        let words = line
            .iter()
            .enumerate()
            .filter(|(at, t)| *at < content || !matches!(t.kind, Kind::Space))
            .map(|(_, t)| t)
            .any(|t| (matches!(t.kind, Kind::Word(..)) || br && matches!(t.kind, Kind::Break) || matches!(t.kind, Kind::Space) && t.w > 0.0) && direct(t));
        let (mut up, mut down) = if words || !self.almost { (su, sd) } else { (-FAR, -FAR) };
        // How high those are that stand at the top of the line, and those at the bottom.
        let mut tall = [0.0f32; 2];
        let mut prev = NONE;
        let mut pm = (su, sd, 0.0);
        let mut ys: [f32; 128] = [0.0; 128];
        if !self.almost {
            // An element inside the line makes it as high as its own text would be, also when it holds none.
            let same = |a: &Style| (a.size, a.lh, a.family, a.bold, a.italic) == (s.size, s.lh, s.family, s.bold, s.italic);
            // One that ends before anything else comes was on the line before.
            let gone = it.iter().take_while(|t| !matches!(t.kind, Kind::Word(..) | Kind::Box | Kind::Break | Kind::Open)).filter(|t| matches!(t.kind, Kind::Close)).count();
            let last = self.still.len() - gone.min(self.still.len());
            let mut i = 0;
            while let Some(node) = self.still.get(i).copied().or_else(|| it[..end].get(i - self.still.len()).map(|t| if matches!(t.kind, Kind::Open) { t.node } else { NONE })) {
                i += 1;
                if node == NONE || (last + 1..=self.still.len()).contains(&i) || same(self.st(node)) && self.st(node).valign == VAlign::Baseline && self.d.nodes[node as usize].parent == n {
                    continue;
                }
                let ((a, b), dy) = (self.metrics(&self.s[node as usize].clone()), self.shift(node));
                if matches!(self.st(node).valign, VAlign::Top | VAlign::Bottom) {
                    let tall = &mut tall[(self.s[node as usize].valign == VAlign::Bottom) as usize];
                    *tall = tall.max(a + b);
                    continue;
                }
                up = up.max(a - dy);
                down = down.max(b + dy);
            }
        }
        for (i, t) in it.iter().enumerate() {
            let mut dy = 0.0;
            match t.kind {
                Kind::Break if !br => {}
                Kind::Space if t.w > 0.0 && i < content && !direct(t) => {
                    let (a, b);
                    ((a, b), dy) = (self.metrics(&self.s[t.node as usize].clone()), self.shift(t.node));
                    up = up.max(a - dy);
                    down = down.max(b + dy);
                }
                Kind::Word(..) | Kind::Break => {
                    if t.node != prev {
                        let (a, b) = self.metrics(&self.s[t.node as usize].clone());
                        pm = (a, b, self.shift(t.node));
                        prev = t.node;
                    }
                    dy = pm.2;
                    up = up.max(pm.0 - dy);
                    down = down.max(pm.1 + dy);
                }
                Kind::Box => {
                    let (v, rise) = (self.st(t.node).valign, self.st(t.node).rise);
                    let parent = self.d.nodes[t.node as usize].parent;
                    let ps = *self.st(parent);
                    dy = self.shift(parent)
                        + match v {
                            VAlign::Middle => (t.up - t.down) / 2.0 - self.half(&ps),
                            VAlign::Half => (t.up - t.down) / 2.0,
                            VAlign::Rise => -rise,
                            VAlign::Sub => whole(ps.size / 5.0 + 1.0),
                            VAlign::Super => -whole(ps.size / 3.0 + 1.0),
                            VAlign::TextTop | VAlign::TextBottom => {
                                let f = self.fonts.find(ps.family, ps.bold, ps.italic, ps.size);
                                let (f, k) = (&self.fonts.faces[f], ps.size / self.fonts.faces[f].upem);
                                if v == VAlign::TextTop { t.up - (f.up * k).round() } else { (f.down * k).round() - t.down }
                            }
                            _ => 0.0,
                        };
                    if matches!(v, VAlign::Top | VAlign::Bottom) {
                        let tall = &mut tall[(v == VAlign::Bottom) as usize];
                        *tall = tall.max(t.up + t.down)
                    } else {
                        up = up.max(t.up - dy);
                        down = down.max(t.down + dy);
                    }
                }
                _ => {}
            }
            if i < 128 {
                ys[i] = dy;
            }
        }
        if up == -FAR {
            (up, down) = (0.0, 0.0);
        }
        down = down.max(tall[0] - up);
        up = up.max(tall[1] - down);
        let h = up + down;
        let free = (room - used).max(0.0);
        let x = x0
            + l
            + match s.align {
                Align::Center => free / 2.0,
                Align::Right => free,
                Align::Start if s.rtl => free,
                _ => 0.0,
            };
        let mut extra = 0.0;
        if s.align == Align::Justify && !last && !hard {
            let k = it[..end].iter().filter(|t| matches!(t.kind, Kind::Space) && t.w > 0.0).count();
            if k > 0 {
                extra = free / k as f32;
            }
        }
        let base = y + up;
        if s.rtl && it[..end].iter().all(|t| matches!(t.kind, Kind::Box | Kind::Space)) {
            it[..end].reverse();
            ys[..end.min(128)].reverse();
        }
        if self.base[n as usize].is_nan() || !matches!(self.st(n).display, Display::Cell) {
            self.base[n as usize] = base;
        }
        if self.begin[n as usize].is_nan() {
            self.begin[n as usize] = base;
        }
        let mut open: Vec<(u32, f32, u32)> = std::mem::take(&mut self.still).into_iter().map(|node| (node, x, 1)).collect();
        let mut bg: Vec<Frag> = vec![];
        let (mut x1, from) = (x, self.frags.len());
        // `ends` has 1 when it began on a line before this one, and 2 when it goes on after it.
        let ground = |p: &mut Self, node: u32, a: f32, b: f32, ends: u32| {
            let st = *p.st(node);
            let f = p.fonts.find(st.family, st.bold, st.italic, st.size);
            let f = &p.fonts.faces[f];
            let k = st.size / f.upem;
            let (u, d) = ((f.up * k).round() + st.pad[0].or0(0.0) + st.b(0), (f.down * k).round() + st.pad[2].or0(0.0) + st.b(2));
            Frag { node, text: (ends, ends), x: a, y: base - u, w: b - a, h: u + d, next: NONE }
        };
        for (i, t) in it[..end].iter().enumerate() {
            let dy = ys[i.min(127)];
            match t.kind {
                Kind::Word(a, b) => self.put(n, Frag { node: t.node, text: (a, b), x: x1, y: base + dy, w: t.w, h: 0.0, next: NONE }),
                Kind::Space => {
                    if t.w > 0.0 && self.st(t.node).lines > 0 {
                        let at = self.buf.len() as u32;
                        self.buf.push(' ');
                        self.put(n, Frag { node: t.node, text: (at, at + 1), x: x1, y: base + dy, w: t.w + extra, h: 0.0, next: NONE });
                    }
                    x1 += if t.w > 0.0 { extra } else { 0.0 };
                }
                Kind::Box => {
                    let m = self.st(t.node).margin;
                    let top = match self.st(t.node).valign {
                        VAlign::Top => y,
                        VAlign::Bottom => y + h - t.up - t.down,
                        _ => base + dy - t.up,
                    };
                    self.r[t.node as usize].x = x1 + m[3].or0(room);
                    self.r[t.node as usize].y = top + m[0].or0(room);
                }
                Kind::Open => open.push((t.node, x1 + self.st(t.node).margin[3].or0(0.0), 0)),
                Kind::Close if t.node != NONE => {
                    if let Some((o, a, ends)) = open.pop() {
                        bg.push(ground(self, o, a, x1 + t.w - self.st(o).margin[1].or0(0.0), ends));
                    }
                }
                _ => {}
            }
            x1 += t.w;
        }
        for t in &it[end..] {
            match t.kind {
                Kind::Open => open.push((t.node, x1, 0)),
                Kind::Close if t.node != NONE => {
                    if let Some((o, a, ends)) = open.pop() {
                        bg.push(ground(self, o, a, x1, ends));
                    }
                }
                _ => {}
            }
        }
        self.still.extend(open.iter().map(|(node, ..)| *node));
        for (o, a, ends) in open.into_iter().rev() {
            bg.push(ground(self, o, a, x1, ends | 2));
        }
        bg.retain(|f| f.w > 0.0);
        if !bg.is_empty() {
            bg.retain(|f| self.st(f.node).bg[3] > 0 || self.st(f.node).ground > 0 || self.st(f.node).rare > 0 || (0..4).any(|side| self.st(f.node).b(side) > 0.0));
            if !bg.is_empty() {
                let words: Vec<Frag> = self.frags[from..].to_vec();
                let keep = words.len();
                self.frags.truncate(from);
                let list = &mut self.head[n as usize];
                if list.0 as usize >= from {
                    *list = (NONE, NONE)
                } else if list.1 as usize >= from {
                    let mut k = list.0;
                    while self.frags[k as usize].next != NONE && (self.frags[k as usize].next as usize) < from {
                        k = self.frags[k as usize].next;
                    }
                    self.frags[k as usize].next = NONE;
                    list.1 = k;
                }
                for f in bg.into_iter().rev() {
                    self.put(n, f);
                }
                for mut f in words.into_iter().take(keep) {
                    f.next = NONE;
                    self.put(n, f);
                }
            }
        }
        Some(h)
    }

    /// How far below the line of the letters an element stands, because of `vertical-align` on it and on those around it.
    pub fn shift(&mut self, n: u32) -> f32 {
        let (mut dy, mut k) = (0.0, n);
        while k != NONE && self.s[k as usize].display == Display::Inline {
            let up = self.d.nodes[k as usize].parent;
            if self.d.nodes[k as usize].tag != Tag::Text && self.s[k as usize].valign != VAlign::Baseline && up != NONE {
                let (s, ps) = (self.s[k as usize], self.s[up as usize]);
                dy += match s.valign {
                    VAlign::Sub => whole(ps.size / 5.0 + 1.0),
                    VAlign::Super => -whole(ps.size / 3.0 + 1.0),
                    VAlign::Rise => -s.rise,
                    VAlign::Middle => {
                        let (a, b) = self.metrics(&s);
                        (a - b) / 2.0 - self.half(&ps)
                    }
                    _ => 0.0,
                };
            }
            k = up;
        }
        dy
    }
    /// How far a tab at `x` goes. A stop that is nearer than half the figure 0 is passed over, as CSS wants it.
    fn tab(&mut self, n: u32, x: f32) -> f32 {
        let s = *self.st(n);
        let f = self.fonts.find(s.family, s.bold, s.italic, s.size);
        let k = s.size / self.fonts.faces[f].upem;
        let stop = if s.tab < 0.0 { -s.tab } else { s.tab * self.fonts.space(f) * k };
        if stop <= 0.0 {
            return s.spacing;
        }
        let left = stop - x % stop;
        left + s.spacing + if left < self.fonts.width(f, "0") * k / 2.0 { stop } else { 0.0 }
    }

    /// Half the height of the letter x.
    fn half(&mut self, s: &Style) -> f32 {
        let f = self.fonts.find(s.family, s.bold, s.italic, s.size);
        self.fonts.faces[f].x / self.fonts.faces[f].upem * s.size / 2.0
    }

    /// A table is as wide as the longest word over it.
    fn titled(&mut self, g: &Grid) -> f32 {
        g.captions.iter().fold(0.0, |most, c| self.intrinsic(*c).0.max(most))
    }

    /// The least width of a box, and the one at which nothing breaks. Without its margins.
    pub fn intrinsic(&mut self, n: u32) -> (f32, f32) {
        if self.wide[n as usize].0 >= 0.0 {
            return self.wide[n as usize];
        }
        let s = *self.st(n);
        let f = self.frame(n, 0.0);
        let fx = f[1] + f[3];
        let out = if self.own.contains_key(&n) {
            let w = self.picture(n, None, None).0;
            // One that is as wide as a part of its box can be as narrow as that box needs it.
            (if matches!(s.w, Len::Mix(p, _) if p > 0.0) || matches!(s.max_w, Len::Mix(p, _) if p > 0.0) { fx } else { w }, w)
        } else if let (Some(w), false) = (s.w.fixed(), matches!(s.display, Display::Table | Display::InlineTable | Display::Cell)) {
            let mut w = self.outer(w, &s, fx);
            if let Some(m) = s.max_w.fixed() {
                w = w.min(self.outer(m, &s, fx));
            }
            if let Some(m) = s.min_w.fixed() {
                w = w.max(self.outer(m, &s, fx));
            }
            (w, w)
        } else if matches!(s.display, Display::Table | Display::InlineTable) {
            let g = self.grid(n);
            let gap = self.gaps(n).0;
            let (c, spans) = self.columns(&g, gap);
            let gaps = gap * (c.len() + 1) as f32 * !c.is_empty() as u8 as f32;
            let whole = if self.scales(n) { Self::whole(&c, spans) } else { spans };
            let words = self.titled(&g);
            let (mut a, mut b) = ((c.iter().map(|c| c.min).sum::<f32>() + gaps + fx).max(words), (c.iter().map(|c| c.max).sum::<f32>().max(whole) + gaps + fx).max(words));
            if let Some(w) = s.w.fixed() {
                a = a.max(w);
                b = a;
            }
            self.ready.insert(n, (g, c, spans));
            (a, b)
        } else {
            let (mut min, mut max): (f32, f32) = (0.0, 0.0);
            let mut c = self.from(self.d.nodes[n as usize].first, n);
            let mut floats = 0.0;
            let row = matches!(s.display, Display::Flex | Display::InlineFlex) && !s.dir_col;
            let (mut ra, mut rb) = (0.0, 0.0);
            let mut indent = s.indent.fixed().unwrap_or(0.0);
            while c != NONE {
                let next = self.after(c, n);
                if self.gone(c) {
                    c = next;
                    continue;
                }
                if self.is_inline(c) && !row {
                    let mut it = self.items.pop().unwrap_or_default();
                    it.clear();
                    let mut space = true;
                    let mut e = c;
                    while e != NONE && (self.is_inline(e) || self.gone(e) || self.st(e).float != 0) {
                        self.gather(e, 0.0, &mut it, &mut space, true);
                        e = self.after(e, n);
                    }
                    let nowrap = matches!(s.white, White::Nowrap | White::Pre);
                    let (mut line, mut word, mut trail) = (indent + floats, indent, 0.0f32);
                    indent = 0.0;
                    // Where nothing stands before a word, it takes the indent along.
                    let mut fresh = true;
                    for (at, t) in it.iter().enumerate() {
                        let begins = matches!(t.kind, Kind::Box | Kind::Word(..));
                        match t.kind {
                            Kind::Break => {
                                let end = closing(&it[at + 1..]).1;
                                max = max.max(line - trail + end);
                                min = min.max(word + end);
                                (line, word) = (-end, -end);
                                trail = 0.0;
                            }
                            Kind::Space => {
                                let mut t = *t;
                                if t.up == TAB {
                                    t.w = self.tab(t.node, line);
                                }
                                line += t.w;
                                trail = if self.st(t.node).white == White::Pre { 0.0 } else { t.w };
                                if nowrap {
                                    word += t.w
                                } else {
                                    min = min.max(word);
                                    word = 0.0;
                                }
                            }
                            Kind::Box => {
                                line += t.w;
                                trail = 0.0;
                                if nowrap {
                                    word += t.w
                                } else {
                                    min = min.max(word).max(t.up + if fresh { word } else { 0.0 });
                                    word = 0.0;
                                }
                            }
                            Kind::Soft => {
                                if !nowrap {
                                    min = min.max(word + t.up);
                                    word = 0.0;
                                }
                            }
                            // A space before the end of an element is still at the end of the line.
                            Kind::Open | Kind::Close => {
                                line += t.w;
                                word += t.w;
                            }
                            _ => {
                                let own = self.st(t.node.min(self.s.len() as u32 - 1));
                                let any = matches!(t.kind, Kind::Word(..)) && (own.brk == 2 || matches!(own.cuts, 1 | 3)) && !matches!(own.white, White::Nowrap | White::Pre);
                                if (t.split || any) && !nowrap && !fresh {
                                    min = min.max(word);
                                    word = 0.0;
                                }
                                line += t.w;
                                word += if any { self.widest(t) } else { t.w };
                                trail = 0.0;
                            }
                        }
                        fresh &= !begins;
                    }
                    max = max.max(line - trail);
                    min = min.max(if nowrap { word - trail } else { word });
                    // What floats before a block stands beside it, and beside words it is counted already.
                    floats = if it.iter().all(|t| matches!(t.kind, Kind::Box | Kind::Space) && (t.w == 0.0 || self.st(t.node).float != 0)) { line - trail } else { 0.0 };
                    self.items.push(it);
                    c = e;
                    continue;
                }
                let cs = *self.st(c);
                let m = cs.margin[1].or0(0.0) + cs.margin[3].or0(0.0);
                let (a, b) = self.intrinsic(c);
                if row {
                    ra += a + m;
                    rb += b + m;
                } else if cs.float != 0 {
                    if cs.clear != 0 {
                        floats = 0.0;
                    }
                    floats += b + m;
                    min = min.max(a + m);
                    max = max.max(floats);
                } else {
                    let beside = matches!(cs.display, Display::Table | Display::Flex) || cs.apart();
                    min = min.max(a + m);
                    max = max.max(b + m + if beside && cs.clear == 0 { floats } else { 0.0 });
                    floats = 0.0;
                }
                c = next;
            }
            if row {
                if s.wrap {
                    min = min.max(rb.min(ra))
                } else {
                    min = ra
                }
                max = rb;
            }
            // Browsers count in parts of 64, and content always has room enough.
            let room = |x: f32| (x * 64.0 - 0.01).ceil() / 64.0;
            let (mut a, mut b) = (room(min) + fx, room(max.max(min)) + fx);
            if let Some(m) = s.max_w.fixed() {
                let m = self.outer(m, &s, fx);
                a = a.min(m);
                b = b.min(m);
            }
            if let Some(m) = s.min_w.fixed() {
                let m = self.outer(m, &s, fx);
                a = a.max(m);
                b = b.max(m);
            }
            (a, b)
        };
        self.wide[n as usize] = out;
        out
    }

    /// The widest letter of a word, for one that may be cut anywhere.
    fn widest(&mut self, item: &Item) -> f32 {
        let Kind::Word(a, b) = item.kind else { return item.w };
        let s = *self.st(item.node);
        let f = self.fonts.find(s.family, s.bold, s.italic, s.size);
        let k = s.size / self.fonts.faces[f].upem;
        self.buf[a as usize..b as usize].char_indices().map(|(at, c)| self.fonts.width(f, &self.buf[a as usize + at..a as usize + at + c.len_utf8()]) * k + s.spacing).fold(0.0, f32::max)
    }

    fn gaps(&self, n: u32) -> (f32, f32) {
        let s = self.st(n);
        if s.collapse { (0.0, 0.0) } else { s.gaps }
    }
    fn grid(&self, n: u32) -> Grid {
        let mut g = Grid::default();
        let mut rows = vec![];
        for c in self.kids(n) {
            if self.gone(c) {
                continue;
            }
            match self.st(c).display {
                Display::Row => rows.push(c),
                Display::Group => rows.extend(self.kids(c).filter(|r| !self.gone(*r) && self.st(*r).display == Display::Row)),
                Display::Caption => g.captions.push(c),
                _ => {}
            }
        }
        let mut held: Vec<u32> = vec![];
        for c in self.kids(n).filter(|c| self.st(*c).display == Display::Column) {
            let mut inside = self.kids(c).filter(|c| self.st(*c).display == Display::Column).peekable();
            let own = inside.peek().is_none().then_some(c);
            for c in own.into_iter().chain(inside) {
                let span = self.d.attr(c, "span").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).clamp(1, 200);
                g.wide.extend(std::iter::repeat_n(self.st(c).w, span.min(1000 - g.wide.len().min(1000))));
            }
        }
        for (y, r) in rows.iter().enumerate() {
            let mut x = 0;
            for c in self.kids(*r) {
                if self.gone(c) || self.st(c).display != Display::Cell {
                    continue;
                }
                while held.get(x).is_some_and(|h| *h > y as u32) {
                    x += 1;
                }
                let span = |a: &str| self.d.attr(c, a).and_then(|v| v.trim().parse::<u32>().ok()).unwrap_or(1).clamp(1, 200);
                let (cs, rs) = (span("colspan"), span("rowspan"));
                if held.len() < x + cs as usize {
                    held.resize(x + cs as usize, 0);
                }
                for h in &mut held[x..x + cs as usize] {
                    *h = y as u32 + rs;
                }
                g.cells.push(Cell { node: c, first: x as u32, span: cs, x: x as u32, y: y as u32, cs, rs: rs.min((rows.len() - y) as u32) });
                x += cs as usize;
            }
        }
        // Columns that no cell begins or ends in are one column.
        let mut edge = vec![0u32; held.len() + 1];
        for k in &g.cells {
            edge[k.x as usize] = 1;
            edge[(k.x + k.cs) as usize] = 1;
        }
        if !g.cells.is_empty() && edge.contains(&0) {
            let mut count = 0;
            for i in 0..edge.len() {
                if edge[i] > 0 && i < held.len() {
                    g.of.push(if edge[i + 1] > 0 { i as u32 } else { NONE });
                }
                count += edge[i];
                edge[i] = count;
            }
            for k in &mut g.cells {
                let (from, to) = (edge[k.x as usize], edge[(k.x + k.cs) as usize]);
                (k.first, k.x, k.cs) = (k.x, from - 1, to - from);
            }
            g.cols = count as usize - 1;
        } else {
            g.cols = held.len();
            g.of = (0..held.len() as u32).collect();
        }
        g.rows = rows;
        g
    }
    /// How wide a cell says it is, with its own space around the content. `<col>` speaks for a cell that says nothing.
    fn says(&self, k: &Cell, g: &Grid) -> Len {
        let s = self.st(k.node);
        let own = match s.w {
            Len::Auto => {
                let of = &g.wide[(k.first as usize).min(g.wide.len())..];
                match of.first() {
                    Some(Len::Mix(p, x)) if k.span == 1 => return Len::Mix(*p, *x),
                    Some(Len::Px(_)) => {
                        let of = &of[..of.len().min(k.span as usize)];
                        let sum = of.iter().map(|one| one.fixed()).sum::<Option<f32>>();
                        return sum.map_or(Len::Auto, Len::Px);
                    }
                    _ => return Len::Auto,
                }
            }
            // A sum of points and parts says nothing here.
            Len::Mix(_, px) if px != 0.0 => return Len::Auto,
            own => own,
        };
        let f = self.frame(k.node, 0.0);
        own.fixed().map_or(own, |px| Len::Px(if px > 0.0 { self.outer(px, s, f[1] + f[3]) } else { LEAST }))
    }
    /// How narrow and how wide each column can be, as WebKit works it out.
    fn columns(&mut self, g: &Grid, gap: f32) -> (Vec<Col>, f32) {
        let mut c = vec![Col { empty: true, ..Col::default() }; g.cols];
        // Which cell gave each column its width in points, and which one the most.
        let mut from = vec![(NONE, NONE); g.cols];
        let mut wide: Vec<(Cell, f32, f32, Len)> = vec![];
        for (x, of) in c.iter_mut().zip(&g.of) {
            match g.wide.get(*of as usize) {
                Some(Len::Mix(p, _)) => x.pct = p.max(0.0),
                Some(Len::Px(px)) => (x.px, x.max) = (*px, *px),
                _ => {}
            }
        }
        for k in &g.cells {
            let (mut a, mut b) = self.intrinsic(k.node);
            let says = self.says(k, g);
            if let Some(px) = says.fixed().filter(|px| *px > LEAST) {
                if self.d.quirks && self.d.attr(k.node, "nowrap").is_some() {
                    a = a.max(px);
                }
                b = a.max(px);
            }
            let s = self.st(k.node);
            let holds = self.d.nodes[k.node as usize].first != NONE || s.bg[3] > 0 || s.ground > 0 || self.frame(k.node, 0.0).iter().any(|side| *side > 0.0);
            let (x, from) = (&mut c[k.x as usize], &mut from[k.x as usize]);
            x.empty &= !holds;
            x.min = x.min.max((holds || k.cs > 1 && says.fixed().is_some_and(|px| px > 0.0)) as u8 as f32);
            x.max = x.max.max(x.min);
            if k.cs > 1 || k.span > 1 {
                wide.push((*k, a, b, says));
                continue;
            }
            x.min = x.min.max(a);
            if b > x.max {
                x.max = b;
                from.1 = k.node;
            }
            match says {
                Len::Mix(p, _) if p > x.pct => (x.pct, x.px) = (p, 0.0),
                Len::Px(px) if px > 0.0 && x.pct == 0.0 && (px > x.px || px == x.px && from.1 == k.node) => {
                    x.px = px;
                    from.0 = k.node;
                }
                _ => {}
            }
        }
        for (x, from) in c.iter_mut().zip(&from) {
            // Pages of old count on it that a width does not hold when another cell of the column needs more.
            if self.d.quirks && x.px > 0.0 && x.max > x.px && from.0 != from.1 {
                x.px = 0.0;
            }
            x.max = x.max.max(x.min);
            x.own = (x.px, x.pct);
        }
        // Those over fewer columns come first, and of the same kind the last one.
        wide.reverse();
        wide.sort_by_key(|(k, ..)| (k.span, std::cmp::Reverse(k.x)));
        let mut whole = 0.0f32;
        for (k, a, b, says) in wide {
            // The space between the columns is a part of the cell.
            let between = gap * (k.cs - 1) as f32;
            whole = whole.max(Self::span(&mut c[k.x as usize..(k.x + k.cs) as usize], a - between, b - between, says));
        }
        (c, whole)
    }
    /// How wide the columns are when each has the part of the table that it wants, and its content on one line.
    fn whole(c: &[Col], spans: f32) -> f32 {
        const LEAST: f32 = 1.0 / 12800.0;
        let (mut most, mut other, mut rest) = (spans, 0.0, 1.0f32);
        for x in c {
            if x.pct > 0.0 {
                let part = x.pct.min(rest);
                most = most.max(x.max / part.max(LEAST));
                rest -= part;
            } else {
                other += x.max;
            }
        }
        most.max(other / rest.max(LEAST)).min(FAR)
    }
    /// Whether the parts of the table that its columns want count for how wide it would like to be. They do not in a cell of another table.
    fn scales(&self, n: u32) -> bool {
        std::iter::successors(Some(n), |n| Some(self.d.nodes[*n as usize].parent).filter(|up| *up != NONE)).skip(1).all(|up| self.st(up).display != Display::Cell)
    }
    /// What a cell over some columns asks of them.
    fn span(c: &mut [Col], mut a: f32, mut b: f32, says: Len) -> f32 {
        let (mut pct, mut fixed) = (0.0, 0.0);
        let (mut parts, mut points, mut auto) = (true, true, false);
        for x in c.iter_mut() {
            if x.own.1 > 0.0 {
                pct += x.own.1;
                points = false;
            } else if x.own.0 > 0.0 {
                fixed += x.own.0;
                parts = false;
            } else {
                auto = true;
                points = false;
                if x.pct > 0.0 {
                    pct += x.pct;
                } else {
                    x.px = 0.0;
                    parts = false;
                }
            }
        }
        let (least, mut most): (f32, f32) = (c.iter().map(|x| x.min).sum(), c.iter().map(|x| x.max).sum());
        let want = if let Len::Mix(p, _) = says { p } else { 0.0 };
        let part = want > 0.0 && pct <= want && !parts;
        // Whether a part of the table comes from another cell over some columns, and not from the column itself.
        let lent = !part && auto && c.iter().any(|x| x.own.1 == 0.0 && x.pct > 0.0);
        // How wide the table is when this cell has the part of it that it wants.
        let table = if part { most.max(b) / want } else { 0.0 };
        if part {
            // The columns without a part of their own share what is missing.
            let mut missing = want - pct;
            let mut sum: f32 = c.iter().filter(|x| x.pct == 0.0).map(|x| x.max.max(1.0)).sum();
            for x in c.iter_mut().filter(|x| x.pct == 0.0) {
                if sum <= 0.0 {
                    break;
                }
                let own = missing * x.max / sum;
                sum -= x.max.max(1.0);
                missing -= own;
                (x.px, x.pct) = (0.0, own.max(0.0));
            }
        }
        if a > least {
            if points {
                for x in c.iter_mut() {
                    let own = x.min.max(a * x.own.0 / fixed);
                    fixed -= x.own.0;
                    a -= own;
                    x.min = own;
                }
            } else if parts {
                for x in c.iter_mut() {
                    let own = if x.own.1 > 0.0 { x.own.1 } else { x.pct };
                    x.min = x.min.max(own * a / pct);
                    x.max = own * b / pct;
                }
                b = 0.0;
            } else if lent && fixed == 0.0 {
                c.iter_mut().filter(|x| x.pct > 0.0).for_each(|x| x.min = x.min.max(x.pct * a / pct));
            } else if !auto || pct == 0.0 || fixed > 0.0 {
                // Beside a part of the table, a column without a width of its own keeps what it holds.
                let (mut high, mut low) = (most, least);
                // First those with points, and then the others by what they hold.
                let mut done = [false; 200];
                for (x, done) in c.iter_mut().zip(&mut done) {
                    if high >= 0.0 && x.own.0 > 0.0 && x.own.1 == 0.0 && auto && fixed <= a {
                        let own = x.min.max(x.own.0);
                        fixed -= x.own.0;
                        low -= x.min;
                        high -= x.max;
                        a -= own;
                        x.min = own;
                        *done = true;
                    }
                }
                if lent && c.iter().any(|x| x.own.0 == 0.0 && x.pct == 0.0) {
                    for (x, done) in c.iter().zip(&mut done).filter(|(x, _)| x.own.1 == 0.0 && x.pct > 0.0) {
                        a -= x.min;
                        low -= x.min;
                        high -= x.max;
                        *done = true;
                    }
                }
                for (x, _) in c.iter_mut().zip(&done).filter(|(_, done)| !**done) {
                    if high < 0.0 || low >= a {
                        break;
                    }
                    let own = x.min.max(if high > 0.0 { a * x.max / high } else { a }).min(x.min + (a - low));
                    high -= x.max;
                    low -= x.min;
                    a -= own;
                    x.min = own;
                }
            }
        }
        if !part {
            if b > most {
                for x in c.iter_mut() {
                    if most < 0.0 {
                        break;
                    }
                    let own = x.max.max(if most > 0.0 { b * x.max / most } else { b });
                    most -= x.max;
                    b -= own;
                    x.max = own;
                }
            }
        } else {
            c.iter_mut().for_each(|x| x.max = x.max.max(x.min));
        }
        // Where all of them are empty, they count as if they held something.
        if c.iter().all(|x| x.empty) {
            c.iter_mut().for_each(|x| x.empty = false);
        }
        table
    }
    /// The columns of a table with `table-layout: fixed`, which only looks at `<col>` and the first row.
    fn fixed(&self, g: &Grid, w: f32) -> Vec<Col> {
        let mut c = vec![Col::default(); g.cols];
        for k in g.cells.iter().filter(|k| k.y == 0) {
            let cs = *self.st(k.node);
            let f = self.frame(k.node, w);
            let more = if cs.border_box { 0.0 } else { f[1] + f[3] };
            let wide = match cs.w {
                Len::Px(px) => self.outer(px, &cs, f[1] + f[3]),
                Len::Mix(p, x) => p * w + x + more,
                Len::Auto => continue,
            };
            for x in &mut c[k.x as usize..(k.x + k.cs) as usize] {
                x.px = wide / k.cs as f32;
            }
        }
        for (x, wide) in c.iter_mut().zip(&g.wide) {
            if let Some(px) = wide.px(w).filter(|px| *px > 0.0) {
                x.px = px;
            }
        }
        c
    }
    fn table(&mut self, n: u32, (avail, of): (f32, f32), force: Option<f32>) -> f32 {
        let s = *self.st(n);
        let f = self.frame(n, of);
        let fx = if s.collapse { s.b(1) + s.b(3) } else { f[1] + f[3] };
        let (g, cols, spans) = self.ready.remove(&n).unwrap_or_else(|| (self.grid(n), vec![], f32::NAN));
        let (gx, gy) = self.gaps(n);
        self.head[n as usize] = (NONE, NONE);
        self.tail[n as usize] = 0.0;
        let (mut cols, spans) = if s.fixed && s.w != Len::Auto {
            (self.fixed(&g, s.w.px(of).unwrap_or(0.0)), 0.0)
        } else if spans.is_nan() {
            self.columns(&g, gx)
        } else {
            (cols, spans)
        };
        let around = fx + gx * (g.cols + 1) as f32 * (g.cols > 0) as u8 as f32;
        let least: f32 = (cols.iter().map(|c| c.min).sum::<f32>() + around).max(self.titled(&g));
        let most = cols.iter().map(|c| c.max).sum::<f32>().max(if s.w == Len::Auto { Self::whole(&cols, spans) } else { 0.0 }) + around;
        let mut w = force.or(s.w.px(of)).unwrap_or_else(|| most.min(avail));
        if let Some(m) = s.max_w.px(of) {
            w = w.min(m);
        }
        if let Some(m) = s.min_w.px(of) {
            w = w.max(m);
        }
        let w = w.max(if s.fixed { 0.0 } else { least });
        if !(s.fixed && s.w != Len::Auto) {
            share(&mut cols, (w - around).max(0.0));
        } else {
            settle(&mut cols, (w - around).max(0.0));
        }
        let mut xs = Vec::with_capacity(g.cols + 1);
        let left = if s.collapse { s.b(3) } else { f[3] };
        let mut x = left + gx;
        for c in &cols {
            xs.push(x);
            x += c.w + gx;
        }
        xs.push(x);
        let top = self.captions(&g, w, false, 0.0);
        let mut hs: Vec<f32> = g.rows.iter().map(|r| self.st(*r).h.fixed().unwrap_or(0.0)).collect();
        // How high each cell is by what it holds, and by what it asks for as well.
        let mut need = Vec::with_capacity(g.cells.len());
        let mut bases = vec![0.0f32; g.rows.len()];
        let want = s.h.fixed().unwrap_or(0.0).max(s.min_h.fixed().unwrap_or(0.0));
        // The height that each row asks for, if the table asks for one to share. A part of the table counts more than points.
        let mut says: Vec<Len> = if want > 0.0 { g.rows.iter().map(|r| self.st(*r).h).collect() } else { vec![] };
        // What a cell counts in parts is counted from the inside of the table.
        let room = (w - fx).max(0.0);
        for k in &g.cells {
            let cw = xs[(k.x + k.cs) as usize] - gx - xs[k.x as usize];
            self.base[k.node as usize] = f32::NAN;
            let h = self.any(k.node, (room, room), &mut Floats::default(), 0.0, 0.0, Some(cw));
            let cs = self.st(k.node);
            let tall = cs.h.fixed().map_or(h, |x| {
                let f = self.frame(k.node, room);
                h.max(outer(x, cs, if self.d.quirks { 0.0 } else { f[0] + f[2] }))
            });
            need.push((h, tall));
            let h = tall;
            if let Some(row) = says.get_mut(k.y as usize) {
                match (cs.h, *row) {
                    _ if k.rs > 1 => {}
                    (Len::Mix(p, _), Len::Mix(q, _)) if p > q => *row = cs.h,
                    (Len::Mix(p, _), Len::Px(_) | Len::Auto) if p > 0.0 => *row = cs.h,
                    (Len::Px(px), Len::Auto) if px > 0.0 => *row = cs.h,
                    _ => {}
                }
            }
            if k.rs == 1 {
                hs[k.y as usize] = hs[k.y as usize].max(h);
                if self.st(k.node).valign == VAlign::Baseline && !self.base[k.node as usize].is_nan() {
                    bases[k.y as usize] = bases[k.y as usize].max(self.base[k.node as usize]);
                }
            }
        }
        for (k, (h, tall)) in g.cells.iter().zip(&need) {
            if k.rs == 1 && self.st(k.node).valign == VAlign::Baseline && !self.base[k.node as usize].is_nan() {
                let y = k.y as usize;
                hs[y] = hs[y].max(h + bases[y] - self.base[k.node as usize]);
            }
            if k.rs > 1 {
                let r = k.y as usize..(k.y + k.rs) as usize;
                let have: f32 = hs[r.clone()].iter().sum::<f32>() + gy * (k.rs - 1) as f32;
                if *tall > have {
                    hs[r.end - 1] += tall - have;
                }
            }
        }
        let fy = if s.collapse { s.b(0) + s.b(2) } else { f[0] + f[2] };
        let total: f32 = hs.iter().sum::<f32>() + gy * (hs.len() + 1) as f32 * (!hs.is_empty()) as u8 as f32 + fy;
        if want > total && !hs.is_empty() {
            // First those that ask for a part of the table, then those that ask for nothing, and else all of them.
            let mut more = want - total;
            for (h, says) in hs.iter_mut().zip(&says) {
                if let Len::Mix(p, _) = says {
                    let own = (want * p - *h).clamp(0.0, more);
                    (*h, more) = (*h + own, more - own);
                }
            }
            let free = says.iter().filter(|says| matches!(says, Len::Auto)).count();
            let (sum, k) = (hs.iter().sum::<f32>(), hs.len() as f32);
            for (h, says) in hs.iter_mut().zip(&says) {
                *h += match says {
                    Len::Auto => more / free as f32,
                    _ if free > 0 => 0.0,
                    _ if sum > 0.0 => more * *h / sum,
                    _ => more / k,
                };
            }
        }
        let mut ys = Vec::with_capacity(hs.len() + 1);
        let mut y = top + if s.collapse { s.b(0) } else { f[0] } + gy;
        let across = (w - around + gx * (g.cols as f32 - 1.0)).max(0.0);
        for (r, h) in g.rows.iter().zip(&hs) {
            ys.push(y);
            self.r[*r as usize] = Rect { x: left + gx, y, w: across, h: *h };
            y += h + gy;
        }
        ys.push(y);
        for c in self.kids(n) {
            if self.st(c).display == Display::Group {
                let mut b: Option<Rect> = None;
                for r in self.kids(c) {
                    if self.st(r).display == Display::Row {
                        let q = self.r[r as usize];
                        b = Some(b.map_or(q, |b| Rect { h: q.y + q.h - b.y, ..b }));
                    }
                }
                self.r[c as usize] = b.unwrap_or_default();
            }
        }
        for (k, (h, _)) in g.cells.iter().zip(&need) {
            let full = ys[(k.y + k.rs) as usize] - gy - ys[k.y as usize];
            let room = full - h;
            let dy = match self.st(k.node).valign {
                VAlign::Middle => (room / 2.0).max(0.0),
                VAlign::Bottom => room.max(0.0),
                VAlign::Baseline if k.rs == 1 && !self.base[k.node as usize].is_nan() => bases[k.y as usize] - self.base[k.node as usize],
                _ => 0.0,
            };
            let q = &mut self.r[k.node as usize];
            q.x = if s.rtl { 2.0 * (left + gx) + across - xs[k.x as usize] - q.w } else { xs[k.x as usize] };
            q.y = ys[k.y as usize];
            q.h = full;
            self.tail[k.node as usize] = dy;
        }
        if let Some(seams) = self.seams.get_mut(&n) {
            seams.xs = xs.iter().map(|x| if s.rtl { 2.0 * left + across - x } else { *x }).collect();
            seams.ys = ys.clone();
        }
        let h = if g.rows.is_empty() { top + fy + want } else { y + if s.collapse { s.b(2) } else { f[2] } };
        // Its line is that of the first row, or else where the content of that row ends.
        self.base[n as usize] = match bases.first() {
            Some(base) if *base > 0.0 => ys[0] + base,
            _ => g.cells.iter().zip(&need).filter(|(k, _)| k.y == 0).map(|(k, (need, _))| ys[0] + self.tail[k.node as usize] + need - self.frame(k.node, room)[2]).fold(f32::NAN, f32::max),
        };
        let under = self.captions(&g, w, true, h);
        if top + under > 0.0 {
            self.beside.insert(n, (top, under));
        }
        self.r[n as usize].w = w;
        self.r[n as usize].h = h + under;
        h + under
    }

    /// Places the captions over or under a table from `y` on, and tells how high they are together.
    fn captions(&mut self, g: &Grid, w: f32, under: bool, y: f32) -> f32 {
        let mut high = 0.0;
        for c in &g.captions {
            let s = *self.st(*c);
            if s.under == under {
                let edge = |side: usize| s.margin[side].or0(w);
                let h = self.any(*c, ((w - edge(1) - edge(3)).max(0.0), w), &mut Floats::default(), 0.0, 0.0, None);
                (self.r[*c as usize].x, self.r[*c as usize].y) = (edge(3), y + high + edge(0));
                high += edge(0) + h + edge(2);
            }
        }
        high
    }

    fn flex(&mut self, n: u32, w: f32, x0: f32, y0: f32, height: Option<f32>) -> f32 {
        let s = *self.st(n);
        let mut kids: Vec<u32> = self.kids(n).filter(|c| !self.gone(*c) && !self.empty_text(*c)).collect();
        kids.sort_by_key(|c| self.st(*c).order);
        if s.reverse {
            kids.reverse();
        }
        let m = |p: &Self, c: u32, i: usize| p.st(c).margin[i].or0(w);
        if s.dir_col {
            let mut y = 0.0;
            for (i, c) in kids.iter().enumerate() {
                let cs = *self.st(*c);
                let own = if cs.own == Just::Auto { s.items } else { cs.own };
                let room = w - m(self, *c, 1) - m(self, *c, 3);
                let force = if own != Just::Stretch && cs.w == Len::Auto {
                    let (a, b) = self.intrinsic(*c);
                    Some(b.min(room).max(a))
                } else {
                    None
                };
                if i > 0 {
                    y += s.gap.0;
                }
                y += m(self, *c, 0);
                let h = self.any(*c, (room, w), &mut Floats::default(), 0.0, 0.0, force);
                let free = room - self.r[*c as usize].w;
                let auto = cs.margin[1] == Len::Auto && cs.margin[3] == Len::Auto;
                let q = &mut self.r[*c as usize];
                q.x = x0
                    + cs.margin[3].or0(w)
                    + if auto || own == Just::Center {
                        free / 2.0
                    } else if own == Just::End {
                        free
                    } else {
                        0.0
                    };
                q.y = y0 + y;
                y += h + m(self, *c, 2);
            }
            return y;
        }
        let mut size: Vec<f32> = kids
            .iter()
            .map(|c| {
                let cs = *self.st(*c);
                let f = self.frame(*c, w);
                let b = if cs.basis == Len::Auto { cs.w } else { cs.basis };
                let v = match b.px(w) {
                    Some(v) => self.outer(v, &cs, f[1] + f[3]),
                    None => self.intrinsic(*c).1,
                };
                let v = cs.max_w.px(w).map_or(v, |x| v.min(self.outer(x, &cs, f[1] + f[3])));
                cs.min_w.px(w).map_or(v, |x| v.max(self.outer(x, &cs, f[1] + f[3])))
            })
            .collect();
        let mut y = 0.0;
        let mut i = 0;
        while i < kids.len() {
            let mut e = i;
            let mut sum = 0.0;
            while e < kids.len() {
                let one = size[e] + m(self, kids[e], 1) + m(self, kids[e], 3) + if e > i { s.gap.1 } else { 0.0 };
                if s.wrap && e > i && sum + one > w + 0.05 {
                    break;
                }
                sum += one;
                e += 1;
            }
            let free = w - sum;
            let grow: f32 = kids[i..e].iter().map(|c| self.st(*c).grow).sum();
            if free > 0.0 && grow > 0.0 {
                for k in i..e {
                    size[k] += free * self.st(kids[k]).grow / grow.max(1.0);
                }
            } else if free < 0.0 {
                let sum: f32 = (i..e).map(|k| self.st(kids[k]).shrink * size[k]).sum();
                if sum > 0.0 {
                    for k in i..e {
                        let least = if self.st(kids[k]).clip { 0.0 } else { self.intrinsic(kids[k]).0 };
                        let least = self.st(kids[k]).w.px(w).map_or(least, |x| least.min(x));
                        size[k] = (size[k] + free * self.st(kids[k]).shrink * size[k] / sum).max(least.min(size[k]));
                    }
                }
            }
            let mut tall: f32 = 0.0;
            for k in i..e {
                let c = kids[k];
                let h = self.any(c, (size[k], w), &mut Floats::default(), 0.0, 0.0, Some(size[k]));
                tall = tall.max(h + m(self, c, 0) + m(self, c, 2));
            }
            if let Some(h) = height
                && !s.wrap
            {
                tall = tall.max(h);
            }
            let free = (w - (i..e).map(|k| size[k] + m(self, kids[k], 1) + m(self, kids[k], 3)).sum::<f32>() - s.gap.1 * (e - i - 1) as f32).max(0.0);
            let autos: usize = (i..e)
                .map(|k| {
                    let g = self.st(kids[k]).margin;
                    (g[1] == Len::Auto) as usize + (g[3] == Len::Auto) as usize
                })
                .sum();
            let k = (e - i) as f32;
            let (mut x, step) = if autos > 0 {
                (0.0, 0.0)
            } else {
                match s.justify {
                    Just::Center => (free / 2.0, 0.0),
                    Just::End => (free, 0.0),
                    Just::Between if e - i > 1 => (0.0, free / (k - 1.0)),
                    Just::Around => (free / k / 2.0, free / k),
                    Just::Evenly => (free / (k + 1.0), free / (k + 1.0)),
                    _ => (0.0, 0.0),
                }
            };
            let each = if autos > 0 { free / autos as f32 } else { 0.0 };
            for k in i..e {
                let c = kids[k];
                let cs = *self.st(c);
                let own = if cs.own == Just::Auto { s.items } else { cs.own };
                let (mt, mb) = (m(self, c, 0), m(self, c, 2));
                let h = self.r[c as usize].h;
                x += if cs.margin[3] == Len::Auto { each } else { m(self, c, 3) };
                let dy = match own {
                    Just::Center => (tall - h - mt - mb) / 2.0,
                    Just::End => tall - h - mt - mb,
                    _ => 0.0,
                };
                let q = &mut self.r[c as usize];
                q.x = x0 + x;
                q.y = y0 + y + mt + dy;
                if own == Just::Stretch && cs.h == Len::Auto {
                    q.h = tall - mt - mb;
                }
                x += size[k] + if cs.margin[1] == Len::Auto { each } else { m(self, c, 1) } + step + s.gap.1;
            }
            y += tall + if e < kids.len() { s.gap.0 } else { 0.0 };
            i = e;
        }
        if let Some(first) = kids.first() {
            self.base[n as usize] = self.r[*first as usize].y + self.base[*first as usize];
        }
        y
    }
}
#[derive(Default)]
struct Grid {
    /// What `<col>` says of the width of each column.
    wide: Vec<Len>,
    /// Which of those each column is, and `NONE` where it is more than one of them.
    of: Vec<u32>,
    rows: Vec<u32>,
    cells: Vec<Cell>,
    cols: usize,
    captions: Vec<u32>,
}
#[derive(Clone, Copy)]
struct Cell {
    node: u32,
    /// Where it begins and how far it goes in the words of the mail, for `<col>`.
    first: u32,
    span: u32,
    x: u32,
    y: u32,
    cs: u32,
    rs: u32,
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Col {
    min: f32,
    max: f32,
    /// How wide it is to be, in points or as a part of the table. Without either its content says it.
    px: f32,
    pct: f32,
    /// The same, before the cells over more than one column had their say.
    own: (f32, f32),
    /// No cell in it has anything.
    empty: bool,
    w: f32,
}
/// The columns of a table with `table-layout: fixed`: those without a width share what is left, and without such a one all of them shrink or grow.
fn settle(c: &mut [Col], w: f32) {
    let sum: f32 = c.iter().map(|x| x.px).sum();
    let free = c.iter().filter(|x| x.px == 0.0).count();
    for x in c {
        x.w = if x.px == 0.0 {
            ((w - sum) / free as f32).max(0.0)
        } else if free > 0 && sum <= w {
            x.px
        } else {
            x.px * w / sum
        };
    }
}
/// Shares the width of a table among its columns as WebKit does it: percent first, then points, then the rest by content.
fn share(c: &mut [Col], w: f32) {
    // Browsers count in parts of 64.
    let cut = |x: f32| (x * 64.0).floor() / 64.0;
    let (part, point) = (|x: &Col| x.pct > 0.0, |x: &Col| x.pct == 0.0 && x.px > 0.0);
    let auto = |x: &Col| x.pct == 0.0 && x.px == 0.0;
    let mut left = w;
    for x in c.iter_mut() {
        x.w = x.min;
        left -= x.w;
    }
    let mut parts: f32 = c.iter().map(|x| x.pct).sum();
    if left > 0.0 && parts > 0.0 {
        for x in c.iter_mut().filter(|x| part(x)) {
            let own = x.min.max(cut(x.pct * w));
            left += x.w - own;
            x.w = own;
        }
        if parts > 1.0 {
            // What is too much goes from the last ones.
            let mut over = w * (parts - 1.0);
            for x in c.iter_mut().rev().filter(|x| part(x)) {
                let less = x.w.min(over);
                over -= less;
                let own = x.min.max(x.w - less);
                left += x.w - own;
                x.w = own;
            }
        }
    }
    if left > 0.0 {
        for x in c.iter_mut().filter(|x| point(x) && x.px > x.w) {
            left += x.w - x.px;
            x.w = x.px;
        }
    }
    // Empty columns get nothing, but where all of them are empty they share.
    if c.iter().all(|x| auto(x) && x.empty) {
        c.iter_mut().for_each(|x| x.empty = false);
    }
    let full = |x: &Col| auto(x) && !x.empty;
    if left > 0.0 && c.iter().any(full) {
        left += c.iter().filter(|x| full(x)).map(|x| x.w).sum::<f32>();
        let mut sum: f32 = c.iter().filter(|x| full(x)).map(|x| x.max).sum();
        // Where they hold nothing at all, each gets the same.
        let same = sum <= 0.0;
        if same {
            sum = c.iter().filter(|x| full(x)).count() as f32;
        }
        for x in c.iter_mut().filter(|x| full(x)) {
            let max = if same { 1.0 } else { x.max };
            if sum <= 0.0 {
                break;
            }
            x.w = x.w.max(cut(left * max / sum));
            left -= x.w;
            sum -= max;
        }
    }
    if left > 0.0 {
        let mut sum: f32 = c.iter().filter(|x| point(x)).map(|x| x.max).sum();
        for x in c.iter_mut().filter(|x| point(x) && x.max > 0.0) {
            let more = cut(left * x.max / sum);
            left -= more;
            sum -= x.max;
            x.w += more;
        }
    }
    // Parts that only come from a cell over some columns do not count here: then all get the same.
    if left > 0.0 && parts < 1.0 && c.iter().any(|x| x.own.1 > 0.0) {
        for x in c.iter_mut().filter(|x| part(x)) {
            let more = cut(left * x.pct / parts);
            left -= more;
            parts -= x.pct;
            x.w += more;
            if left <= 0.0 || parts <= 0.0 {
                break;
            }
        }
    }
    let mut count = c.iter().filter(|x| !auto(x) || !x.empty).count() as f32;
    if left > 0.0 {
        for x in c.iter_mut().rev().filter(|x| !auto(x) || !x.empty) {
            let more = cut(left / count);
            left -= more;
            count -= 1.0;
            x.w += more;
        }
    }
    // Too much was given: it comes back from those whose content says it, then from points, and then from percent.
    for kind in [&auto as &dyn Fn(&Col) -> bool, &point, &part] {
        let mut room: f32 = c.iter().filter(|x| kind(x)).map(|x| x.w - x.min).sum();
        for x in c.iter_mut().rev().filter(|x| kind(x)) {
            if left >= 0.0 || room <= 0.0 {
                break;
            }
            let less = left * (x.w - x.min) / room;
            room -= x.w - x.min;
            x.w += less;
            left -= less;
        }
    }
}
