//! What 21 accounts cost while nothing happens. usage: tools/test.sh run -q --release -p trial --example idle
use std::time::Instant;

use engine::store::{Account, Store};
use engine::sync::{Reply, Sync};

fn main() {
    let dir = std::env::temp_dir().join(format!("idle-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut store = Store::open(&dir.join("mail.db")).unwrap();
    let mut accounts: Vec<Sync> = (1..=21).map(|id| {
        store.add_account(&Account { id, name: id.to_string(), address: id.to_string(), color: 0 }).unwrap();
        Sync::new(id)
    }).collect();
    let mut now = 1_800_000_000_000;
    let (mut calls, mut spent, mut asked, mut wal) = (0, 0.0, 0u32, 0);
    // The first ten minutes settle everything, the next ten count.
    for second in 0..1200 {
        now += 1000;
        if second == 600 {
            (calls, spent, asked) = (0, 0.0, 0);
            wal = store.writes();
        }
        for sync in &mut accounts {
            let since = Instant::now();
            while let Some(call) = sync.next(&mut store, now).unwrap() {
                calls += 1;
                sync.answer(&mut store, call.number, &Reply::Answer(200, br#"{"historyId":"5000"}"#.to_vec()), now).unwrap();
            }
            asked += 1;
            spent += since.elapsed().as_secs_f64();
        }
    }
    println!("ten idle minutes, 21 accounts: {calls} calls, {} rows written, {:.0} microseconds a question, {:.3}% of a core", store.writes() - wal, spent * 1e6 / f64::from(asked), spent / 6.0);
    std::fs::remove_dir_all(&dir).unwrap();
}
