<p align="center">
  <picture>
    <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/hero-narrow-dark.webp">
    <source media="(max-width: 600px)" srcset="docs/images/hero-narrow-light.webp">
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-dark.webp">
    <img src="docs/images/hero-light.webp" width="896" alt="Mailwoot. The Fastest &amp; Most Resource-Efficient macOS Mail Client Ever Made. Below it the window of the app: the accounts, the list, and an invoice with pictures.">
  </picture>
</p>

<h3 align="center">Raced in ten metrics. First in all ten.</h3>

<p align="center"><a href="#the-scoreboard">The scoreboard</a> &nbsp;·&nbsp; <a href="#what-stands-behind-the-line-at-the-top">What stands behind the line, and the race still ahead</a></p>

<p align="center">
  <a href="https://mailwoot.com">mailwoot.com</a> &nbsp;·&nbsp; <a href="#the-scoreboard">Benchmarks</a> &nbsp;·&nbsp; <a href="#it-tells-you-when-a-sender-pretends">False senders</a> &nbsp;·&nbsp; <a href="#fewer-newsletters-and-you-decide-which">Newsletters</a> &nbsp;·&nbsp; <a href="#a-closer-look">A closer look</a> &nbsp;·&nbsp; <a href="#what-works-today">What works today</a> &nbsp;·&nbsp; <a href="CONTRIBUTING.md">Contribute</a>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-0a74ea?style=flat" alt="license: GPL-3.0"></a>
  <img src="https://img.shields.io/badge/language-Rust-0a74ea?style=flat" alt="language: Rust">
  <img src="https://img.shields.io/badge/platform-macOS-0a74ea?style=flat" alt="platform: macOS">
  <img src="https://img.shields.io/badge/Electron-none-0a74ea?style=flat" alt="Electron: none">
</p>

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/numbers-narrow-dark.webp">
  <source media="(max-width: 600px)" srcset="docs/images/numbers-narrow-light.webp">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/numbers-dark.webp">
  <img src="docs/images/numbers-light.webp" width="896" alt="Mailwoot is first in 10 of 10 metrics raced, 9 times as fast as Chromium at laying out a mail, 500 times as fast as SQLite full-text search for each key, and takes 22 MB of memory with its window closed.">
</picture>

**Mailwoot is a Gmail app for the Mac, and every part of it lives by a number.** We time it, rebuild it and time it again. Then it races what other mail apps use for the same job, on the same mails and the same machine. So far that makes ten metrics and ten first places.

Eight of the ten mail apps [below](#what-other-mail-apps-are-built-on) show your mail in a web browser engine. Mailwoot is written in Rust on AppKit, and it draws your mail, finds it and lists it with engines we wrote for mail and nothing else. It also [warns you](#it-tells-you-when-a-sender-pretends) when a sender is not who they say they are.

It is young. It reads, writes, sorts and searches your mail today. There is no download yet. The first one will be for Macs with Apple silicon and macOS 14 or newer. Until then you can [build it and try it with invented mail](CONTRIBUTING.md).

## The scoreboard

Every metric we have raced, with the closest rival in each:

| | Mailwoot | Second place | Our lead |
| --- | ---: | --- | ---: |
| **Showing a mail** | | | |
| From HTML to finished layout | **0.37 ms** | 1.74 ms, PlutoBook | **4.7 × as fast** |
| The same, for the slowest 5 % of mails | **0.95 ms** | 5.74 ms, PlutoBook | **6 × as fast** |
| Mails that look as they do in WebKit | **125 of 125** | 121, Chromium | **4 more** |
| Memory during that race | **20.1 MB** | 35.2 MB, Blitz in Flectar | **43 % less** |
| **Searching 230,000 mails** | | | |
| From a key to every result | **0.04 ms** | 1.07 ms, FTS5 for the newest 50 | **24 × as fast** |
| The same, for the slowest 5 % of keys | **1.06 ms** | 47.09 ms, FTS5 for the newest 50 | **44 × as fast** |
| Index on disk | **59.1 MB** | 68.6 MB, FTS5 | **14 % smaller** |
| Building that index | **13.3 s** | 16.6 s, Tantivy | **1.2 × as fast** |
| **Listing them in 21 accounts** | | | |
| An inbox of 63,251 conversations | **5.97 ms** | 90.58 ms, SQLite | **15 × as fast** |
| Unread mail of every account | **2.74 ms** | 53.93 ms, SQLite | **20 × as fast** |

Browser engines run in several processes, so they are not in the memory race. These are races between engines on one Linux server. [Whole apps on one Mac](#what-stands-behind-the-line-at-the-top) come next. [How each figure was measured](docs/benchmarks.md)

## Numbers without a rival yet

Nobody has stood beside us in these so far. We measure them all the same.

| | |
| ---: | --- |
| **22 MB** | of memory with the window closed, while Mailwoot stays ready for your next mail |
| **250,000** | senders checked in one second, on one core. Each takes 0.004 ms |
| **0.24 s** | from the start to the first picture, with 60,000 mails in 21 accounts |
| **2.9 ms** | from a key in the search field to the new list on your Mac. A 120 Hz screen needs 8.3 ms for its next picture |
| **15.8 ms** | from a click to the next mail. The blink of an eye takes about six times as long |
| **76&nbsp;of&nbsp;76** | searches done before the screen could draw again, the slowest in 2.1 ms |
| **4.7 MB** | for the whole program, with its three engines inside |
| **0** | servers of ours between you and Gmail |

[Where each of them comes from](docs/benchmarks.md#figures-without-a-rival)

## It tells you when a sender pretends

`hello@mailwoot.com` and `hello@mailwооt.com` are two different addresses. The second has two Cyrillic letters, and nobody can see that. Mailwoot can.

<img src="docs/images/warning.webp" width="896" alt="An invented mail from PayPal Support, help@paypa1.example. Above its text stands: This may be a fake sender. The address ends in paypa1.example. It looks like PayPal, but it belongs to somebody else.">

| It warns you about | Such as |
| --- | --- |
| **An address that only looks right** | `paypa1.com`, `rnicrosoft.com`, or a letter of another alphabet |
| **A borrowed name** | "PT Bank Central Asia Tbk" or a person you write to, at the address of a stranger |
| **A borrowed logo** | The picture at the top is labelled with the name of a company that the mail does not come from |
| **A name that shows another address** | "ceo@yourbank.example", sent from somewhere else |
| **A borrowed address** | Gmail checked the sender (DMARC), and could not confirm it |

**It learns who is who from your own mail.** Nobody can keep a list of every company, and your school was never on one. Mailwoot starts with a short list and then goes by your mail: after about ten mails from one place it knows who that is, and it tells you when somebody else uses that name. Ten mails from a look-alike do not make it a real one.

All of it happens on your Mac. Looking at one sender takes 0.004 ms, nothing is sent to anybody, and there is nothing to set up. [How it decides](engine/src/doubt.rs)

## Fewer newsletters, and you decide which

Many apps empty your inbox by hiding mail from you. Mailwoot shows you who fills it, and you say what happens.

<img src="docs/images/subscriptions.webp" width="896" alt="The page Subscriptions: six senders, how much each of them wrote in 90 days, and beside each the buttons Auto-Read and Unsubscribe. Auto-Read is on for the first one.">

- **Unsubscribe** tells the sender. If they still write after two weeks, the page says so, and you can block them.
- **Auto-Read** is for a newsletter that you want to keep. It stays in your Inbox and comes in as read, and so do its old issues.
- **Archive** clears away what a sender has left in your Inbox, with Undo beside it.

Nothing is hidden, sorted into another tab or thrown away unless you say so.

## A closer look

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/closer-narrow-dark.webp">
  <source media="(max-width: 600px)" srcset="docs/images/closer-narrow-light.webp">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/closer-dark.webp">
  <img src="docs/images/closer-light.webp" width="896" alt="The list of Mailwoot with four marks: every account in one list with a coloured edge, files on the card, unread mail of all accounts at once, and six mails of one conversation on one card.">
</picture>

## Why Mailwoot

| You get | Because |
| --- | --- |
| **A mail that is open when you click** | While you read one mail, the app lays out its neighbours in the list. Your click only has to put a finished page on the screen. |
| **Results before your finger is up** | A key takes 0.04 ms in 230,000 mails, and you see every mail that fits. |
| **Newsletters as they were designed** | All 125 test mails look as they do in WebKit, the engine behind Apple Mail. |
| **One inbox for 21 accounts** | Unread, Spam, Trash and Sent work across all of them too. |
| **Old mail without the download** | Search also asks Gmail for the mail that is not on your Mac. |
| **A warning when a sender pretends** | The app compares each one with your own mail and with what Gmail found. |
| **Mail that stays yours** | There is no server of ours. Your mail is on your Mac and at Gmail. |
| **Numbers you can check** | Every race is in this repository. Run it on your own machine. |

## On a Mac

| MacBook Pro with M4 Pro, 60,000 mails in 21 accounts | |
| --- | --- |
| **Memory with the window open**, after reading 60 mails | **57 MB** |
| **Memory with the window closed**, once you work in another app for two minutes | **22 MB** |
| From a click to the next mail on the screen | 15.8 ms |
| From a click to a mail far down the list | 17.4 ms |
| From a key in the search field to the new list | 2.9 ms |
| From a click to another folder | 5.5 ms |
| Pictures missed in 1,440 while reading, scrolling and flinging at 120 Hz | 3 |
| Pictures missed in 360 while the scroller is dragged through all 60,000 mails | 56 |
| From the start to the first picture | 0.24 s |

How it gets there: on this screen macOS keeps eight bytes for each pixel that an app draws the usual way. We draw into surfaces of our own, cut so that a part of one colour takes nothing, black on white takes one byte and colour takes four. When you close the window, the app starts itself again without one, in a twentieth of a second, and stays the same app to macOS.

These are the figures of 23 December 2026, with the new look of macOS 27, in a window of 1728 x 1084 points that shows newsletters with their pictures. That morning the same window took 84 MB, and the next mail came after 19.3 ms. Since then the main window has a toolbar of our own, which starts 0.04 s sooner than the one of macOS and takes 7.5 MB less, and several cores draw the text of a mail. Dragging the scroller got worse in that run, from 1 missed picture to 56. Several cores draw the list too since then, and the new figure comes here after the next run on that Mac.

The app measured itself, with invented mail and no connection to Gmail. The times are middle values. [How they were taken](docs/benchmarks.md#on-a-mac)

## The engine in your mail app

One mail, eight engines, slowed down 1,000 times:

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/race-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/race-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/race-dark.svg">
  <img src="docs/images/race-light.svg" width="896" alt="A race from HTML to finished layout. Mailwoot 0.37 ms, PlutoBook 1.74, Blitz 2.4, Blitz in Flectar 2.94, Chromium 3.42, WebKit 3.67, Gecko 4.33, litehtml 9.65.">
</picture>

| Engine | Found in | One mail | Next to ours | Looks like WebKit |
| --- | --- | ---: | ---: | ---: |
| **Mailwoot** | | **0.37 ms** | | **125 of 125** |
| Blitz in Flectar | Flectar Mail | 2.94 ms | 7.9 × as long | 27 |
| Chromium | Mailspring, KMail | 3.42 ms | 9.2 × as long | 121 |
| WebKit | Apple Mail, Evolution, Geary | 3.67 ms | 9.9 × as long | the measure |
| Gecko | Thunderbird | 4.33 ms | 11.7 × as long | 86 |
| litehtml | Hyperbox, with changes of its own | 9.65 ms | 26 × as long | 87 |

From the HTML of a mail to its finished layout, the median of 125 public newsletters and receipts.

### Speed is worth nothing if the mail looks wrong

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/likeness-narrow-dark.webp">
  <source media="(max-width: 600px)" srcset="docs/images/likeness-narrow-light.webp">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/likeness-dark.webp">
  <img src="docs/images/likeness-light.webp" width="896" alt="The same newsletter four times. WebKit and Mailwoot draw it the same way. litehtml moves the pictures to the left, and Blitz breaks a row of four products into two rows.">
</picture>

WebKit is the engine behind Apple Mail, so it is our measure. The mail above is one of the 125, chosen because it shows what goes wrong elsewhere. The grey boxes stand in for its photos.

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/wall-narrow-dark.webp">
  <source media="(max-width: 600px)" srcset="docs/images/wall-narrow-light.webp">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/wall-dark.webp">
  <img src="docs/images/wall-light.webp" width="896" alt="Forty newsletters and receipts in rows, all drawn by the layout engine of Mailwoot.">
</picture>

Forty of the 125, drawn by our engine.

## Search that keeps up with your fingers

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/keys-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/keys-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/keys-dark.svg">
  <img src="docs/images/keys-light.svg" width="896" alt="Every key of the search race as a dot on a scale from 0.01 to 1,000 ms. Within one frame of a 120 Hz screen: Mailwoot 76 of 76 keys, FTS5 for the newest 50 mails 51, FTS5 with prefix lists 26, Tantivy 25, Xapian 21, FTS5 21.">
</picture>

Each dot is one key, typed into 230,000 mails. A fast screen shows a new picture every 8.3 ms. **All 76 of our keys are done before the next one. The runner-up manages 51**, and only by stopping after 50 mails.

Half-typed words are the hard part: "s" fits tens of thousands of words. Our index has those lists ready, one bit for each mail. It finds the same 6,390,283 mails as the others and is still the smallest on disk and the quickest to build.

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/race-search-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/race-search-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/race-search-dark.svg">
  <img src="docs/images/race-search-light.svg" width="896" alt="Our word index against Tantivy, FTS5 and Xapian: 0.04 ms per key in the median, 1.06 ms for the slowest 5 %, 59.1 MB on disk, built in 13.3 s">
</picture>

SQLite's FTS5 is what Mailspring, Geary, Godwit, Nimbra, Flectar Mail and Hyperbox search with. KMail uses Xapian. "FTS5, newest 50" may stop after 50 mails, and all others find every mail. The first picture says 500 times: that is FTS5 with prefix lists, finding every mail. Our median was 2.07 ms before [three changes](docs/benchmarks.md#from-207-to-004-ms).

## An inbox is one pass through memory

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/race-lists-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/race-lists-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/race-lists-dark.svg">
  <img src="docs/images/race-lists-light.svg" width="896" alt="Listing 63,251 conversations: Mailwoot 5.97 ms, SQLite 90.58 ms. Counting unread mail in 21 accounts: 2.74 ms against 53.93 ms">
</picture>

A list needs a date, an account, a folder and a few marks. We keep just those side by side in one file. Accounts, drafts and labels stay in SQLite, where they are safe.

## What other mail apps are built on

| App | Shows a mail with | Window | Searches words with |
| --- | --- | --- | --- |
| **Mailwoot** | **own layout engine** | **AppKit** | **own index** |
| Thunderbird | Gecko | Gecko | SQLite FTS3 |
| Mailspring | Chromium | Electron | SQLite FTS5 |
| KMail | Qt WebEngine (Chromium) | Qt Widgets | Xapian |
| Evolution, Geary | WebKitGTK | GTK | own index files, SQLite FTS5 |
| Godwit, Nimbra | web view of the system | own toolkit, GPUI | SQLite FTS5 |
| Penguin Mail | web view of the system | GTK | |
| Flectar Mail | Blitz | Slint | SQLite FTS5 |
| Hyperbox | litehtml | Qt Quick | SQLite FTS5 |

They do things we do not: more kinds of accounts, other systems than the Mac, calendars.

## What stands behind the line at the top

It stands on [ten metrics and ten first places](#the-scoreboard), all of them races between engines: laying out a mail, looking like WebKit, searching, listing and counting.

One race is still ahead: **whole apps on one Mac, memory included**, against Apple Mail, Mimestream, Edison Mail, Flectar Mail and Hyperbox. Until it has been run, the figures under [On a Mac](#on-a-mac) are ours alone, and say nothing about the memory or the speed of another app. If one of them beats us, you will read it here.

## What works today

- All your Gmail accounts in one list, with Unread, Spam, Trash and Sent across all of them
- Whole conversations, with the pictures of the mail
- Writing, answering one person or everybody, and forwarding, with suggestions for recipients, files, pictures and templates
- Signatures written as they will look, or as HTML with a preview beside it
- Attachments that open with one click, and all of them saved with another
- Drafts that are saved while you type, sending later, and a moment to take a sent mail back
- Labels, pinning, and putting a mail off until later
- A warning when a sender is not who they say they are, which learns from your own mail
- Unsubscribe in one click that tells the sender, and blocking by sender or by domain
- [Every subscription on one page](#fewer-newsletters-and-you-decide-which), and Auto-Read for the ones that you want to keep
- Swipe to archive, flag, mark as read or throw away, and undo
- Rules for new mail. Each one shows how many of your mails fit before you turn it on, and can do the same with those
- Search on your Mac and in the old mail that is still only at Gmail
- Keyboard shortcuts that you can change, with ⌘K for the search, notifications of macOS, a dark theme and a Settings window
- The look of macOS 27: its toolbar, sidebar, glass and accent colour

## What comes next

**A first draft of your answer, written on your Mac.** You will press Draft Reply and change what you like. No AI company will read your mail, because the model runs on your own Mac. There is no account to make, no key to paste and no MCP server. This is what we work on next, and it is not in the app yet.

- Apple Intelligence comes first. Where Apple's model knows the language of the mail, there is nothing to download.
- Mailwoot will notice the language by itself. If Apple's model does not know it, you can download Qwen once, an open model of 1.2 or 2.6 GB.
- It writes drafts and never sends one by itself. Until you use it, it downloads nothing and takes no memory.

**Also on the way:** Outlook, iCloud, Yahoo and other mail over IMAP, copying a verification code from the notification or the mail, a warning when a stranger shows the logo of a company you know, a reminder when nobody answers, calendar invitations, and bringing in mail from other apps. So are the race against whole apps, a smaller start, and the first download.

## Take a number and make it smaller

Every change here is judged by a figure, so it is easy to see whether yours is an improvement. These four are open:

| Number | Now | Where | A way in |
| --- | --- | --- | --- |
| Building the word index | 13.3 s for 230,000 mails | [`words.rs`](engine/src/words.rs) | Join its files on several cores |
| Going to another folder | 5.5 ms | [`sidebar.rs`](mac/src/sidebar.rs) | Draw only the lines that changed |
| Memory of the list index | 6.6 MB for 100,000 mails | [`index.rs`](engine/src/index.rs) | Read it straight from the file |
| Mails we hand to WebKit | right-to-left text | [`page`](engine/src/page) | Order the words of a line in both directions |

You need no Mac for most of this. The engine, its tests and all races run on Linux too. [CONTRIBUTING.md](CONTRIBUTING.md) shows how to start.

## Licence

GPL-3.0. The interface began as a port of Edison Mail, itself a changed version of Mailspring, and now follows the design of macOS 27. [NOTICE](NOTICE) lists what was taken and what is new. Mailwoot has no connection with the makers of either.
