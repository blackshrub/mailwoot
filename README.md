<p align="center">
  <picture>
    <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/hero-narrow-dark.webp">
    <source media="(max-width: 600px)" srcset="docs/images/hero-narrow-light.webp">
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-dark.webp">
    <img src="docs/images/hero-light.webp" width="896" alt="Mailwoot. The Fastest &amp; Most Resource-Efficient macOS Mail Client Ever Made. Below it the window of the app: the accounts, the list, and an invoice with pictures.">
  </picture>
</p>

<p align="center"><a href="https://github.com/blackshrub/mailwoot/releases/latest/download/Mailwoot.dmg"><img src="docs/images/download.svg" width="220" height="52" alt="Download Mailwoot for Mac"></a></p>

<p align="center">Free, 6 MB, for Macs with Apple silicon (M1 or newer) and macOS 14 or newer. <a href="#install-it">How to install it</a></p>

<h3 align="center">Raced in ten metrics. First in all ten.</h3>

<p align="center"><a href="#the-scoreboard">The scoreboard</a> &nbsp;·&nbsp; <a href="#what-stands-behind-the-line-at-the-top">What stands behind the line, and the race still ahead</a></p>

<p align="center">
  <a href="https://mailwoot.com">mailwoot.com</a> &nbsp;·&nbsp; <a href="#the-scoreboard">Benchmarks</a> &nbsp;·&nbsp; <a href="#it-tells-you-when-a-sender-pretends">False senders</a> &nbsp;·&nbsp; <a href="#fewer-newsletters-and-you-decide-which">Newsletters</a> &nbsp;·&nbsp; <a href="#a-first-draft-of-your-answer-written-on-your-mac">Draft Reply</a> &nbsp;·&nbsp; <a href="#a-closer-look">A closer look</a> &nbsp;·&nbsp; <a href="#what-works-today">What works today</a> &nbsp;·&nbsp; <a href="CONTRIBUTING.md">Contribute</a>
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
  <img src="docs/images/numbers-light.webp" width="896" alt="Mailwoot is first in 10 of 10 metrics raced, 9 times as fast as Chromium at laying out a mail, 500 times as fast as SQLite full-text search for each key, and takes 21 MB of memory with its window closed.">
</picture>

**Mailwoot is a native mail app for the Mac, for Gmail, Outlook, iCloud, Yahoo, Fastmail and other IMAP mail, and every part of it lives by a number.** We time it, rebuild it and time it again. Then it races what other mail apps use for the same job, on the same mails and the same machine. So far that makes ten metrics and ten first places.

Eight of the ten mail apps [below](#what-other-mail-apps-are-built-on) show your mail in a web browser engine. Mailwoot is written in Rust on AppKit, and it draws your mail, finds it and lists it with engines we wrote for mail and nothing else. It also [warns you](#it-tells-you-when-a-sender-pretends) when a sender is not who they say they are.

It is young. It reads, writes, sorts and searches your mail today. You can [download it](https://github.com/blackshrub/mailwoot/releases/latest/download/Mailwoot.dmg), or [build it and try it with invented mail](CONTRIBUTING.md).

## The scoreboard

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/lead-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/lead-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/lead-dark.svg">
  <img src="docs/images/lead-light.svg" width="896" alt="Nine metrics on one scale, with Mailwoot as the line at the left and every rival as a dot. The nearest rival needs 4.7 times as long for the layout of a mail, 6 times for the slowest 5 %, 2.2 times the memory, 23 times as long for a key, 36 times for the slowest 5 % of keys, 1.1 times the disk, 3.2 times as long to build the index, 29 times for an inbox and 30 times for the unread mail.">
</picture>

The blue line is Mailwoot and every dot is a rival. A dot at 10 × needs ten times as much time, memory or disk as we do. No dot is on our side of the line. The tenth metric is how a mail looks, and there [all 125 of ours are right](#speed-is-worth-nothing-if-the-mail-looks-wrong).

These are races between engines on one Linux server. Browser engines run in several processes, so they are not in the memory race. [Whole apps on one Mac](#what-stands-behind-the-line-at-the-top) come next. [Every figure, and how it was measured](docs/benchmarks.md#the-scoreboard)

### First with every single mail

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/mails-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/mails-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/mails-dark.svg">
  <img src="docs/images/mails-light.svg" width="896" alt="125 dots for each of eight layout engines, one for each mail, on a scale from 0.1 to 30 ms. All dots of Mailwoot stand between 0.2 and 1.14 ms. Most of the others stand between 1 and 10 ms, and those of litehtml between 5 and 30.">
</picture>

Each dot is one of 125 newsletters and receipts, and Mailwoot was the fastest with each of them. Our slowest mail took 1.14 ms. The middle mail of the next engine took 1.74 ms.

## Numbers without a rival yet

Nobody has stood beside us in these so far. We measure them all the same.

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/blink-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/blink-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/blink-dark.svg">
  <img src="docs/images/blink-light.svg" width="896" alt="What fits in 100 ms, the blink of an eye: 8 folders opened at 11.9 ms each, 8 searches at 12.4 ms, or 6 mails at 14.3 ms.">
</picture>

If you could press that fast, a blink would be long enough for eight folders, eight searches or six mails. Each block is as wide as the time that Mailwoot took on a MacBook Pro.

- **250,000 senders** checked in one second, on one core. Each takes 0.004 ms
- **0.25 s** from the start to the first picture, with 60,000 mails in 21 accounts
- **6 MB** to download, with three engines inside. On your Mac it takes 14.5 MB
- **0 servers** of ours between you and your mail service

### What it had to survive

An invented Gmail swallowed 241,579 answers, and the program was killed 26,247 times in the middle of its work. Afterwards every mail, label and draft had to be as the person wanted it. Then came mails that were broken at random. The slowest of them took 38 ms.

<picture><source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/trust-narrow-dark.svg"><source media="(max-width: 600px)" srcset="docs/images/trust-narrow-light.svg"><source media="(prefers-color-scheme: dark)" srcset="docs/images/trust-dark.svg"><img alt="Squares that stand for 10,000 each. 65,826 mails sent: 0 lost or sent twice. 355,753 clicks: 0 undone. 3,079,643 broken mails: 0 crashes." src="docs/images/trust-light.svg" width="896"></picture>

The page on the left is [HTTPLeaks](https://github.com/cure53/HTTPLeaks), made by the security firm Cure53. The 53 addresses are all pictures. The holes were counted by [Trivy](https://github.com/aquasecurity/trivy) in the 129 libraries of Mailwoot and the 528 of Mailspring 2.0.2.

<picture><source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/race-safety-narrow-dark.svg"><source media="(max-width: 600px)" srcset="docs/images/race-safety-narrow-light.svg"><source media="(prefers-color-scheme: dark)" srcset="docs/images/race-safety-dark.svg"><img alt="Bar charts. Addresses contacted by a page with 285 ways to give you away: ours with pictures off 0, ours with pictures on 53, WebKit by itself 93. Known holes in the libraries inside: Mailwoot 0, Mailspring 73." src="docs/images/race-safety-light.svg" width="896"></picture>

[Where each of them comes from](docs/benchmarks.md#figures-without-a-rival)

## It tells you when a sender pretends

`hello@mailwoot.com` and `hello@mailwооt.com` are two different addresses. The second has two Cyrillic letters, and nobody can see that. Mailwoot can.

<img src="docs/images/warning.webp" width="896" alt="An invented mail from PayPal Support, help@paypa1.example. Above its text stands: This may be a fake sender. The address ends in paypa1.example. It looks like PayPal, but it belongs to somebody else. Beside it are the buttons Block and Trust Sender.">

| It warns you about | Such as |
| --- | --- |
| **An address that only looks right** | `paypa1.com`, `rnicrosoft.com`, or a letter of another alphabet |
| **A borrowed name** | "PT Bank Central Asia Tbk" or a person you write to, at the address of a stranger |
| **A borrowed logo** | The picture at the top is labelled with the name of a company that the mail does not come from |
| **A name that shows another address** | "ceo@yourbank.example", sent from somewhere else |
| **A borrowed address** | Your mail service checked the sender (DMARC), and could not confirm it |

**It learns who is who from your own mail.** Nobody can keep a list of every company, and your school was never on one. Mailwoot starts with a short list and then goes by your mail: after about ten mails from one place it knows who that is, and it tells you when somebody else uses that name. Ten mails from a look-alike do not make it a real one.

All of it happens on your Mac. Looking at one sender takes 0.004 ms, nothing is sent to anybody, and there is nothing to set up. [How it decides](engine/src/doubt.rs)

## Fewer newsletters, and you decide which

Many apps empty your inbox by hiding mail from you. Mailwoot shows you who fills it, and you say what happens.

<img src="docs/images/subscriptions.webp" width="896" alt="The page Subscriptions: six senders, how much each of them wrote in 90 days, and under each the buttons Auto-Read and Unsubscribe.">

- **Unsubscribe** tells the sender, one of them or as many as you pick at once. The page says how each one went. If they still write after two weeks, the page says so, and you can block them.
- **Auto-Read** is for a newsletter that you want to keep. It stays in your Inbox and comes in as read, and so do its old issues.
- **Archive** clears away what a sender has left in your Inbox, with Undo beside it.

Nothing is hidden, sorted into another tab or thrown away unless you say so.

## A first draft of your answer, written on your Mac

Press Draft Reply and change what you like. No AI company reads your mail, because the model runs on your own Mac. There is no account to make, no key to paste and no MCP server. On our Mac it has written answers in English, German and French with Apple's model, and in Indonesian with Qwen. Read each draft before you send it, because a small model can still get something wrong.

You type a few words and press Draft Reply. A moment later the whole answer stands there:

<p>
  <img src="docs/images/draft-before.webp" width="49%" alt="A window for writing with the note: 3 pm ok. will bring the samples. need the final size from you.">
  <img src="docs/images/draft-after.webp" width="49%" alt="The same window after Draft Reply: Hi Laura, 3 pm on Thursday works for me. I will bring the paper samples, including the uncoated ones. I need the final size from you. See you then.">
</p>

- The draft is in the language of the mail, and says no more than the mail and your words do.
- Where Apple Intelligence is on and knows that language, there is nothing to download.
- Qwen knows more languages and keeps closer to your notes. It is an open model of 1.3 or 2.7 GB that you download once, and then it writes all your drafts.
- It writes drafts and never sends one by itself. Until you use it, it downloads nothing and takes no memory.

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
| **Results before your finger is up** | A key takes 0.05 ms in 230,000 mails, and you see every mail that fits. |
| **Newsletters as they were designed** | All 125 test mails look as they do in WebKit, the engine behind Apple Mail. |
| **One inbox for 21 accounts** | Unread, Spam, Trash and Sent work across all of them too. |
| **Old mail without the download** | Search also asks your mail service for the mail that is not on your Mac. |
| **A warning when a sender pretends** | The app compares each one with your own mail and with what your mail service found. |
| **Mail that stays yours** | There is no server of ours. Your mail is on your Mac and at your mail service. |
| **Numbers you can check** | Every race is in this repository. Run it on your own machine. |

## On a Mac

A MacBook Pro with M4 Pro, 60,000 invented mails in 21 accounts, a screen with 120 pictures a second.

### A search in 12 ms, a folder in 12, the next mail in 14

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/frames-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/frames-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/frames-dark.svg">
  <img src="docs/images/frames-light.svg" width="896" alt="Times on a Mac beside the pictures of a 120 Hz screen. From a key to the new list: 12.4 ms in the middle, 24.6 at worst. Another folder: 11.9 and 20.9. The next mail: 14.3 and 21.0. A mail far down the list: 15.6 and 23.7.">
</picture>

The blue bands are the pictures of the screen, one every 8.3 ms. In the middle, all three are ready for the second one.

Version 0.1.0 said 3.9 ms for a search and 9.8 ms for a folder. That clock stopped before the new rows were drawn. This one stops after it, so the figures are higher and closer to what you see.

### 21 MB when you close the window

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/memory-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/memory-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/memory-dark.svg">
  <img src="docs/images/memory-light.svg" width="896" alt="Memory from the start on: 39 MB just started, 61 MB after 60 mails, 46 MB with the window covered, 21 MB with the window closed, 38 MB with the window open again. The most at any moment was 89 MB.">
</picture>

How it gets there: on this screen macOS keeps eight bytes for each pixel that an app draws the usual way. We draw into surfaces of our own, cut so that a part of one colour takes nothing, black on white takes one byte and colour takes four. A window that nobody has seen for 20 seconds gives its pictures back, which leaves 46 MB. When you close the window, the app starts itself again without one, in less than a tenth of a second, and stays the same app to macOS.

### 1,800 pictures of scrolling, none missed

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/scroll-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/scroll-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/scroll-dark.svg">
  <img src="docs/images/scroll-light.svg" width="896" alt="360 pictures for each way to scroll. None was missed at reading speed, in a quick swipe, in a hard fling, through an open mail or with the scroller dragged through the whole list.">
</picture>

Every square is one picture of the screen. The fifth way to scroll is the hard one: the scroller flies through all 60,000 mails, and every row is new in every picture. On 23 December, 56 of 360 came late there. Several cores draw the list since then, and now all of them are in time.

### Timed, rebuilt, timed again

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/versions-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/versions-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/versions-dark.svg">
  <img src="docs/images/versions-light.svg" width="896" alt="Eight figures before and after each rebuild. Memory after 60 mails from 84 to 63 to 57 to 62 to 60 to 66 to 61 MB. The most memory at once from 143 to 75 to 85 to 89 to 89 to 99 to 89 MB. A click to the next mail from 19.3 to 15.6 to 16.2 to 17.1 to 14.3 ms. Start from 277 to 239 to 258 to 270 to 252 to 247 ms. The middle search from 1.33 to 2.07 to 0.04 to 0.05 ms. The slowest 5 % of searches from 20.5 to 4.86 to 1.06 to 1.07 ms. Building the index from 40.7 to 17.4 to 13.3 to 2.3 s. The index on disk from 91 to 54.1 to 59.1 to 50 MB.">
</picture>

Not every line goes down each time. The first build of version 0.1.2 took 66 MB after 60 mails and 99 MB at most, more than the version before. We found two groups of threads that drew side by side, and pictures that were copied for nothing. The next build takes 61 and 89 MB, and it opens the next mail in 14.3 ms, after 17.1.

In its last step the index lost 9 MB and is built in 2.3 seconds instead of 13.3, because eight threads now share the work. Its middle search went from 0.04 to 0.05 ms, which is within what one run differs from the next. The first four come from the Mac, the others from the index on our server.

These are the figures of version 0.1.2, which measured itself on 24 December 2026. The one to download is 0.1.14. In a race of four turns each, version 0.1.6 opened a folder in 10.4 ms, where 0.1.5 took 12.4. The report has [that race and every run since](docs/benchmarks.md#versions-013-to-0114), with the figures of 0.1.1. Both ran with the look of macOS 27, in a window of 1728 x 1084 points, without a connection to Gmail. [How they were taken](docs/benchmarks.md#on-a-mac)

## The engine in your mail app

One mail, eight engines, slowed down 1,000 times:

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/race-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/race-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/race-dark.svg">
  <img src="docs/images/race-light.svg" width="896" alt="A race from HTML to finished layout. Mailwoot 0.37 ms, PlutoBook 1.74, Blitz 2.4, Blitz in Flectar 2.94, Chromium 3.42, WebKit 3.67, Gecko 4.33, litehtml 9.65.">
</picture>

From the HTML of a mail to its finished layout, the median of 125 public newsletters and receipts. And this is where you find those engines:

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/apps-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/apps-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/apps-dark.svg">
  <img src="docs/images/apps-light.svg" width="896" alt="The time that the engine of each mail app takes for one mail. Mailwoot 0.37 ms, Flectar Mail 2.94, Mailspring and KMail 3.42, Apple Mail, Evolution and Geary 3.67, Thunderbird 4.33, Hyperbox 9.65.">
</picture>

These are the times of the engines, not of the finished apps. Hyperbox has changes of its own in litehtml, and that copy was not raced.

### Speed is worth nothing if the mail looks wrong

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/waffle-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/waffle-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/waffle-dark.svg">
  <img src="docs/images/waffle-light.svg" width="896" alt="125 squares for each engine, filled when the mail looks as it does in WebKit. Mailwoot 125, Chromium 121, litehtml 87, Gecko 86, Blitz in Flectar 27, PlutoBook 14, Blitz 13.">
</picture>

One square for each of the 125 mails. WebKit is the engine behind Apple Mail, so it is our measure. This is what a different look means:

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/likeness-narrow-dark.webp">
  <source media="(max-width: 600px)" srcset="docs/images/likeness-narrow-light.webp">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/likeness-dark.webp">
  <img src="docs/images/likeness-light.webp" width="896" alt="The same newsletter four times. WebKit and Mailwoot draw it the same way. litehtml moves the pictures to the left, and Blitz breaks a row of four products into two rows.">
</picture>

The mail above is one of the 125, chosen because it shows what goes wrong elsewhere. The grey boxes stand in for its photos.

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
  <img src="docs/images/race-search-light.svg" width="896" alt="Our word index against Tantivy, FTS5 and Xapian: 0.05 ms per key in the median, 1.07 ms for the slowest 5 %, 50 MB on disk, built in 2.3 s">
</picture>

SQLite's FTS5 is what Mailspring, Geary, Godwit, Nimbra, Flectar Mail and Hyperbox search with. KMail uses Xapian. "FTS5, newest 50" may stop after 50 mails, and all others find every mail. The first picture says 500 times: that is FTS5 with prefix lists, finding every mail. Our median was 2.07 ms before [these changes](docs/benchmarks.md#from-207-to-005-ms).

## An inbox is one pass through memory

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="docs/images/race-lists-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="docs/images/race-lists-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/race-lists-dark.svg">
  <img src="docs/images/race-lists-light.svg" width="896" alt="Listing 63,251 conversations: Mailwoot 3.45 ms, SQLite 99.76 ms. Counting unread mail in 21 accounts: 1.89 ms against 56.88 ms">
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

## Install it

1. Open [Mailwoot.dmg](https://github.com/blackshrub/mailwoot/releases/latest/download/Mailwoot.dmg) and drag Mailwoot to Applications. Apple has checked it, so macOS opens it without a warning.
2. Open Mailwoot and add your account. For Gmail, Outlook.com and Microsoft 365 you sign in on the page of Google or Microsoft. For iCloud, Yahoo and Fastmail you use an app password from your mail service.

New versions come by themselves. Mailwoot looks for one when you open it, and a moment later the window is back as the new version. While you use it, a button in the sidebar offers the restart. You never need to download it again.

**Google is still reviewing Mailwoot.** Until that is done, Google shows a warning when you add a Gmail account, and only the first 100 accounts can be added. Microsoft writes "unverified" under our name for now. Mail from other services is not affected.

## What works today

<table>
<tr><td width="33%" valign="top"><img src="docs/images/feature-photos.webp" alt="A mail with twelve photos. Three of them show on cards above the text, with Save All and Show All."><br>Photos and files stand above the text</td><td width="33%" valign="top"><img src="docs/images/feature-invitation.webp" alt="An invitation to a meeting on 28 December, with the buttons Accept, Maybe and Decline."><br>Answer an invitation where it stands</td><td width="33%" valign="top"><img src="docs/images/feature-code.webp" alt="A mail with the code 482 913, and a button Copy 482913 beside the sender."><br>Copy a code in one click</td></tr>
<tr><td width="33%" valign="top"><img src="docs/images/feature-file.webp" alt="A search that found the word moored inside the file Berth contract.pdf."><br>Find a word inside a PDF or a scan</td><td width="33%" valign="top"><img src="docs/images/feature-send-later.webp" alt="Send Later: later today, tomorrow, next week, or a date and time of your own."><br>Send it later</td><td width="33%" valign="top"><img src="docs/images/feature-paper.webp" alt="The style Paper: the open mail lies on a sheet of its own."><br>Pick Paper, the second style</td></tr>
<tr><td width="33%" valign="top"><img src="docs/images/feature-dark.webp" alt="The dark window with an open newsletter, which is dark too."><br>Use it in the dark</td><td width="33%" valign="top"><img src="docs/images/feature-remind.webp" alt="Remind Me if Nobody Answers: tomorrow, in 3 days, in a week, or a date and time of your own."><br>Hear about it when nobody answers</td><td width="33%" valign="top"><img src="docs/images/feature-rule.webp" alt="A rule for bills from the printer. It says that 3 messages on this Mac fit."><br>See what a rule will do first</td></tr>
<tr><td width="33%" valign="top"><img src="docs/images/feature-signature.webp" alt="A signature in HTML, and below it how it will look."><br>Write a signature as HTML</td><td width="33%" valign="top"><img src="docs/images/feature-snooze.webp" alt="Snooze: later today, tomorrow, next week, or a date and time of your own."><br>Put a mail off until it suits you</td><td width="33%" valign="top"><img src="docs/images/feature-under.webp" alt="The list at the top, and the open mail with its photos below it."><br>Have the open mail below the list</td></tr>
<tr><td width="33%" valign="top"><img src="docs/images/feature-templates.webp" alt="Three templates, one of them open: Quote for menu cards."><br>Keep a template for what you write often</td><td width="33%" valign="top"><img src="docs/images/feature-labels.webp" alt="Apply Labels: Clients, Family and Invoices, with a field to search or type a new name."><br>Give it a label</td><td width="33%" valign="top"><img src="docs/images/feature-find.webp" alt="The open mail with a field for a word, and the places where it stands marked."><br>Find a word in the open mail</td></tr>
</table>

- Gmail, and Outlook.com and Microsoft 365 through Microsoft Graph. You sign in on the page of Google or Microsoft, and your mail is there without a setting to change first. Some companies let only their administrator approve a mail app, and then Mailwoot writes that request for you
- iCloud, Yahoo, Fastmail, GMX and other mail over IMAP and SMTP. You type the address and the password, and Mailwoot finds the servers. You can also enter the server settings yourself. IMAP is new here: it was tested against a mail server that we made up to fail in every way, so [tell us](https://github.com/blackshrub/mailwoot/issues) when yours does something else
- All your accounts in one list, with Unread, Spam, Trash and Sent across all of them
- New mail comes in by itself. If you have scrolled down, a button says how many new messages there are and takes you to them
- Whole conversations, with the pictures of the mail. Older mail under an answer is folded away until you ask for it
- Everybody a mail went to: one click on the line under the sender shows all names and addresses in To, Cc and Bcc
- The logo of a company beside its mail, from the company itself
- Two styles to choose from: Classic, and Paper, which lays the open mail on a sheet of its own with a larger subject
- Writing, answering one person or everybody, and forwarding, with files, pictures, templates, and suggestions for recipients that leave what you type alone
- [A first draft of your answer](#a-first-draft-of-your-answer-written-on-your-mac), written on your Mac from the mail and a few words that you type
- Signatures written as they will look, or as HTML with a preview beside it
- Attachments above the text, where you see them before you read. Photos show on their cards, one click opens a file, and another saves them all
- Drafts that stand in the list as soon as you close them, also without a network. They are marked in red, with Edit and Delete beside them
- Mail that was not sent stays in sight: a red button in the sidebar opens it with all you wrote, and says why it did not go
- Drafts that are saved while you type, sending later, a moment to take a sent mail back, and a reminder when nobody answers
- A verification code copied with one click, and Accept, Maybe or Decline on an invitation to a meeting
- Labels, pinning, and putting a mail off until later
- A warning when a sender is not who they say they are or shows the logo of somebody else, which learns from your own mail
- Unsubscribe in one click that tells the sender, and blocking by sender or by domain
- [Every subscription on one page](#fewer-newsletters-and-you-decide-which), and Auto-Read for the ones that you want to keep
- Swipe to archive, flag, mark as read or throw away, and undo
- Rules for new mail. Each one shows how many of your mails fit before you turn it on, and can do the same with those
- Remove Account takes the mail off your Mac and ends the access of Mailwoot at Google
- The open mail beside the list, under it or over it, a smaller or larger interface, and each mail on a line of its own if you do not like conversations
- Finding a word in the open mail, and no notifications from a sender that you mute
- Search on your Mac and in the old mail that is still only at your mail service
- Search inside attachments of the last 90 days: PDFs, scanned pages and photos with text. The result names the file, and your Mac reads all of them itself
- Old mail from other apps, brought in as mbox, eml or emlx files
- New versions that come by themselves. Open Mailwoot and it is up to date a moment later. While you use it, a button in the sidebar offers the restart, and you are back at the same mail
- Keyboard shortcuts that you can change, with ⌘K for the search, notifications of macOS, the unread number on the Dock icon with or without them, a dark theme and a Settings window
- The look of macOS 27: its toolbar, sidebar, glass and accent colour

## What comes next

The race against whole apps on one Mac, and a smaller start.

Copy Code on a notification is in the app already. We have not tried it on a Mac yet, so it is not in the list above. Copying the code from the open mail works.

## Questions people ask

**Which Macs does it run on?** Macs with Apple silicon and macOS 14 or newer. We test on macOS 27. If you have macOS 14, 15 or 26, [tell us what looks wrong](https://github.com/blackshrub/mailwoot/issues/10).

**What does it cost?** Nothing. There is no paid version, no advertising and no account to make with us.

**Does it open Outlook and Microsoft 365?** Yes, since version 0.1.9. Press Continue with Microsoft and sign in on Microsoft's page. IMAP does not have to be on. At some companies an administrator has to approve every mail app first. Mailwoot then says so and gives you the request to send.

**My Apple Account ends in @gmail.com. How do I add my iCloud mail?** Choose Another Email Address and type your iCloud address, which ends in @icloud.com, @me.com or @mac.com. The password is an [app-specific password](https://support.apple.com/102654) from Apple. Paste it as you copied it.

**Can I keep using Apple Mail or the app on my phone?** Yes. They all open the same mailbox at your mail service, so a mail that you read, answer or trash here is read, answered or trashed there too.

**Who can read my mail?** You, your mail service, and nobody at Mailwoot. Your Mac talks to the mail service directly, and there is no server of ours in between. The [privacy policy](https://mailwoot.com/privacy/) names everything that goes over the net.

**Does Draft Reply send my mail to an AI company?** No. The model runs on your Mac and never sends the answer for you.

**Is it Electron?** No. It is a Mac app written in Rust with the parts of macOS itself. WebKit shows the few mails that our own engine does not draw yet.

**Is there an app for Windows, Linux or the iPhone?** No, only for the Mac. The engine and its tests also run on Linux, which helps if you want to work on it.

**How do I remove it?** Choose Remove Accounts and Settings in the settings, under General. That also ends the access of Mailwoot at Google, on your other Macs too. Then put Mailwoot in the Trash, and the folder `Library/Application Support/com.mailwoot.app` in your home folder too. Your mail stays at your mail service.

## Take a number and make it smaller

Every change here is judged by a figure, so it is easy to see whether yours is an improvement. These four are open:

| Number | Now | Where | A way in |
| --- | --- | --- | --- |
| Memory after 60 mails | 61 MB | [`tiles.rs`](mac/src/tiles.rs) | The blocks in use add up to 20 MB, and the pages they lie on to 34. Find out what keeps those pages |
| The most memory at once | 89 MB while 60 mails are read | [`tiles.rs`](mac/src/tiles.rs) | Every core that draws has a canvas of its own. Try smaller bands |
| Memory of the list index | 4.9 MB for 100,000 mails, 6.6 before | [`index.rs`](engine/src/index.rs) | Read it straight from the file |
| Mails we hand to WebKit | right-to-left text, and CSS such as `filter` and `mask` | [`page`](engine/src/page) | Order the words of a line in both directions |

You need no Mac for most of this. The engine, its tests and all races run on Linux too, and one command takes you from a clone to green tests. [CONTRIBUTING.md](CONTRIBUTING.md) shows how to start, and the [good first issues](https://github.com/blackshrub/mailwoot/labels/good%20first%20issue) each name the file, the way in and the test that proves it. Questions and ideas go to [Discussions](https://github.com/blackshrub/mailwoot/discussions).

## Licence

GPL-3.0. The interface began as a port of Edison Mail, itself a changed version of Mailspring, and now follows the design of macOS 27. [NOTICE](NOTICE) lists what was taken and what is new. Mailwoot has no connection with the makers of either.
