# Contributing

## Start

You need Rust. For the app itself you also need a Mac with macOS 14 or newer. The engine and the races run on Linux too.

```sh
cargo test --release -p engine -p sample -p trial
```

On a Mac, fill a folder with invented mail and open it. No account is needed.

```sh
cargo run --release -p email-mac -- --sample ~/mailwoot-sample --count 20000
cargo run --release -p email-mac -- --data ~/mailwoot-sample
```

## Where things are

| Folder | What it does |
| --- | --- |
| `engine/src/page` | Lays out the HTML of a mail |
| `engine/src/words.rs` | The word index behind search |
| `engine/src/index.rs` | The lists and the counts |
| `engine/src/worker.rs`, `sync.rs` | Keeps the Mac and Gmail in step |
| `mac` | The window, in AppKit |
| `race` | The races against other engines, and the charts |
| `trial` | Cuts the connection a thousand times and looks for lost or doubled mail |

## A change that we can merge

- It has one purpose, and its description says what gets better.
- For speed or memory, give the figure before and after, from the same machine. [race/README.md](race/README.md) has the races.
- A mail that is drawn wrong comes with a small HTML file that shows it. Take out names, addresses and tracking links first.
- Tests pass. New logic brings a test that fails without it.
- Mail is never lost or sent twice. When speed and that rule are at odds, the rule wins.
- No keys, tokens or real mail in the repo.

Features come after the basics are done. Open an issue before you build one.

By contributing you agree that your work is published under GPL-3.0.
