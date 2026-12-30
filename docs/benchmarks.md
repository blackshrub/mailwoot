# Benchmarks

What each part of Mailwoot is built on, what other mail apps use for the same part, and how the two compare on the same mails.

**Ten metrics have been raced so far, and Mailwoot is first in all ten.** Four of them are about [showing a mail](#showing-a-mail), four about [searching](#searching) and two about [listing](#listing).

The races below are between parts, not finished apps. A race of whole apps on one Mac has not been run yet. The section [On a Mac](#on-a-mac) has figures of Mailwoot alone.

All races ran on one server (Xeon Gold 6138, 2.0 GHz, Linux), one engine after the other. The layout of mails and Xapian were timed on 22 December 2026. The memory of the layout, the other word indexes and the lists were measured again on 24 December, with the code of version 0.1.2. The numbers are in [benchmarks.json](benchmarks.json), and `python3 race/charts.py` draws the charts from it.

## The scoreboard

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/lead-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="images/lead-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="images/lead-dark.svg">
  <img src="images/lead-light.svg" width="896" alt="Nine metrics on one scale, with Mailwoot as the line at the left and every rival as a dot. The nearest rival needs 4.7 times as long for the layout of a mail, 6 times for the slowest 5 %, 2.2 times the memory, 23 times as long for a key, 36 times for the slowest 5 % of keys, 1.1 times the disk, 3.2 times as long to build the index, 29 times for an inbox and 30 times for the unread mail.">
</picture>

The line is Mailwoot, and every dot is a rival. The tenth metric, how a mail looks, counts mails and has [a chart of its own](#showing-a-mail).

| | Mailwoot | Second place | Our lead |
| --- | ---: | --- | ---: |
| **Showing a mail** | | | |
| From HTML to finished layout | **0.37 ms** | 1.74 ms, PlutoBook | **4.7 × as fast** |
| The same, for the slowest 5 % of mails | **0.95 ms** | 5.74 ms, PlutoBook | **6 × as fast** |
| Mails that look as they do in WebKit | **125 of 125** | 121, Chromium | **4 more** |
| Memory while laying out | **7.4 MB** | 16.4 MB, PlutoBook | **55 % less** |
| **Searching 230,000 mails** | | | |
| From a key to every result | **0.05 ms** | 1.22 ms, FTS5 for the newest 50 | **23 × as fast** |
| The same, for the slowest 5 % of keys | **1.07 ms** | 38.29 ms, Tantivy | **36 × as fast** |
| Index on disk | **50.0 MB** | 56.8 MB, Tantivy | **12 % smaller** |
| Building that index | **2.3 s** | 7.3 s, Tantivy | **3.2 × as fast** |
| **Listing them in 21 accounts** | | | |
| An inbox of 63,251 conversations | **3.45 ms** | 99.76 ms, SQLite | **29 × as fast** |
| Unread mail of every account | **1.89 ms** | 56.88 ms, SQLite | **30 × as fast** |

"Second place" is the best of the others in that metric.

## What the apps are built on

| App | Shows a mail with | Window | Searches words with |
| --- | --- | --- | --- |
| **Mailwoot** | own layout engine, Core Text | AppKit, from Rust | own index |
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

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/mails-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="images/mails-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="images/mails-dark.svg">
  <img src="images/mails-light.svg" width="896" alt="125 dots for each of eight layout engines, one for each mail, on a scale from 0.1 to 30 ms. All dots of Mailwoot stand between 0.2 and 1.14 ms. Most of the others stand between 1 and 10 ms, and those of litehtml between 5 and 30.">
</picture>

Mailwoot was the fastest with each of the 125 mails. The smallest lead was 1.3 times, with a mail that is almost plain text. The slowest mail of ours took 1.14 ms.

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/waffle-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="images/waffle-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="images/waffle-dark.svg">
  <img src="images/waffle-light.svg" width="896" alt="125 squares for each engine, filled when the mail looks as it does in WebKit. Mailwoot 125, Chromium 121, litehtml 87, Gecko 86, Blitz in Flectar 27, PlutoBook 14, Blitz 13.">
</picture>

125 public newsletter and receipt templates, 700 points wide, the same fonts for every engine, pictures replaced by boxes of the same size. The time runs from the HTML text to the finished layout.

A browser engine is built for any web page: scripts, live changes to the page, several processes. A mail needs none of that. Our engine reads the HTML and CSS that mails use, lays the page out once and keeps only the result.

- "Looks like WebKit's" means that less than 5 % of the picture differs. WebKit is the measure because Apple Mail shows mails with it, so it has no bar of its own in that chart.
- 71 of the templates were used while the engine was written. The other 54 came later: 52 of them passed at first sight and the last two after three fixes.
- Mails that the engine is unsure about, such as right-to-left text, are shown by the web view of macOS.
- Memory is the peak of the test program while it lays out 71 mails and draws none of them (`race mail2 700 none fonts`). Until 24 December this page showed the peak with the drawing for the comparison of pictures: 20.1 MB for ours and 35.2 for the next one. Browsers run in several processes, so they are left out of that chart.
- Versions: PlutoBook 0.21, Blitz 0.3.0-beta.6, Flectar's copy of Blitz 0.3.0-beta.4, litehtml 0.10, Chromium 156, Firefox 159, WebKit from Playwright build 2405. Hyperbox patches litehtml, and that patched copy was not raced.

## Searching

<picture><source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/keys-narrow-dark.svg"><source media="(max-width: 600px)" srcset="images/keys-narrow-light.svg"><source media="(prefers-color-scheme: dark)" srcset="images/keys-dark.svg"><img alt="Every key of the search race as a dot, for six indexes, on a scale from 0.01 to 1,000 ms" src="images/keys-light.svg"></picture>

<picture><source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/race-search-narrow-dark.svg"><source media="(max-width: 600px)" srcset="images/race-search-narrow-light.svg"><source media="(prefers-color-scheme: dark)" srcset="images/race-search-dark.svg"><img alt="Bar charts of five word indexes: median and slowest 5 % per key, size on disk and time to build" src="images/race-search-light.svg"></picture>

230,000 invented mails with 303 MB of text. 76 inputs, typed key by key, and every engine returns every mail that fits: 6,390,283 hits in all, the same number for each.

While you type, the last word is unfinished, so "s" has to find every mail with a word that begins with s. General search libraries look up each of those words and merge the lists. Our index keeps finished lists for beginnings of one to three letters, and packs its lists by how close together the mail numbers stand.

### From 2.07 to 0.05 ms

Our index was once slower than the quickest way to ask FTS5. Three changes turned that around, and none of them keeps answers. A fourth made it quick to build:

1. Every entry of a list used to be packed as one piece, so the place of an entry depended on all entries before it. Now the high bits of a list stand together and the low bits stand together. For a word that more than one mail in five holds, the high bits are one bit for each mail, and the search takes them over 64 mails at a time.
2. The index consists of a few files. Each list now counts from its own first mail, so the lists in the later files are dense too.
3. A second thread writes the files while the next mails are read, and files are joined less often.
4. Since 24 December up to eight threads take the mails apart, each its own share, and as many join the files. Half of the cores stay free for the person. The lists also take less room.

| Our index | Median per key | Slowest 5 % | Slowest | On disk | Built in |
| --- | ---: | ---: | ---: | ---: | ---: |
| First version | 1.33 ms | 20.5 ms | 24.8 ms | 91.0 MB | 40.7 s |
| Packed lists, lists for beginnings | 2.07 ms | 4.86 ms | 5.91 ms | 54.1 MB | 17.4 s |
| Lists in pieces, two threads | 0.04 ms | 1.06 ms | 2.10 ms | 59.1 MB | 13.3 s |
| Eight threads build | **0.05 ms** | **1.07 ms** | **1.87 ms** | **50.0 MB** | **2.3 s** |

- "FTS5, newest 50" has prefix lists and may stop after the newest 50 mails. That is the quickest way to ask FTS5, and it finds 3,796 mails where the others find all of them. It is second in the median and still needs 50 ms for its slowest 5 %.
- Each input was asked five times, and its median counts. The figures are those of the last of three runs. Over the three, building took 2.2 to 3.4 s for ours and 7.3 to 9.5 s for Tantivy, and the median key 0.046 to 0.053 ms for ours and 6.8 to 9.6 for Tantivy.
- Ours and Tantivy could use the same 16 cores. Tantivy writes with 8 threads, the most it allows, and joins its parts into one at the end. The first version of this race gave it one thread: that took 16.6 s and 78.7 MB, with 14.16 ms for the median key.
- The apps set FTS5 up in their own ways. This race measures the library with one common setup.

## Listing

<picture><source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/race-lists-narrow-dark.svg"><source media="(max-width: 600px)" srcset="images/race-lists-narrow-light.svg"><source media="(prefers-color-scheme: dark)" srcset="images/race-lists-dark.svg"><img alt="Bar charts: listing an inbox and counting unread conversations, our index against SQLite" src="images/race-lists-light.svg"></picture>

The same 230,000 mails in 21 accounts. SQLite had an index that covers the whole question. Ours keeps the few fields that a list needs side by side in one file, so a list is one pass through memory.

## On a Mac

MacBook Pro with M4 Pro, macOS 27.2, 120 Hz, a window of 1728 x 1084 points, 60,000 invented mails in 21 accounts, version 0.1.2 on 24 December 2026, with the look of macOS 27. The version to download is 0.1.15, and [every run since](#versions-013-to-0115) stands below. Version 0.1.1 ran the same trial on the same Mac that morning, and its figures stand in the last column. The app opens, types and scrolls by itself, and takes the time until everything is drawn and the new picture is handed to macOS. Memory is what the `footprint` tool of macOS says. The invented accounts have no connection to Gmail, so what 21 open connections add is not in these figures.

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/frames-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="images/frames-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="images/frames-dark.svg">
  <img src="images/frames-light.svg" width="896" alt="Times on a Mac beside the pictures of a 120 Hz screen. From a key to the new list: 12.4 ms in the middle, 24.6 at worst. Another folder: 11.9 and 20.9. The next mail: 14.3 and 21.0. A mail far down the list: 15.6 and 23.7.">
</picture>

| | Middle | Slowest 5 % | Worst | Version 0.1.1: middle, slowest 5 %, worst |
| --- | --- | --- | --- | --- |
| Click to the next mail, 29 times | 14.3 ms | 20.7 ms | 21.0 ms | 16.2, 18.8, 19.7 ms |
| Click to a mail far away, 30 times | 15.6 ms | 20.2 ms | 23.7 ms | 18.3, 22.0, 30.7 ms |
| A key in the search field to the new list | 12.4 ms | 15.9 ms | 24.6 ms | 11.8, 14.2, 25.4 ms |
| Another folder or account | 11.9 ms | 20.2 ms | 20.9 ms | 14.6, 17.5, 26.4 ms |
| Start to the first picture, 12 times | 247 ms | | 257 ms | 270 ms, worst 279 |

**The clock changed.** Version 0.1.0 said 3.9 ms for a key and 9.8 ms for another folder. That clock stopped when the list was ready, before macOS had drawn its rows. Since version 0.1.1 it stops after the rows are drawn. Our engine takes 1.3 ms of a key and 0.4 ms of another folder, after 1.7 and 1.0 ms in version 0.1.1. The rest is drawing. The clock for a mail and for the start has always waited for the picture.

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/memory-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="images/memory-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="images/memory-dark.svg">
  <img src="images/memory-light.svg" width="896" alt="Memory from the start on: 39 MB just started, 61 MB after 60 mails, 46 MB with the window covered, 21 MB with the window closed, 38 MB with the window open again. The most at any moment was 89 MB.">
</picture>

| Memory | | Version 0.1.1 |
| --- | --- | --- |
| After the start | 39 MB | 41 MB |
| After 60 mails were read | 61 MB | 60 MB |
| 5 seconds later | 59 MB | 59 MB |
| The most it took at any moment | 89 MB | 89 MB |
| The window covered or hidden | 46 MB | 59 MB |
| Started again without a window, 3 seconds later | 21 MB | 22 MB |
| The window made again after that | 38 MB | 40 MB |

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/scroll-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="images/scroll-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="images/scroll-dark.svg">
  <img src="images/scroll-light.svg" width="896" alt="360 pictures for each way to scroll. None was missed at reading speed, in a quick swipe, in a hard fling, through an open mail or with the scroller dragged through the whole list.">
</picture>

| Scrolling at 120 Hz, 360 pictures each | Missed | Version 0.1.1 |
| --- | --- | --- |
| Reading speed | 0 | 0 |
| A quick swipe | 0 | 0 |
| A hard fling | 0 | 0 |
| The scroller dragged through the whole list | 0 | 0 |
| Through an open mail | 0 | 0 |

The run of 23 December missed 56 with the scroller. There every row of the list is new in every picture, and one core had to draw them all within 8.3 ms. Several cores draw them now. The most memory at any moment had gone up from 75 to 85 MB that day, because each core that draws has a canvas of its own. Since then only the fast cores help. The most is 89 MB in versions 0.1.1 and 0.1.2. In the trial the app starts itself again 2 seconds after the window was closed instead of 120.

**How much a run differs from the next.** Four runs on the morning of 23 December, before several cores drew the text of a mail, gave 18.3, 20.5, 18.3 and 19.3 ms for the next mail, and three of them gave 5.9, 8.1 and 8.4 ms for another folder, with the old clock. So a millisecond or two more or less says nothing. The build just before version 0.1.1 was measured with the new clock, half an hour earlier. It gave 12.1 ms for a key, 14.6 for another folder, 15.5 for the next mail and 18.1 for a mail far away. The build just before version 0.1.0 had the old clock. It gave 3.8 ms for a key, 9.7 for another folder, 18.0 for the next mail, 19.2 for a mail far away, 269 ms to the first picture and 62 MB after 60 mails, and it missed four pictures of 1,800.

**Two builds of version 0.1.2.** The first build of that day took 66 MB after 60 mails, 65 with the window covered and 99 MB at most. It went to the next mail in 17.1 ms, opened a folder in 11.3, answered a key in 11.7, went to a mail far away in 15.2 and showed the first picture after 252 ms. It missed four pictures of 1,800. Then three things changed:

1. Two groups of threads could draw at the same time, each with canvases of its own, and also on the thrifty cores. Now there is one queue and one group.
2. The decoded pictures of a mail were copied into memory that macOS may take back. `footprint` showed that it could take them back before, too, so the copies are gone.
3. A covered window had let go of its surfaces, but macOS went on counting 14 MB of them as ours. Now they are emptied first.

The build after that is the one in the tables.

**What went up.** Beside version 0.1.1, memory is 1 MB higher right after the last of 60 mails, and the same five seconds later. A key takes 12.4 ms in the middle, after 11.8. The slowest 5 % are slower for the next mail (20.7 ms, after 18.8), for a folder (20.2, after 17.5) and for a key (15.9, after 14.2). The first picture comes in 247 ms, and the build of 23 December needed 239. With the old clock, another folder went from 5.5 to 9.8 ms between 23 December and version 0.1.0, and a key from 2.9 to 3.9 ms.

### Versions 0.1.3 to 0.1.15

Version 0.1.3 changed how updates arrive and not how mail is drawn. It ran the same trial three times on 24 December 2026, each time as a new build. Version 0.1.4 ran it once that day. It draws a part of the sidebar again when a symbol of macOS was not there yet, and that step took 0.0 ms in the middle and in the slowest 5 %. Even so its run was the slowest of them all for the next mail and for a folder, also in parts that had not changed. Version 0.1.5 puts a draft into the list when it is written and lines up many small things. It ran three times, each time as a new build. The first of them was the fastest, and the last one, which went out, was the slowest of the first eight runs for a mail far away. The runs show how far one is from the next, so we drew no new charts.

Version 0.1.6 waits up to 6 ms for a new list, so that the window is drawn once and not twice, and lays out a short mail in the same turn. Its first build also woke the threads that draw as soon as a button went down. In the full run a folder then took 14.0 ms, longer than in any run of 0.1.5, so that build did not go out. We let three programs take turns on the same Mac, four times each. These are the averages of the four middle values, with the lowest and the highest behind them:

| | 0.1.5 | 0.1.6 with threads woken early | 0.1.6 without that |
| --- | --- | --- | --- |
| Another folder or account | 12.4 ms (12.1 to 12.7) | 14.3 ms (13.7 to 14.7) | 10.4 ms (9.8 to 11.1) |
| A key in the search field to the new list | 11.7 ms (11.4 to 11.8) | 12.5 ms (12.4 to 12.7) | 11.2 ms (10.9 to 11.6) |
| Click to a mail far away | 16.9 ms (15.0 to 17.8) | 16.9 ms (15.4 to 17.5) | 15.2 ms (14.7 to 16.4) |
| Click to the next mail | 14.4 ms (13.9 to 15.1) | 14.4 ms (13.2 to 15.2) | 13.9 ms (13.6 to 14.3) |

For a folder, each of the four runs without early waking was faster than each run of 0.1.5. In the other three rows the ranges overlap, so there we claim nothing. The early waking is gone from the build to download. The table below has the full run of both builds.

Version 0.1.7 has a second style and many repairs. Its full run on 25 December 2026 took more memory than the run of 0.1.6 the day before: 3 MB more after 60 mails, and 5 MB more with the window covered. So we let both versions take turns on the same Mac, three times each. After 60 mails 0.1.6 took 60.7 MB on average (60 to 61) and 0.1.7 took 60.3 MB (60 to 61). Five seconds later it was 59.7 and 59.3 MB, and with the window covered 46.7 and 46.0 MB. Version 0.1.6 itself took about 3 MB more than the day before, so the difference in the table comes from the Mac and not from the version. Version 0.1.8 makes the engine safer and changes nothing that is measured here. Version 0.1.9 adds Outlook.com and Microsoft 365. Its full run took 3 MB less after 60 mails and 4 MB less with the window covered than the run of 0.1.8 that morning. That is as much as one run differs from another, so we claim no gain from it.

Version 0.1.10 draws the unread number on its icon by itself for as long as macOS does not show one. Its first build kept the icon in every size for that, which took 2 MB with the window open and 3 MB without. The build to download keeps one small picture. In the full run its start took 274 ms against 242 ms for 0.1.9, so both took turns on the same Mac, seven starts each: 276 ms for 0.1.9 and 254 ms for 0.1.10, the middle of each.

Version 0.1.15 marks a mail as read once it is on the screen. In its full run on 30 December 2026 the start took 290 ms against 256 ms for 0.1.14, and 10 pictures were missed against 4. The first six starts of that run took 246 ms and the last six 333 ms, the middle of each, with the same program. The two versions did not take turns this time, so we cannot say whether the difference comes from the version or from the Mac.

| | 0.1.2 | 0.1.3, first | 0.1.3, second | 0.1.3, third | 0.1.4 | 0.1.5, first | 0.1.5, second | 0.1.5, third | 0.1.6, not released | 0.1.6, to download | 0.1.7 | 0.1.8 | 0.1.9 | 0.1.10 | 0.1.11 | 0.1.12 | 0.1.13 | 0.1.14 | 0.1.15 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Click to the next mail: middle, slowest 5 %, worst | 14.3, 20.7, 21.0 ms | 16.1, 19.0, 21.0 ms | 13.9, 17.5, 17.8 ms | 15.4, 19.1, 19.4 ms | 17.1, 20.0, 22.3 ms | 12.4, 15.4, 16.5 ms | 14.9, 19.9, 21.0 ms | 14.7, 18.2, 19.5 ms | 13.1, 16.9, 17.6 ms | 14.4, 17.2, 17.8 ms | 13.7, 16.9, 20.2 ms | 14.5, 19.6, 19.9 ms | 13.4, 18.6, 18.6 ms | 14.2, 18.1, 18.5 ms | 13.3, 17.4, 18.2 ms | 14.1, 17.2, 17.2 ms | 14.2, 17.4, 18.1 ms | 14.3, 19.0, 19.5 ms | 12.5, 15.7, 15.9 ms |
| Click to a mail far away | 15.6, 20.2, 23.7 ms | 15.9, 20.6, 25.7 ms | 15.4, 21.4, 27.9 ms | 16.2, 19.7, 29.8 ms | 16.9, 19.9, 29.9 ms | 13.4, 16.0, 16.9 ms | 15.3, 20.0, 20.4 ms | 17.0, 21.7, 28.2 ms | 14.7, 23.4, 24.2 ms | 15.1, 17.2, 24.0 ms | 14.1, 17.2, 22.5 ms | 14.9, 18.0, 23.5 ms | 13.5, 17.9, 18.6 ms | 15.0, 18.6, 24.2 ms | 14.8, 21.8, 24.4 ms | 14.8, 17.8, 18.0 ms | 15.3, 18.4, 25.0 ms | 15.1, 18.3, 21.6 ms | 13.3, 17.8, 23.5 ms |
| A key in the search field to the new list | 12.4, 15.9, 24.6 ms | 12.6, 15.5, 26.5 ms | 11.0, 14.6, 25.5 ms | 12.3, 15.4, 25.2 ms | 12.9, 15.8, 27.5 ms | 11.7, 13.4, 18.8 ms | 12.4, 16.2, 24.9 ms | 11.8, 14.8, 26.7 ms | 11.7, 15.2, 19.8 ms | 11.1, 13.7, 21.7 ms | 11.7, 13.7, 19.8 ms | 11.1, 13.4, 22.6 ms | 11.9, 14.5, 17.1 ms | 10.4, 12.7, 19.2 ms | 11.0, 13.6, 30.8 ms | 11.1, 13.9, 22.2 ms | 11.1, 14.2, 18.7 ms | 10.4, 14.3, 22.1 ms | 10.4, 14.4, 15.5 ms |
| Another folder or account | 11.9, 20.2, 20.9 ms | 12.7, 21.6, 22.0 ms | 11.8, 17.5, 19.3 ms | 12.2, 17.4, 17.5 ms | 13.5, 20.4, 23.4 ms | 11.4, 17.8, 22.3 ms | 11.8, 19.8, 21.6 ms | 12.0, 16.3, 18.2 ms | 14.0, 17.1, 17.4 ms | 10.4, 15.9, 16.9 ms | 11.1, 14.6, 17.6 ms | 11.3, 14.7, 20.2 ms | 11.0, 13.8, 17.7 ms | 10.0, 14.7, 15.5 ms | 10.6, 16.9, 18.5 ms | 10.4, 16.9, 18.8 ms | 11.1, 15.9, 18.1 ms | 10.3, 17.6, 18.1 ms | 8.9, 12.0, 13.4 ms |
| Start to the first picture: middle, worst of 12 | 247, 257 ms | 240, 273 ms | 250, 260 ms | 252, 344 ms | 246, 265 ms | 242, 266 ms | 250, 292 ms | 249, 267 ms | 247, 256 ms | 250, 267 ms | 249, 261 ms | 256, 277 ms | 242, 262 ms | 274, 297 ms | 248, 330 ms | 248, 256 ms | 253, 269 ms | 256, 269 ms | 290, 361 ms |
| Memory after the start | 39 MB | 38 MB | 38 MB | 39 MB | 40 MB | 41 MB | 40 MB | 40 MB | 40 MB | 40 MB | 42 MB | 42 MB | 39 MB | 41 MB | 39 MB | 40 MB | 42 MB | 42 MB | 40 MB |
| After 60 mails, and 5 seconds later | 61, 59 MB | 57, 56 MB | 58, 57 MB | 61, 60 MB | 60, 59 MB | 61, 60 MB | 60, 59 MB | 60, 59 MB | 58, 57 MB | 58, 57 MB | 61, 60 MB | 61, 60 MB | 58, 58 MB | 59, 58 MB | 58, 57 MB | 60, 59 MB | 60, 59 MB | 62, 61 MB | 61, 60 MB |
| The window covered | 46 MB | 42 MB | 42 MB | 46 MB | 46 MB | 46 MB | 46 MB | 46 MB | 43 MB | 42 MB | 47 MB | 47 MB | 43 MB | 44 MB | 42 MB | 43 MB | 45 MB | 47 MB | 45 MB |
| The window closed, and open again | 21, 38 MB | 21, 37 MB | 21, 38 MB | 21, 39 MB | 21, 39 MB | 21, 40 MB | 22, 40 MB | 22, 40 MB | 21, 40 MB | 21, 40 MB | 22, 40 MB | 22, 41 MB | 22, 41 MB | 22, 41 MB | 22, 42 MB | 23, 42 MB | 24, 43 MB | 23, 43 MB | 23, 43 MB |
| The most at any moment | 89 MB | 84 MB | 86 MB | 88 MB | 92 MB | 87 MB | 90 MB | 85 MB | 94 MB | 86 MB | 93 MB | 89 MB | 84 MB | 90 MB | 90 MB | 89 MB | 87 MB | 96 MB | 90 MB |
| Pictures missed of 1,800 | 0 | 4 | 1 | 0 | 4 | 6 | 0 | 1 | 0 | 0 | 2 | 1 | 2 | 1 | 0 | 0 | 0 | 4 | 10 |

A signed copy also updated itself on this Mac, from a file on its own disk. The window was there again as the new version after 0.6 seconds. A real update has to come over the net first, which adds the time for 6.9 MB.

**What went before.**

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/versions-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="images/versions-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="images/versions-dark.svg">
  <img src="images/versions-light.svg" width="896" alt="Eight figures before and after each rebuild. Memory after 60 mails from 84 to 63 to 57 to 62 to 60 to 66 to 61 MB. The most memory at once from 143 to 75 to 85 to 89 to 89 to 99 to 89 MB. A click to the next mail from 19.3 to 15.6 to 16.2 to 17.1 to 14.3 ms. Start from 277 to 239 to 258 to 270 to 252 to 247 ms. The middle search from 1.33 to 2.07 to 0.04 to 0.05 ms. The slowest 5 % of searches from 20.5 to 4.86 to 1.06 to 1.07 ms. Building the index from 40.7 to 17.4 to 13.3 to 2.3 s. The index on disk from 91 to 54.1 to 59.1 to 50 MB.">
</picture>

Memory after 60 mails was 84 MB in the first run of 23 December, and the most at any moment 143 MB. The second run took 63 MB. A newsletter on a coloured ground used to take four bytes for each point of that ground. Now each band of the window is cut into parts, and a part of one colour takes nothing. The pictures of a mail also go when the mail does. The click did not get faster by it. Half of a click, 9.5 of 19.3 ms, was drawing on one core. With several cores that part takes 6.9 of 15.8 ms.

On 22 December, a plain window of the same size took 59 MB after 60 mails, went to the next mail in 14.6 ms and started in 230 ms. The pictures in the invented newsletters stayed empty in that run, and the window did not yet have the toolbar, sidebar and glass of macOS 27.

**What the toolbar of macOS costs.** On 23 December 2026 the app was started four times each way, in turns. These are the middle values.

| | First picture | Memory after the start |
| --- | --- | --- |
| The whole window | 295 ms | 45.5 MB |
| With the toolbar, without its buttons and search field | 238 ms | 37 MB |
| Without a toolbar | 239 ms | 36 MB |

So the toolbar itself was free, and what we put in it was not. The main window now has a toolbar of our own. Four more starts each way, in turns:

| | First picture | Memory after the start |
| --- | --- | --- |
| With the toolbar of macOS | 277 ms | 46.5 MB |
| With ours | 239 ms | 39 MB |

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/race-toolbar-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="images/race-toolbar-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="images/race-toolbar-dark.svg">
  <img src="images/race-toolbar-light.svg" width="896" alt="Start to first picture: 239 ms with our toolbar, 277 ms with the one of macOS. Memory after the start: 39 MB against 46.5 MB.">
</picture>

In an earlier run, leaving out the sidebar of macOS saved 9 ms and 3 MB, and leaving out the symbols saved 1 ms and 3 MB.

To repeat it: [tools/mac/memory.sh](../tools/mac/memory.sh).

## Figures without a rival

<picture>
  <source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/blink-narrow-dark.svg">
  <source media="(max-width: 600px)" srcset="images/blink-narrow-light.svg">
  <source media="(prefers-color-scheme: dark)" srcset="images/blink-dark.svg">
  <img src="images/blink-light.svg" width="896" alt="What fits in 100 ms, the blink of an eye: 8 folders opened at 11.9 ms each, 8 searches at 12.4 ms, or 6 mails at 14.3 ms.">
</picture>

Nobody else has been timed at these beside us yet. They come from our own runs.

| Figure | Where it comes from |
| --- | --- |
| 21 MB with the window closed | `footprint` on the Mac above, 3 seconds after the app started itself again without a window. The invented accounts have no connection to Gmail, so what open connections add is not in it |
| 250,000 senders in a second | 4.0 µs for each of 200,000 senders, with 5,000 people known, on one core of the server (three runs: 3.8, 4.1 and 4.2 µs). The test `how_fast` in [doubt.rs](../engine/src/doubt.rs) repeats it. This page said 0.002 ms before 23 December 2026, and that could not be repeated |
| 0.25 s to the first picture | 247 ms, the middle of twelve starts (221 to 257 ms) in the run above |
| 11.9, 12.4 and 14.3 ms | The middle values of the run above. The next picture of a 120 Hz screen is due after 8.3 ms |
| The blink of an eye | 0.1 to 0.4 s, from the [BioNumbers database](https://bionumbers.hms.harvard.edu/bionumber.aspx?id=100706) of Harvard. We compare with the shortest |
| 76 of 76 searches before the next picture | Every input of the [search race](#searching). The slowest took 1.873 ms |
| 7 MB to download | 6,529,327 bytes, `Mailwoot.dmg` of version 0.1.15. On the disk the app takes 14.6 MB, and 12.2 MB of that is the program. On 23 December 2026 the program was 4.7 MB. It uses SQLite, Core Text and WebKit from macOS |

## Reliability and safety

Run on our server on 23 December 2026, with the engine that the app uses. No other mail app has been through the first three tests yet.

<picture><source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/trust-narrow-dark.svg"><source media="(max-width: 600px)" srcset="images/trust-narrow-light.svg"><source media="(prefers-color-scheme: dark)" srcset="images/trust-dark.svg"><img alt="Squares that stand for 10,000 each. 65,826 mails sent: 0 lost or sent twice. 355,753 clicks: 0 undone. 3,079,643 broken mails: 0 crashes." src="images/trust-light.svg" width="896"></picture>

<picture><source media="(max-width: 600px) and (prefers-color-scheme: dark)" srcset="images/race-safety-narrow-dark.svg"><source media="(max-width: 600px)" srcset="images/race-safety-narrow-light.svg"><source media="(prefers-color-scheme: dark)" srcset="images/race-safety-dark.svg"><img alt="Bar charts. Addresses contacted by a page with 285 ways to give you away: ours with pictures off 0, ours with pictures on 53, WebKit by itself 93. Known holes in the libraries inside: Mailwoot 0, Mailspring 73." src="images/race-safety-light.svg" width="896"></picture>

| Test | Result | How it works |
| --- | --- | --- |
| 40,000 invented accounts | No mail lost, none sent twice, no click undone | [trial](../trial/src/main.rs) plays a person who clicks, writes and sends against an invented Gmail. That Gmail loses answers, shows old states, and sometimes says yes without doing it. The program is killed at any moment. 355,753 clicks, 65,826 mails sent, 241,579 answers lost, 26,247 kills. At the end every mail, label and draft has to be as the person wanted it, here and at Gmail |
| 3,079,643 broken mails | No crash, the slowest took 38 ms | `trial fuzz` takes a mail apart at random and gives it to every reader: the mail itself, its page at two widths, addresses, invitations and the search. Built with checks for overflowing numbers |
| [HTTPLeaks](https://github.com/cure53/HTTPLeaks) of Cure53, version 21b147c | Pictures off: 0 addresses. Pictures on: 53, all of them pictures | One page with 285 ways to make a mail program call a server. The same WebKit (Playwright 2405) without our rules goes to 93 addresses, with scripts, fonts and style sheets among them. Measured on Linux, and not yet on a Mac |
| Known holes in libraries | 0 in 129 libraries | [Trivy](https://github.com/aquasecurity/trivy) 0.77.0 on `Cargo.lock`, with its list of 23 December 2026. The same scan of `app/package-lock.json` in Mailspring 2.0.2 (28de43e) finds 73 in 528 libraries, 4 of them critical. A hole in a library does not have to be one in the app |

These tests found faults of ours before they came out like this. In 20,000 accounts one label came back after it had been taken off. A mail could make its page endlessly high, and an invitation could
overflow a number. All three were corrected on the same day, and the figures are from after that.

## The same look, checked on a Mac

The race above compares pictures on Linux, where every engine gets the same fonts. On 23 December 2026 the app itself drew the pages on a MacBook Pro with M4 Pro and macOS 27.2, and WKWebView drew them again beside it. `tools/mac/pages.sh` does both.

| Pages | Half of them differ by less than | Differ by less than 5 % | Same height |
| --- | --- | --- | --- |
| 72 mails of the race | 0.61 % of the picture | 66 | 64 |
| 159 test pages of [Can I Email](https://github.com/hteumeuleu/caniemail) | 1.92 % | 104 | 115 |

Six mails are still further off. Most of those we looked at name a web font such as Open Sans, which WebKit fetches and we do not. The Can I Email pages try one feature of HTML or CSS each. Mailwoot knows which ones it
cannot draw, such as `filter` and `mask`, and gives such a mail to WebKit, so that nobody sees it wrong. That happens with 72 of the 159 pages.

## Where we use what the others use

- **Mail store.** SQLite holds accounts, drafts, labels and the outbox, as in most of the apps above. Its transactions keep this data whole when the app or the Mac stops half way.
- **Language.** Rust, like Nimbra, Penguin Mail and Flectar Mail.
- **Reach.** Gmail, Outlook.com, Microsoft 365 and IMAP, on a Mac only. Some companies let only their administrator approve a mail app, and then Mailwoot has to wait for that. Most apps above handle more kinds of accounts, and most of them run on Linux or Windows too.

## Run it yourself

[race/README.md](../race/README.md) has the steps for both races. The tests of reliability run like this: a thousand accounts, a minute of broken mails, and the addresses that a page would fetch.

```sh
cargo build --release -p trial
target/release/trial 1000
target/release/trial fuzz 60 1
target/release/trial leaks leak.html
```
