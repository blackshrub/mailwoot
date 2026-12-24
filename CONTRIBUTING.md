# Contributing

## Start

You need [Rust](https://rustup.rs) and a C compiler. The engine, its tests and the invented mail services run on Linux and on a Mac.

```sh
git clone https://github.com/blackshrub/mailwoot && cd mailwoot
cargo test --release -p engine -p sample -p trial
```

That is all of it. From a clean copy it took four and a half minutes on 8 cores, crates included, and 0.8 GB of disk. After a change in the engine the same command takes about 50 seconds. One part of the engine takes 30:

```sh
cargo test --release -p engine --lib -- page::
```

The crash test cuts the connection and kills the engine in the middle of its work, then counts whether each mail left exactly once:

```sh
cargo run --release -p trial -- 100
```

For the app itself you need a Mac with macOS 14 or newer. Fill a folder with invented mail and open it. No account is needed.

```sh
cargo run --release -p email-mac -- --sample ~/mailwoot-sample --count 20000
cargo run --release -p email-mac -- --data ~/mailwoot-sample
```

Looking for something to do? The issues with the label [good first issue](https://github.com/blackshrub/mailwoot/labels/good%20first%20issue) each name the file, the way in and the test that proves it. For a harder one, [make a number smaller](README.md#take-a-number-and-make-it-smaller). Questions go to [Discussions](https://github.com/blackshrub/mailwoot/discussions).

## Where things are

The app has two halves. `engine` knows everything about mail and nothing about a Mac, so it can be tested anywhere. `mac` draws the window and passes on what the person does.

A new mail goes this way: `sync.rs` fetches it, `store.rs` writes it to the disk, `words.rs` and `index.rs` learn it for the search and the lists, `mac/src/mails.rs` asks them, and `list.rs` draws the row. When somebody opens it, `engine/src/page` turns its HTML into a scene, and `mac/src/scenes.rs` draws that.

| You want to change | Look in |
| --- | --- |
| How a mail is drawn | `engine/src/page`: `html.rs` reads it, `style.rs` works out the CSS, `layout.rs` places it, `scene.rs` lists what to draw |
| Which mails go to WebKit instead | `engine/src/page/beyond.rs` |
| What the search understands | `engine/src/query.rs`, and `words.rs` for the word index |
| The lists and the counts | `engine/src/index.rs` |
| What is kept on the disk | `engine/src/store.rs` |
| Keeping the Mac and Gmail in step | `engine/src/worker.rs`, `sync.rs`, `changes.rs` |
| Sending, and never twice | `engine/src/outbox.rs` |
| Warnings about false senders | `engine/src/doubt.rs` |
| Unsubscribing | `engine/src/leave.rs`, `mac/src/leaving.rs` |
| The window | `mac/src`: `sidebar.rs`, `list.rs`, `reader.rs`, `composer.rs`, `prefs.rs` |
| Invented mail, and the crash test | `sample`, `trial` |
| The races and the charts | `race`, `docs/benchmarks.json` |

Every file starts with a few lines that say what it is for. The word `shortcut:` in a comment marks a place where we chose the simple way, and says when it stops being good enough.

## A change that we can merge

- It has one purpose, and its description says what gets better.
- For speed or memory, give the figure before and after, from the same machine. [race/README.md](race/README.md) has the races.
- A mail that is drawn wrong comes with a small HTML file that shows it. Take out names, addresses and tracking links first.
- Tests pass. New logic brings a test that fails without it.
- Mail is never lost or sent twice. When speed and that rule are at odds, the rule wins.
- No keys, tokens or real mail in the repo.

Features come after the basics are done. Ask in [Discussions](https://github.com/blackshrub/mailwoot/discussions) before you build one, so that your work is not in vain. A hole in the security goes [the private way](SECURITY.md), and everybody here follows the [code of conduct](CODE_OF_CONDUCT.md).

By contributing you agree that your work is published under GPL-3.0.
