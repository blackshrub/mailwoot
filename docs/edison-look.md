# What Edison looks like

Seen and measured on the test Mac on 22 December 2026: Edison Mail desktop 1.24.886, light theme, window 1728 x 1084
points. Our app matches this. Any difference that is not named here is a defect.

- All sizes are points. Coordinates start at the top left of the window (the menu bar is not counted).
- Colours are sRGB, converted from the display profile of the capture. They can be off by one or two steps per channel.
- Pictures with every address and mail text blanked: `a folder of ours`. The 100 public
  pictures and the 2019 findings are next to them.
- Name, logo, account logos, illustrations and Apple fonts are Edison's or Apple's. We draw our own, same size and place.

## Colours

| Use | Value |
| --- | --- |
| Every background | `#ffffff` |
| Accent: buttons, links, unread dot, ticks | `#1293fd` |
| Titles, sender, subject | `#000000` |
| Second text: preview, time, sidebar names, Reply and Forward | `#797d80` |
| Toolbar icons, counts, placeholders, section headings | `#b6bdc2` |
| Sidebar folder icons | `#59656f` |
| Selected row | `#dfedf9` |
| Lines, card and button borders, all 1 pt | `#e8ebed` |
| Search field, selected settings page | `#f8f8fa` |
| Label pill | `#e7e7e7` with `#797d80` text |
| Block button | `#f4f6f8` with accent text |
| Attachment name | `#606060` |
| Tip at the end of the search hints | `#f7f7f7` with `#658096` text |

Account colours are Google's Material set. Two rows of twelve in Settings, the last one is "none".

## Type

System font. Sizes are worked out from line heights, so check them on the Mac against these text widths:
"Inbox" title 83 x 38, "All Inboxes" 68 x 17, "Compose" 59 x 15, "Search all emails" 102 x 17, "Reply" 40 x 18,
"Forward" 58 x 18, "11:58" 30 x 14, "Unread" 46 x 17, "Snoozed" 55 x 17.

Edison ships its own older cut of the system font in two shapes, "text" and "display". We use the font of macOS and set the space between
letters so that lines come out as wide. Widths of Edison's text were worked out from its style sheets and agree with the pictures to 0.3 pt.

| Text | Size and weight | Shape | Space between letters in our font |
| --- | --- | --- | --- |
| Page title | 32 bold | display | not checked yet |
| Sender, subject in the list | 15 regular, unread 15 bold | text | +0.24, bold +0.25 |
| Preview, attachment names | 14 regular, lines 18 apart | text | +0.18 |
| Sidebar names | 14 regular | display | -0.25 |
| Search field | 14 regular | display | -0.47 |
| Compose | 13 bold | display | -0.44, not checked yet |
| Time in the list | 12 regular | text | 0 |
| Counts | 11 | text | 0 |
| Reply, Forward | 15 bold | display | -0.2 |

Baselines in a row, from its top: sender 26.5, subject 51.5, preview 74, 92 and 110.

## Main window

Three columns: sidebar 250, list 542, reader the rest. A header 68 high runs over list and reader with a line under it, and one
line stands between list and reader. The sidebar has no line, it throws a soft shadow about 14 wide onto the list.

### Sidebar

- Traffic lights 12 wide at x 10, 30, 50, y 8 (centre 14).
- Compose: white pill 116 x 33 at 13, 30, soft shadow all round, pencil 20 and text in the accent colour.
- Refresh: 40 x 40 at 202, 27, icon 15 wide.
- Rows are 36 high. "All Inboxes" is the first at y 78, then a line from x 30 to 248 at y 124, then the accounts from y 135.
- Account row: colour bar 2 x 22 at x 12, logo 18 at x 19, name at x 49 cut with "...", count right-aligned at x 234.
- Open account: its folders follow, icon at x 31, name at x 61. Order: Inbox, Today, Unread, Flagged, Pinned, Snoozed, Drafts,
  Spam, Trash, Sent (from the source; it was not on screen), then Scheduled and the account's own labels.
- Ours differs on purpose: Unread, Spam, Trash and Sent of all accounts stand right under "All Inboxes", icon at x 19 and
  name at x 49, then the line and the accounts. Edison has such a list at the very bottom, after the last account.
- The chosen place has no highlight of its own.

### List

- Row 126 high with a three-line preview, 166 with attachment cards. No line between rows.
- From the top of the row: avatar 38 at x 264, y 12. Sender at x 316, y 12. Subject y 37. Preview y 61, three lines. Cards y 121,
  32 high, border 1, radius about 8, file icon 18 and the name shortened in the middle ("Form PO...pdf"), next card 12 on.
- Text ends at x 785. Time ends at x 773. Paperclip 18 at x 762 on the subject line. Account colour bar 4 x 24 at x 780, y 10.
- Unread: dot 10 at x 317 before the sender, sender and subject bold.
- Conversation: number of mails after the names, "(2)". Own name shown as "Me".
- Pointer on a row: shadow above and below (about 6), the time gives way to the quick actions (icons centred at x 688, 723, 758,
  round grey ground under the pointer, tooltip such as "Mark as Spam"), and an 18 wide circle for selecting appears under the avatar.
- Selected row: `#dfedf9`, over the full 542.

### Reader

- Toolbar at the top right, 24 high at y 76, icons centred at x 1491 spam, 1541 read or unread, 1591 trash, 1641 more, a line at
  1666, 1692 open in its own window. It stays in place when the mail scrolls, with a shadow under it.
- Subject at x 823, y 132, bold, about 18. A small arrow for "add label" and one grey pill per label with an x follow it.
- Avatar 40 at x 823, y 173. Sender at x 879, "To:" line under it with a small arrow that opens all addresses.
- Right side of that line: a crossed-out eye when a tracker was stopped, "Today, 10:50", reply, Block (only for bulk senders), more.
- Conversation: when some mails sit in Trash or Spam, a band 35 high on `#e6f4ff` under the subject says "13 messages in this thread are
  hidden because it was moved to trash or spam." with "Show all messages" in the accent colour at its right.
- Older mails are one entry each: avatar 40, name 15 bold `#656565`, one line of preview and the date in `#aeb0b2`. Between the first and the
  last of them a grey disc 40 with a white number and "more emails". The newest mail is open under them. Entries follow each other every 66.
- Marked important (Gmail): a yellow arrow 15 x 13, `#ffd41a`, after the subject.
- Text of a plain mail starts at x 823, y 263. An HTML mail starts at y 247, centred in the pane.
- Reply and Forward: two buttons 150 x 45, 20 apart, border 1, radius about 5, right under a short mail. When the mail is longer than the
  window they sit in a bar 81 high at the bottom with a shadow above it.
- More: Reply, Forward, Pin Thread, Snooze Thread, Archive, Flag, Move to Folder, Apply Labels, Print Thread, Collapse All.

### Compose

Its own window, 1728 x 542 when the main window is full size, bottom corners rounded. Positions count from its top left.

- Traffic lights as in the main window. No title.
- Four fields, 44 high each, the first from y 34, lines `#e8ebed` from x 10 to 10 before the right edge: TO, CC, FROM, Subject.
- "TO", "CC", "FROM": 13 semibold capitals, `#797d80`, at x 20. "BCC" the same at the right end of the TO line. "Subject" is a placeholder,
  `#b6bdc2`, at x 20. The cursor stands in TO, 1 x 18, accent colour.
- FROM: name and address in black at x 78, a small triangle 8 wide after it. Signature icon 23 at the right end, `#b6bdc2`.
- Format bar, 44 high, icons `#797d80`, 34 apart from centre to centre. From x 27: bold, italic, underline, strike through, clear format, colour
  (square 14, radius 3). Line at 220. Font name at 242 with an arrow at 315. Line at 333. Size at 352 with an arrow at 368. From x 391: emoji,
  stickers, link, indent, outdent, left, centre, right, quote, code, numbers, bullets.
- Text area up to a full-width line at y 487.
- Bottom bar 54 high: paper plane 19 and "Send" 15 bold in the accent colour at x 27, line at 115, clock (send later) at 145, line at 174,
  paperclip 204, picture 246, templates 288 with an arrow, line at 332. At the right end a bin and "Delete", `#797d80`.
- Closing an empty one leaves no draft: the Drafts count stayed the same.

Send later: a white panel 523 x 427 in the middle, radius about 12, soft shadow, the window behind it darkened by 30%. A red close dot
at its top left, "Send Later" 17 bold, "All times are in WIB" 17 grey, a gear at the right (opens Schedule Options), a line.
Then "Later today 18:00", "Tomorrow 9:00", "Next week Monday at 9:00", 50 apart, name black and time grey, each with a ring 24 at
the right. "Pick date & time" with an arrow. "Schedule": 440 x 44, fully round, accent colour, white bold.

### Search

- Field 380 x 40 at 1328, 14, radius about 6, magnifier 20, placeholder "Search all emails", an x while it is in use.
- Empty and in use, a panel under it lists: `from:` an email address, `to:` an email address, `in:` folder or label, `before:` date received or
  range, `since:` date received or range, `is:` unread, starred, `subject:` an email subject, `has:` attachment. Last line: "Pro tip: Combine
  search terms with AND and OR to create complex queries."
- While typing, the panel shows up to ten matching subjects with an envelope icon, the title turns into "Searching All", a wheel replaces the
  magnifier, the list fills as results come, and hits are marked yellow. The reader shows a drawing of an envelope and a magnifier.

## Menus

- Email: About, View License, Version (grey) | Settings... Cmd-comma, Add Account... | Services | Hide, Hide Others, Show All | Quit.
- File: New Email Cmd-N | Check for Mail... Shift-Cmd-N | Close Window Cmd-W | Print Cmd-P.
- Edit: Cut, Copy, Paste, Paste without Style Opt-Shift-Cmd-V, Select All | Find | the system's own entries.
- View: Full Screen, Reading Pane on Right, Reading Pane on Bottom (one ticked) | Previous Message, Next Message | Go to All Inbox, Go to
  Unread, Go to Sent | Enter Full Screen Ctrl-Cmd-F.
- Thread: Check for Mail... | Reply Cmd-R, Reply All Shift-Cmd-R, Forward Shift-Cmd-F | Flag Cmd-S, Trash, Move to... Shift-Cmd-M, Pin thread |
  Mark as Unread Shift-Cmd-U, Mark as Spam Shift-Cmd-J | Copy Thread Url Opt-Cmd-C, Export to PDF.
- Window: Minimize Cmd-M, Zoom Ctrl-Opt-Cmd-M | Message Viewer Cmd-0 | All Accounts Cmd-1, each account Cmd-2 to Cmd-9, the rest without a
  key, Add Account... | Bring All to Front.
- Help: Help Center, Report Bug | Privacy Policy, Terms of Use.

## Keys (set "Edison")

| Group | Keys |
| --- | --- |
| App | New Message c, d, Cmd-N. Search /. Undo Cmd-Z. New Folder Cmd-Shift-F. Get new emails Cmd-Shift-N |
| Mail | Reply r, Cmd-R. Reply All a, Cmd-Shift-R. Forward f, Cmd-Shift-F. Archive Ctrl-Cmd-A. Trash Backspace, Del. Flag Cmd-S. Snooze z. Label l. Move to folder Shift-Cmd-M. Mark read Shift-I. Mark unread Shift-Cmd-U, _. Mark spam Cmd-Shift-J. Important +, =. Not important -. Pin and Unpin none |
| Composer | Send Cmd-Enter. To Cmd-Shift-T. Cc Cmd-Shift-C. Bcc Cmd-Shift-B. Link Cmd-K. Quote Cmd-Shift-9. Numbers Cmd-Shift-7. Bullets Cmd-Shift-8. Indent Cmd-], Cmd-[. Underline Cmd-U. Bold Cmd-B. Italic Cmd-I. Attach Cmd-Shift-A |
| Moving | Back to list Esc, u. Open Enter, o. Previous Up, k. Next Down, j. Previous folder Cmd-Up, Cmd-K. Next folder Cmd-Down, Cmd-J. Select x |
| Select | `*` then a all, n none, r read, u unread, s flagged, t unflagged |
| Go to | g then i Inbox, s Flagged, t Sent, d Drafts, a Archive. Unread none |

Cmd-Shift-F and Cmd-K appear twice. The place that has the focus decides.

## Settings

Own window 1102 x 672: pages on the left (250 wide, rows 36, chosen one bold on `#f8f8fa`), title 32 bold and a search field on top.
Pages: General, Back up & Sync, Notifications, Labels, Accounts, Appearance, Customize Actions, Shortcuts, Signatures, Templates, Summary, Snooze
Options, Schedule Options, Blocked Senders, Privacy.

Our defaults:

- General, Email: icon in menu bar off. Focused Inbox off. Important markers on (Gmail). Labels on (Gmail). Unread count for all folders on. Usage
  data off. After archive or delete: return to the list. Send from: automatically the best account. Send sound on. Default reply: Reply All. Undo time: 5
  seconds. Show only one undo on.
- General, Reading and responding: mark as read instantly. Load images on. Open links in a browser on. Reply in a new window off. Include the
  original mail on. Lock the original mail off. Show history in the reply window off. Show CC in a new mail. Newest first off. Group by conversation on.
  System text replacement off. Spelling off, language: system default.
- General, Downloads: open the folder after downloading off. Dropped files become attachments on. Save to Downloads. Below: Reset Email Cache, Reset
  Accounts and Settings, Optimize Local Data, Support ID.
- Notifications, per account: None, All mail (chosen), Marked as important. Sound on.
- Labels, per account: show or hide in the menu, edit, remove, New Label.
- Accounts: name shown, sender name, automatic CC or BCC with addresses, colour, aliases, order.
- Appearance: icons in the sidebar on. Attachment cards on. Preview 3 lines. Date DD/MM/YY, 24 hours. Account colours in the list on. Profile pictures.
  Reading pane right (others: full screen, bottom). Theme light (others: dark, system). Adaptive colouring of mail on.
- Customize Actions: quick actions on: Spam, none, read or unread, Trash. Swipe on: left short and long Trash, right short and long read or unread.
- Signatures: several, each the default for chosen accounts. Templates: with fields for name and so on.
- Snooze and Schedule: later today 18:00, tomorrow 9:00, next week Monday 9:00.
- Blocked Senders: list with search and selection. Whole domains too.

## Speed to beat

From a recording at 15 pictures a second, so each figure is good to 0.07 seconds. One measurement each.

| Step | Edison |
| --- | --- |
| Click a mail until it is on screen | 0.3 s |
| Type in the search field until the first results | 1.3 s |
| Until the list stops changing | 4.7 s |
| Clear the search until the Inbox is back | 0.7 s |
| Click Compose until the window is there | 0.9 s |

Ours, first native window with invented mail on the same Mac, 22 December 2026 (`tools/mac/measure.sh`): start to the first picture 0.29 s, click to a
neighbouring mail 0.022 s, to any other mail 0.039 s, no missed picture in 1,440 at 120 Hz while scrolling, processor at rest 0.1%, memory 324 MB in
four processes by `ps` (260 MB without shared pages).

Memory: 780 MB in 26 processes with 21 accounts, added up with `ps` on 22 December 2026. `ps` counts memory that processes share
more than once, so ours is measured with the same command. The main process alone had 118 MB.

## Not seen yet

The composer with text, files or addresses in it, its pop-ups for colour, font, size, emoji, stickers, templates and dates, the sidebar below
Trash, dark mode, the bottom and full-screen layouts, the snooze and move panels, the undo message, multi-select, Add Account,
notifications and start time.
