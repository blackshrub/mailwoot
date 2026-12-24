//! Where the time goes when a filled folder is opened. usage: load <folder>
use std::time::Instant;
fn main() {
    let dir = std::env::args().nth(1).expect("a folder");
    let store = engine::store::Store::open(&std::path::Path::new(&dir).join("mail.db")).unwrap();
    for _ in 0..4 {
        let t = Instant::now();
        let index = store.load(false).unwrap();
        println!("load {:.0} ms, {} mails", t.elapsed().as_secs_f64() * 1000.0, index.len());
    }
}
