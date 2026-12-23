//! Mail HTML into one flat list of nodes. Text and attributes stay slices of the source.
use memchr::{memchr, memmem};

use super::names::{ALL, OLD};

macro_rules! tags { ($($id:ident $name:literal),* $(,)?) => {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)] #[repr(u8)] #[allow(clippy::upper_case_acronyms)] pub enum Tag { Text, Other, $($id),* }
    impl Tag { pub fn of(name: &[u8]) -> Tag { let mut b = [0u8; 12]; if name.len() > 12 { return Tag::Other; } for (i, c) in name.iter().enumerate() { b[i] = c.to_ascii_lowercase(); } match &b[..name.len()] { $($name => Tag::$id,)* b"dir" | b"menu" => Tag::Ul, b"hgroup" | b"legend" | b"search" => Tag::Div, b"listing" | b"xmp" | b"plaintext" => Tag::Pre, _ => Tag::Other } } }
} }
tags! { Html b"html", Head b"head", Body b"body", Div b"div", P b"p", Span b"span", A b"a", B b"b", Strong b"strong", I b"i", Em b"em", U b"u", S b"s", Strike b"strike", Del b"del", Font b"font", Br b"br", Hr b"hr", Img b"img", Table b"table",
Tbody b"tbody", Thead b"thead", Tfoot b"tfoot", Tr b"tr", Td b"td", Th b"th", Caption b"caption", Colgroup b"colgroup", Col b"col", Center b"center", Ul b"ul", Ol b"ol", Li b"li", Dl b"dl", Dt b"dt", Dd b"dd", H1 b"h1", H2 b"h2", H3 b"h3", H4 b"h4", H5 b"h5", H6 b"h6",
Blockquote b"blockquote", Pre b"pre", Code b"code", Small b"small", Big b"big", Sub b"sub", Sup b"sup", Style b"style", Script b"script", Title b"title", Meta b"meta", Link b"link", Base b"base", Input b"input", Button b"button", Section b"section", Article b"article", Header b"header",
Footer b"footer", Main b"main", Nav b"nav", Aside b"aside", Address b"address", Figure b"figure", Figcaption b"figcaption", Tt b"tt", Kbd b"kbd", Samp b"samp", Cite b"cite", Var b"var", Dfn b"dfn", Ins b"ins", Svg b"svg", Template b"template", Noscript b"noscript", Textarea b"textarea", Wbr b"wbr", Area b"area", Source b"source", Param b"param", Embed b"embed", Track b"track", Details b"details", Summary b"summary", Form b"form", Fieldset b"fieldset", Q b"q", Iframe b"iframe", Object b"object", Video b"video", Audio b"audio",
Dialog b"dialog", Datalist b"datalist", Rp b"rp", Select b"select", Progress b"progress", Meter b"meter", Marquee b"marquee", Math b"math", Ruby b"ruby", Rt b"rt", Bdo b"bdo", Mark b"mark", Abbr b"abbr", Acronym b"acronym", Nobr b"nobr" }

pub const NONE: u32 = u32::MAX;
#[derive(Clone, Copy)]
pub struct Node<'a> {
    pub tag: Tag,
    pub parent: u32,
    pub first: u32,
    pub last: u32,
    pub next: u32,
    pub prev: u32,
    pub attrs: (u32, u32),
    pub text: &'a str,
}
pub struct Dom<'a> {
    pub nodes: Vec<Node<'a>>,
    pub attrs: Vec<(&'a str, &'a str)>,
    /// Each style sheet with the screens that it is for.
    pub css: Vec<(&'a str, &'a str)>,
    /// Whether a node stands in one that was made after it.
    mixed: bool,
    pub quirks: bool,
    pub almost: bool,
}

impl<'a> Dom<'a> {
    pub fn attr(&self, n: u32, name: &str) -> Option<&'a str> {
        let (a, b) = self.nodes[n as usize].attrs;
        self.attrs[a as usize..b as usize].iter().find(|x| x.0.eq_ignore_ascii_case(name)).map(|x| x.1)
    }
    fn list(&self, n: u32) -> &[(&'a str, &'a str)] {
        let (a, b) = self.nodes[n as usize].attrs;
        &self.attrs[a as usize..b as usize]
    }
    #[inline(always)]
    fn add(&mut self, parent: u32, tag: Tag, attrs: (u32, u32), text: &'a str) -> u32 {
        let id = self.nodes.len() as u32;
        let prev = if parent == NONE { NONE } else { self.nodes[parent as usize].last };
        self.nodes.push(Node { tag, parent, first: NONE, last: NONE, next: NONE, prev, attrs, text });
        if parent != NONE {
            if prev == NONE {
                self.nodes[parent as usize].first = id
            } else {
                self.nodes[prev as usize].next = id
            }
            self.nodes[parent as usize].last = id;
        }
        id
    }
    /// Moves a node with all that is in it to the end of another one.
    #[inline(never)]
    fn hang(&mut self, n: u32, parent: u32) {
        let Node { parent: old, prev, next, .. } = self.nodes[n as usize];
        if prev == NONE { self.nodes[old as usize].first = next } else { self.nodes[prev as usize].next = next }
        if next == NONE { self.nodes[old as usize].last = prev } else { self.nodes[next as usize].prev = prev }
        let last = std::mem::replace(&mut self.nodes[parent as usize].last, n);
        if last == NONE { self.nodes[parent as usize].first = n } else { self.nodes[last as usize].next = n }
        (self.nodes[n as usize].parent, self.nodes[n as usize].prev, self.nodes[n as usize].next) = (parent, last, NONE);
    }
    /// Numbers the nodes in the order of the mail, so that each one comes after the one around it.
    #[inline(never)]
    fn sort(&mut self) {
        let mut to = vec![NONE; self.nodes.len()];
        let (mut order, mut n) = (Vec::with_capacity(to.len()), 0);
        loop {
            to[n as usize] = order.len() as u32;
            order.push(n);
            let node = &self.nodes[n as usize];
            let (mut next, mut up) = (if node.first == NONE { node.next } else { node.first }, node.parent);
            while next == NONE && up != NONE {
                (next, up) = (self.nodes[up as usize].next, self.nodes[up as usize].parent);
            }
            if next == NONE {
                break;
            }
            n = next;
        }
        let new = |n: u32| if n == NONE { NONE } else { to[n as usize] };
        self.nodes = order
            .iter()
            .map(|n| {
                let node = self.nodes[*n as usize];
                Node { parent: new(node.parent), first: new(node.first), last: new(node.last), next: new(node.next), prev: new(node.prev), ..node }
            })
            .collect();
    }
    /// Adds a node in front of another one.
    #[inline(never)]
    fn before(&mut self, next: u32, tag: Tag, attrs: (u32, u32), text: &'a str) -> u32 {
        let id = self.nodes.len() as u32;
        let Node { parent, prev, .. } = self.nodes[next as usize];
        self.nodes.push(Node { tag, parent, first: NONE, last: NONE, next, prev, attrs, text });
        self.nodes[next as usize].prev = id;
        if prev == NONE {
            self.nodes[parent as usize].first = id
        } else {
            self.nodes[prev as usize].next = id
        }
        id
    }
}
fn is_void(t: Tag) -> bool {
    use Tag::*;
    matches!(t, Br | Hr | Img | Meta | Link | Base | Input | Col | Wbr | Area | Source | Param | Embed | Track)
}
fn closes_p(t: Tag) -> bool {
    use Tag::*;
    matches!(
        t,
        Div | P
            | Table
            | Center
            | Ul
            | Ol
            | Dl
            | H1
            | H2
            | H3
            | H4
            | H5
            | H6
            | Blockquote
            | Pre
            | Hr
            | Section
            | Article
            | Header
            | Footer
            | Main
            | Nav
            | Aside
            | Address
            | Figure
            | Figcaption
            | Form
            | Fieldset
            | Details
            | Li
            | Dt
            | Dd
    )
}
/// The formats that nobody has ended yet, each cell with its own.
#[derive(Default)]
struct Active {
    all: Vec<u32>,
    /// Each open cell: its place among the open elements, its node, and how many formats were there before it.
    cells: Vec<(usize, u32, usize)>,
}
impl Active {
    /// The place of the first format of the innermost cell.
    fn from(&self) -> usize {
        self.cells.last().map_or(0, |cell| cell.2)
    }
    /// Whether a format was closed only because the block around it ended.
    fn waits(&self, stack: &[u32]) -> bool {
        self.all[self.from()..].last().is_some_and(|n| !stack.contains(n))
    }
    /// Leaves out the formats of cells that have ended.
    fn forget(&mut self, stack: &[u32]) {
        while let Some((_, _, from)) = self.cells.pop_if(|(at, cell, _)| stack.get(*at) != Some(cell)) {
            self.all.truncate(from);
        }
    }
}
/// Opens again what was closed only because the block around it ended, as in `<p><b>one<p>two`.
#[inline(never)]
fn reopen(d: &mut Dom, stack: &mut Vec<u32>, active: &mut Active) {
    let from = active.from();
    let formats = &mut active.all[from..];
    let from = formats.iter().rposition(|n| stack.contains(n)).map_or(0, |at| at + 1);
    for one in &mut formats[from..] {
        if stack.len() >= 400 {
            return;
        }
        let Node { tag, attrs, text, .. } = d.nodes[*one as usize];
        *one = d.add(*stack.last().unwrap(), tag, attrs, text);
        stack.push(*one);
    }
}
/// Ends a format such as `<b>`. A block that began in it stays open and goes on without it, as browsers do it.
fn end_format(d: &mut Dom, stack: &mut Vec<u32>, active: &mut Active, tag: Tag) {
    let from = active.from();
    let active = &mut active.all;
    if let Some(at) = active[from..].iter().rposition(|n| d.nodes[*n as usize].tag == tag) {
        active.remove(from + at);
    }
    let wall = stack.iter().rposition(|n| matches!(d.nodes[*n as usize].tag, Tag::Td | Tag::Th | Tag::Table | Tag::Caption)).map_or(0, |at| at + 1).max(1);
    let Some(mut at) = stack.iter().rposition(|n| d.nodes[*n as usize].tag == tag).filter(|at| *at >= wall) else { return };
    for _ in 0..8 {
        let Some(block) = (at + 1..stack.len()).find(|i| closes_p(d.nodes[stack[*i] as usize].tag) || matches!(d.nodes[stack[*i] as usize].tag, Tag::Li | Tag::Dt | Tag::Dd)) else { break };
        d.mixed = true;
        // The formats between them begin again around the block.
        let mut up = stack[at - 1];
        for i in at + 1..block {
            let Node { tag, attrs, text, .. } = d.nodes[stack[i] as usize];
            let again = d.add(up, tag, attrs, text);
            active.iter_mut().filter(|n| **n == stack[i]).for_each(|n| *n = again);
            stack[i] = again;
            up = again;
        }
        d.hang(stack[block], up);
        let Node { tag, attrs, text, .. } = d.nodes[stack[at] as usize];
        let inside = d.nodes[stack[block] as usize].first;
        stack.remove(at);
        let block = block - 1;
        if inside == NONE {
            return;
        }
        // What stands in the block already keeps the format.
        let again = d.add(stack[block], tag, attrs, text);
        let mut kid = inside;
        while kid != again {
            let next = d.nodes[kid as usize].next;
            d.hang(kid, again);
            kid = next;
        }
        if block + 1 == stack.len() {
            return;
        }
        stack.insert(block + 1, again);
        at = block + 1;
    }
    stack.truncate(at);
}
/// Whether an element holds only parts of a table.
fn is_table(t: Tag) -> bool {
    use Tag::*;
    matches!(t, Table | Tbody | Thead | Tfoot | Tr)
}
fn is_format(t: Tag) -> bool {
    use Tag::*;
    matches!(t, A | B | Strong | I | Em | U | S | Strike | Font | Small | Big | Code | Tt | Nobr)
}

pub fn parse(src: &str) -> Dom<'_> {
    use Tag::*;
    let b = src.as_bytes();
    let mut d = Dom { nodes: Vec::with_capacity(src.len() / 24), attrs: Vec::with_capacity(src.len() / 30), css: vec![], mixed: false, quirks: true, almost: true };
    let html = d.add(NONE, Html, (0, 0), "");
    let body = d.add(html, Body, (0, 0), "");
    let mut stack = vec![body];
    let mut active = Active::default();
    let (mut p, mut told) = (0, false);
    while p < b.len() {
        let lt = memchr(b'<', &b[p..]).map_or(b.len(), |i| p + i);
        if lt > p {
            let t = &src[p..lt];
            let top = *stack.last().unwrap();
            let in_table = is_table(d.nodes[top as usize].tag);
            let blank = || t.bytes().all(|c| c.is_ascii_whitespace());
            if !in_table && active.waits(&stack) && !blank() {
                reopen(&mut d, &mut stack, &mut active);
            }
            let top = *stack.last().unwrap();
            if !in_table {
                // The end of the line that a `<pre>` begins on is not part of it.
                let first = d.nodes[top as usize].tag == Pre && d.nodes[top as usize].last == NONE;
                d.add(top, Text, (0, 0), if first { t.strip_prefix("\r\n").or_else(|| t.strip_prefix('\n')).unwrap_or(t) } else { t });
            } else if !blank() {
                // Text between cells belongs in front of the table.
                let table = stack.iter().rposition(|n| d.nodes[*n as usize].tag == Table).unwrap();
                d.before(stack[table], Text, (0, 0), t);
            }
            p = lt;
            if p >= b.len() {
                break;
            }
        }
        let c = *b.get(p + 1).unwrap_or(&b' ');
        if c == b'!' || c == b'?' {
            if b[p..].starts_with(b"<!--") {
                p = memmem::find(&b[p + 4..], b"-->").map_or(b.len(), |i| p + 4 + i + 3);
                continue;
            }
            let end = memchr(b'>', &b[p..]).map_or(b.len(), |i| p + i + 1);
            let t = src[p..end].to_ascii_lowercase();
            // Only the first one counts. The pane writes its own, as Edison does, and the one of the mail comes too late.
            if t.starts_with("<!doctype html") && !std::mem::replace(&mut told, true) {
                let old = t.contains("transitional") || t.contains("frameset");
                d.quirks = old && (t.contains("html 3") || t.contains("html 4") && !t.contains("http:"));
                d.almost = old;
            }
            p = end;
            continue;
        }
        let close = c == b'/';
        let mut q = p + 1 + close as usize;
        if !b.get(q).is_some_and(|c| c.is_ascii_alphabetic()) {
            if close {
                p = memchr(b'>', &b[p..]).map_or(b.len(), |i| p + i + 1);
            } else {
                let top = *stack.last().unwrap();
                d.add(top, Text, (0, 0), &src[p..p + 1]);
                p += 1;
            }
            continue;
        }
        let s = q;
        while q < b.len() && !matches!(b[q], b' ' | b'>' | b'/' | b'\n' | b'\t' | b'\r') {
            q += 1;
        }
        let tag = Tag::of(&b[s..q]);
        let from = d.attrs.len() as u32;
        loop {
            while q < b.len() && matches!(b[q], b' ' | b'\n' | b'\t' | b'\r' | b'/') {
                q += 1;
            }
            if q >= b.len() || b[q] == b'>' {
                q += 1;
                break;
            }
            let s = q;
            while q < b.len() && !matches!(b[q], b' ' | b'>' | b'=' | b'\n' | b'\t' | b'\r' | b'/') {
                q += 1;
            }
            if q == s {
                q += 1;
            }
            let name = src.get(s..q).unwrap_or("");
            let mut e = q;
            while e < b.len() && b[e].is_ascii_whitespace() {
                e += 1;
            }
            let mut value = "";
            if e < b.len() && b[e] == b'=' {
                e += 1;
                while e < b.len() && b[e].is_ascii_whitespace() {
                    e += 1;
                }
                if e < b.len() && (b[e] == b'"' || b[e] == b'\'') {
                    let end = memchr(b[e], &b[e + 1..]).map_or(b.len(), |i| e + 1 + i);
                    value = &src[e + 1..end];
                    q = end + 1;
                } else {
                    let s = e;
                    while e < b.len() && !b[e].is_ascii_whitespace() && b[e] != b'>' {
                        e += 1;
                    }
                    value = &src[s..e];
                    q = e;
                }
            }
            if !close {
                d.attrs.push((name, value));
            }
        }
        p = q.min(b.len());
        while !src.is_char_boundary(p) {
            p += 1;
        }
        let attrs = (from, d.attrs.len() as u32);
        let tag_at = |d: &Dom, n: u32| d.nodes[n as usize].tag;
        if close {
            if matches!(tag, Html | Body | Head) {
                continue;
            }
            if tag == P && !stack.iter().any(|n| tag_at(&d, *n) == P) {
                let top = *stack.last().unwrap();
                d.add(top, P, (0, 0), "");
                continue;
            }
            if tag == Br {
                let top = *stack.last().unwrap();
                d.add(top, Br, (0, 0), "");
                continue;
            }
            if is_format(tag) {
                end_format(&mut d, &mut stack, &mut active, tag);
                continue;
            }
            let wall = if matches!(tag, Table | Tbody | Thead | Tfoot | Tr | Td | Th) {
                0
            } else {
                stack.iter().rposition(|n| matches!(tag_at(&d, *n), Td | Th | Table)).map_or(0, |i| i + 1)
            };
            let Some(at) = stack.iter().rposition(|n| tag_at(&d, *n) == tag).filter(|i| *i >= wall.max(1)) else { continue };
            stack.truncate(at);
            if matches!(tag, Table | Tbody | Thead | Tfoot | Tr | Td | Th | Caption) {
                active.forget(&stack);
            }
            continue;
        }
        match tag {
            Style => {
                let end = memmem::find(&b[p..], b"</style").or_else(|| memmem::find(&b[p..], b"</STYLE")).map_or(b.len(), |i| p + i);
                let screens = d.attrs[from as usize..].iter().find(|(name, _)| name.eq_ignore_ascii_case("media")).map_or("", |(_, screens)| screens);
                d.css.push((screens, &src[p..end]));
                p = memchr(b'>', &b[end..]).map_or(b.len(), |i| end + i + 1);
                continue;
            }
            // A browser that gets this mail does not know them either, and shows what the sender put in them for that case.
            Noscript | Object | Video | Audio => continue,
            Script | Title | Textarea | Template | Svg | Iframe => {
                if matches!(tag, Textarea | Svg) {
                    let top = *stack.last().unwrap();
                    d.add(top, tag, (from, d.attrs.len() as u32), "");
                }
                let name = &src[s..s + b[s..].iter().take_while(|c| c.is_ascii_alphanumeric()).count()];
                let lower =
                    b[p..].windows(name.len() + 2).position(|w| w[0] == b'<' && w[1] == b'/' && w[2..].eq_ignore_ascii_case(name.as_bytes())).map_or(b.len(), |i| p + i);
                p = memchr(b'>', &b[lower..]).map_or(b.len(), |i| lower + i + 1);
                continue;
            }
            Html | Body => {
                let n = if tag == Html { html } else { body };
                if d.nodes[n as usize].attrs == (0, 0) {
                    d.nodes[n as usize].attrs = attrs;
                }
                continue;
            }
            Head | Meta | Link | Base => continue,
            _ => {}
        }
        // A part of a table ends what stands between the parts, and a table there ends the table around it.
        let part = matches!(tag, Tbody | Thead | Tfoot | Tr | Td | Th | Caption | Colgroup | Col);
        let mut table = None;
        if part || is_table(tag_at(&d, *stack.last().unwrap())) {
            let at = stack.iter().rposition(|n| matches!(tag_at(&d, *n), Table | Tbody | Thead | Tfoot | Tr | Td | Th) || tag == Col && tag_at(&d, *n) == Colgroup);
            if let Some(at) = at.filter(|at| part && !matches!(tag_at(&d, stack[*at]), Td | Th)) {
                stack.truncate(at + 1);
            }
            if !part {
                table = stack.iter().rposition(|n| tag_at(&d, *n) == Table);
            }
            match tag {
                // A form there holds nothing, and its fields are in the cells.
                Form => continue,
                Table => stack.truncate(table.take().unwrap_or(1).max(1)),
                _ => {}
            }
            active.forget(&stack);
        }
        // What a new element ends.
        let pop_to = |d: &Dom, stack: &mut Vec<u32>, want: &[Tag], wall: &[Tag]| {
            if let Some(i) = stack.iter().rposition(|n| want.contains(&tag_at(d, *n)) || wall.contains(&tag_at(d, *n)))
                && want.contains(&tag_at(d, stack[i]))
            {
                stack.truncate(i);
            }
        };
        if closes_p(tag) && !(tag == Table && d.quirks) {
            pop_to(&d, &mut stack, &[P], &[Td, Th, Table, Div, Li, Center]);
        }
        match tag {
            H1 | H2 | H3 | H4 | H5 | H6 => {
                if matches!(tag_at(&d, *stack.last().unwrap()), H1 | H2 | H3 | H4 | H5 | H6) {
                    stack.pop();
                }
            }
            Li => pop_to(&d, &mut stack, &[Li], &[Ul, Ol, Td, Th, Table]),
            Dt | Dd => pop_to(&d, &mut stack, &[Dt, Dd], &[Dl, Td, Th, Table]),
            A | Nobr => end_format(&mut d, &mut stack, &mut active, tag),
            Td | Th => pop_to(&d, &mut stack, &[Td, Th], &[Tr, Table]),
            Tr => pop_to(&d, &mut stack, &[Tr], &[Table]),
            Tbody | Thead | Tfoot | Caption | Colgroup => pop_to(&d, &mut stack, &[Tbody, Thead, Tfoot, Caption, Colgroup], &[Table]),
            _ => {}
        }
        if matches!(tag, Td | Th | Tr) && tag_at(&d, *stack.last().unwrap()) == Table {
            let n = d.add(*stack.last().unwrap(), Tbody, (0, 0), "");
            stack.push(n);
        }
        if matches!(tag, Td | Th) && !matches!(tag_at(&d, *stack.last().unwrap()), Tr) {
            match tag_at(&d, *stack.last().unwrap()) {
                Tbody | Thead | Tfoot => {
                    let top = *stack.last().unwrap();
                    let n = d.add(top, Tr, (0, 0), "");
                    stack.push(n);
                }
                _ => continue,
            }
        }
        if matches!(tag, Tr | Tbody | Thead | Tfoot) && !matches!(tag_at(&d, *stack.last().unwrap()), Table | Tbody | Thead | Tfoot) {
            continue;
        }
        if table.is_none() && !part && !closes_p(tag) && !matches!(tag, Li | Dt | Dd) && active.waits(&stack) {
            reopen(&mut d, &mut stack, &mut active);
        }
        let top = *stack.last().unwrap();
        let name = if tag == Other { &src[s..s + b[s..].iter().take_while(|c| !c.is_ascii_whitespace() && **c != b'>' && **c != b'/').count()] } else { "" };
        // What stands between the cells belongs in front of the table.
        let n = match table {
            Some(table) => d.before(stack[table], tag, attrs, name),
            None => d.add(top, tag, attrs, name),
        };
        // Nobody nests this deep but somebody who wants to break the program: further ones stand beside each other.
        if !is_void(tag) && stack.len() < 400 {
            stack.push(n);
            if matches!(tag, Td | Th | Caption) {
                let at = stack.len() - 1;
                active.forget(&stack[..at]);
                active.cells.push((at, n, active.all.len()));
            } else if is_format(tag) {
                // Of the same kind browsers remember three.
                let from = active.from();
                let active = &mut active.all;
                let same = |one: &u32| d.nodes[*one as usize].tag == tag && d.list(*one) == d.list(n);
                if active[from..].iter().filter(|one| same(one)).count() >= 3
                    && let Some(at) = active[from..].iter().position(same)
                {
                    active.remove(from + at);
                }
                active.push(n);
            }
        }
    }
    if d.mixed {
        d.sort();
    }
    d
}

/// What `&#128;` and the next ones stand for, as Windows counted them. Nothing is the sign with that number.
const WINDOWS: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// The sign with a name that ends in a semicolon.
fn named(name: &str) -> Option<&'static str> {
    // These are nearly all that mails have. The full list takes longer to go through.
    Some(match name {
        "nbsp" => "\u{a0}",
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "copy" => "©",
        "reg" => "®",
        "zwnj" => "\u{200c}",
        "mdash" => "—",
        "ndash" => "–",
        "hellip" => "…",
        "bull" => "•",
        "middot" => "·",
        "rsquo" => "’",
        "ldquo" => "“",
        "rdquo" => "”",
        _ => {
            let mut key = [b' '; 40];
            key[0] = b'\n';
            key.get_mut(1..=name.len())?.copy_from_slice(name.as_bytes());
            let end = name.len() + 2;
            let rest = &ALL[memmem::find(ALL.as_bytes(), key.get(..end)?)? + end..];
            &rest[..memchr(b'\n', rest.as_bytes())?]
        }
    })
}

/// Appends text with its entities read and white space as it stands.
pub fn decode(t: &str, out: &mut String) {
    read(t, false, out);
}

/// The same for the value of an attribute, where `?a=1&copy=2` is an address and has no sign in it.
pub fn decode_attr(t: &str, out: &mut String) {
    read(t, true, out);
}

fn read(t: &str, attr: bool, out: &mut String) {
    let mut rest = t;
    while let Some(i) = memchr(b'&', rest.as_bytes()) {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let run = |from: usize, is: fn(&u8) -> bool| rest.bytes().skip(from).take_while(is).count();
        let mut end;
        if rest.starts_with('#') {
            let hex = rest[1..].starts_with(['x', 'X']);
            let from = 1 + hex as usize;
            end = from + run(from, if hex { u8::is_ascii_hexdigit } else { u8::is_ascii_digit });
            if end == from {
                out.push('&');
                continue;
            }
            out.push(match u32::from_str_radix(&rest[from..end], if hex { 16 } else { 10 }) {
                Ok(at @ 0x80..=0x9f) => WINDOWS[at as usize - 0x80],
                Ok(0) | Err(_) => '\u{fffd}',
                Ok(at) => char::from_u32(at).unwrap_or('\u{fffd}'),
            });
        } else {
            end = run(0, u8::is_ascii_alphanumeric);
            let next = rest.as_bytes().get(end);
            if let Some(sign) = (next == Some(&b';')).then(|| named(&rest[..end])).flatten() {
                out.push_str(sign);
            } else if let Some(old) = (2..=end.min(6)).rev().find(|end| OLD.binary_search(&&rest[..*end]).is_ok()).filter(|old| !attr || *old == end && next != Some(&b'=')) {
                out.push_str(named(&rest[..old]).unwrap_or(""));
                rest = &rest[old..];
                continue;
            } else {
                out.push('&');
                continue;
            }
        }
        end += rest[end..].starts_with(';') as usize;
        rest = &rest[end..];
    }
    out.push_str(rest);
}
