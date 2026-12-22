//! Where the rows of the list lie.
use crate::sample::{CONVERSATIONS, has_files};

pub const ROW: f64 = 126.0;
const CARDS: f64 = 40.0;

/// Where each row lies. Rows with attachment cards are higher, so the index counts those before each row.
pub struct Places(Vec<u32>);

impl Places {
    pub fn new() -> Self {
        let mut cards = 0;
        Self((0..=CONVERSATIONS).map(|n| { let before = cards; cards += u32::from(has_files(n)); before }).collect())
    }

    pub fn top(&self, n: usize) -> f64 {
        n as f64 * ROW + f64::from(self.0[n]) * CARDS
    }

    /// The row at height `y`, or the nearest one.
    pub fn at(&self, y: f64) -> usize {
        let (mut low, mut high) = (0, CONVERSATIONS - 1);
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
        let places = Places::new();
        let mut top = 0.0;
        for n in 0..CONVERSATIONS {
            assert_eq!(places.top(n), top);
            assert_eq!(places.at(top), n);
            top += if has_files(n) { 166.0 } else { 126.0 };
            assert_eq!(places.at(top - 0.5), n);
        }
        assert_eq!(places.top(CONVERSATIONS), top);
        assert_eq!((places.at(-50.0), places.at(top + 500.0)), (0, CONVERSATIONS - 1));
    }
}
