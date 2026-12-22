//! One bit for each mail, by its number in the store.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Bits(Vec<u64>);

impl Bits {
    pub fn new(len: usize) -> Self {
        Self(vec![0; len.div_ceil(64)])
    }

    /// Numbers beyond the length are left out: a word index may know mails that the list does not have yet.
    #[inline]
    pub fn set(&mut self, n: u32) {
        if let Some(word) = self.0.get_mut(n as usize >> 6) {
            *word |= 1 << (n & 63);
        }
    }

    #[inline]
    pub fn has(&self, n: u32) -> bool {
        self.0.get(n as usize >> 6).is_some_and(|word| word >> (n & 63) & 1 == 1)
    }

    pub fn and(&mut self, other: &Self) {
        self.0.iter_mut().zip(&other.0).for_each(|(a, b)| *a &= b);
    }

    pub fn or(&mut self, other: &Self) {
        self.0.iter_mut().zip(&other.0).for_each(|(a, b)| *a |= b);
    }

    pub fn count(&self) -> usize {
        self.0.iter().map(|word| word.count_ones() as usize).sum()
    }
}
