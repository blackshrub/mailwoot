# The race

Compares this engine with WebKit, Chromium and others on the same mails, with the same letters and without pictures from the internet.

1. Put mails in `mail/`. The first race used 71 public templates: Sendwithus (every second one), Mailchimp, Cerberus and Lee Munroe.
2. `python3 flatten.py` makes `mail2/`: fonts by name, and a box of the same size for each picture.
3. `PLAYWRIGHT=<folder of playwright-core> node ref.cjs webkit` measures WebKit and makes its pictures in `g-webkit/`. `chromium` and `firefox` work the same way. Firefox reads the test fonts only when `FONTS` names their folder: look at one of its pictures before you trust its figures.
4. `cargo run --release -p race -- mail2 700 g-ours fonts` measures ours. With `heavy` in place of the width it reads hostile, huge and broken mails.
5. `python3 compare.py ours` tells how far the pictures are from WebKit's.

The race of the word indexes is in `search/`: `race-search <own|tantivy|fts5|lists> 230000 <folder>`. `sentences` and `phrases` measure what the app does for a whole search, the second one with words between quotes, for which it reads the texts of the mails. Every engine writes the time of each key to stderr, and those are the dots in the report. For Xapian, `race-search mails 230000 <folder>` writes the mails, and `search/xapian.cpp` says how to go on.

The results are in [docs/benchmarks.md](../docs/benchmarks.md).
