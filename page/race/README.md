# The race

Compares this engine with WebKit, Chromium and others on the same mails, with the same letters and without pictures from the internet.

1. Put mails in `surat/`. The first race used 71 public templates: Sendwithus (every second one), Mailchimp, Cerberus and Lee Munroe.
2. `python3 rata.py` makes `surat2/`: fonts by name, and a box of the same size for each picture.
3. `node ref.cjs webkit` measures WebKit and makes its pictures in `g-webkit/`.
4. `cargo run --release -p page --example race surat2 700 g-sendiri huruf` measures ours. With `berat` in place of the width it reads hostile, huge and broken mails.
5. `python mirip.py sendiri` tells how far the pictures are from WebKit's.

22 December 2026, median of 71 mails, from HTML to finished layout, Xeon 2.0 GHz: ours 0.33 ms, PlutoBook 1.9, Blitz 2.6, Chromium 3.4, Flectar's Blitz 3.8, WebKit 3.8, litehtml 11.3.
Difference from WebKit's picture: ours 0.0 %, Chromium 0.5, litehtml 2.3, Blitz 24, PlutoBook 25.
