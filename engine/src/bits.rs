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

    /// The same for bits that lie in a file. The lowest bit of the first byte is mail `from`, which is a multiple of 64.
    pub fn or_bytes(&mut self, from: u32, bytes: &[u8]) {
        let (eights, rest) = bytes.as_chunks::<8>();
        let own = self.0.get_mut(from as usize / 64..).unwrap_or_default();
        own.iter_mut().zip(eights).for_each(|(a, b)| *a |= u64::from_le_bytes(*b));
        if let Some(last) = own.get_mut(eights.len()) {
            rest.iter().enumerate().for_each(|(n, byte)| *last |= u64::from(*byte) << (8 * n));
        }
    }

    pub fn count(&self) -> usize {
        self.0.iter().map(|word| word.count_ones() as usize).sum()
    }
}
