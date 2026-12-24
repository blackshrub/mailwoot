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

    /// Does something with each number, rising.
    #[inline]
    pub fn each(&self, mut f: impl FnMut(u32)) {
        for (n, word) in self.0.iter().enumerate() {
            let mut left = *word;
            while left != 0 {
                f(n as u32 * 64 + left.trailing_zeros());
                left &= left - 1;
            }
        }
    }

    /// The numbers for which `test` says 1. It answers for up to 64 at once, from the one that it is given, so that the processor can look at many together.
    pub fn of(len: usize, test: impl Fn(usize, &mut [u8; 64])) -> Self {
        let mut yes = [0; 64];
        Self((0..len).step_by(64).map(|from| {
            yes.fill(0);
            test(from, &mut yes);
            // The multiplication brings the lowest bits of eight bytes together in the highest byte.
            yes.as_chunks::<8>().0.iter().rev().fold(0, |all, eight| all << 8 | u64::from_le_bytes(*eight).wrapping_mul(0x0102_0408_1020_4080) >> 56)
        }).collect())
    }

    pub fn count(&self) -> usize {
        self.0.iter().map(|word| word.count_ones() as usize).sum()
    }
}
