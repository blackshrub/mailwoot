<p align="center">
  <picture>
    <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/hero-narrow-dark.webp">
    <source media="(max-width: 600px)" srcset="docs/images/hero-narrow-light.webp">
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-dark.webp">
    <img src="docs/images/hero-light.webp" width="896" alt="Pulse Mail. Your mail is already open. The app window slides out of a blue envelope whose fold is a heartbeat.">
  </picture>
</p>

<p align="center">
  <a href="docs/benchmarks.md">Benchmarks</a> &nbsp;·&nbsp; <a href="#why-it-is-fast">Why it is fast</a> &nbsp;·&nbsp; <a href="#take-a-number-and-make-it-smaller">Take a number and make it smaller</a>
</p>

Pulse Mail is a Gmail app for the Mac, written in Rust on AppKit. It has its own layout engine for mail, its own word index and its own list index, because mail deserves better than a browser with a mailbox in it.

It is young. It reads, sorts and searches your mail today. Writing mail is being built, and there is no download yet.

## One mail, eight engines, slowed down 1,000 times

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/race-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/race-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/race-dark.svg">
  <img src="docs/images/race-light.svg" width="896" alt="A race from HTML to finished layout. Pulse Mail 0.37 ms, PlutoBook 1.74, Blitz 2.4, Blitz in Flectar 2.94, Chromium 3.42, WebKit 3.67, Gecko 4.33, litehtml 9.65.">
</picture>

From the HTML of a mail to its finished layout: the median of 125 public newsletters and receipts, on one machine. Our engine is through after 0.37 ms. Chromium, which draws the mail in every Electron app, needs 3.42 ms.

## And it looks right

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/likeness-narrow-dark.webp">
  <source media="(max-width: 600px)" srcset="docs/images/likeness-narrow-light.webp">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/likeness-dark.webp">
  <img src="docs/images/likeness-light.webp" width="896" alt="The same newsletter four times. WebKit and Pulse Mail draw it the same way. litehtml moves the pictures to the left, and Blitz breaks a row of four products into two rows.">
</picture>

WebKit is the engine behind Apple Mail, so it is our measure. All 125 mails look like they do there. Chromium manages 121, litehtml 87 and Blitz 13. The mail above is one of the 125, chosen because it shows what goes wrong. The grey boxes stand in for its photos.

## Why it is fast

### The next mail is ready before you ask

While you read one mail, Pulse Mail lays out its neighbours in the list. Your click only has to put a finished page on the screen.

### Search answers every key

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/race-search-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/race-search-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/race-search-dark.svg">
  <img src="docs/images/race-search-light.svg" width="896" alt="Our word index against Tantivy, FTS5 and Xapian: 0.04 ms per key in the median, 0.74 ms for the slowest 5 %, 54.4 MB on disk, built in 17.5 s">
</picture>

In 230,000 mails, a key takes 0.04 ms, and the slowest one 1.1. Half-typed words are the hard part: "s" fits tens of thousands of words. Our index has those lists ready, one bit for each mail, and still takes less room on disk than SQLite's FTS5, which most mail apps use. It took 2.07 ms before [one change in how the bits lie](docs/benchmarks.md#searching).

### An inbox is one pass through memory

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/race-lists-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/race-lists-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/race-lists-dark.svg">
  <img src="docs/images/race-lists-light.svg" width="896" alt="Listing 63,251 conversations: Pulse Mail 5.97 ms, SQLite 90.58 ms. Counting unread mail in 21 accounts: 2.74 ms against 53.93 ms">
</picture>

A list needs a date, an account, a folder and a few marks. We keep just those side by side in one file. Accounts, drafts and labels stay in SQLite, where they are safe.

## What other mail apps are built on

| App | Shows a mail with | Window | Searches words with |
| --- | --- | --- | --- |
| **Pulse Mail** | **own layout engine** | **AppKit** | **own index** |
| Thunderbird | Gecko | Gecko | SQLite FTS3 |
| Mailspring | Chromium | Electron | SQLite FTS5 |
| KMail | Qt WebEngine (Chromium) | Qt Widgets | Xapian |
| Evolution, Geary | WebKitGTK | GTK | own index files, SQLite FTS5 |
| Godwit, Nimbra | web view of the system | own toolkit, GPUI | SQLite FTS5 |
| Penguin Mail | web view of the system | GTK | |
| Flectar Mail | Blitz | Slint | SQLite FTS5 |
| Hyperbox | litehtml | Qt Quick | SQLite FTS5 |

They do things we do not: more kinds of accounts, other systems than the Mac, calendars. [The benchmarks](docs/benchmarks.md) say how each figure was measured, and where we are behind.

## What works today

- All your Gmail accounts in one list, with Unread, Spam, Trash and Sent across all of them
- Whole conversations, with the pictures of the mail
- Swipe to archive, flag, mark as read or throw away, and undo
- Search on your Mac and in the old mail that is still only at Gmail
- No server of ours: your mail is on your Mac and at Gmail

Next come writing and answering mail, labels, keyboard shortcuts and the Preferences window.

## Take a number and make it smaller

Every change here is judged by a figure, so it is easy to see whether yours is an improvement. These four are open:

| Number | Now | Where | A way in |
| --- | --- | --- | --- |
| Building the word index | 17.5 s for 230,000 mails | [`words.rs`](engine/src/words.rs) | Cut the text into words on several cores |
| Memory of the window | 8 bytes a pixel | [`draw.rs`](mac/src/draw.rs) | Draw into surfaces of our own: text on white needs one byte |
| Memory of the list index | 6.6 MB for 100,000 mails | [`index.rs`](engine/src/index.rs) | Read it straight from the file |
| Mails we hand to WebKit | right-to-left text | [`page`](engine/src/page) | Order the words of a line in both directions |

You need no Mac for most of this. The engine, its tests and all races run on Linux too. [CONTRIBUTING.md](CONTRIBUTING.md) shows how to start.

## Licence

GPL-3.0. The look is ported from Edison Mail, itself a changed version of Mailspring. [NOTICE](NOTICE) lists what was taken and what is new. Pulse Mail has no connection with the makers of either.
