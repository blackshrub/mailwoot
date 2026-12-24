//! What has to be drawn for a mail, in order, without anything of the mail itself. It is made once, on any thread, and drawn as often as needed.
use super::frame::{Frame, Round, SQUARE, Shade, Shadow, Step, Stroke, frame, round, shade, shrunk, within};
use super::ground::{Fit, Kind};
use super::html::{NONE, Tag, decode_attr};
use super::layout::{Page, Rect, Seams, Side, Sizes, halves};
use super::style::{ROOT, Color, Display, Len, Sheet, Style};
use super::text::Fonts;

#[derive(Clone, Debug)]
pub enum What {
    Fill(Color),
    /// A line along the inside of the box, as thick as the number, and how long its pieces and the gaps between them are when it is not whole.
    Edge(f32, Color, Option<[f32; 2]>),
    /// What lies in this outline an odd number of times.
    Shape(Color, Vec<Step>),
    /// A straight line of pieces and gaps that are as long as the first number. The second one is how far into them it begins.
    Dashes(Color, f32, f32),
    /// A line along words, with the places where a letter crosses it, from the left of the box. The box is as high as the line is thick.
    Stripe(Color, Stroke, Vec<(f32, f32)>),
    /// What a box lets fall on the ground, or into itself.
    Shade(Box<Shading>),
    /// The shadow of `Scene::runs`: how far to the side, down, and how blurred.
    Glow(u32, Color, [f32; 3]),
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

/// What a colour is for, which decides what becomes of it in a dark window.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Role {
    Ground,
    Frame,
    Letter,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub area: Rect,
    pub round: Round,
    pub role: Role,
    pub what: What,
}

#[derive(Clone, Debug)]
pub struct Shading {
    pub color: Color,
    /// Which of `Scene::shades`. Without one its edge is sharp.
    pub shade: Option<u32>,
    /// The shadow as a box, before it is blurred.
    pub on: Rect,
    pub round: Round,
    /// The box itself. Nothing is drawn in it, and with `inside` only there.
    pub hole: Rect,
    pub hole_round: Round,
    pub inside: bool,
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
    /// The addresses of pictures that only tell the sender when the mail is opened, as they stand in the mail. Nobody asks for them.
    pub counted: Vec<String>,
    /// Older mail stands under this one, and whether it was left out here. Whoever lays the mail out says so.
    pub older: Option<bool>,
    /// Where the room begins that `older::parted` made between both.
    pub seam: Option<f32>,
    /// The addresses of the pictures, each once.
    pub pictures: Vec<String>,
    pub shades: Vec<Shade>,
}

/// The dots of all shadows of a mail together. No mail that somebody means well with has so many.
const SHADES: usize = 1 << 22;
/// A box this thin with a colour is a line between two parts of a mail.
const THIN: f32 = 4.0;
/// A picture this small shows nothing to a person. It counts who opens the mail.
const HIDDEN: f32 = 3.0;

/// Whether this picture is too small to see and comes from the internet.
fn counts(page: &Page, n: usize) -> bool {
    let small = |len: Len| len.fixed().map(|px| px <= HIDDEN);
    let sizes = [small(page.s[n].w), small(page.s[n].h)];
    let far = |address: &str| address.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("http")) || address.starts_with("//");
    sizes.contains(&Some(true)) && !sizes.contains(&Some(false)) && page.d.attr(n as u32, "src").is_some_and(|address| far(address.trim()))
}

impl Scene {
    pub fn new(html: &str, width: f32, fonts: &mut Fonts, sizes: &Sizes) -> Self {
        super::open(html, width, fonts, sizes, |page, height, sheet| {
            let seam = if html.contains(super::older::SEAM) { (0..page.d.nodes.len() as u32).find(|n| page.d.attr(*n, "id") == Some(super::older::SEAM)) } else { None }.unwrap_or(NONE);
            let mut walk = Walk { scene: Scene { width, height: height.clamp(0.0, super::style::MOST), unsure: sheet.unsure || page.unsure, ..Scene::default() }, sheet, sizes, dots: page.fonts.dots, seam };
            walk.canvas(page);
            walk.node(page, 0, (0.0, 0.0), NONE, 1.0);
            let mut scene = walk.scene;
            scene.text = std::mem::take(&mut page.buf);
            scene.unsure |= !scene.text.is_ascii() && scene.text.chars().any(strange);
            scene.counted = (0..page.d.nodes.len()).filter(|n| page.d.nodes[*n].tag == Tag::Img && counts(page, *n)).filter_map(|n| page.d.attr(n as u32, "src")).map(str::to_string).collect();
            scene.order();
            scene.reach();
            scene
        })
    }

    /// Makes room at the end for what stands below its box, because that box is not as high as what it holds.
    fn reach(&mut self) {
        let (mut cuts, mut low) = (0, self.height);
        for item in &self.items {
            match &item.what {
                What::Cut => cuts += 1,
                What::Uncut => cuts -= 1,
                What::Text(run) if cuts == 0 => {
                    let run = &self.runs[*run as usize];
                    if run.base > self.height + run.size * 0.25 && run.color[3] > 0 {
                        low = low.max(run.base + (run.size * 0.25).ceil());
                    }
                }
                What::Picture(_) if cuts == 0 => low = low.max(item.area.y + item.area.h),
                _ => {}
            }
        }
        self.height = low.min(super::style::MOST);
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
            if let What::Text(at) | What::Glow(at, ..) = &mut item.what {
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

/// A line that may go on with the next word.
struct Open {
    kind: usize,
    item: usize,
    end: f32,
}

struct Walk<'a, 'b> {
    scene: Scene,
    sheet: &'a Sheet<'b>,
    sizes: &'a Sizes,
    /// How many dots of the screen go into each point.
    dots: f32,
    /// The element of `older::SEAM`.
    seam: u32,
}

fn faint(color: Color, opacity: f32) -> Color {
    [color[0], color[1], color[2], (f32::from(color[3]) * opacity).round() as u8]
}

impl Walk<'_, '_> {
    fn put(&mut self, area: Rect, role: Role, what: What) {
        self.scene.items.push(Item { area, round: SQUARE, role, what });
    }

    /// The ground of the whole page is behind all of it, however small its box is.
    fn canvas(&mut self, page: &mut Page) {
        let Some(of) = [0, 1].into_iter().find(|n| page.s.get(*n).is_some_and(|s| s.bg[3] > 0 || s.ground > 0)) else { return };
        let mut s = page.s[of];
        (page.s[of].bg, page.s[of].ground) = ([0; 4], 0);
        (s.line, s.rare, s.radius) = ([Stroke::None; 4], 0, [0.0; 4]);
        self.ground(&s, 0.0, 0.0, self.scene.width, self.scene.height, s.opacity.clamp(0.0, 1.0));
    }

    fn address(&mut self, list: fn(&mut Scene) -> &mut Vec<String>, raw: &str) -> u32 {
        let mut address = String::new();
        decode_attr(raw.trim(), &mut address);
        let list = list(&mut self.scene);
        // Mails point to few places, and mostly to the same one again.
        list.iter().rposition(|one| *one == address).unwrap_or_else(|| {
            list.push(address);
            list.len() - 1
        }) as u32
    }

    /// The nearest place where a dot of the screen begins, so that edges are sharp.
    fn dot(&self, at: f32) -> f32 {
        (at * self.dots).round() / self.dots
    }

    /// What is behind the text of a box: colour, picture and frame.
    fn ground(&mut self, s: &Style, x: f32, y: f32, w: f32, h: f32, opacity: f32) {
        if s.unseen {
            return;
        }
        let (x0, y0) = (self.dot(x), self.dot(y));
        let (w, h) = (self.dot(x + w) - x0, self.dot(y + h) - y0);
        if w <= 0.0 && h <= 0.0 {
            return;
        }
        let area = Rect { x: x0, y: y0, w: w.max(0.0), h: h.max(0.0) };
        let edge: [f32; 4] = std::array::from_fn(|side| s.b(side));
        let sheet = self.sheet;
        let rare = s.rare.checked_sub(1).map(|at| &sheet.more.rares[at as usize]);
        let corners = round(s.radius, rare.and_then(|rare| rare.tall), area.w, area.h);
        let role = if w.min(h) < THIN { Role::Frame } else { Role::Ground };
        let shadows = rare.map_or(&[][..], |rare| &rare.shadows);
        for shadow in shadows.iter().rev().filter(|shadow| !shadow.inside) {
            self.shadow(shadow, area, corners, s, opacity);
        }
        let whole = (area, corners);
        let (area, corners) = if rare.is_some_and(|rare| rare.inner) { (shrunk(&area, edge), within(&corners, edge)) } else { whole };
        if s.bg[3] > 0 && w > 0.0 && h > 0.0 {
            self.scene.items.push(Item { area, round: corners, role, what: What::Fill(faint(s.bg, opacity)) });
        }
        if let Some(ground) = s.ground.checked_sub(1).map(|at| &sheet.more.grounds[at as usize])
            && w > 0.0
            && h > 0.0
        {
            let what = match &ground.kind {
                Kind::None => None,
                Kind::Run(way, colors) => Some(What::Colors(way.degrees(area.w, area.h), colors.iter().map(|(at, color)| (*at, faint(*color, opacity))).collect())),
                Kind::Picture(address) => {
                    let picture = self.address(|scene| &mut scene.pictures, address);
                    let own = self.sizes.get(&self.scene.pictures[picture as usize]).copied().unwrap_or((0.0, 0.0));
                    // It is measured from inside the frame, and goes on under the frame.
                    let (px, py, pw, ph) = ground.area(w - edge[1] - edge[3], h - edge[0] - edge[2], own);
                    let (left, top) = if rare.is_some_and(|rare| rare.inner) { (0.0, 0.0) } else { (edge[3], edge[0]) };
                    (own.0 > 0.0 && pw > 0.0 && ph > 0.0).then_some(What::Behind(picture, Rect { x: px + left, y: py + top, w: pw, h: ph }, ground.repeat))
                }
            };
            if let Some(what) = what {
                self.scene.items.push(Item { area, round: corners, role, what });
            }
        }
        let (area, corners) = whole;
        for shadow in shadows.iter().rev().filter(|shadow| shadow.inside) {
            self.shadow(shadow, shrunk(&area, edge), within(&corners, edge), s, opacity);
        }
        if edge.iter().sum::<f32>() > 0.0 {
            let color = std::array::from_fn(|side| faint(s.border_c[side].unwrap_or(s.color), opacity));
            frame(&Frame { area, round: corners, edge, line: s.line, color, dots: self.dots }, &mut self.scene.items);
        }
        if let Some((wide, line, color, off)) = rare.map(|rare| rare.outline).filter(|line| line.0 > 0.0 && line.1 > Stroke::Hidden) {
            let out = -(wide + off);
            let round = corners.map(|r| if r[0] > 0.0 { [(r[0] - out).max(0.0), (r[1] - out).max(0.0)] } else { r });
            let color = [faint(color.unwrap_or(s.color), opacity); 4];
            frame(&Frame { area: shrunk(&area, [out; 4]), round, edge: [wide; 4], line: [line; 4], color, dots: self.dots }, &mut self.scene.items);
        }
    }

    /// The shadow of a box with this ground, or with `inside` the one that its frame throws into it.
    fn shadow(&mut self, shadow: &Shadow, hole: Rect, hole_round: Round, s: &Style, opacity: f32) {
        let color = faint(shadow.color.unwrap_or(s.color), opacity);
        let more = if shadow.inside { -shadow.spread } else { shadow.spread };
        let on = Rect { x: hole.x + shadow.x - more, y: hole.y + shadow.y - more, w: (hole.w + 2.0 * more).max(0.0), h: (hole.h + 2.0 * more).max(0.0) };
        if color[3] == 0 || hole.w <= 0.0 || hole.h <= 0.0 || !shadow.inside && (on.w <= 0.0 || on.h <= 0.0) {
            return;
        }
        let round = hole_round.map(|r| if r[0] > 0.0 && r[0] + more > 0.0 && r[1] + more > 0.0 { [r[0] + more, r[1] + more] } else { [0.0; 2] });
        let mut picture = None;
        if shadow.blur > 0.0 {
            let made = shade(on.w, on.h, &round, shadow.blur, shadow.inside);
            let known = self.scene.shades.iter().position(|one| *one == made);
            if known.is_none() && self.scene.shades.iter().map(|one| one.dots.len()).sum::<usize>() > SHADES {
                return;
            }
            picture = Some(known.unwrap_or_else(|| {
                self.scene.shades.push(made);
                self.scene.shades.len() - 1
            }) as u32);
        }
        let out = super::frame::reach(shadow.blur);
        let area = if shadow.inside { hole } else { shrunk(&on, [-out; 4]) };
        // Under a ground that nothing shows through it goes on a little, so that no light comes between the two.
        let (hole, hole_round) = if shadow.inside || s.bg[3] < 255 || hole.w < 4.0 || hole.h < 4.0 { (hole, hole_round) } else { (shrunk(&hole, [1.0; 4]), within(&hole_round, [1.0; 4])) };
        self.scene.items.push(Item { area, round: SQUARE, role: Role::Ground, what: What::Shade(Box::new(Shading { color, shade: picture, on, round, hole, hole_round, inside: shadow.inside })) });
    }

    /// The lines between the cells of a table, the weakest ones first, so that the others lie over their ends.
    fn seams(&mut self, seams: &Seams, (x, y): (f32, f32), opacity: f32) {
        let mut all: Vec<(Side, Rect, bool)> = vec![];
        for edge in &seams.edges {
            let place = |list: &[f32], at: u32, from: f32| self.dot(from + list.get(at as usize).copied().unwrap_or(0.0));
            let (a, b) = (place(&seams.xs, edge.from.0, x), place(&seams.xs, edge.to.0, x));
            let (l, r) = (a.min(b), a.max(b));
            let (t, d) = (place(&seams.ys, edge.from.1, y), place(&seams.ys, edge.to.1, y));
            // How far each line goes to the left or up from where the cells meet, and how far to the other side.
            let [top, right, low, left] = edge.sides.map(|side| halves(side.wide));
            for (at, side) in edge.sides.into_iter().enumerate().filter(|(_, side)| side.wide > 0.0 && side.color[3] > 0) {
                let (into, off) = halves(side.wide);
                let level = at % 2 == 0;
                let area = if level {
                    let y = if at == 0 { t } else { d };
                    Rect { x: l - left.1, y: y - off, w: r + right.0 - l + left.1, h: into + off }
                } else {
                    let x = if at == 1 { r } else { l };
                    Rect { x: x - off, y: t - top.1, w: into + off, h: d + low.0 - t + top.1 }
                };
                all.push((side, area, level));
            }
        }
        all.sort_by(|(a, p, up), (b, q, down)| {
            let place = |r: &Rect, level: bool| if level { [r.y, r.x] } else { [r.x, r.y] };
            a.wide.total_cmp(&b.wide).then(a.line.cmp(&b.line)).then(a.color.cmp(&b.color)).then(up.cmp(down)).then(place(p, *up)[0].total_cmp(&place(q, *down)[0])).then(place(p, *up)[1].total_cmp(&place(q, *down)[1]))
        });
        let mut whole: Vec<(Side, Rect, bool)> = Vec::with_capacity(all.len());
        for (side, area, level) in all {
            if let Some((last, to, same)) = whole.last_mut()
                && (*last, *same) == (side, level)
            {
                // Pieces of one line become one, and a line that two cells tell of is drawn once.
                if level && to.y == area.y && area.x <= to.x + to.w {
                    to.w = to.w.max(area.x + area.w - to.x);
                    continue;
                }
                if !level && to.x == area.x && area.y <= to.y + to.h {
                    to.h = to.h.max(area.y + area.h - to.y);
                    continue;
                }
            }
            whole.push((side, area, level));
        }
        for (side, area, level) in whole {
            let edge = if level { [area.h, 0.0, 0.0, 0.0] } else { [0.0, 0.0, 0.0, area.w] };
            // What looks sunk in or raised for one cell is a groove or a ridge between two.
            let how = match side.line {
                Stroke::Inset => Stroke::Ridge,
                Stroke::Outset => Stroke::Groove,
                how => how,
            };
            frame(&Frame { area, round: SQUARE, edge, line: [how; 4], color: [faint(side.color, opacity); 4], dots: self.dots }, &mut self.scene.items);
        }
    }

    fn picture(&mut self, page: &Page, n: u32, area: Rect, link: u32, opacity: f32) {
        let s = &page.s[n as usize];
        self.ground(s, area.x, area.y, area.w, area.h, opacity);
        let known = |len: Len| matches!(len.fixed(), Some(px) if px <= HIDDEN);
        if known(s.w) || known(s.h) || s.unseen || opacity == 0.0 {
            return;
        }
        // Pictures are always drawn whole here.
        self.scene.unsure |= opacity < 1.0;
        let side = |side: usize| s.pad[side].or0(area.w) + s.b(side);
        let inner = Rect { x: area.x + side(3), y: area.y + side(0), w: area.w - side(1) - side(3), h: area.h - side(0) - side(2) };
        let Some(address) = page.d.attr(n, "src").filter(|address| !address.trim().is_empty()) else { return };
        let picture = self.address(|scene| &mut scene.pictures, address);
        let rare = s.rare.checked_sub(1).map(|at| &self.sheet.more.rares[at as usize]);
        let edge: [f32; 4] = std::array::from_fn(side);
        let corners = within(&round(s.radius, rare.and_then(|rare| rare.tall), area.w, area.h), edge);
        let own = self.sizes.get(&self.scene.pictures[picture as usize]).copied().filter(|own| own.0 > 0.0 && own.1 > 0.0);
        if let Some((fit, own)) = rare.and_then(|rare| rare.fit).zip(own) {
            let ground = super::ground::Ground { fit, at: (Len::Mix(0.5, 0.0), Len::Mix(0.5, 0.0)), ..Default::default() };
            let (x, y, w, h) = ground.area(inner.w, inner.h, own);
            let out = matches!(fit, Fit::Cover | Fit::Own) || corners != SQUARE;
            if out {
                self.scene.items.push(Item { area: inner, round: corners, role: Role::Ground, what: What::Cut });
            }
            self.put(Rect { x: inner.x + x, y: inner.y + y, w, h }, Role::Ground, What::Picture(picture));
            if out {
                self.put(inner, Role::Ground, What::Uncut);
            }
        } else {
            self.scene.items.push(Item { area: inner, round: corners, role: Role::Ground, what: What::Picture(picture) });
        }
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

    /// How far `position: relative` moves an element from its place.
    fn moved(&self, page: &Page, n: u32, s: &Style) -> (f32, f32) {
        let Some(rare) = s.rare.checked_sub(1).map(|at| &self.sheet.more.rares[at as usize]).filter(|rare| rare.moves) else { return (0.0, 0.0) };
        let mut room = (0.0, None);
        if rare.at.iter().any(|len| matches!(len, Len::Mix(..))) {
            // Parts are counted from the inside of the block around it, and those of the height only when it has a height of its own.
            let mut up = page.d.nodes[n as usize].parent;
            while up != NONE && page.s[up as usize].display == Display::Inline {
                up = page.d.nodes[up as usize].parent;
            }
            if up != NONE {
                let (of, r) = (page.s[up as usize], page.r[up as usize]);
                let side = |side: usize| of.pad[side].or0(r.w) + of.b(side);
                room = ((r.w - side(1) - side(3)).max(0.0), of.h.fixed().map(|_| (r.h - side(0) - side(2)).max(0.0)));
            }
        }
        let far = |side: usize| match rare.at[side] {
            Len::Mix(..) => if side % 2 == 1 { rare.at[side].px(room.0) } else { rare.at[side].px(room.1?) },
            len => len.fixed(),
        };
        let [top, right, bottom, left] = std::array::from_fn(far);
        (left.or(right.map(|x| -x)).unwrap_or(0.0), top.or(bottom.map(|y| -y)).unwrap_or(0.0))
    }

    /// The lines of this set along a word, and before them those behind it. Those of the words before it on the same line go on, so that there is no seam.
    #[expect(clippy::too_many_arguments)]
    fn stripes(&mut self, page: &mut Page, frag: &super::layout::Frag, set: u32, (left, base): (f32, f32), opacity: f32, over: bool, open: &mut Vec<Open>) {
        let own = page.s[frag.node as usize];
        let sheet = self.sheet;
        let Some(lines) = set.checked_sub(1).map(|at| &sheet.more.lines[at as usize]) else { return };
        self.stripes(page, frag, lines.behind, (left, base), opacity, over, open);
        // Browsers draw the line through the words after them, and the two others before them.
        for at in if over { &[1][..] } else { &[0, 2] } {
            let Some(line) = lines.own[*at] else { continue };
            let of = page.s[line.node as usize];
            // Where the letters of the element that asked for the line stand.
            let base = self.dot(base - page.shift(frag.node) + page.shift(line.node));
            let thick = line.thick.unwrap_or(line.size / 16.0).max(0.0);
            let face = page.fonts.find(of.family, of.bold, of.italic, line.size);
            let up = (page.fonts.faces[face].up * line.size / page.fonts.faces[face].upem).round();
            let y = match at {
                0 => base + line.gap.unwrap_or_else(|| (thick / 2.0).ceil().max(1.0)),
                1 => base - up / 3.0,
                _ => base - up,
            };
            let begun = open.iter().position(|one| {
                let item = &self.scene.items[one.item];
                one.kind == *at && (one.end - left).abs() < 0.05 && item.area.y == y && item.area.h == thick && matches!(item.what, What::Stripe(color, how, _) if (color, how) == (faint(line.color, opacity), line.how))
            });
            let item = begun.map_or(self.scene.items.len(), |one| open[one].item);
            if begun.is_none() {
                self.scene.items.push(Item { area: Rect { x: left, y, w: 0.0, h: thick }, round: SQUARE, role: Role::Letter, what: What::Stripe(faint(line.color, opacity), line.how, vec![]) });
            }
            let mut holes = vec![];
            if *at != 1 && line.how != Stroke::Wavy {
                let face = page.fonts.find(own.family, own.bold, own.italic, own.size);
                let text = &page.buf[frag.text.0 as usize..frag.text.1 as usize];
                page.fonts.crossed(face, own.size, own.spacing, text, (y - base, thick), &mut holes);
            }
            let to = &mut self.scene.items[item];
            let from = left - to.area.x;
            to.area.w = from + frag.w;
            if let What::Stripe(_, _, all) = &mut to.what {
                all.extend(holes.into_iter().map(|(a, b)| (from + a - thick, from + b + thick)));
            }
            let now = Open { kind: *at, item, end: left + frag.w };
            match begun {
                Some(one) => open[one] = now,
                None => open.push(now),
            }
        }
    }

    fn node(&mut self, page: &mut Page, n: u32, (x, y): (f32, f32), link: u32, opacity: f32) {
        let s = page.s[n as usize];
        let (dx, dy) = self.moved(page, n, &s);
        let (x, y) = (x + dx, y + dy);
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
        if n == self.seam {
            self.scene.seam = Some(ay);
        }
        if tag == Tag::Img {
            return self.picture(page, n, Rect { x: ax, y: ay, w: r.w, h: r.h }, link, opacity);
        }
        let table = matches!(s.display, Display::Row | Display::Group);
        if table {
            // A row has no frame, and its colour is only behind its cells. A shadow or a line around it goes to the browser.
            self.scene.unsure |= s.rare.checked_sub(1).map(|at| &self.sheet.more.rares[at as usize]).is_some_and(|rare| rare.shadows.iter().any(|one| !one.inside) || rare.outline.0 > 0.0 && rare.outline.1 > Stroke::Hidden);
            if s.ground > 0 {
                self.ground(&Style { bg: s.bg, ground: s.ground, unseen: s.unseen, ..ROOT }, ax, ay, r.w, r.h, opacity);
            }
        } else if boxed && s.display != Display::Column {
            if s.display == Display::Cell {
                for behind in [page.d.nodes[up as usize].parent, up] {
                    let behind = &page.s[behind as usize];
                    if matches!(behind.display, Display::Row | Display::Group) && behind.bg[3] > 0 && behind.ground == 0 {
                        self.ground(&Style { bg: behind.bg, unseen: behind.unseen, ..ROOT }, ax, ay, r.w, r.h, opacity);
                    }
                }
            }
            // The words over and under a table stand outside its frame.
            let (over, under) = if matches!(s.display, Display::Table | Display::InlineTable) { page.beside.get(&n).copied().unwrap_or_default() } else { (0.0, 0.0) };
            self.ground(&s, ax, ay + over, r.w, r.h - over - under, opacity);
        }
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
            let edge: [f32; 4] = std::array::from_fn(|side| s.b(side));
            let tall = s.rare.checked_sub(1).and_then(|at| self.sheet.more.rares[at as usize].tall);
            let area = Rect { x: ax, y: ay, w: r.w, h: r.h };
            self.scene.items.push(Item { area: shrunk(&area, edge), round: within(&round(s.radius, tall, r.w, r.h), edge), role: Role::Ground, what: What::Cut });
        }
        let mut stripes = vec![];
        let mut next = page.head[n as usize].0;
        while next != NONE {
            let frag = page.frags[next as usize];
            next = frag.next;
            let own = page.s[frag.node as usize];
            let (mut cx, mut cy, mut opacity) = (cx, cy, opacity);
            if (self.sheet.more.moves || self.sheet.more.fades) && frag.node != n {
                let mut at = frag.node;
                while at != n && at != NONE {
                    if page.d.nodes[at as usize].tag != Tag::Text {
                        let (dx, dy) = self.moved(page, at, &page.s[at as usize]);
                        (cx, cy) = (cx + dx, cy + dy);
                        opacity *= page.s[at as usize].opacity.clamp(0.0, 1.0);
                    }
                    at = page.d.nodes[at as usize].parent;
                }
                if opacity <= 0.0 {
                    continue;
                }
            }
            if frag.text.0 == frag.text.1 {
                // On the lines between its first and its last one, its frame has no ends.
                let mut own = own;
                for (_, side, corners) in [(1, 3, [0, 3]), (2, 1, [1, 2])].into_iter().filter(|(end, ..)| frag.text.0 & end != 0) {
                    own.line[side] = Stroke::None;
                    corners.iter().for_each(|corner| own.radius[*corner] = 0.0);
                }
                self.ground(&own, cx + frag.x, cy + frag.y, frag.w, frag.h, opacity);
                continue;
            }
            if own.unseen {
                continue;
            }
            let (left, base) = (cx + frag.x, self.dot(cy + frag.y));
            self.scene.unsure |= own.rtl;
            if frag.node == n && own.display == Display::ListItem {
                let mark = page.buf[frag.text.0 as usize..].chars().next();
                if let Some(kind) = mark.and_then(|mark| ['•', '◦', '▪'].iter().position(|one| *one == mark)) {
                    // As WebKit measures them, from the height of the letters.
                    let face = page.fonts.find(own.family, own.bold, own.italic, own.size);
                    let up = (page.fonts.faces[face].up * own.size / page.fonts.faces[face].upem).round();
                    let part = (up * 2.0 / 3.0).floor();
                    let size = (up * 2.0 / 3.0 + 1.0) / 2.0;
                    let area = Rect { x: if own.inside { self.dot(left) - 1.0 } else { self.dot(cx + frag.x + frag.w + own.size * 0.5 - part - 7.0) }, y: base - up + (3.0 * (up - part) / 2.0).floor(), w: size, h: size };
                    let color = faint(own.color, opacity);
                    let what = if kind == 1 { What::Edge(1.0, color, None) } else { What::Fill(color) };
                    self.scene.items.push(Item { area, round: [[if kind == 2 { 0.0 } else { size / 2.0 }; 2]; 4], role: Role::Letter, what });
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
                text: frag.text,
                block: n,
                node: frag.node,
            });
            if own.glow > 0 {
                for shadow in self.sheet.more.glows[own.glow as usize - 1].iter().rev() {
                    let out = shadow.blur + shadow.x.abs().max(shadow.y.abs());
                    self.put(shrunk(&area, [-out; 4]), Role::Ground, What::Glow(run, faint(shadow.color.unwrap_or(own.color), opacity), [shadow.x, shadow.y, shadow.blur]));
                }
            }
            if own.lines > 0 {
                self.stripes(page, &frag, own.lines, (left, base), opacity, false, &mut stripes);
            }
            self.put(area, Role::Letter, What::Text(run));
            if own.lines > 0 {
                self.stripes(page, &frag, own.lines, (left, base), opacity, true, &mut stripes);
                // Lines that did not go on with this word have ended.
                stripes.retain(|one: &Open| one.end == left + frag.w);
            } else {
                stripes.clear();
            }
        }
        let mut kid = page.d.nodes[n as usize].first;
        while kid != NONE {
            self.node(page, kid, (cx, cy), link, opacity);
            kid = page.d.nodes[kid as usize].next;
        }
        if let Some(seams) = page.seams.get(&n).filter(|_| !s.unseen) {
            self.seams(seams, (ax, ay), opacity);
        }
        if cut {
            self.put(Rect { x: ax, y: ay, w: r.w, h: r.h }, Role::Ground, What::Uncut);
        }
    }
}
