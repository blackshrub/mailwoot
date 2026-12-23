//! What a browser draws around a box: frames and shadows, worked out as shapes that any painter can fill.
use super::layout::Rect;
use super::scene::{Item, Role, What};
use super::style::Color;

/// The kinds of lines, in the order in which one wins from another where two cells of a table share it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Stroke {
    None,
    Hidden,
    Inset,
    Groove,
    Outset,
    Ridge,
    Dotted,
    Dashed,
    Solid,
    Double,
    Wavy,
    /// Takes its room here and is drawn by the table around it.
    Held,
}

impl Stroke {
    pub fn of(word: &str) -> Option<Self> {
        Some(match word.to_ascii_lowercase().as_str() {
            "none" => Self::None,
            "hidden" => Self::Hidden,
            "inset" => Self::Inset,
            "groove" => Self::Groove,
            "outset" => Self::Outset,
            "ridge" => Self::Ridge,
            "dotted" => Self::Dotted,
            "dashed" => Self::Dashed,
            "solid" => Self::Solid,
            "double" => Self::Double,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shadow {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    /// Nothing is the colour of the letters.
    pub color: Option<Color>,
    pub inside: bool,
}

/// How far each corner is round, to the side and down.
pub type Round = [[f32; 2]; 4];
pub const SQUARE: Round = [[0.0; 2]; 4];

/// The corners as the box has room for them. All shrink together when two beside each other are longer than their side.
pub fn round(radius: [f32; 4], tall: Option<[f32; 4]>, w: f32, h: f32) -> Round {
    if radius == [0.0; 4] {
        return SQUARE;
    }
    let tall = tall.unwrap_or(radius);
    let part = |r: f32, side: f32| if r < 0.0 { -r * side } else { r };
    let mut all: Round = std::array::from_fn(|at| [part(radius[at], w), part(tall[at], h)]);
    let fits = |side: f32, a: f32, b: f32| if a + b > side { side.max(0.0) / (a + b) } else { 1.0 };
    let less = fits(w, all[0][0], all[1][0]).min(fits(w, all[3][0], all[2][0])).min(fits(h, all[0][1], all[3][1])).min(fits(h, all[1][1], all[2][1]));
    for one in &mut all {
        *one = if one[0] <= 0.0 || one[1] <= 0.0 { [0.0; 2] } else { [one[0] * less, one[1] * less] };
    }
    all
}

/// The corners of the box that lies this far inside.
pub fn within(round: &Round, edge: [f32; 4]) -> Round {
    let less = |r: [f32; 2], x: f32, y: f32| {
        let (a, b) = (r[0] - x, r[1] - y);
        if a > 0.0 && b > 0.0 { [a, b] } else { [0.0; 2] }
    };
    [less(round[0], edge[3], edge[0]), less(round[1], edge[1], edge[0]), less(round[2], edge[1], edge[2]), less(round[3], edge[3], edge[2])]
}

pub fn shrunk(area: &Rect, edge: [f32; 4]) -> Rect {
    Rect { x: area.x + edge[3], y: area.y + edge[0], w: (area.w - edge[1] - edge[3]).max(0.0), h: (area.h - edge[0] - edge[2]).max(0.0) }
}

/// A part of an outline. What it goes around an odd number of times is filled.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Move(f32, f32),
    Line(f32, f32),
    Curve([f32; 6]),
    Close,
}

type Dot = (f32, f32);
/// How far the handles of a curve stand from its ends so that it is a quarter of a circle.
const BEND: f32 = 0.552_284_8;

/// The curve of a corner, the way the clock goes, and where the sides would meet.
fn corner(area: &Rect, round: &Round, at: usize) -> [Dot; 4] {
    let [rx, ry] = round[at];
    let (l, t, r, b) = (area.x, area.y, area.x + area.w, area.y + area.h);
    let (kx, ky) = (rx * (1.0 - BEND), ry * (1.0 - BEND));
    match at {
        0 => [(l, t + ry), (l, t + ky), (l + kx, t), (l + rx, t)],
        1 => [(r - rx, t), (r - kx, t), (r, t + ky), (r, t + ry)],
        2 => [(r, b - ry), (r, b - ky), (r - kx, b), (r - rx, b)],
        _ => [(l + rx, b), (l + kx, b), (l, b - ky), (l, b - ry)],
    }
}

fn mix(a: Dot, b: Dot, t: f32) -> Dot {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// The two parts of a curve.
fn split(c: [Dot; 4], t: f32) -> ([Dot; 4], [Dot; 4]) {
    let (a, b, d) = (mix(c[0], c[1], t), mix(c[1], c[2], t), mix(c[2], c[3], t));
    let (e, f) = (mix(a, b, t), mix(b, d, t));
    let mid = mix(e, f, t);
    ([c[0], a, e, mid], [mid, f, d, c[3]])
}

/// The outline of a box, for painters that have no shape of their own for it.
pub fn outline(area: &Rect, round: &Round, out: &mut Vec<Step>) {
    for at in 0..4 {
        let c = corner(area, round, at);
        out.push(if at == 0 { Step::Move(c[0].0, c[0].1) } else { Step::Line(c[0].0, c[0].1) });
        if round[at][0] > 0.0 {
            out.push(Step::Curve([c[1].0, c[1].1, c[2].0, c[2].1, c[3].0, c[3].1]));
        }
    }
    out.push(Step::Close);
}

/// One side of a frame with round corners: it ends where the line between the outer and the inner corner cuts the curves.
fn part(area: &Rect, round: &Round, edge: [f32; 4], side: usize) -> Vec<Step> {
    let (inner, less) = (shrunk(area, edge), within(round, edge));
    let point = |area: &Rect, at: usize| (area.x + if at == 1 || at == 2 { area.w } else { 0.0 }, area.y + if at > 1 { area.h } else { 0.0 });
    let turn = |at: usize, c: [Dot; 4]| {
        let (o, i) = (point(area, at), point(&inner, at));
        let over = |dot: Dot| (i.0 - o.0) * (dot.1 - o.1) - (i.1 - o.1) * (dot.0 - o.0);
        let (first, last) = (over(c[0]), over(c[3]));
        if first == 0.0 || last == 0.0 || first.signum() == last.signum() {
            return if first.abs() <= last.abs() { 0.0 } else { 1.0 };
        }
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..20 {
            let mid = (low + high) / 2.0;
            if over(split(c, mid).0[3]).signum() == first.signum() { low = mid } else { high = mid }
        }
        low
    };
    let mut out = vec![];
    let mut push = |c: [Dot; 4]| {
        out.push(if out.is_empty() { Step::Move(c[0].0, c[0].1) } else { Step::Line(c[0].0, c[0].1) });
        out.push(Step::Curve([c[1].0, c[1].1, c[2].0, c[2].1, c[3].0, c[3].1]));
    };
    let ends = |area: &Rect, round: &Round| {
        let (a, b) = (side, (side + 1) % 4);
        let (first, last) = (corner(area, round, a), corner(area, round, b));
        (split(first, turn(a, first)).1, split(last, turn(b, last)).0)
    };
    let (a, b) = ends(area, round);
    push(a);
    push(b);
    let (a, b) = ends(&inner, &less);
    for mut one in [b, a] {
        one.reverse();
        push(one);
    }
    out.push(Step::Close);
    out
}

fn light(color: Color) -> f32 {
    let part = |at: usize| {
        let c = f32::from(color[at]) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * part(0) + 0.7152 * part(1) + 0.0722 * part(2)
}

/// The two colours that make a frame look sunk in or raised: of the sides in the shade, and of those in the light. As WebKit makes them.
fn relief(color: Color) -> (Color, Color) {
    let scaled = |color: Color, step: f32| {
        let most = f32::from(color[..3].iter().copied().max().unwrap_or(0)) / 255.0;
        if most == 0.0 {
            let grey = (step.max(0.0) * 255.0).round() as u8;
            return [grey, grey, grey, color[3]];
        }
        let by = (most + step).clamp(0.0, 1.0) / most;
        let part = |at: usize| (f32::from(color[at]) * by).round() as u8;
        [part(0), part(1), part(2), color[3]]
    };
    let bright = light(color);
    if bright <= 0.014_443_844 {
        let up = scaled(color, 0.33);
        return (up, scaled(up, 0.33));
    }
    (scaled(color, -0.33), if bright > 0.830_77 { color } else { scaled(color, 0.33) })
}

pub struct Frame {
    pub area: Rect,
    pub round: Round,
    pub edge: [f32; 4],
    pub line: [Stroke; 4],
    pub color: [Color; 4],
    /// How many dots the screen has for each point.
    pub dots: f32,
}

/// The pieces of a line along words, for a painter with so many dots to a point. `holes` are where letters cross it.
pub fn stripe(area: &Rect, how: Stroke, holes: &[(f32, f32)], scale: f32, mut put: impl FnMut(Rect)) {
    let thick = (area.h * scale).ceil().max(1.0) / scale;
    let (x, y) = ((area.x * scale).round() / scale, (area.y * scale).ceil() / scale);
    let mut piece = |from: f32, till: f32| {
        if till <= from {
            return;
        }
        let step = thick * if how == Stroke::Dashed { 2.0 } else { 1.0 };
        if matches!(how, Stroke::Dotted | Stroke::Dashed) && area.w < LONG {
            // The gaps are where they would be without the letters.
            let mut at = (from / (2.0 * step)).floor() * 2.0 * step;
            while at < till {
                let (a, b) = (at.max(from), (at + step).min(till));
                if b > a {
                    put(Rect { x: x + a, y, w: b - a, h: thick });
                }
                at += 2.0 * step;
            }
            return;
        }
        put(Rect { x: x + from, y, w: till - from, h: thick });
        if how == Stroke::Double {
            put(Rect { x: x + from, y: y + 2.0 * thick, w: till - from, h: thick });
        }
    };
    let mut from = 0.0f32;
    for (a, b) in holes {
        piece(from, a.min(area.w));
        from = from.max(*b);
    }
    piece(from, area.w);
}

/// How thick each of the two lines of a double one is.
fn third(edge: f32, dots: f32) -> f32 {
    (edge * dots / 3.0).floor().max(1.0) / dots
}

/// Longer lines than this have no gaps, because no window shows them whole.
const LONG: f32 = 20_000.0;

/// A straight line of short ones, as WebKit places them: both ends are always full, and the rest is even on both sides.
fn dashes(area: Rect, line: Stroke, color: Color, out: &mut Vec<Item>) {
    let level = area.w >= area.h;
    let (long, thick) = if level { (area.w, area.h) } else { (area.h, area.w) };
    let mut put = |from: f32, size: f32, what: What| {
        let area = if level { Rect { x: area.x + from, w: size, ..area } } else { Rect { y: area.y + from, h: size, ..area } };
        out.push(Item { area, round: SQUARE, role: Role::Frame, what });
    };
    let dotted = line == Stroke::Dotted;
    let end = if dotted { thick } else { (2.0 * thick).min(thick.max(long / 3.0)) };
    let rest = long - 2.0 * end;
    let step = if dotted { thick } else { (3.0 * thick).min(thick.max(rest / 3.0)) };
    if long > LONG || rest <= 0.0 {
        return put(0.0, long, What::Fill(color));
    }
    put(0.0, end, What::Fill(color));
    put(long - end, end, What::Fill(color));
    if rest <= step + 1.0 {
        return;
    }
    let count = (rest / step).floor();
    let over = rest - count * step;
    let phase = if count % 2.0 == 1.0 { step - over / 2.0 } else if over > 0.0 { step + step - (step + over) / 2.0 } else { step + step / 2.0 };
    put(end, rest, What::Dashes(color, step, phase));
}

pub fn frame(f: &Frame, out: &mut Vec<Item>) {
    let Frame { area, round, edge, line, color, dots } = *f;
    let has = |side: usize| edge[side] > 0.0 && color[side][3] > 0 && line[side] != Stroke::Held;
    if area.w <= 0.0 || area.h <= 0.0 || !(0..4).any(has) {
        return;
    }
    let same = (1..4).all(|side| (edge[side], line[side], color[side]) == (edge[0], line[0], color[0]));
    let mut put = |area: Rect, round: Round, what: What| out.push(Item { area, round, role: Role::Frame, what });
    let straight = round == SQUARE;
    if same && !straight {
        match line[0] {
            Stroke::Solid => return put(area, round, What::Edge(edge[0], color[0], None)),
            Stroke::Double if edge[0] * dots >= 3.0 => {
                let thin = third(edge[0], dots);
                put(area, round, What::Edge(thin, color[0], None));
                let gap = [edge[0] - thin; 4];
                return put(shrunk(&area, gap), within(&round, gap), What::Edge(thin, color[0], None));
            }
            Stroke::Dotted | Stroke::Dashed => {
                // One line all the way round, whose gaps grow a little so that it ends as it began.
                let mid = (shrunk(&area, [edge[0] / 2.0; 4]), within(&round, [edge[0] / 2.0; 4]));
                let long: f32 = 2.0 * (mid.0.w + mid.0.h) - mid.1.iter().map(|r| r[0] + r[1] - std::f32::consts::FRAC_PI_2 * (r[0] * r[1]).sqrt()).sum::<f32>();
                let dash = edge[0] * if line[0] == Stroke::Dashed { 3.0 } else { 1.0 };
                let mut count = (long / dash).floor();
                if count < 4.0 || long > LONG {
                    return put(area, round, What::Edge(edge[0], color[0], None));
                }
                count -= count % 2.0;
                return put(area, round, What::Edge(edge[0], color[0], Some([dash, (long - dash * count / 2.0) / (count / 2.0)])));
            }
            _ => {}
        }
    }
    let flat = |side: usize| !has(side) || matches!(line[side], Stroke::Solid | Stroke::Double | Stroke::Dotted | Stroke::Dashed);
    let first = (0..4).find(|side| has(*side)).unwrap_or(0);
    let alike = |side: usize| !has(side) || (line[side], color[side]) == (line[first], color[first]);
    if !straight && (0..4).all(alike) && flat(first) {
        let mut steps = vec![];
        outline(&area, &round, &mut steps);
        outline(&shrunk(&area, edge), &within(&round, edge), &mut steps);
        return put(area, round, What::Shape(color[first], steps));
    }
    // The upper and lower side take the corners when all are alike, so that no seam shows.
    let whole = straight && (0..4).all(|side| !has(side) || line[side] == Stroke::Solid && color[side] == color[first]);
    for side in (0..4).filter(|side| has(*side)) {
        let bar = match side {
            0 => Rect { h: edge[0], ..area },
            1 => Rect { x: area.x + area.w - edge[1], w: edge[1], ..area },
            2 => Rect { y: area.y + area.h - edge[2], h: edge[2], ..area },
            _ => Rect { w: edge[3], ..area },
        };
        if straight && matches!(line[side], Stroke::Dotted | Stroke::Dashed) {
            dashes(bar, line[side], color[side], out);
            continue;
        }
        let mut put = |area: Rect, what: What| out.push(Item { area, round: SQUARE, role: Role::Frame, what });
        let across = [edge[(side + 3) % 4], edge[(side + 1) % 4]];
        if whole || line[side] == Stroke::Solid && across == [0.0; 2] && straight {
            let bar = if whole && side % 2 == 1 { Rect { y: bar.y + edge[0], h: bar.h - edge[0] - edge[2], ..bar } } else { bar };
            if bar.w > 0.0 && bar.h > 0.0 {
                put(bar, What::Fill(color[side]));
            }
            continue;
        }
        let (dark, bright) = relief(color[side]);
        let sunk = |sunk: bool| if sunk == (side == 0 || side == 3) { dark } else { bright };
        // Each band from where to where in the thickness, and its colour.
        let half = |a: Color, b: Color| vec![(0.0, 0.5, a), (0.5, 1.0, b)];
        let bands = match line[side] {
            Stroke::Inset => vec![(0.0, 1.0, sunk(true))],
            Stroke::Outset => vec![(0.0, 1.0, sunk(false))],
            Stroke::Groove if edge[side] * dots >= 2.0 => half(sunk(true), sunk(false)),
            Stroke::Ridge if edge[side] * dots >= 2.0 => half(sunk(false), sunk(true)),
            Stroke::Double if edge[side] * dots >= 3.0 => {
                let thin = third(edge[side], dots) / edge[side];
                vec![(0.0, thin, color[side]), (1.0 - thin, 1.0, color[side])]
            }
            _ => vec![(0.0, 1.0, color[side])],
        };
        for (from, till, color) in bands {
            let off = edge.map(|one| one * from);
            put(bar, What::Shape(color, part(&shrunk(&area, off), &within(&round, off), edge.map(|one| one * (till - from)), side)));
        }
    }
}

/// How much of a bell curve lies before `x`, which is counted in its widths.
fn before(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.231_641_9 * x.abs());
    let tail = 0.398_942_3 * (-x * x / 2.0).exp() * t * (0.319_381_53 + t * (-0.356_563_78 + t * (1.781_477_9 + t * (-1.821_255_9 + t * 1.330_274_4))));
    if x > 0.0 { 1.0 - tail } else { tail }
}

/// How dark a shadow is at each dot, in rows. Its middle can be drawn out to any size, so it is only as large as its corners need.
#[derive(Clone, PartialEq, Debug)]
pub struct Shade {
    pub wide: usize,
    pub high: usize,
    pub dots: Vec<u8>,
    /// How many dots there are for a point.
    pub scale: f32,
    /// How far it reaches out of the box, in points.
    pub out: f32,
    /// Where the row and the column are that can be drawn out, in dots. Nothing when the box is too small for that.
    pub long: (Option<usize>, Option<usize>),
}

/// The largest shade, in dots.
const DOTS: usize = 1 << 20;

/// How far a blurred edge is seen. It is a number of whole dots, however few of them there are.
pub fn reach(blur: f32) -> f32 {
    (blur * 0.375).ceil() * 4.0
}

/// The blurred picture of a box, or with `inside` of what is around it. `blur` is the number of CSS, which is twice the width of the bell curve.
pub fn shade(w: f32, h: f32, round: &Round, blur: f32, inside: bool) -> Shade {
    let width = blur / 2.0;
    let out = reach(blur);
    let keep = |axis: usize| (round.iter().map(|r| r[axis]).fold(out, f32::max) / 4.0).ceil() * 8.0 + 4.0;
    let (bw, bh) = (w.min(keep(0)), h.min(keep(1)));
    // The more it is blurred, the fewer dots show it as well. Halves and doubles keep its parts on whole dots of the screen.
    let mut scale = if width < 3.0 { 2.0 } else if width < 8.0 { 1.0 } else if width < 16.0 { 0.5 } else { 0.25 };
    let dots = |scale: f32| (((bw + 2.0 * out) * scale).ceil() as usize, ((bh + 2.0 * out) * scale).ceil() as usize);
    while dots(scale).0 * dots(scale).1 > DOTS {
        scale /= 2.0;
    }
    let (wide, high) = dots(scale);
    let at = |dot: usize| (dot as f32 + 0.5) / scale - out;
    // How far the sides are moved in at each height.
    let side = |r: [f32; 2], y: f32| if y < r[1] { r[0] - r[0] * (1.0 - ((r[1] - y) / r[1]).powi(2)).max(0.0).sqrt() } else { 0.0 };
    let ends = |y: f32| (side(round[0], y).max(side(round[3], bh - y)), bw - side(round[1], y).max(side(round[2], bh - y)));
    let rows = (bh * scale).ceil().max(1.0) as usize;
    let mut sum = vec![0.0f32; wide * high];
    let mut row = if bw > 0.0 && bh > 0.0 { 0 } else { rows };
    while row < rows {
        let here = ends((row as f32 + 0.5) / scale);
        let mut end = row + 1;
        while end < rows && ends((end as f32 + 0.5) / scale) == here {
            end += 1;
        }
        let line: Vec<f32> = (0..wide).map(|x| (before((at(x) - here.0) / width) - before((at(x) - here.1) / width)).max(0.0)).collect();
        let (top, low) = (row as f32 / scale, (end as f32 / scale).min(bh));
        for (y, to) in sum.chunks_exact_mut(wide).enumerate() {
            let part = before((at(y) - top) / width) - before((at(y) - low) / width);
            if part > 0.0005 {
                to.iter_mut().zip(&line).for_each(|(to, one)| *to += part * one);
            }
        }
        row = end;
    }
    let middle = |box_: f32, full: f32| (box_ < full).then_some(((out + box_ / 2.0) * scale) as usize);
    Shade { wide, high, dots: sum.into_iter().map(|one| ((if inside { 1.0 - one.min(1.0) } else { one.min(1.0) }) * 255.0).round() as u8).collect(), scale, out, long: (middle(bw, w), middle(bh, h)) }
}

/// The parts of a shade: where each stands in it, in dots, and where it goes. `area` is the box itself.
pub fn pieces(shade: &Shade, area: &Rect) -> Vec<(Rect, Rect)> {
    let cuts = |long: Option<usize>, dots: usize, from: f32, size: f32| -> Vec<(f32, f32, f32, f32)> {
        let (start, full) = (from - shade.out, size + 2.0 * shade.out);
        let Some(at) = long else { return vec![(0.0, dots as f32, start, dots as f32 / shade.scale)] };
        let (first, last) = (at as f32 / shade.scale, (dots - at - 1) as f32 / shade.scale);
        vec![(0.0, at as f32, start, first), (at as f32, 1.0, start + first, full - first - last), (at as f32 + 1.0, (dots - at - 1) as f32, start + full - last, last)]
    };
    let across = cuts(shade.long.0, shade.wide, area.x, area.w);
    let down = cuts(shade.long.1, shade.high, area.y, area.h);
    down.iter().flat_map(|y| across.iter().map(move |x| (Rect { x: x.0, y: y.0, w: x.1, h: y.1 }, Rect { x: x.2, y: y.2, w: x.3, h: y.3 }))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Rect = Rect { x: 0.0, y: 0.0, w: 216.0, h: 56.0 };

    fn drawn(edge: [f32; 4], line: [Stroke; 4], color: [Color; 4], radius: f32) -> Vec<Item> {
        let mut out = vec![];
        frame(&Frame { area: BOX, round: round([radius; 4], None, BOX.w, BOX.h), edge, line, color, dots: 1.0 }, &mut out);
        out
    }

    #[test]
    fn corners_shrink_together() {
        assert_eq!(round([100.0; 4], None, 200.0, 40.0), [[20.0; 2]; 4]);
        assert_eq!(round([20.0, 20.0, 0.0, 0.0], None, 200.0, 30.0)[0], [20.0; 2]);
        assert_eq!(round([-0.5; 4], None, 200.0, 40.0), [[100.0, 20.0]; 4]);
    }

    #[test]
    fn frames_have_the_colours_and_gaps_of_webkit() {
        // Read from the dots of WebKit.
        for (color, dark, bright) in [([0; 3], [84; 3], [168; 3]), ([128; 3], [44; 3], [212; 3]), ([48; 3], [0; 3], [132; 3]), ([255; 3], [171; 3], [255; 3]), ([0, 51, 102], [0, 9, 18], [0, 93, 186])] {
            let full = |c: [u8; 3]| [c[0], c[1], c[2], 255];
            assert_eq!(relief(full(color)), (full(dark), full(bright)), "{color:?}");
        }
        let one = [0, 102, 204, 255];
        let dashed = drawn([8.0; 4], [Stroke::Dashed; 4], [one; 4], 0.0);
        assert!(matches!(dashed[2].what, What::Dashes(_, step, phase) if (step, phase) == (24.0, 16.0)), "{:?}", dashed[2]);
        assert_eq!((dashed[0].area.w, dashed.len()), (16.0, 12));
        assert_eq!(drawn([1.0; 4], [Stroke::Solid; 4], [one; 4], 0.0).len(), 4);
        assert!(matches!(drawn([1.0; 4], [Stroke::Solid; 4], [one; 4], 9.0)[..], [Item { what: What::Edge(..), .. }]));
        assert!(matches!(drawn([0.0, 0.0, 0.0, 4.0], [Stroke::Solid; 4], [one; 4], 9.0)[..], [Item { what: What::Shape(..), .. }]));
    }

    #[test]
    fn a_shadow_fades_as_in_webkit() {
        let shade = shade(100.0, 60.0, &SQUARE, 20.0, false);
        let (middle, high) = (shade.wide / 2, 30.0 + shade.out);
        // From the edge of the box outwards, five points each.
        let seen: Vec<_> = (0..5).map(|out| 255 - shade.dots[((high - 30.0 - 0.5 - out as f32 * 5.0) * shade.scale) as usize * shade.wide + middle]).collect();
        for (mine, theirs) in seen.iter().zip([133, 181, 219, 241, 251]) {
            assert!(mine.abs_diff(theirs) < 9, "{seen:?}");
        }
        let parts = pieces(&super::shade(400.0, 300.0, &[[8.0; 2]; 4], 10.0, false), &Rect { x: 0.0, y: 0.0, w: 400.0, h: 300.0 });
        assert_eq!((parts.len(), parts[4].1.w > 300.0), (9, true));
        assert_eq!(parts.iter().map(|(_, to)| to.w * to.h).sum::<f32>(), 432.0 * 332.0);
    }
}
