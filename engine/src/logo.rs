//! Whose logo a picture is. The app learns the first picture in the mails of places that the person knows, as a print of 64 bits, so that the mail
//! of a stranger with the same logo can be told. The prints stay on this Mac.
use std::path::PathBuf;

/// A picture as small as this has room for the print: nine dots across and eight down.
pub const WIDE: usize = 9;
pub const HIGH: usize = 8;

/// After so many mails a logo belongs to a place.
const SURE: u32 = 2;
const MOST: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Print {
    bits: u64,
    /// Ten times its width by its height.
    form: u32,
}

/// `gray` is the picture in `WIDE` by `HIGH` dots on a white ground, `size` how large it is in the mail. `None` when it is too small or too plain to
/// belong to anybody.
pub fn print(gray: &[u8; WIDE * HIGH], size: (f32, f32)) -> Option<Print> {
    if size.0 <= 24.0 || size.1 <= 12.0 {
        return None;
    }
    let bits = (0..HIGH * (WIDE - 1)).fold(0_u64, |bits, n| {
        let at = n / (WIDE - 1) * WIDE + n % (WIDE - 1);
        bits << 1 | u64::from(gray[at + 1] > gray[at].saturating_add(3))
    });
    (6..=48).contains(&bits.count_ones()).then_some(Print { bits, form: (size.0 / size.1 * 10.0) as u32 })
}

impl Print {
    /// Whether both are the same picture, perhaps in another size.
    fn is(self, other: Self) -> bool {
        let far = (self.bits ^ other.bits).count_ones();
        far <= 6 && far * 5 <= self.bits.count_ones().max(other.bits.count_ones()) && self.form.abs_diff(other.form) * 8 <= self.form.max(other.form).max(8)
    }
}

#[derive(Default)]
pub struct Logos {
    file: PathBuf,
    all: Vec<(Print, String, u32)>,
}

impl Logos {
    pub fn open(file: PathBuf) -> Self {
        let read = |line: &str| {
            let mut parts = line.split(' ');
            let bits = u64::from_str_radix(parts.next()?, 16).ok()?;
            Some((Print { bits, form: parts.next()?.parse().ok()? }, parts.next()?.to_string(), parts.next()?.parse().ok()?))
        };
        let all = std::fs::read_to_string(&file).unwrap_or_default().lines().filter_map(read).collect();
        Self { file, all }
    }

    /// A mail that surely comes from this place shows this picture first. Gives what has to be written to the file, if anything is new.
    pub fn learn(&mut self, print: Print, place: &str) -> Option<(PathBuf, String)> {
        match self.all.iter_mut().find(|(one, its, _)| one.is(print) && its == place) {
            Some((_, _, count)) if *count >= SURE => return None,
            Some((_, _, count)) => *count += 1,
            None => {
                if self.all.len() >= MOST {
                    self.all.remove(0);
                }
                self.all.push((print, place.into(), 1));
            }
        }
        let text = self.all.iter().map(|(one, place, count)| format!("{:016x} {} {place} {count}\n", one.bits, one.form)).collect();
        Some((self.file.clone(), text))
    }

    /// The place that this logo belongs to, when that is another one. A picture that several places use, such as the sign of a service that sends mail
    /// for them, belongs to nobody.
    pub fn whose(&self, print: Print, place: &str) -> Option<&str> {
        let mut found: Vec<_> = self.all.iter().filter(|(one, ..)| one.is(print)).collect();
        found.dedup_by(|a, b| a.1 == b.1);
        match found[..] {
            [(_, its, count)] if its != place && *count >= SURE => Some(its),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sign made of a few boxes on white, drawn at a size and brought down to the print.
    fn sign(boxes: &[(usize, usize, usize, usize)], light: u8, size: (f32, f32)) -> Option<Print> {
        let mut gray = [255; WIDE * HIGH];
        for (x, y, w, h) in boxes {
            for at in 0..w * h {
                gray[(y + at / w) * WIDE + x + at % w] = light;
            }
        }
        print(&gray, size)
    }

    #[test]
    fn knows_whose_logo_a_picture_is() {
        let bank = [(0, 1, 2, 6), (3, 2, 1, 4), (5, 1, 1, 6), (7, 3, 1, 3)];
        let shop = [(1, 0, 1, 8), (4, 0, 2, 3), (4, 5, 2, 3), (7, 2, 1, 2)];
        let dir = std::env::temp_dir().join(format!("mail-logos-{}", std::process::id()));
        let mut logos = Logos::open(dir.clone());
        let (one, other) = (sign(&bank, 20, (180.0, 60.0)).unwrap(), sign(&shop, 60, (180.0, 60.0)).unwrap());
        assert!(!one.is(other));
        let (_, text) = logos.learn(one, "harborbank.example").unwrap();
        std::fs::write(&dir, text).unwrap();
        assert_eq!(logos.whose(one, "elsewhere.example"), None, "one mail says too little");
        let (_, text) = logos.learn(sign(&bank, 25, (181.0, 60.0)).unwrap(), "harborbank.example").unwrap();
        std::fs::write(&dir, text).unwrap();
        assert!(logos.learn(one, "harborbank.example").is_none(), "nothing new to write");
        // Twice as large and a little lighter, after the next start of the program.
        let logos = Logos::open(dir.clone());
        let copy = sign(&bank, 40, (360.0, 120.0)).unwrap();
        assert_eq!(logos.whose(copy, "elsewhere.example"), Some("harborbank.example"));
        assert_eq!(logos.whose(copy, "harborbank.example"), None);
        assert_eq!(logos.whose(other, "elsewhere.example"), None);
        // A picture that two places use says nothing.
        let mut logos = logos;
        logos.learn(one, "shop.example");
        assert_eq!(logos.whose(copy, "elsewhere.example"), None);
        let _ = std::fs::remove_file(dir);
    }

    #[test]
    fn leaves_out_what_belongs_to_nobody() {
        assert_eq!(sign(&[(0, 0, 9, 8)], 200, (600.0, 200.0)), None, "one colour");
        assert_eq!(sign(&[(0, 1, 2, 6), (3, 2, 1, 4)], 20, (16.0, 16.0)), None, "a small sign beside a link");
        assert_eq!(sign(&[(2, 2, 1, 1)], 20, (300.0, 100.0)), None, "almost empty");
    }
}
