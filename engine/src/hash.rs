//! A short hash for our own keys. The one of the standard library also guards against keys made up to collide, which costs more than the
//! rest of the lookup.
use std::hash::{BuildHasherDefault, Hasher};

pub type Quick = BuildHasherDefault<Hash>;

#[derive(Default)]
pub struct Hash(u64);

impl Hasher for Hash {
    /// The table looks at the low bits, and multiplying mixes the high ones best.
    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write(&mut self, bytes: &[u8]) {
        let (eights, rest) = bytes.as_chunks();
        eights.iter().for_each(|eight| self.write_u64(u64::from_le_bytes(*eight)));
        if !rest.is_empty() {
            self.write_u64(rest.iter().rev().fold(0, |all, byte| all << 8 | u64::from(*byte)));
        }
    }
}
