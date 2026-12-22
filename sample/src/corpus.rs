//! Invented mail whose words follow the spread of real language: few very common words, a very long tail, and many numbers seen once.
pub struct Rng(pub u64);
impl Rng {
    pub fn number(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ z >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ z >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ z >> 31
    }
    pub fn unit(&mut self) -> f64 { (self.number() >> 11) as f64 / (1u64 << 53) as f64 }
    pub fn below(&mut self, n: usize) -> usize { (self.number() % n as u64) as usize }
}
pub struct Words { pub list: Vec<String>, sums: Vec<f64> }
impl Words {
    pub fn new(count: usize) -> Self {
        let (a, b) = (["b","c","d","g","h","j","k","l","m","n","p","r","s","t","w","y","","ng","pr","tr","st","kr"], ["a","i","u","e","o","a","an","en","in","ar","er","as"]);
        let mut rng = Rng(7);
        let mut seen = std::collections::HashSet::new();
        let mut list = vec![];
        while list.len() < count {
            // common words are short
            let parts = 1 + rng.below(2) + usize::from(list.len() > 60) + usize::from(list.len() > 3000) * rng.below(3);
            let w: String = (0..parts).map(|_| format!("{}{}", a[rng.below(a.len())], b[rng.below(b.len())])).collect();
            if seen.insert(w.clone()) { list.push(w); }
        }
        let mut sum = 0.0;
        let sums = (0..count).map(|n| { sum += 1.0 / (n as f64 + 2.7).powf(1.05); sum }).collect();
        Self { list, sums }
    }
    pub fn pick(&self, rng: &mut Rng) -> &str {
        let x = rng.unit() * self.sums.last().unwrap();
        &self.list[self.sums.partition_point(|&s| s < x).min(self.list.len() - 1)]
    }
}
pub struct Mail { pub from: String, pub to: String, pub subject: String, pub body: String }
pub fn mail(words: &Words, n: usize) -> Mail {
    let mut rng = Rng(n as u64 * 31 + 5);
    let say = |count: usize, rng: &mut Rng| {
        let mut s = String::with_capacity(count * 7);
        for k in 0..count {
            if k > 0 { s.push(' '); }
            if rng.below(40) == 0 { s += &(rng.number() % 10_000_000).to_string(); } else { s += words.pick(rng); }
        }
        s
    };
    let person = |rng: &mut Rng| { let p = (rng.unit().powi(3) * 8000.0) as usize; let l = &words.list; format!("{} {} <{}@{}.com>", l[p + 100], l[p * 7 % 20000 + 300], l[p + 100], l[p % 900 + 2000]) };
    let length = (90.0 * (1.1 * ((-2.0 * rng.unit().max(1e-9).ln()).sqrt() * (std::f64::consts::TAU * rng.unit()).cos())).exp()) as usize;
    let (from, to) = (person(&mut rng), person(&mut rng));
    let subject = say(3 + n % 7, &mut rng);
    Mail { from, to, subject, body: say(length.clamp(3, 4000), &mut rng) }
}
