//! Where the rows of a list lie.
use crate::index::{FILES, Row};

/// A row without a preview, and what each line of it adds.
const BARE: f64 = 72.0;
pub const LINE: f64 = 18.0;
/// A row that has everything side by side.
pub const WIDE: f64 = 55.0;
const CARDS: f64 = 36.0;

/// Rows with attachment cards are higher, so this counts those before each row.
#[derive(Default)]
pub struct Heights {
    before: Vec<u32>,
    row: f64,
    cards: f64,
    /// Before this row there is room for a heading.
    parted: usize,
}

/// The room for a heading between two groups of rows.
pub const HEADING: f64 = 30.0;

impl Heights {
    /// `lines` of each mail are shown, or everything side by side without a number, and its files on cards or not.
    pub fn new(rows: &[Row], lines: Option<u8>, with_cards: bool) -> Self {
        let mut cards = 0;
        let mut before = Vec::with_capacity(rows.len() + 1);
        before.push(0);
        before.extend(rows.iter().map(|row| {
            cards += u32::from(row.flags & FILES != 0);
            cards
        }));
        Self { before, row: lines.map_or(WIDE, |lines| BARE + LINE * f64::from(lines)), cards: if with_cards { CARDS } else { 0.0 }, parted: usize::MAX }
    }

    /// With a heading before row `n`.
    pub fn parted(self, n: Option<usize>) -> Self {
        Self { parted: n.unwrap_or(usize::MAX), ..self }
    }

    /// Where the heading begins.
    pub fn heading(&self) -> Option<f64> {
        (self.parted < self.before.len()).then(|| self.top(self.parted) - HEADING)
    }

    pub fn top(&self, n: usize) -> f64 {
        self.bare(n) + if n >= self.parted { HEADING } else { 0.0 }
    }

    /// Where row `n` ends. The next one begins there, unless a heading stands between them.
    pub fn end(&self, n: usize) -> f64 {
        self.top(n) + self.bare(n + 1) - self.bare(n)
    }

    fn bare(&self, n: usize) -> f64 {
        n as f64 * self.row + f64::from(self.before.get(n).copied().unwrap_or(0)) * self.cards
    }

    /// The row at height `y`, or the nearest one.
    pub fn at(&self, y: f64) -> usize {
        let (mut low, mut high) = (0, self.before.len().saturating_sub(2));
        while low < high {
            let middle = (low + high).div_ceil(2);
            if self.top(middle) <= y { low = middle } else { high = middle - 1 }
        }
        low
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_height_belongs_to_the_row_that_covers_it() {
        let rows: Vec<Row> = (0..20_000).map(|n| Row { mail: n, count: 1, flags: if n * 7919 % 10 < 3 { FILES } else { 0 }, thread: n }).collect();
        let heights = Heights::new(&rows, Some(3), true);
        let mut top = 0.0;
        for (n, row) in rows.iter().enumerate() {
            assert_eq!(heights.top(n), top);
            assert_eq!(heights.at(top), n);
            top += if row.flags & FILES != 0 { 162.0 } else { 126.0 };
            assert_eq!(heights.at(top - 0.5), n);
        }
        assert_eq!(heights.top(rows.len()), top);
        assert_eq!((heights.at(-50.0), heights.at(top + 500.0)), (0, rows.len() - 1));
        let low = Heights::new(&rows, Some(0), false);
        assert_eq!((low.top(100), low.at(7_199.0)), (7_200.0, 99));
        let wide = Heights::new(&rows, None, true);
        // The first one has files.
        assert_eq!((wide.top(1), wide.top(2)), (91.0, 146.0));
        let parted = Heights::new(&rows, Some(3), true).parted(Some(1));
        assert_eq!([parted.top(0), parted.end(0), parted.heading().unwrap(), parted.top(1)], [0.0, heights.top(1), heights.top(1), heights.top(1) + HEADING]);
        assert_eq!([parted.end(1), parted.top(3)], [parted.top(2), heights.top(3) + HEADING]);
        assert_eq!([parted.at(heights.top(1) + 5.0), parted.at(heights.top(1) + HEADING)], [0, 1]);
        assert_eq!(heights.heading(), None);
        let empty = Heights::new(&[], Some(3), true);
        assert_eq!((empty.at(300.0), empty.top(0)), (0, 0.0));
    }
}
