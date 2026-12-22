//! What a drawn band needs to keep. Most of a mail window is one colour, and most of the rest is black on white. macOS gives a view eight bytes
//! for each point of light, whatever is in it. Here one colour takes nothing, gray takes one byte, and only the rest takes four.

/// Part of a band that is not just ground, in points of light.
#[derive(Debug, PartialEq)]
pub struct Run {
    pub from: usize,
    pub till: usize,
    pub top: usize,
    pub bottom: usize,
    /// One byte says it all, and nothing shines through.
    pub gray: bool,
    pub solid: bool,
}

/// So many columns are looked at together.
const CELL: usize = 64;

/// The colour behind everything, and the parts that differ from it. `pixels` are ARGB with rows of `wide`.
pub fn split(pixels: &[u32], wide: usize) -> (u32, Vec<Run>) {
    // A ground that is half see-through cannot be told apart from what was drawn on it.
    let ground = pixels.first().copied().filter(|first| first >> 24 == 255).unwrap_or(0);
    let mut cells: Vec<Option<Run>> = (0..wide.div_ceil(CELL)).map(|_| None).collect();
    for (y, row) in pixels.chunks_exact(wide.max(1)).enumerate() {
        for (n, part) in row.chunks(CELL).enumerate() {
            if part.iter().fold(0, |all, one| all | (one ^ ground)) == 0 {
                continue;
            }
            let tint = part.iter().fold(0, |all, one| all | (one ^ (one >> 8)) & 0xffff);
            let clear = part.iter().fold(0, |all, one| all | !one >> 24);
            let cell = cells[n].get_or_insert(Run { from: n * CELL, till: n * CELL + part.len(), top: y, bottom: y, gray: true, solid: true });
            cell.bottom = y + 1;
            cell.gray &= tint == 0 && clear == 0;
            cell.solid &= clear == 0;
        }
    }
    let mut runs: Vec<Run> = vec![];
    for cell in cells.into_iter().flatten() {
        match runs.last_mut() {
            Some(last) if last.till == cell.from && last.gray == cell.gray => {
                (last.till, last.top, last.bottom) = (cell.till, last.top.min(cell.top), last.bottom.max(cell.bottom));
                last.solid &= cell.solid;
            }
            _ => runs.push(cell),
        }
    }
    // The rows that one cell left out show the ground, which has to fit the kind of the run.
    let (tinted, clear) = ((ground ^ (ground >> 8)) & 0xffff != 0, ground >> 24 != 255);
    for run in &mut runs {
        run.gray &= !tinted && !clear;
        run.solid &= !clear;
    }
    (ground, runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: u32 = 0xffff_ffff;

    /// Every point must come back from what is kept.
    fn check(pixels: &[u32], wide: usize) -> (u32, Vec<Run>) {
        let (ground, runs) = split(pixels, wide);
        let mut back = vec![ground; pixels.len()];
        for run in &runs {
            for y in run.top..run.bottom {
                for x in run.from..run.till {
                    let one = pixels[y * wide + x];
                    back[y * wide + x] = if run.gray { 0xff00_0000 | (one & 255) * 0x01_0101 } else { one };
                    assert!(!run.solid || one >> 24 == 255);
                }
            }
        }
        assert!(back == pixels);
        (ground, runs)
    }

    #[test]
    fn keeps_only_what_is_needed() {
        let wide = 5 * CELL + 7;
        let mut band = vec![WHITE; wide * 40];
        assert_eq!(check(&band, wide), (WHITE, vec![]));
        band[3 * wide + 70] = 0xff33_3333;
        band[9 * wide + 130] = 0xff00_0000;
        band[5 * wide + wide - 1] = 0xff12_93fd;
        let (_, runs) = check(&band, wide);
        assert_eq!(runs, [
            Run { from: CELL, till: 3 * CELL, top: 3, bottom: 10, gray: true, solid: true },
            Run { from: 5 * CELL, till: wide, top: 5, bottom: 6, gray: false, solid: true },
        ]);
        // On a tinted ground no part is gray, also not one with black text only.
        let mut chosen = vec![0xffdf_edf9; wide * 40];
        chosen[..CELL].fill(0xff00_0000);
        chosen[0] = 0xffdf_edf9;
        assert!(check(&chosen, wide).1.iter().all(|run| !run.gray));
        // Nothing behind it: the ground is empty, and black with an edge that shines through stays as it is.
        let mut clear = vec![0; wide * 4];
        clear[wide + 5] = 0x8000_0000;
        assert_eq!(check(&clear, wide), (0, vec![Run { from: 0, till: CELL, top: 1, bottom: 2, gray: false, solid: false }]));
        // A ground that is half see-through counts as drawn.
        check(&vec![0x8010_1010; wide * 2], wide);
        assert_eq!(split(&[], 0), (0, vec![]));
    }
}
