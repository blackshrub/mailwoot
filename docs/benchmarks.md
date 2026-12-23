# Benchmarks

What each part of Pulse Mail is built on, what other mail apps use for the same part, and how the two compare on the same mails.

The races below are between parts, not finished apps. A race of whole apps on one Mac has not been run yet. The section [On a Mac](#on-a-mac) has figures of Pulse Mail alone.

All races ran on 22 December 2026 on one server (Xeon Gold 6138, 2.0 GHz, Linux), one engine after the other. The numbers are in [benchmarks.json](benchmarks.json), and `python3 race/charts.py` draws the charts from it.

## What the apps are built on

| App | Shows a mail with | Window | Searches words with |
| --- | --- | --- | --- |
| **Pulse Mail** | own layout engine, Core Text | AppKit, from Rust | own index |
| Thunderbird | Gecko | Gecko | SQLite FTS3, own tokenizer |
| Evolution | WebKitGTK | GTK | own index files |
| KMail | Qt WebEngine (Chromium) | Qt Widgets | Xapian |
| Geary | WebKitGTK | GTK | SQLite FTS5 |
| Mailspring | Chromium | Electron | SQLite FTS5 |
| Godwit | web view of the system | own toolkit, in Go | SQLite FTS5, three-letter pieces |
| Nimbra | web view of the system | GPUI | SQLite FTS5 |
| Penguin Mail | WebKitGTK, WKWebView or WebView2 | GTK | not found in its source |
| Flectar Mail | Blitz, own copy | Slint | SQLite FTS5 |
| Hyperbox | litehtml, patched | Qt Quick | SQLite FTS5 |

Read from the public source of each app on 22 December 2026. The window toolkits of Evolution, KMail, Godwit and Hyperbox, and the web views of Godwit, come from the comparison in Hyperbox's README.

## Showing a mail

<picture><source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/race-layout-narrow-dark.svg"><source media="(max-width: 600px)" srcset="images/race-layout-narrow-light.svg"><source media="(prefers-color-scheme: dark)" srcset="images/race-layout-dark.svg"><img alt="Bar charts of eight layout engines: median time, slowest 5 %, likeness to WebKit and memory" src="images/race-layout-light.svg"></picture>

125 public newsletter and receipt templates, 700 points wide, the same fonts for every engine, pictures replaced by boxes of the same size. The time runs from the HTML text to the finished layout.

A browser engine is built for any web page: scripts, live changes to the page, several processes. A mail needs none of that. Our engine reads the HTML and CSS that mails use, lays the page out once and keeps only the result.

- "Looks like WebKit's" means that less than 5 % of the picture differs. WebKit is the measure because Apple Mail shows mails with it, so it has no bar of its own in that chart.
- 71 of the templates were used while the engine was written. The other 54 came later: 52 of them passed at first sight and the last two after three fixes.
- Mails that the engine is unsure about, such as right-to-left text, are shown by the web view of macOS.
- Memory is the peak of the test program over 71 mails. Browsers run in several processes, so they are left out of that chart.
- Versions: PlutoBook 0.21, Blitz 0.3.0-beta.6, Flectar's copy of Blitz 0.3.0-beta.4, litehtml 0.10, Chromium 156, Firefox 159, WebKit from Playwright build 2405. Hyperbox patches litehtml, and that patched copy was not raced.

## Searching

<picture><source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/keys-narrow-dark.svg"><source media="(max-width: 600px)" srcset="images/keys-narrow-light.svg"><source media="(prefers-color-scheme: dark)" srcset="images/keys-dark.svg"><img alt="Every key of the search race as a dot, for six indexes, on a scale from 0.01 to 1,000 ms" src="images/keys-light.svg"></picture>

<picture><source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/race-search-narrow-dark.svg"><source media="(max-width: 600px)" srcset="images/race-search-narrow-light.svg"><source media="(prefers-color-scheme: dark)" srcset="images/race-search-dark.svg"><img alt="Bar charts of five word indexes: median and slowest 5 % per key, size on disk and time to build" src="images/race-search-light.svg"></picture>

230,000 invented mails with 303 MB of text. 76 inputs, typed key by key, and every engine returns every mail that fits: 6,390,283 hits in all, the same number for each.

While you type, the last word is unfinished, so "s" has to find every mail with a word that begins with s. General search libraries look up each of those words and merge the lists. Our index keeps finished lists for beginnings of one to three letters, and packs its lists by how close together the mail numbers stand.

### From 2.07 to 0.04 ms

Our index was once slower than the quickest way to ask FTS5. Three changes turned that around, and none of them keeps answers:

1. Every entry of a list used to be packed as one piece, so the place of an entry depended on all entries before it. Now the high bits of a list stand together and the low bits stand together. For a word that more than one mail in five holds, the high bits are one bit for each mail, and the search takes them over 64 mails at a time.
2. The index consists of a few files. Each list now counts from its own first mail, so the lists in the later files are dense too.
3. A second thread writes the files while the next mails are read, and files are joined less often.

| Our index | Median per key | Slowest 5 % | Slowest | On disk | Built in |
| --- | ---: | ---: | ---: | ---: | ---: |
| First version | 1.33 ms | 20.5 ms | 24.8 ms | 91.0 MB | 40.7 s |
| Packed lists, lists for beginnings | 2.07 ms | 4.86 ms | 5.91 ms | 54.1 MB | 17.4 s |
| Lists in pieces, two threads | **0.04 ms** | **1.06 ms** | **2.10 ms** | 59.1 MB | **13.3 s** |

- "FTS5, newest 50" has prefix lists and may stop after the newest 50 mails. That is the quickest way to ask FTS5, and it finds 3,796 mails where the others find all of them. It is ahead of the other engines in the median and still needs 47 ms for its slowest 5 %.
- Each input was asked five times, and its median counts. Building varies between runs: ours took 13.0 to 13.3 s and Tantivy 15.7 to 17.8 s.
- Our index is built with two threads, and up to eight more make the lists for beginnings. Tantivy also uses several.
- The apps set FTS5 up in their own ways. This race measures the library with one common setup.

## Listing

<picture><source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/race-lists-narrow-dark.svg"><source media="(max-width: 600px)" srcset="images/race-lists-narrow-light.svg"><source media="(prefers-color-scheme: dark)" srcset="images/race-lists-dark.svg"><img alt="Bar charts: listing an inbox and counting unread conversations, our index against SQLite" src="images/race-lists-light.svg"></picture>

The same 230,000 mails in 21 accounts. SQLite had an index that covers the whole question. Ours keeps the few fields that a list needs side by side in one file, so a list is one pass through memory.

## On a Mac

MacBook Pro with M4 Pro, macOS 27.2, 120 Hz, a window of 1440 x 860 points, 60,000 invented mails in 21 accounts, 23 December 2026, with the look of macOS 27. The app opens, types and scrolls by itself, and takes the time until the new picture is handed to macOS. Memory is what the `footprint` tool of macOS says. The invented accounts have no connection to Gmail, so what 21 open connections add is not in these figures.

| | Middle | Slowest 5 % | Worst |
| --- | --- | --- | --- |
| Click to the next mail, 29 times | 14.4 ms | 19.2 ms | 20.0 ms |
| Click to a mail far away, 30 times | 19.4 ms | 24.2 ms | 35.4 ms |
| A key in the search field to the new list | 3.7 ms | 4.7 ms | 20.4 ms |
| Another folder or account | 8.1 ms | 13.5 ms | 21.0 ms |
| Start to the first picture, once | 278 ms | | |

The day before, with the plain window that we had then, the start took 230 ms in the middle of 11 and 284 ms at worst. The very first one after the app was installed took 468 ms and is left out.

| Memory | |
| --- | --- |
| After 60 mails were read | 67 MB |
| The window covered or hidden | 67 MB |
| Started again without a window, 3 seconds later | 22 MB |
| The window made again after that | 49 MB |

Scrolling through the list at four speeds and through a mail takes 1,800 pictures. This run missed 2. Three runs the day before missed 5, 4 and none. In the trial the app starts itself again 2 seconds after the window was closed instead of 120.

**What the new look costs.** The plain window of the day before took 59 MB after 60 mails, 20 MB without a window and 45 MB when it was made again, and a key in the search field took 2.9 ms. That window was larger, 1728 x 1084 points, so the two days are no fair race: a larger window needs more memory for its pictures. What we can say is that small pieces of memory went from 24 to 41 MB, with the toolbar, sidebar and glass of macOS 27 in the window. The next run has the larger window again.

**What the invented mail leaves out.** The pictures of the invented newsletters did not show in these runs, because they are SVG, which macOS does not read here. The next runs have pictures that show, and will take more memory.

To repeat it: [tools/mac/memory.sh](../tools/mac/memory.sh).

## Where we use what the others use

- **Mail store.** SQLite holds accounts, drafts, labels and the outbox, as in most of the apps above. Its transactions keep this data whole when the app or the Mac stops half way.
- **Language.** Rust, like Nimbra, Penguin Mail and Flectar Mail.
- **Reach.** Gmail on a Mac only. Every app above handles more kinds of accounts, and most of them run on Linux or Windows too.

## Run it yourself

[race/README.md](../race/README.md) has the steps for both races.
