//! Prints the words that a search finds inside of files. usage: cargo run --release -p engine --example inside -- <file>...
fn main() {
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).expect("a file that can be read");
        let started = std::time::Instant::now();
        let text = engine::inside::kind(&path, "").and_then(|kind| engine::inside::read(&bytes, kind));
        println!("{path}: {:.2} ms, {:?}", started.elapsed().as_secs_f64() * 1000.0, text.map(|text| text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(400).collect::<String>()));
    }
}
