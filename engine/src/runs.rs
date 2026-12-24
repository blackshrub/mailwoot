//! What a drawn band needs to keep. Most of a mail window is one colour, and most of the rest is black on white. macOS gives a view eight bytes
//! for each point of light, whatever is in it. Here a part of one colour takes nothing, gray takes one byte, and only the rest takes four.

/// Part of a band that is not just ground, in points of light. No two of a band lie over each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub from: usize,
    pub till: usize,
    pub top: usize,
    pub bottom: usize,
    /// The whole part has this colour, so there is nothing to keep of it.
    pub flat: Option<u32>,
    /// One byte says it all, and nothing shines through.
    pub gray: bool,
    pub solid: bool,
}

/// So many columns and rows are looked at together.
const CELL: usize = 32;
const DOWN: usize = 32;
/// macOS hands out memory in pieces of this size.
const PIECE: usize = 16 << 10;
/// What a part costs beside its own points of light. macOS needs about one piece for what it has to know about it. To make it and to send it to the
/// screen takes a trip into the system each, and that time is worth two more: a third fewer parts, for a few hundredths more memory.
const EACH: usize = 3 * PIECE;

impl Run {
    /// What macOS spends on it, about.
    fn cost(&self) -> usize {
        if self.flat.is_some() {
            return PIECE / 4;
        }
        ((self.till - self.from) * (self.bottom - self.top) * if self.gray { 1 } else { 4 }).next_multiple_of(PIECE) + EACH
    }

    /// The part that holds both.
    fn with(&self, other: &Self) -> Self {
        Self {
            from: self.from.min(other.from),
            till: self.till.max(other.till),
            top: self.top.min(other.top),
            bottom: self.bottom.max(other.bottom),
            flat: self.flat.filter(|_| self.flat == other.flat),
            gray: self.gray && other.gray,
            solid: self.solid && other.solid,
        }
    }

    fn meets(&self, other: &Self) -> bool {
        self.from < other.till && other.from < self.till && self.top < other.bottom && other.top < self.bottom
    }
}

fn neutral(color: u32) -> bool {
    (color ^ (color >> 8)) & 0xffff == 0 && color >> 24 == 255
}

/// The colour behind everything, or 0 for none, and the parts that differ from it. `pixels` are ARGB with rows of `wide`.
pub fn split(pixels: &[u32], wide: usize) -> (u32, Vec<Run>) {
    let wide = wide.max(1);
    let high = pixels.len() / wide;
    let mut cells: Vec<Run> = Vec::with_capacity(wide.div_ceil(CELL) * high.div_ceil(DOWN));
    for (n, rows) in pixels[..high * wide].chunks(DOWN * wide).enumerate() {
        let (top, bottom, first) = (n * DOWN, n * DOWN + rows.len() / wide, cells.len());
        cells.extend((0..wide).step_by(CELL).map(|from| {
            let one = rows[from];
            Run { from, till: (from + CELL).min(wide), top, bottom, flat: Some(one).filter(|one| one >> 24 == 255 || *one == 0), gray: neutral(one), solid: one >> 24 == 255 }
        }));
        for row in rows.chunks_exact(wide) {
            for (part, cell) in row.chunks(CELL).zip(&mut cells[first..]) {
                if let Some(color) = cell.flat {
                    if part.iter().fold(0, |all, one| all | (one ^ color)) == 0 {
                        continue;
                    }
                    cell.flat = None;
                }
                if cell.gray || cell.solid {
                    let tint = part.iter().fold(0, |all, one| all | (one ^ (one >> 8)) & 0xffff);
                    let clear = part.iter().fold(0, |all, one| all | !one >> 24);
                    cell.gray &= tint == 0 && clear == 0;
                    cell.solid &= clear == 0;
                }
            }
        }
    }
    // The ground is the colour of most of the parts that have only one. Where anything shines through there is none, because it would show.
    let mut colors: Vec<(u32, usize)> = vec![];
    if cells.iter().all(|cell| cell.solid) {
        for color in cells.iter().filter_map(|cell| cell.flat) {
            match colors.iter_mut().find(|one| one.0 == color) {
                Some(one) => one.1 += 1,
                None => colors.push((color, 1)),
            }
        }
    }
    let ground = colors.iter().max_by_key(|one| one.1).map_or(0, |one| one.0);
    // Side by side first, then what stands under each other and is just as wide.
    let mut runs: Vec<Run> = vec![];
    let mut above = 0..0;
    for row in cells.chunks(wide.div_ceil(CELL)) {
        let first = runs.len();
        for cell in row.iter().filter(|cell| cell.flat != Some(ground)) {
            match runs[first..].last_mut() {
                Some(last) if last.till == cell.from && alike(last, cell) => *last = last.with(cell),
                _ => runs.push(cell.clone()),
            }
        }
        let mut next = first;
        for n in first..runs.len() {
            let one = runs[n].clone();
            let same = above.clone().chain(0..0).find(|at: &usize| {
                let up = &runs[*at];
                up.bottom == one.top && up.from == one.from && up.till == one.till && alike(up, &one)
            });
            match same {
                Some(at) => runs[at] = runs[at].with(&one),
                None => {
                    runs[next] = one;
                    next += 1;
                }
            }
        }
        runs.truncate(next);
        above = 0..next;
    }
    // Two become one wherever that takes no more than both.
    loop {
        let mut best: Option<(usize, usize, usize)> = None;
        for a in 0..runs.len() {
            for b in a + 1..runs.len() {
                let both = runs[a].with(&runs[b]);
                let (now, then) = (runs[a].cost() + runs[b].cost(), both.cost());
                let less = now.saturating_sub(then);
                if then > now || best.is_some_and(|best| best.2 >= less) || (both.gray && !neutral(ground)) || (both.flat.is_some() && !tight(&runs[a], &runs[b], &both)) {
                    continue;
                }
                if runs.iter().enumerate().all(|(n, one)| n == a || n == b || !one.meets(&both)) {
                    best = Some((a, b, less));
                }
            }
        }
        let Some((a, b, _)) = best else { break };
        runs[a] = runs[a].with(&runs[b]);
        runs.swap_remove(b);
    }
    // What was put together holds some ground as well, and rows of nothing else at its edges can go.
    for run in runs.iter_mut().filter(|run| run.flat.is_none()) {
        run.solid &= ground >> 24 == 255;
        let empty = |y: usize| pixels[y * wide + run.from..y * wide + run.till].iter().fold(0, |all, one| all | (one ^ ground)) == 0;
        while run.top + 1 < run.bottom && empty(run.top) {
            run.top += 1;
        }
        while run.top + 1 < run.bottom && empty(run.bottom - 1) {
            run.bottom -= 1;
        }
    }
    (ground, runs)
}

/// Of one kind, so that putting them together changes nothing for either.
fn alike(a: &Run, b: &Run) -> bool {
    a.flat == b.flat && a.gray == b.gray && a.solid == b.solid
}

/// Whether both fill what holds both. Otherwise ground would get the colour of a part.
fn tight(a: &Run, b: &Run, both: &Run) -> bool {
    let size = |one: &Run| (one.till - one.from) * (one.bottom - one.top);
    size(a) + size(b) == size(both)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: u32 = 0xffff_ffff;
    const BEIGE: u32 = 0xfff3_efe6;

    /// Every point must come back from what is kept.
    fn check(pixels: &[u32], wide: usize) -> (u32, Vec<Run>) {
        let (ground, runs) = split(pixels, wide);
        let mut back = vec![ground; pixels.len()];
        for (n, run) in runs.iter().enumerate() {
            assert!(runs[..n].iter().all(|one| !one.meets(run)), "two lie over each other");
            assert!(run.solid || ground == 0, "the ground shines through");
            assert!(run.flat.is_none_or(|color| color >> 24 == 255), "a layer has a whole colour");
            for y in run.top..run.bottom {
                for x in run.from..run.till {
                    let one = pixels[y * wide + x];
                    back[y * wide + x] = run.flat.unwrap_or(if run.gray { 0xff00_0000 | (one & 255) * 0x01_0101 } else { one });
                    assert!(!run.solid || one >> 24 == 255);
                }
            }
        }
        assert!(back == pixels);
        (ground, runs)
    }

    fn fill(band: &mut [u32], wide: usize, (left, top, w, h): (usize, usize, usize, usize), color: impl Fn(usize, usize) -> u32) {
        for y in top..top + h {
            for x in left..left + w {
                band[y * wide + x] = color(x, y);
            }
        }
    }

    fn bytes(runs: &[Run]) -> usize {
        runs.iter().filter(|run| run.flat.is_none()).map(|run| (run.till - run.from) * (run.bottom - run.top) * if run.gray { 1 } else { 4 }).sum()
    }

    #[test]
    fn keeps_only_what_is_needed() {
        let wide = 20 * CELL + 7;
        let mut band = vec![WHITE; wide * 100];
        assert_eq!(check(&band, wide), (WHITE, vec![]));
        band[3 * wide + CELL + 6] = 0xff33_3333;
        band[9 * wide + 2 * CELL + 2] = 0xff00_0000;
        band[5 * wide + wide - 1] = 0xff12_93fd;
        let (_, runs) = check(&band, wide);
        // Two small parts cost more to make and to send than the ground between them costs to keep.
        assert_eq!(runs, [Run { from: CELL, till: wide, top: 3, bottom: 10, flat: None, gray: false, solid: true }]);
        // Black text stays apart from a colour far away, or each of its points would take four bytes.
        let wide = 64 * CELL;
        let mut band = vec![WHITE; wide * 256];
        fill(&mut band, wide, (CELL, 0, 20 * CELL, 256), |x, y| if (x / 3 + y / 5) % 3 == 0 { 0xff33_3333 } else { WHITE });
        band[5 * wide + wide - 1] = 0xff12_93fd;
        assert_eq!(check(&band, wide).1, [
            Run { from: CELL, till: 21 * CELL, top: 0, bottom: 256, flat: None, gray: true, solid: true },
            Run { from: 63 * CELL, till: wide, top: 5, bottom: 6, flat: None, gray: false, solid: true },
        ]);
        // On a tinted ground no part is gray, also not one with black text only.
        let mut chosen = vec![0xffdf_edf9; wide * 40];
        chosen[..CELL].fill(0xff00_0000);
        chosen[0] = 0xffdf_edf9;
        assert!(check(&chosen, wide).1.iter().all(|run| !run.gray));
        // Nothing behind it: the ground is empty, and black with an edge that shines through stays as it is.
        let mut clear = vec![0; wide * 4];
        clear[wide + 5] = 0x8000_0000;
        assert_eq!(check(&clear, wide), (0, vec![Run { from: 0, till: CELL, top: 1, bottom: 2, flat: None, gray: false, solid: false }]));
        // A ground that is half see-through counts as drawn.
        check(&vec![0x8010_1010; wide * 2], wide);
        assert_eq!(split(&[], 0), (0, vec![]));
    }

    /// A newsletter: beige at both sides, a white sheet with black text, and two pictures.
    #[test]
    fn a_newsletter_keeps_little_more_than_its_pictures() {
        let wide = 2112;
        let mut band = vec![WHITE; wide * 256];
        fill(&mut band, wide, (34, 0, 2044, 256), |_, _| BEIGE);
        fill(&mut band, wide, (450, 0, 1212, 256), |_, _| WHITE);
        fill(&mut band, wide, (470, 10, 536, 90), |x, y| 0xff00_0000 | (x * 7919 + y * 104_729) as u32 & 0xff_ffff);
        fill(&mut band, wide, (1080, 10, 536, 90), |x, y| 0xff00_0000 | (x * 31 + y * 977) as u32 & 0xff_ffff);
        fill(&mut band, wide, (470, 130, 500, 100), |x, y| if (x / 3 + y / 5) % 3 == 0 { 0xff33_3333 } else { WHITE });
        let (_, runs) = check(&band, wide);
        assert!(bytes(&runs) < 800_000, "{} bytes in {} parts", bytes(&runs), runs.len());
        assert!(runs.len() <= 16, "{} parts: {runs:?}", runs.len());
        assert!(runs.iter().any(|run| run.flat.is_some()));
    }

    /// Any drawing at all comes back as it was.
    #[test]
    fn every_drawing_comes_back() {
        let mut seed = 7_u64;
        let mut next = |most: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % most.max(1)
        };
        for round in 0..300 {
            let (wide, high) = (1 + next(700), 1 + next(200));
            let colors = [WHITE, BEIGE, 0xff00_0000, 0xff12_93fd, if round % 3 == 0 { 0 } else { WHITE }, if round % 5 == 0 { 0x4012_1212 } else { 0xff80_8080 }];
            let mut band = vec![colors[next(6)]; wide * high];
            for _ in 0..next(14) {
                let (left, top) = (next(wide), next(high));
                let (w, h, color, kind) = (1 + next(wide - left), 1 + next(high - top), colors[next(6)], next(3));
                fill(&mut band, wide, (left, top, w, h), |x, y| if kind == 0 && (x + y) % 3 > 0 { WHITE } else { color });
            }
            check(&band, wide);
        }
    }

    /// `cargo test --release -p engine --lib runs -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement"]
    fn how_fast() {
        let wide = 2112;
        let mut band = vec![WHITE; wide * 256];
        fill(&mut band, wide, (34, 0, 2044, 256), |_, _| BEIGE);
        fill(&mut band, wide, (450, 0, 1212, 256), |_, _| WHITE);
        fill(&mut band, wide, (470, 0, 1100, 256), |x, y| if (x / 3 + y / 5) % 3 == 0 && y % 40 < 26 && (x * 13 + y / 40 * 7) % 1200 < 1000 { 0xff33_3333 } else { WHITE });
        let start = std::time::Instant::now();
        let mut parts = 0;
        for _ in 0..200 {
            parts = split(std::hint::black_box(&band), wide).1.len();
        }
        println!("{:.3} ms a band, {parts} parts, {} KB", start.elapsed().as_secs_f64() * 5.0, bytes(&split(&band, wide).1) >> 10);
    }
}
