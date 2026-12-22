//! Where the rows of a list lie.
use crate::index::{FILES, Row};

pub const ROW: f64 = 126.0;
const CARDS: f64 = 40.0;

/// Rows with attachment cards are higher, so this counts those before each row.
#[derive(Default)]
pub struct Heights(Vec<u32>);

impl Heights {
    pub fn new(rows: &[Row]) -> Self {
        let mut cards = 0;
        let mut before = Vec::with_capacity(rows.len() + 1);
        before.push(0);
        before.extend(rows.iter().map(|row| {
            cards += u32::from(row.flags & FILES != 0);
            cards
        }));
        Self(before)
    }

    pub fn top(&self, n: usize) -> f64 {
        n as f64 * ROW + f64::from(self.0.get(n).copied().unwrap_or(0)) * CARDS
    }

    /// The row at height `y`, or the nearest one.
    pub fn at(&self, y: f64) -> usize {
        let (mut low, mut high) = (0, self.0.len().saturating_sub(2));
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
        let heights = Heights::new(&rows);
        let mut top = 0.0;
        for (n, row) in rows.iter().enumerate() {
            assert_eq!(heights.top(n), top);
            assert_eq!(heights.at(top), n);
            top += if row.flags & FILES != 0 { 166.0 } else { 126.0 };
            assert_eq!(heights.at(top - 0.5), n);
        }
        assert_eq!(heights.top(rows.len()), top);
        assert_eq!((heights.at(-50.0), heights.at(top + 500.0)), (0, rows.len() - 1));
        let empty = Heights::new(&[]);
        assert_eq!((empty.at(300.0), empty.top(0)), (0, 0.0));
    }
}
