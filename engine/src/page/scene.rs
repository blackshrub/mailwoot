//! What has to be drawn for a mail, in order, without anything of the mail itself. It is made once, on any thread, and drawn as often as needed.
use super::ground::Kind;
use super::html::{NONE, Tag, decode};
use super::layout::{Page, Rect, Sizes};
use super::style::{Color, Display, Len, Sheet, Style};
use super::text::Fonts;

#[derive(Clone, Debug)]
pub enum What {
    Fill(Color),
    /// A line along the inside of the box, as thick as the number.
    Edge(f32, Color),
    /// Which of `Scene::runs`.
    Text(u32),
    /// Which of `Scene::pictures`, filling the box.
    Picture(u32),
    /// The same behind a box: where the first one stands in it, how large it is, and whether it repeats to the side and down.
    Behind(u32, Rect, (bool, bool)),
    Colors(f32, Vec<(f32, Color)>),
    /// Nothing outside the box is drawn until the `Uncut` that belongs to it.
    Cut,
    Uncut,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub area: Rect,
    pub round: [f32; 4],
    pub what: What,
}

/// Letters of one kind on one line.
#[derive(Clone, Debug)]
pub struct Run {
    pub x: f32,
    /// Where the letters stand.
    pub base: f32,
    pub w: f32,
    pub family: u8,
    pub bold: bool,
    pub italic: bool,
    pub size: f32,
    pub spacing: f32,
    pub color: Color,
    pub under: bool,
    pub strike: bool,
    /// The part of `Scene::text`.
    pub text: (u32, u32),
    /// The paragraph or cell that it belongs to.
    pub block: u32,
    node: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub width: f32,
    pub height: f32,
    /// A browser would show it better.
    pub unsure: bool,
    pub items: Vec<Item>,
    pub text: String,
    /// In the order of reading.
    pub runs: Vec<Run>,
    /// Where a click opens something, and which of `addresses`.
    pub links: Vec<(Rect, u32)>,
    pub addresses: Vec<String>,
    /// The addresses of the pictures, each once, and whether it is one that only tells the sender that the mail was opened.
    pub pictures: Vec<String>,
}

/// A picture this small shows nothing to a person. It counts who opens the mail.
const HIDDEN: f32 = 3.0;

impl Scene {
    pub fn new(html: &str, width: f32, fonts: &mut Fonts, sizes: &Sizes) -> Self {
        super::open(html, width, fonts, sizes, |page, height, sheet| {
            let mut walk = Walk { scene: Scene { width, height: height.clamp(0.0, super::style::MOST), unsure: sheet.unsure, ..Scene::default() }, sheet, sizes };
            walk.node(page, 0, (0.0, 0.0), NONE, 1.0);
            let mut scene = walk.scene;
            scene.text = std::mem::take(&mut page.buf);
            scene.unsure |= !scene.text.is_ascii() && scene.text.chars().any(strange);
            scene.order();
            scene
        })
    }

    /// Puts the runs in the order of reading. The items that point to them follow.
    fn order(&mut self) {
        let mut order: Vec<u32> = (0..self.runs.len() as u32).collect();
        order.sort_by_key(|at| (self.runs[*at as usize].node, self.runs[*at as usize].text.0));
        let mut to = vec![0; order.len()];
        for (new, old) in order.iter().enumerate() {
            to[*old as usize] = new as u32;
        }
        let mut old: Vec<_> = std::mem::take(&mut self.runs).into_iter().map(Some).collect();
        self.runs = order.iter().filter_map(|at| old[*at as usize].take()).collect();
        for item in &mut self.items {
            if let What::Text(at) = &mut item.what {
                *at = to[*at as usize];
            }
        }
    }

    pub fn words(&self, run: usize) -> &str {
        let (from, to) = self.runs[run].text;
        &self.text[from as usize..to as usize]
    }

    /// The text between two places, each a run and a byte in it, as a person would type it.
    pub fn copy(&self, from: (usize, usize), to: (usize, usize)) -> String {
        let mut out = String::new();
        for at in from.0..=to.0.min(self.runs.len().wrapping_sub(1)) {
            let (run, words) = (&self.runs[at], self.words(at));
            if at > from.0 {
                let last = &self.runs[at - 1];
                let same_line = (last.base - run.base).abs() < last.size.max(run.size) * 0.6 && run.x >= last.x;
                if last.block != run.block {
                    out.push(if same_line { '\t' } else { '\n' });
                } else if (!same_line || run.x > last.x + last.w + 0.5) && !out.ends_with(' ') && !words.starts_with(' ') {
                    out.push(' ');
                }
            }
            let start = if at == from.0 { from.1.min(words.len()) } else { 0 };
            let end = if at == to.0 { to.1.min(words.len()) } else { words.len() };
            out.push_str(words.get(start..end.max(start)).unwrap_or(""));
        }
        out
    }

    /// Every place where these words stand, also over the end of a line. Large and small letters count as the same.
    pub fn find(&self, words: &str) -> Vec<((usize, usize), (usize, usize))> {
        let wanted: Vec<char> = words.split_whitespace().collect::<Vec<_>>().join(" ").chars().flat_map(char::to_lowercase).collect();
        if wanted.is_empty() {
            return vec![];
        }
        // Each letter with the place where it begins and where it ends.
        let mut all: Vec<(char, (usize, usize), (usize, usize))> = vec![];
        for run in 0..self.runs.len() {
            if let Some(last) = run.checked_sub(1) {
                let (last, now) = (&self.runs[last], &self.runs[run]);
                let apart = last.block != now.block || (last.base - now.base).abs() > 1.0 || now.x > last.x + last.w + 0.5;
                if apart && all.last().is_some_and(|last| last.0 != ' ') {
                    all.push((' ', (run, 0), (run, 0)));
                }
            }
            for (at, letter) in self.words(run).char_indices() {
                if letter.is_whitespace() {
                    if all.last().is_none_or(|last| last.0 != ' ') {
                        all.push((' ', (run, at), (run, at + letter.len_utf8())));
                    }
                } else {
                    all.extend(letter.to_lowercase().map(|small| (small, (run, at), (run, at + letter.len_utf8()))));
                }
            }
        }
        let (mut found, mut at) = (vec![], 0);
        while at + wanted.len() <= all.len() {
            if all[at..].iter().zip(&wanted).all(|(one, wanted)| one.0 == *wanted) {
                found.push((all[at].1, all[at + wanted.len() - 1].2));
                at += wanted.len();
            } else {
                at += 1;
            }
        }
        found
    }
}

/// Writing from right to left, or without gaps between words, which needs rules that we do not have.
fn strange(c: char) -> bool {
    matches!(c, '\u{590}'..='\u{8ff}' | '\u{900}'..='\u{109f}' | '\u{1780}'..='\u{17ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
}

struct Walk<'a, 'b> {
    scene: Scene,
    sheet: &'a Sheet<'b>,
    sizes: &'a Sizes,
}

fn faint(color: Color, opacity: f32) -> Color {
    [color[0], color[1], color[2], (f32::from(color[3]) * opacity).round() as u8]
}

impl Walk<'_, '_> {
    fn put(&mut self, x: f32, y: f32, w: f32, h: f32, what: What) {
        self.scene.items.push(Item { area: Rect { x, y, w, h }, round: [0.0; 4], what });
    }

    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        if color[3] > 0 && w > 0.0 && h > 0.0 {
            self.put(x, y, w, h, What::Fill(color));
        }
    }

    fn address(&mut self, list: fn(&mut Scene) -> &mut Vec<String>, raw: &str) -> u32 {
        let mut address = String::new();
        decode(raw.trim(), &mut address);
        let list = list(&mut self.scene);
        // Mails point to few places, and mostly to the same one again.
        list.iter().rposition(|one| *one == address).unwrap_or_else(|| {
            list.push(address);
            list.len() - 1
        }) as u32
    }

    /// What is behind the text of a box: colour, picture and frame.
    fn ground(&mut self, s: &Style, x: f32, y: f32, w: f32, h: f32, opacity: f32) {
        if s.unseen {
            return;
        }
        let (x0, y0) = (x.round(), y.round());
        let (w, h) = ((x + w).round() - x0, (y + h).round() - y0);
        let edge: [f32; 4] = std::array::from_fn(|side| s.b(side));
        let half = w.min(h) / 2.0;
        let round = s.radius.map(|r| if r >= 1000.0 { half } else { r.min(half) }.max(0.0));
        if s.bg[3] > 0 && w > 0.0 && h > 0.0 {
            self.scene.items.push(Item { area: Rect { x: x0, y: y0, w, h }, round, what: What::Fill(faint(s.bg, opacity)) });
        }
        if let Some(ground) = s.ground.checked_sub(1).map(|at| &self.sheet.grounds[at as usize])
            && w > 0.0
            && h > 0.0
        {
            let what = match &ground.kind {
                Kind::None => None,
                Kind::Run(way, colors) => Some(What::Colors(*way, colors.iter().map(|(at, color)| (*at, faint(*color, opacity))).collect())),
                Kind::Picture(address) => {
                    let picture = self.address(|scene| &mut scene.pictures, address);
                    let own = self.sizes.get(&self.scene.pictures[picture as usize]).copied().unwrap_or((0.0, 0.0));
                    let (px, py, pw, ph) = ground.area(w, h, own);
                    (own.0 > 0.0 && pw > 0.0 && ph > 0.0).then_some(What::Behind(picture, Rect { x: px, y: py, w: pw, h: ph }, ground.repeat))
                }
            };
            if let Some(what) = what {
                self.scene.items.push(Item { area: Rect { x: x0, y: y0, w, h }, round, what });
            }
        }
        if edge.iter().sum::<f32>() > 0.0 {
            let color = |side: usize| faint(s.border_c[side].unwrap_or(s.color), opacity);
            if round.iter().any(|r| *r > 0.0) && edge.iter().all(|one| *one == edge[0]) {
                self.scene.items.push(Item { area: Rect { x: x0, y: y0, w, h }, round, what: What::Edge(edge[0], color(0)) });
            } else {
                self.fill(x0, y0, w, edge[0], color(0));
                self.fill(x0, y0 + h - edge[2], w, edge[2], color(2));
                self.fill(x0, y0 + edge[0], edge[3], h - edge[0] - edge[2], color(3));
                self.fill(x0 + w - edge[1], y0 + edge[0], edge[1], h - edge[0] - edge[2], color(1));
            }
        }
    }

    fn picture(&mut self, page: &Page, n: u32, area: Rect, link: u32, opacity: f32) {
        let s = &page.s[n as usize];
        self.ground(s, area.x, area.y, area.w, area.h, opacity);
        let known = |len: Len| matches!(len.fixed(), Some(px) if px <= HIDDEN);
        if known(s.w) || known(s.h) || s.unseen || opacity == 0.0 {
            return;
        }
        let side = |side: usize| s.pad[side].or0(area.w) + s.b(side);
        let inner = Rect { x: area.x + side(3), y: area.y + side(0), w: area.w - side(1) - side(3), h: area.h - side(0) - side(2) };
        let Some(address) = page.d.attr(n, "src").filter(|address| !address.trim().is_empty()) else { return };
        let picture = self.address(|scene| &mut scene.pictures, address);
        let half = inner.w.min(inner.h) / 2.0;
        self.scene.items.push(Item { area: inner, round: s.radius.map(|r| r.min(half).max(0.0)), what: What::Picture(picture) });
        if link != NONE && area.w > 0.0 && area.h > 0.0 {
            self.scene.links.push((area, link));
        }
    }

    /// The nearest link around `n`, looked for up to `end`.
    fn link(&mut self, page: &Page, n: u32, end: u32, outer: u32) -> u32 {
        let mut at = n;
        while at != end && at != NONE {
            let node = &page.d.nodes[at as usize];
            if node.tag == Tag::A
                && let Some(address) = page.d.attr(at, "href")
            {
                return self.address(|scene| &mut scene.addresses, address);
            }
            at = node.parent;
        }
        outer
    }

    fn node(&mut self, page: &mut Page, n: u32, (x, y): (f32, f32), link: u32, opacity: f32) {
        let s = page.s[n as usize];
        let opacity = opacity * s.opacity.clamp(0.0, 1.0);
        let tag = page.d.nodes[n as usize].tag;
        if s.display == Display::None || s.out || tag == Tag::Text || opacity <= 0.0 {
            return;
        }
        let up = page.d.nodes[n as usize].parent;
        let link = self.link(page, n, up, link);
        let r = page.r[n as usize];
        let boxed = !(s.display == Display::Inline && page.head[n as usize].0 == NONE && r.w == 0.0);
        let (ax, ay) = if boxed { (x + r.x, y + r.y) } else { (x, y) };
        if tag == Tag::Img {
            return self.picture(page, n, Rect { x: ax, y: ay, w: r.w, h: r.h }, link, opacity);
        }
        if boxed && s.display != Display::Column {
            self.ground(&s, ax, ay, r.w, r.h, opacity);
        }
        let table = matches!(s.display, Display::Row | Display::Group);
        let (cx, cy) = match s.display {
            _ if table => (x, y),
            Display::Cell => (ax, ay + page.tail(n)),
            _ => (ax, ay),
        };
        let cut = s.clip && boxed && !table;
        if cut {
            if r.h < 0.5 || r.w < 0.5 {
                return;
            }
            self.put(ax, ay, r.w, r.h, What::Cut);
        }
        let mut next = page.head[n as usize].0;
        while next != NONE {
            let frag = page.frags[next as usize];
            next = frag.next;
            let own = page.s[frag.node as usize];
            if frag.text.0 == frag.text.1 {
                self.ground(&own, cx + frag.x, cy + frag.y, frag.w, frag.h, opacity);
                continue;
            }
            if own.unseen {
                continue;
            }
            let (left, base) = (cx + frag.x, (cy + frag.y).round());
            self.scene.unsure |= own.rtl;
            if frag.node == n && own.display == Display::ListItem {
                let mark = page.buf[frag.text.0 as usize..].chars().next();
                if let Some(kind) = mark.and_then(|mark| ['•', '◦', '▪'].iter().position(|one| *one == mark)) {
                    // As WebKit measures them, from the height of the letters.
                    let face = page.fonts.find(own.family, own.bold, own.italic, own.size);
                    let up = (page.fonts.faces[face].up * own.size / page.fonts.faces[face].upem).round();
                    let part = (up * 2.0 / 3.0).floor();
                    let size = ((part + 1.0) / 2.0).floor();
                    let area = Rect { x: if own.inside { left.round() - 1.0 } else { (cx + frag.x + frag.w + own.size * 0.5 - part - 8.0).round() }, y: base - up + (3.0 * (up - part) / 2.0).floor(), w: size, h: size };
                    let color = faint(own.color, opacity);
                    let what = if kind == 1 { What::Edge(1.0, color) } else { What::Fill(color) };
                    self.scene.items.push(Item { area, round: [if kind == 2 { 0.0 } else { size / 2.0 }; 4], what });
                    continue;
                }
            }
            let link = self.link(page, frag.node, n, link);
            let area = Rect { x: left, y: base - own.size * 1.1, w: frag.w, h: own.size * 1.5 };
            if link != NONE {
                self.scene.links.push((area, link));
            }
            let run = self.scene.runs.len() as u32;
            self.scene.runs.push(Run {
                x: left,
                base,
                w: frag.w,
                family: own.family,
                bold: own.bold,
                italic: own.italic,
                size: own.size,
                spacing: own.spacing,
                color: faint(own.color, opacity),
                under: own.under,
                strike: own.strike,
                text: frag.text,
                block: n,
                node: frag.node,
            });
            self.scene.items.push(Item { area, round: [0.0; 4], what: What::Text(run) });
        }
        let mut kid = page.d.nodes[n as usize].first;
        while kid != NONE {
            self.node(page, kid, (cx, cy), link, opacity);
            kid = page.d.nodes[kid as usize].next;
        }
        if cut {
            self.put(ax, ay, r.w, r.h, What::Uncut);
        }
    }
}
