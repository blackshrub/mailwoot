//! What scrolls in the pane on the right: the subject of a conversation, its mails under each other, and the two buttons to answer.
use std::cell::{Cell, OnceCell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use engine::guard;
use engine::changes::Action;
use engine::invite::Said;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSCursor, NSEvent, NSEventModifierFlags, NSEventType, NSImage, NSImageView, NSMenu, NSMenuItem, NSPasteboard, NSPasteboardTypeString, NSScrollElasticity, NSScrollView, NSScrollerStyle, NSView, NSWorkspace, NSViewBoundsDidChangeNotification};
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_foundation::{NSArray, NSAttributedString, NSPoint, NSRect, NSSize, NSString, NSURL, NSNotification, NSNotificationCenter};

use crate::button;
use crate::composer::{self, Start};
use crate::crowd;
use crate::deed::{self, Deed};
use crate::draw::{Color, Font, Pen, Theme, rect, rgb, themed};
use crate::faces;
use crate::files::{self, Stage, Want};
use crate::fold::{Block, Drawer, Fold, Look};
use crate::list;
use crate::icons::of_file;
use crate::moving;
use crate::marks::{self, About, Is};
use crate::mails::{INBOX_TAG, Leaving, Letter, Meeting, Missing, Tags, Talk, Warning};
use crate::pages::Page;
use crate::reader;
use crate::scenes::{self, Spot};
use crate::settings;
use crate::tiles::{self, Painter};
use crate::touch::{Touch, at_once, fade, is_still};
use crate::web::Web;

/// What a mail without any rules of its own looks like.
pub const BASE: &str = "<style>body{margin:0;font:14px -apple-system}</style>";

/// Beside the text. On paper its lines keep the length that reads best, in the middle of the sheet.
fn side(wide: f64) -> f64 {
    if settings::is_paper() { ((wide - 760.0) / 2.0).max(36.0).round() } else { 30.0 }
}

/// The letters of the subject, where it begins and from one of its lines to the next.
fn headline(t: &Theme) -> (&Font, f64, f64) {
    if t.paper { (&t.letter, 30.0, 32.0) } else { (&t.subject, 21.0, 22.0) }
}

/// From one closed mail to the next, and the picture of its sender. On paper it is a single line.
fn closed() -> (f64, f64) {
    if settings::is_paper() { (42.0, 26.0) } else { (66.0, 40.0) }
}

/// From the top of an open mail to its text.
const HEAD: f64 = 64.0;
/// From there to the card with everybody, which belongs to the line that opens it.
const CROWD: f64 = 50.0;
const BUTTON: (f64, f64) = (116.0, 36.0);
/// The air on both sides of what stands in such a button.
const BUTTON_AIR: f64 = 20.0;
/// How high an open mail is thought to be until it is laid out.
const GUESS: f64 = 200.0;
/// A card for a file, and the least width of one.
const CARD: f64 = 48.0;
const CARD_WIDE: f64 = 230.0;
/// The card of a photo shows it over its name.
const PHOTO: f64 = 146.0;
const PHOTO_WIDE: f64 = 160.0;
const PHOTO_LEAST: f64 = 136.0;
const GAP: f64 = 12.0;
/// The words over several cards.
const FILES: f64 = 34.0;
/// So many lines of cards stand over the text. The rest comes when the person asks, because the text has to stay in sight.
const ROWS: usize = 2;
/// Narrower than this, what can be done with a list is only in the menu.
const ROOMY: f64 = 640.0;

/// Something to press.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    /// Opens or closes a mail of the conversation.
    Toggle(usize),
    /// Shows the older mails that stand behind a number.
    More,
    All,
    /// To the sender alone, and to everybody.
    Reply(u32),
    ReplyAll(u32),
    Forward(u32),
    Menu(u32),
    /// Goes on with a draft.
    Edit(u32),
    /// Asks Gmail once more for the text of this mail.
    Again(u32),
    /// Shows everybody in a mail with their address, or one line of names.
    To(usize),
    /// One of them, by its number among all people of that mail.
    Person(usize, usize),
    /// Gets the pictures from the internet after all.
    Images(u32),
    /// Copies the code that this mail brings.
    Code(u32),
    /// Waits for no answer any more.
    Unremind(u32),
    /// Shows the older mail under this one, or leaves it out again.
    Older(u32),
    /// Says what the crossed-out eye means.
    Counted(u32),
    Leave(u32),
    Block(u32),
    /// The sender of this mail is who they say they are.
    Trust(u32),
    /// Says to the organizer whether the person comes.
    Answer(u32, Said),
    /// A file of a mail, by its number there.
    File(u32, usize),
    Save(u32, usize),
    SaveAll(u32),
    /// Shows every file of a mail, or only the first ones.
    Files(usize),
    /// Takes one of the labels off.
    Unlabel(usize),
    AddLabel,
    Important,
    /// Deletes a draft.
    Discard(u32),
}

struct Part {
    letter: Letter,
    open: bool,
    /// Its place on the paper. Zero high means that it stands behind the number.
    top: f64,
    high: f64,
    page: Option<Arc<Page>>,
    /// The height of the web view, for a mail that needs one.
    web: Option<f64>,
    /// From its top to its text.
    head: f64,
    /// The part of that which everybody with their address takes, while they are shown.
    crowd: f64,
    /// Where their card begins.
    under: f64,
    /// The part that the warning about the sender takes, under them.
    warn: f64,
    /// The part that the card of a meeting takes, under the warning.
    card: f64,
    /// And the part that its files take, right over the text.
    files: f64,
    wide: bool,
    /// All files are shown, however many there are.
    every: bool,
    /// How wide the text is and where its end was while the older mail under it was left out. The button for that stays there.
    seam: (f64, f64),
}

impl Part {
    fn text_top(&self) -> f64 {
        self.top + self.head
    }

    /// Where the button for the older mail begins, from the top of the text: right under the mail itself, whether the older mail is shown or not. So the
    /// second press is where the first one was. `None` where nobody knows where the older mail begins, and then it stands under all of it.
    fn turn(&self) -> Option<f64> {
        let page = self.page.as_ref()?;
        let was = Some(self.seam.1).filter(|_| (self.seam.0 - f64::from(page.scene.width)).abs() < 0.5);
        match page.scene.seam.map(f64::from) {
            // Margins between both can move it by some points.
            Some(seam) => Some(was.filter(|was| (was - seam).abs() <= 9.0).unwrap_or(seam) + 10.0),
            None => was.map(|was| was + 10.0),
        }
    }

    /// It has pictures on the internet that the person has not asked for.
    fn hides(&self) -> bool {
        !self.letter.outside && self.page.as_ref().is_some_and(|page| page.scene.pictures.iter().any(|address| address.starts_with("http") || address.starts_with("//")))
    }
}

const AGAIN: &str = "Try Again";
const LINE: f64 = 20.0;

fn why(missing: Missing) -> &'static str {
    match missing {
        Missing::Coming => "Getting the rest of this message\u{2026}",
        Missing::Offline => "This Mac is offline. The rest of this message comes when it is online again.",
        Missing::Failed => "The rest of this message did not come.",
    }
}

/// How high the first words of a mail are whose text is still at Gmail, and where the button is that asks for it again.
fn first_words(t: &Theme, words: &str, missing: Missing, wide: f64, top: f64) -> (f64, Option<CGRect>) {
    let high = LINE * Pen::lines(&t.preview, words, wide - 2.0 * side(wide)).clamp(1, 6) as f64 + 14.0 + 20.0;
    let again = (missing == Missing::Failed).then(|| rect(side(wide), top + high + 12.0, t.label.width(AGAIN) + 28.0, 30.0));
    (high + again.map_or(0.0, |area| 12.0 + area.size.height) + 20.0, again)
}

/// What a control without a word on it does.
fn hint(press: Press) -> Option<String> {
    let said = match press {
        Press::Reply(_) => "Reply to the sender only",
        Press::ReplyAll(_) => "Reply to everybody in this message",
        Press::Menu(_) => "More",
        Press::Edit(_) => "Go on with this draft",
        Press::Discard(_) => "Delete this draft",
        Press::To(_) => "Everybody in this message, with their address",
        Press::Counted(_) => "A hidden tracking picture was not loaded",
        Press::File(mail, n) => match files::stage(mail, n).0 {
            Stage::Coming(_) => "Downloading",
            Stage::Failed => "Try again",
            _ => "Click to look at it",
        },
        Press::Save(mail, n) => match files::stage(mail, n).0 {
            Stage::Coming(_) => "Downloading",
            Stage::Saved => "Show in Finder",
            _ => "Save to Downloads",
        },
        _ => return None,
    };
    Some(said.into())
}

/// The right end of the head of an open mail.
struct Corner {
    more: CGRect,
    code: Option<CGRect>,
    waits: Option<CGRect>,
    images: Option<CGRect>,
    block: Option<CGRect>,
    leave: Option<CGRect>,
    reply: CGRect,
    /// Only where it would go to more people.
    reply_all: Option<CGRect>,
    /// Where a picture was left out that tells the sender when the mail is opened.
    eye: Option<CGRect>,
    /// Where the buttons with words begin when they stand in the line below, because the name needs the room beside it.
    low: Option<f64>,
}

impl Corner {
    /// Where the first of its buttons begins.
    fn left(&self) -> f64 {
        self.eye.unwrap_or(self.reply).origin.x
    }

    /// The same for the line below.
    fn below(&self) -> f64 {
        self.low.unwrap_or(f64::MAX).min(self.left())
    }
}

/// Whether two areas have more than an edge in common, and neither lies inside the other.
pub fn crosses(one: CGRect, other: CGRect) -> bool {
    let span = |from: f64, long: f64| (from, from + long);
    let (a, b) = (span(one.origin.x, one.size.width), span(other.origin.x, other.size.width));
    let (c, d) = (span(one.origin.y, one.size.height), span(other.origin.y, other.size.height));
    let shared = |a: (f64, f64), b: (f64, f64)| a.1.min(b.1) - a.0.max(b.0) > 1.0;
    let inside = |a: (f64, f64), b: (f64, f64)| a.0 >= b.0 - 0.5 && a.1 <= b.1 + 0.5;
    shared(a, b) && shared(c, d) && !(inside(a, b) && inside(c, d)) && !(inside(b, a) && inside(d, c))
}

/// Who wrote a mail. In its place a mail that is not sent says so, in the colour that the list has for it.
fn signed<'a>(t: &'a Theme, letter: &Letter, usual: &'a Color) -> (String, &'a Color) {
    if letter.draft { (list::unsent(letter.fate), if letter.fate.0.is_some() && !letter.fate.1 { &t.accent } else { &t.draft }) } else { (letter.from.clone(), usual) }
}

/// How high the button for the older mail is.
const TURN: f64 = 28.0;

fn older(folded: bool) -> &'static str {
    if folded { "Show Quoted Text" } else { "Hide Quoted Text" }
}

fn copy(code: &str) -> String {
    format!("Copy {code}")
}

fn leaving(how: Leaving) -> &'static str {
    match how {
        Leaving::No => "Unsubscribe",
        Leaving::Now => "Unsubscribing\u{2026}",
        Leaving::Page(false) => "Open Their Page",
        Leaving::Page(true) => "Mark as Unsubscribed",
        Leaving::Done => "Unsubscribed",
    }
}

/// Whether the person can press it.
fn is_open(how: Leaving) -> bool {
    matches!(how, Leaving::No | Leaving::Page(_))
}

fn reminder(when: &str) -> String {
    format!("Reminder: {when}  \u{d7}")
}

/// Where the name in a head begins.
fn names(wide: f64) -> f64 {
    side(wide) + 56.0
}

/// From one button of a head to the next.
const APART: f64 = 36.0;
/// Over the line of the name, so that a button of 28 has the same middle as the name.
const RAISED: f64 = -3.0;

fn corner(t: &Theme, part: &Part, wide: f64, y: f64) -> Corner {
    let y = y + RAISED;
    // The three dots do not fill their button. They end where the text of the mail ends, not the button.
    let dots = wide - side(wide) - 23.0;
    let more = rect(dots, y, 28.0, 28.0);
    let letter = &part.letter;
    let code = letter.code.as_deref().map(copy);
    let waits = letter.waits.as_deref().map(reminder);
    let images = part.hides().then_some("Load Images");
    let (block, leave) = match letter.list {
        // A warning brings its own.
        Some(how) if wide > ROOMY => ((!letter.is_doubted()).then_some(BLOCK), Some(leaving(how))),
        _ => (None, None),
    };
    let long = |words: &str| t.label.width(words) + 26.0;
    let pills: f64 = [code.as_deref(), waits.as_deref(), images, block, leave].into_iter().flatten().map(|words| long(words) + 8.0).sum();
    let several = letter.several && !letter.draft;
    let eye = part.page.as_ref().is_some_and(|page| !letter.draft && !page.scene.counted.is_empty());
    let signs = APART * (1.0 + f64::from(several) + f64::from(eye));
    // The name, its address and the time come first. Where the buttons with words would take their room, they stand at the end of the line below.
    let clip = if letter.files.is_empty() { 0.0 } else { CLIP };
    let low = pills > 0.0 && dots - pills - signs - 28.0 - names(wide) - t.note.width(&letter.time) - clip < TIGHT;
    let mut x = if low { wide - side(wide) + 8.0 } else { dots };
    let mut pill = |words: &str| {
        x -= long(words) + 8.0;
        rect(x, if low { y + 30.0 } else { y }, long(words), 28.0)
    };
    let (code, waits, images, block, leave) = (code.as_deref().map(&mut pill), waits.as_deref().map(&mut pill), images.map(&mut pill), block.map(&mut pill), leave.map(&mut pill));
    let mut end = if low { dots } else { x };
    let mut sign = || {
        end -= APART;
        rect(end, y, 28.0, 28.0)
    };
    let last = sign();
    let (reply, reply_all) = if several { (sign(), Some(last)) } else { (last, None) };
    let eye = eye.then(sign);
    Corner { more, code, waits, images, block, leave, reply, reply_all, eye, low: low.then_some(x) }
}

/// The warning about a sender: its ground, its buttons, and the room for the text.
struct Warned {
    area: CGRect,
    block: Option<CGRect>,
    trust: Option<CGRect>,
    room: f64,
}

fn warned(t: &Theme, warning: &Warning, wide: f64, y: f64) -> Warned {
    let across = wide - 2.0 * side(wide);
    let (block, trust) = (t.label.width(BLOCK) + 26.0, t.label.width(TRUST) + 26.0);
    let (block, trust) = (if warning.strong { block + 8.0 } else { 0.0 }, if warning.excused { trust + 8.0 } else { 0.0 });
    let buttons = block + trust;
    // In a narrow window the buttons stand below the text.
    let below = wide <= ROOMY && buttons > 0.0;
    let room = (across - 48.0 - if below || buttons == 0.0 { 16.0 } else { buttons + 20.0 }).max(100.0);
    let text = 46.0 + 20.0 * Pen::lines(&t.note, &warning.text, room) as f64;
    let high = text + if below { 38.0 } else { 0.0 };
    let (x, top) = if below { (side(wide) + 48.0, y + text - 4.0) } else { (side(wide) + across - buttons - 6.0, y + (high - 28.0) / 2.0) };
    Warned {
        area: rect(side(wide), y, across, high),
        block: warning.strong.then(|| rect(x, top, block - 8.0, 28.0)),
        trust: warning.excused.then(|| rect(x + block, top, trust - 8.0, 28.0)),
        room,
    }
}

/// The leaf of the calendar on the card of a meeting.
const LEAF: (f64, f64) = (52.0, 56.0);
const ANSWERS: [(Said, &str, &str); 3] = [(Said::Yes, "Accept", "Accepted"), (Said::Maybe, "Maybe", "Maybe"), (Said::No, "Decline", "Declined")];

/// The card of a meeting: its ground, how many lines its title has, and its buttons. A button keeps its place when its word changes.
fn booked(t: &Theme, meeting: &Meeting, wide: f64, y: f64) -> (CGRect, usize, Vec<(CGRect, Said)>) {
    let across = (wide - 2.0 * side(wide)).min(560.0);
    let room = across - LEAF.0 - 48.0;
    let title = Pen::lines(&t.strong, &meeting.title, room).clamp(1, 3);
    let lines: usize = meeting.lines.iter().map(|line| Pen::lines(&t.note, line, room).clamp(1, 3)).sum();
    let text = (20 * (title + lines)) as f64 + 2.0;
    let mut high = 32.0 + text.max(LEAF.1);
    let mut buttons = vec![];
    if meeting.asks {
        let needs = ANSWERS.map(|(_, ask, done)| t.label.width(ask).max(t.label.width(done) + CHECK) + 28.0);
        let (all, room) = (needs.iter().sum::<f64>() + 16.0, across - 32.0);
        // They stand under the words. Where the card is too narrow for that they begin at its edge, and give some of their air if they have to.
        let mut x = side(wide) + if LEAF.0 + 16.0 + all <= room { LEAF.0 + 32.0 } else { 16.0 };
        for ((said, ..), needed) in ANSWERS.iter().zip(needs) {
            let w = needed - ((all - room) / 3.0).clamp(0.0, 20.0);
            buttons.push((rect(x, y + 16.0 + text + 12.0, w, 30.0), *said));
            x += w + 8.0;
        }
        high = 16.0 + text + 12.0 + 30.0 + 16.0;
    }
    (rect(side(wide), y, across, high), title, buttons)
}

/// The clip beside the time of a mail with files.
const CLIP: f64 = 22.0;
/// The arrow after the names, which says that there is more to see.
const ARROW: f64 = 18.0;
/// The mark before the answer that was given.
const CHECK: f64 = 18.0;

/// With less room than this for a name, the time gets a line of its own under the people.
const TIGHT: f64 = 200.0;

/// How much room there is for the name of the sender, and under it for the people, and whether the time stands beside them.
fn room_for_names(t: &Theme, part: &Part, wide: f64) -> (f64, f64, bool) {
    let clip = if part.letter.files.is_empty() { 0.0 } else { CLIP };
    let corner = corner(t, part, wide, 0.0);
    let (whole, below) = (corner.left() - 12.0 - names(wide), corner.below() - 12.0 - names(wide));
    let beside = whole - t.note.width(&part.letter.time) - 16.0;
    // With the buttons in the line below, the time stays in its place for longer.
    let least = if corner.low.is_some() { TIGHT / 2.0 } else { TIGHT };
    if beside - clip >= least { (beside - clip, below.min(beside - clip), true) } else { (whole.max(40.0), below.max(40.0), false) }
}

/// The files of a mail, which stand over its text: the words and buttons above several of them, and the cards that are shown.
struct Filed {
    save: Option<CGRect>,
    /// There are more than fit in the first lines.
    every: Option<CGRect>,
    /// With the number of the file. Photos stand over the others.
    cards: Vec<(usize, CGRect)>,
    high: f64,
}

/// How many files there are and how large they are together. Without room for that and the buttons beside it, the size goes first and then the word.
fn count_of(t: &Theme, part: &Part, wide: f64) -> String {
    let (letter, count) = (&part.letter, part.letter.files.len());
    let size = files::together(letter.id, count).map(|size| format!(" \u{b7} {}", engine::compose::size(size)));
    let room = wide - 2.0 * side(wide) - t.label.width(SAVE_ALL) - t.label.width(every(part.every)) - 36.0;
    [format!("{count} attachments{}", size.unwrap_or_default()), format!("{count} attachments")].into_iter().find(|words| t.label.width(words) <= room).unwrap_or_else(|| format!("{count} files"))
}

/// The part of an address that says where a mail comes from, for a line without room for all of it: from the @ on, or the end of that. Half a name
/// says nothing or something else, so without room for that there is none.
fn from_where(address: &str, fits: impl Fn(&str) -> bool) -> Option<String> {
    let domain = &address[address.find('@')?..];
    if fits(domain) {
        return Some(domain.into());
    }
    let mut rest = &domain[1..];
    while let Some((_, after)) = rest.split_once('.') {
        rest = after;
        // "co.uk" and the like belong to nobody.
        let (own, end) = rest.split_once('.')?;
        if end.len() == 2 && own.len() <= 3 {
            return None;
        }
        let words = format!("\u{2026}{rest}");
        if fits(&words) {
            return Some(words);
        }
    }
    None
}

fn every(all: bool) -> &'static str {
    if all { "Show Fewer" } else { "Show All" }
}

fn filed(t: &Theme, part: &Part, wide: f64, y: f64) -> Filed {
    let count = part.letter.files.len();
    let (room, top) = (wide - 2.0 * side(wide), if count > 1 { FILES } else { 0.0 });
    let (photos, others): (Vec<usize>, Vec<usize>) = (0..count).partition(|n| files::is_photo(&part.letter.files[*n]));
    // One line of photos and one of other files, or two of those, so that the text stays in sight.
    let (mut cards, mut at) = (vec![], y + top);
    for (files, least, most, tall, rows) in [(&photos, PHOTO_WIDE, 220.0, PHOTO, 1), (&others, CARD_WIDE, 320.0, CARD, if photos.is_empty() { ROWS } else { 1 })] {
        // Two photos stand side by side even where they have to be a little smaller. One alone leaves half of the line empty.
        let fit = |least: f64| ((room + GAP) / (least + GAP)) as usize;
        let across = fit(least).max(if tall == PHOTO { fit(PHOTO_LEAST).min(2) } else { 1 }).max(1);
        let one = ((room + GAP) / across as f64 - GAP).min(most);
        let shown = if part.every { files.len() } else { files.len().min(across * rows) };
        cards.extend(files[..shown].iter().enumerate().map(|(n, file)| (*file, rect(side(wide) + (n % across) as f64 * (one + GAP), at + (n / across) as f64 * (tall + GAP), one, tall))));
        at += shown.div_ceil(across) as f64 * (tall + GAP);
    }
    let mut x = side(wide) + t.label.width(&count_of(t, part, wide)) + 8.0;
    let mut button = |words: &str| {
        let w = t.label.width(words) + 16.0;
        x += w + 4.0;
        rect(x - w - 4.0, y - 4.0, w, 26.0)
    };
    Filed {
        save: (count > 1).then(|| button(SAVE_ALL)),
        every: (part.every || cards.len() < count).then(|| button(every(part.every))),
        high: at - GAP - y,
        cards,
    }
}

#[derive(Default)]
pub struct State {
    subject: RefCell<String>,
    tags: RefCell<Tags>,
    /// Where the label pills stand.
    pills: RefCell<Vec<CGRect>>,
    /// The buttons under the last mail begin here among `press`.
    foot: Cell<usize>,
    /// The words that the person looks for, where they stand, and which of these places is the one now.
    needle: RefCell<String>,
    hits: RefCell<Vec<(usize, Spot, Spot)>>,
    hit: Cell<usize>,
    /// The mail that was asked for.
    mail: Cell<Option<u32>>,
    parts: RefCell<Vec<Part>>,
    aside: Cell<usize>,
    /// The newest mail stands at the top.
    down: Cell<bool>,
    /// The older mails between the first and the last closed one are drawn as a number.
    folded: Cell<bool>,
    press: RefCell<Vec<(CGRect, Press)>>,
    touch: Touch,
    /// Chosen text: which part, where the choosing began and where it is now.
    chosen: Cell<Option<(usize, Spot, Spot)>>,
    held: Cell<bool>,
    /// Where the button went down, and whether the hand has clearly moved since.
    from: Cell<NSPoint>,
    moved: Cell<bool>,
    /// The pictures that move, by their mail and their number in it.
    moving: RefCell<Vec<(u32, usize, Retained<NSImageView>)>>,
    /// Where in the window the menu was opened.
    asked: Cell<NSPoint>,
    web: OnceCell<Retained<Web>>,
    /// The mail whose text has not been on the screen yet.
    fresh: Cell<Option<u32>>,
    /// The mail that has not been on the screen at all. Once it has, it counts as read, whatever shows its text: the paper, the web view, or only its first
    /// words while the rest is on its way.
    unseen: Cell<Option<u32>>,
    /// A mail came into the conversation while the window lay behind others.
    behind: Cell<bool>,
    /// The part beyond the screen is about to be drawn.
    ahead: Cell<bool>,
    /// The text of an old mail takes long enough to say so.
    slow: Cell<bool>,
    /// What opens or closes right now. Meanwhile the line that was pressed stays under the pointer.
    drawer: Drawer,
    steady: Cell<bool>,
}

/// The words of the button for a sender who only looks like a false one.
const SAVE_ALL: &str = "Save All";
const TRUST: &str = "Trust Sender";
const BLOCK: &str = "Block";

/// What a button under the last mail says.
fn under(press: &Press) -> &'static str {
    match press {
        Press::Edit(_) => "Edit Draft",
        Press::Discard(_) => "Delete Draft",
        Press::Reply(_) => "Reply",
        Press::ReplyAll(_) => "Reply All",
        _ => "Forward",
    }
}

/// So much of a window is kept ready above and below it.
const AHEAD: f64 = 0.5;

/// Tells the readers what is on the screen, after this picture has gone there.
fn tell_painted(mail: Option<u32>, first: bool, whole: bool) {
    if let Some(mail) = mail {
        dispatch2::DispatchQueue::main().exec_async(move || reader::all().iter().for_each(|reader| reader.painted(mail, first, whole)));
    }
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailPaper"]
    #[ivars = State]
    pub struct Paper;

    impl Paper {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(isOpaque))]
        fn is_opaque(&self) -> bool {
            true
        }

        #[unsafe(method(setFrameSize:))]
        fn set_size(&self, size: NSSize) {
            let was = self.frame().size.width;
            // SAFETY: the method of the class above takes the same size.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            if was != size.width {
                reader::of(self, |reader| reader.resized());
            }
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self) -> bool {
            true
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_layer(&self) -> bool {
            true
        }

        /// What is on the screen comes first. The rest follows in a moment, unless this one is old again by then.
        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            self.show_all();
        }

        #[unsafe(method(scrolled:))]
        fn scrolled(&self, _note: &NSNotification) {
            self.cover(AHEAD, false);
            self.play();
        }

        /// AppKit would have several windows ahead ready and keep all of it. Half a window on each side is enough, because a page is drawn in a
        /// few milliseconds.
        #[unsafe(method(prepareContentInRect:))]
        fn prepare_content(&self, _area: NSRect) {
            let ready = self.cover(AHEAD, false);
            // SAFETY: the method of the superclass takes the same rectangle.
            unsafe { msg_send![super(self), prepareContentInRect: ready] }
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.point(self.at(event));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().touch.over(self, None);
            NSCursor::arrowCursor().set();
        }

        /// A click that brings the window to the front also counts where it only shows something. What changes a mail takes a click of its own.
        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, event: Option<&NSEvent>) -> bool {
            use Press::*;
            let press = event.and_then(|event| self.pressed(self.at(event)));
            press.is_some_and(|press| matches!(self.ivars().press.borrow()[press].1, Toggle(_) | More | All | Reply(_) | ReplyAll(_) | Forward(_) | Menu(_) | Edit(_) | Again(_) | To(_) | Code(_) | File(..) | Files(_)))
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if let Some(window) = self.window() {
                window.makeFirstResponder(Some(self));
            }
            let (at, state) = (self.at(event), self.ivars());
            if let Some(press) = self.pressed(at) {
                return state.touch.down(self, Some(press));
            }
            let had = state.chosen.take().is_some();
            state.from.set(at);
            state.moved.set(false);
            state.held.set(true);
            if let Some((part, spot, on)) = self.text(at) {
                let clicks = event.clickCount();
                if clicks > 1 && on {
                    let page = state.parts.borrow()[part].page.clone();
                    if let Some(page) = page {
                        let (from, till) = scenes::around(&page, spot, clicks > 2);
                        state.chosen.set(Some((part, from, till)));
                        state.moved.set(true);
                    }
                } else {
                    state.chosen.set(Some((part, spot, spot)));
                }
            }
            if had || event.clickCount() > 1 {
                self.setNeedsDisplay(true);
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            let state = self.ivars();
            if !state.held.get() {
                return state.touch.drag(self, self.pressed(self.at(event)));
            }
            let Some((part, from, last)) = state.chosen.get() else { return };
            let at = self.at(event);
            // A finger is never quite still. Until it has clearly moved this is a click, and a link opens.
            let (start, far) = (state.from.get(), |a: f64, b: f64| (a - b).abs() > 4.0);
            if !state.moved.get() && !far(at.x, start.x) && !far(at.y, start.y) {
                return;
            }
            self.autoscroll(event);
            let spot = {
                let parts = state.parts.borrow();
                parts[part].page.as_ref().and_then(|page| scenes::nearest(page, at.x - self.side(), at.y - parts[part].text_top()))
            };
            if let Some((spot, _)) = spot.filter(|(spot, _)| *spot != last) {
                state.moved.set(true);
                state.chosen.set(Some((part, from, spot)));
                self.setNeedsDisplay(true);
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let (at, state) = (self.at(event), self.ivars());
            state.held.set(false);
            if let Some(press) = state.touch.up(self, self.pressed(at)) {
                let press = state.press.borrow().get(press).map(|(_, press)| *press);
                return press.into_iter().for_each(|press| self.act(press, event));
            }
            if !state.moved.get() {
                state.chosen.set(None);
                if let Some(address) = self.link(at) {
                    let part = self.under(at).map(|(n, ..)| n);
                    self.follow(&address, &self.said(at).unwrap_or_default(), part);
                }
            }
        }

        #[unsafe(method_id(menuForEvent:))]
        fn menu_for(&self, event: &NSEvent) -> Option<Retained<NSMenu>> {
            self.menu_at(event)
        }

        #[unsafe(method(doFile:))]
        fn do_file(&self, item: &NSMenuItem) {
            files::chosen(item);
        }

        // The panel of Quick Look asks the view with the keyboard who fills it.
        #[unsafe(method(acceptsPreviewPanelControl:))]
        fn takes_panel(&self, _panel: &AnyObject) -> bool {
            true
        }

        #[unsafe(method(beginPreviewPanelControl:))]
        fn begin_panel(&self, panel: &AnyObject) {
            files::fill(panel);
        }

        #[unsafe(method(endPreviewPanelControl:))]
        fn end_panel(&self, _panel: &AnyObject) {}

        #[unsafe(method(openLink:))]
        fn open_link(&self, item: &NSMenuItem) {
            if let Some(address) = item.representedObject().and_then(|address| address.downcast::<NSString>().ok()) {
                open(&address.to_string());
            }
        }

        #[unsafe(method(copyImage:))]
        fn copy_image(&self, item: &NSMenuItem) {
            with_picture(item, |image, size| {
                let image = NSImage::initWithCGImage_size(NSImage::alloc(), image, size);
                let board = NSPasteboard::generalPasteboard();
                board.clearContents();
                board.writeObjects(&NSArray::from_retained_slice(&[ProtocolObject::from_retained(image)]));
            });
        }

        #[unsafe(method(saveImage:))]
        fn save_image(&self, item: &NSMenuItem) {
            with_picture(item, |image, _| files::keep_image(image));
        }

        /// The dictionary of macOS shows what the word means, right at the word.
        #[unsafe(method(lookUp:))]
        fn look_words_up(&self, item: &NSMenuItem) {
            let Some(words) = item.representedObject().and_then(|words| words.downcast::<NSString>().ok()) else { return };
            let at = self.convertPoint_fromView(self.ivars().asked.get(), None);
            self.showDefinitionForAttributedString_atPoint(Some(&NSAttributedString::from_nsstring(&words)), at);
        }

        #[unsafe(method(searchWeb:))]
        fn search_web(&self, item: &NSMenuItem) {
            let Some(words) = item.representedObject().and_then(|words| words.downcast::<NSString>().ok()) else { return };
            let words: String = words.to_string().bytes().map(|byte| if byte.is_ascii_alphanumeric() { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect();
            open_page(&format!("https://www.google.com/search?q={words}"));
        }

        #[unsafe(method(copyLink:))]
        fn copy_link(&self, item: &NSMenuItem) {
            if let Some(address) = item.representedObject().and_then(|address| address.downcast::<NSString>().ok()) {
                keep(&address.to_string());
            }
        }

        #[unsafe(method(copy:))]
        fn copy(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            if let Some(text) = self.chosen_text() {
                keep(&text);
            }
        }

        #[unsafe(method(selectAll:))]
        fn select_all(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            let state = self.ivars();
            let last = {
                let parts = state.parts.borrow();
                parts.iter().rposition(|part| part.open).and_then(|at| {
                    let scene = &parts[at].page.as_ref()?.scene;
                    let run = scene.runs.len().checked_sub(1)?;
                    Some((at, (0, 0), (run, scene.words(run).len())))
                })
            };
            state.chosen.set(last);
            self.setNeedsDisplay(true);
        }

        /// The arrows walk through the list, wherever the person clicked last. A window of its own has no list.
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if reader::front().is_none() {
                return crate::with_window(|w| w.list.keyDown(event));
            }
            let mut done = false;
            if event.keyCode() == 53 {
                reader::of(self, |reader| done = reader.close_window());
            }
            if !done && !crate::keys::alone(event) {
                // SAFETY: hands a key we do not use to the class above.
                let () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        #[unsafe(method_id(accessibilityRole))]
        fn role(&self) -> Retained<NSString> {
            NSString::from_str("AXTextArea")
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn label(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str(&self.ivars().subject.borrow()))
        }

        #[unsafe(method_id(accessibilityValue))]
        fn value(&self) -> Option<Retained<objc2::runtime::AnyObject>> {
            Some(NSString::from_str(&self.spoken()).into())
        }

        #[unsafe(method_id(accessibilityChildren))]
        fn children(&self) -> Option<Retained<NSArray>> {
            Some(self.marks())
        }
    }
);

/// What can be done with each person in the head of a mail, the sender first.
fn people(mtm: MainThreadMarker, menu: &NSMenu, mail: u32) {
    let mut all = vec![];
    crate::with_mails(|mails| all = mails.named(mail));
    let Some((sender, others)) = all.split_first() else { return };
    crowd::deeds(mtm, menu, sender);
    if !others.is_empty() {
        menu.addItem(&NSMenuItem::separatorItem(mtm));
    }
    for one in others.iter().take(30) {
        let (item, inner) = (NSMenuItem::new(mtm), NSMenu::new(mtm));
        item.setTitle(&NSString::from_str(if one.0.is_empty() { &one.1 } else { &one.0 }));
        crowd::deeds(mtm, &inner, one);
        item.setSubmenu(Some(&inner));
        menu.addItem(&item);
    }
}

/// Hands over the picture that a menu item is about.
fn with_picture(item: &NSMenuItem, f: impl FnOnce(&objc2_core_graphics::CGImage, NSSize)) {
    let Some(name) = item.representedObject().and_then(|name| name.downcast::<NSString>().ok()) else { return };
    crate::with_window(|w| _ = w.reader.pictures.with(&name.to_string(), |one| f(&one.image, NSSize::new(one.size.0.into(), one.size.1.into()))));
}

fn open(address: &str) {
    let address = &*guard::whole(&guard::clean(address));
    if address.get(..7).is_some_and(|kind| kind.eq_ignore_ascii_case("mailto:")) {
        return composer::write_to(address);
    }
    if !open_page(address) {
        // Silence would look as if the click was lost.
        crate::toast::warn("This link does not lead anywhere");
    }
}

/// Opens an address outside the app, if it is of a kind that a mail may open.
pub fn open_page(address: &str) -> bool {
    let kind = address.split(':').next().unwrap_or_default().to_ascii_lowercase();
    ["http", "https", "tel", "sms", "facetime", "webcal"].contains(&&*kind)
        && NSURL::URLWithString(&NSString::from_str(address)).or_else(|| NSURL::URLWithString(&NSString::from_str(&guard::escaped(address)))).is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url))
}

pub fn keep(text: &str) {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    // SAFETY: the name is one that AppKit exports.
    board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
}

/// Programs that remember what was copied are asked to leave this out.
pub fn copy_code(code: &str) {
    keep(code);
    NSPasteboard::generalPasteboard().setString_forType(&NSString::from_str(""), &NSString::from_str("org.nspasteboard.ConcealedType"));
    crate::toast::show(&format!("Copied {code}"), None, 3.0);
}

impl Paper {
    /// Opens a link of a mail, whose words are these. When they name another place than the one it leads to, or when its sender may be a false
    /// one, the person decides.
    fn follow(&self, address: &str, words: &str, part: Option<usize>) {
        let address = address.to_string();
        if let Some((said, real)) = guard::lies(words, &address) {
            let text = format!("The words say {said}, but the link leads to {real}. Mails that want to steal a password often do this.");
            return crate::ask("This link leads somewhere else", &text, &[format!("Open {real}")], move |_| open(&address));
        }
        let warning = part.and_then(|n| self.ivars().parts.borrow().get(n)?.letter.warning.clone());
        let real = guard::host(&guard::clean(&address));
        match warning.zip(real) {
            Some((warning, real)) => {
                let text = format!("{} The link leads to {real}. Never type a password there unless you are sure.", warning.text);
                crate::ask(&warning.title, &text, &[format!("Open {real}")], move |_| open(&address));
            }
            None => open(&address),
        }
    }

    /// Something about the sender became clear when the pictures came. Says whether that is new.
    pub fn warn(&self, mail: u32, warning: Warning) -> bool {
        let mut parts = self.ivars().parts.borrow_mut();
        let Some(part) = parts.iter_mut().find(|part| part.letter.id == mail && part.letter.warning.is_none()) else { return false };
        part.letter.warning = Some(warning);
        true
    }

    /// For trials: the subject on the paper.
    pub fn title(&self) -> String {
        self.ivars().subject.borrow().clone()
    }

    /// Whether the person is warned about the sender of an open mail.
    pub fn warns(&self) -> bool {
        self.ivars().parts.borrow().iter().any(|part| part.open && part.warn > 0.0)
    }

    /// For trials: where the first thing of this kind is in the window.
    pub fn spot(&self, is: impl Fn(&Press) -> bool) -> Option<NSPoint> {
        let press = self.ivars().press.borrow();
        let (area, _) = press.iter().find(|(_, press)| is(press))?;
        Some(self.convertPoint_toView(NSPoint::new(area.origin.x + area.size.width / 2.0, area.origin.y + area.size.height / 2.0), None))
    }

    /// For trials: two areas that cover a part of each other, so that the ground of the one shows under the other. One inside the other is meant.
    pub fn crossed(&self) -> Option<String> {
        let press = self.ivars().press.borrow();
        let mut pairs = press.iter().enumerate().flat_map(|(n, one)| press[n + 1..].iter().map(move |other| (one, other)));
        pairs.find(|((one, _), (other, _))| crosses(*one, *other)).map(|((_, one), (_, other))| format!("{one:?} and {other:?}"))
    }

    /// The text of an old mail is still on its way.
    pub fn slow(&self) {
        let state = self.ivars();
        if !state.slow.get() && state.parts.borrow().iter().any(|part| part.open && part.letter.missing.is_some()) {
            state.slow.set(true);
            self.place(false);
        }
    }

    /// For trials: whether the text of every open mail is there.
    pub fn is_whole(&self) -> bool {
        let parts = self.ivars().parts.borrow();
        !parts.is_empty() && parts.iter().filter(|part| part.open).all(|part| part.letter.missing.is_none() && part.page.is_some())
    }

    /// For trials: whether the files of an open mail stand over its text, and how many of them are shown.
    pub fn files_first(&self) -> Option<usize> {
        let (parts, press) = (self.ivars().parts.borrow(), self.ivars().press.borrow());
        let part = parts.iter().find(|part| part.open && !part.letter.files.is_empty())?;
        let cards: Vec<_> = press.iter().filter(|(_, press)| matches!(press, Press::File(mail, _) if *mail == part.letter.id)).map(|(area, _)| area).collect();
        cards.iter().all(|area| area.origin.y > part.top + HEAD - 10.0 && area.origin.y + area.size.height < part.text_top()).then_some(cards.len())
    }

    /// How many people of a mail stand there with their address, and whether it is known who of them was in Cc.
    pub fn people_shown(&self) -> (usize, bool) {
        let known = self.ivars().parts.borrow().iter().any(|part| part.wide && part.letter.crowd.known);
        (self.ivars().press.borrow().iter().filter(|(_, press)| matches!(press, Press::Person(..))).count(), known)
    }

    /// How many cards show their photo.
    pub fn photos_shown(&self) -> usize {
        self.ivars().press.borrow().iter().filter(|(_, press)| matches!(press, Press::File(mail, n) if files::photo(*mail, *n).is_some())).count()
    }

    /// Whether a mail says that its list was left.
    pub fn has_left(&self) -> bool {
        self.ivars().parts.borrow().iter().any(|part| part.letter.list == Some(Leaving::Done))
    }

    /// The same for a link in the mail that the web view shows.
    pub fn follow_in_web(&self, address: &str) {
        self.follow(address, "", self.in_web());
    }

    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> (Retained<NSScrollView>, Retained<Self>) {
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(State::default())), initWithFrame: rect(0.0, 0.0, frame.size.width, frame.size.height)] };
        Touch::watch(&this, false);
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
        scroll.setAutomaticallyAdjustsContentInsets(false);
        scroll.setHasVerticalScroller(true);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        scroll.setVerticalScrollElasticity(NSScrollElasticity::Allowed);
        scroll.setDrawsBackground(false);
        scroll.setDocumentView(Some(&this));
        let clip = scroll.contentView();
        clip.setPostsBoundsChangedNotifications(true);
        let object: &objc2::runtime::AnyObject = &clip;
        // SAFETY: `scrolled:` exists above and takes a notification. The paper lives as long as the program.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&this, objc2::sel!(scrolled:), Some(NSViewBoundsDidChangeNotification), Some(object));
        }
        this.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        (scroll, this)
    }

    /// Has the part on the screen ready, with `more` windows of it above and below.
    /// For the tour: whether the older mail under the open one is left out, and how many pictures move.
    pub fn folds(&self) -> (Option<bool>, usize) {
        let folded = self.ivars().parts.borrow().iter().filter(|part| part.open).find_map(|part| part.page.as_ref()?.scene.older);
        (folded, self.ivars().moving.borrow().len())
    }

    /// Plays the pictures that move and are on the screen, and no others.
    pub fn play(&self) {
        let state = self.ivars();
        let seen = self.visibleRect();
        let (mut before, mut now) = (state.moving.take(), vec![]);
        if !is_still() {
            crate::with_window(|w| for part in state.parts.borrow().iter().filter(|part| part.open && part.high > 0.0) {
                let Some(page) = part.page.as_ref().filter(|page| !page.scene.unsure) else { continue };
                for (n, at, area) in scenes::free(page) {
                    let area = rect(self.side() + area.origin.x, part.text_top() + area.origin.y, area.size.width, area.size.height);
                    if area.origin.y > seen.origin.y + seen.size.height || area.origin.y + area.size.height < seen.origin.y {
                        continue;
                    }
                    let had = before.iter().position(|(mail, one, _)| (*mail, *one) == (part.letter.id, n)).map(|had| before.swap_remove(had).2);
                    let view = w.reader.pictures.with(&page.pictures(part.letter.id)[at], |picture| {
                        let moves = picture.moves.as_ref()?;
                        had.or_else(|| moving::view(self.mtm(), moves).inspect(|view| self.addSubview(view)))
                    }).flatten();
                    if let Some(view) = view {
                        view.setFrame(area);
                        now.push((part.letter.id, n, view));
                    }
                }
            });
        }
        before.iter().for_each(|(.., view)| view.removeFromSuperview());
        state.moving.replace(now);
    }

    fn show_all(&self) {
        self.cover(0.0, true);
        if !self.ivars().ahead.replace(true) {
            let soon = dispatch2::DispatchTime::try_from(std::time::Duration::from_millis(100)).unwrap_or(dispatch2::DispatchTime::NOW);
            let _ = dispatch2::DispatchQueue::main().after(soon, || reader::all().iter().for_each(|reader| reader.ahead()));
        }
    }

    /// Where stands what a press opens or closes.
    fn block(&self, fold: Fold) -> Option<Block> {
        let parts = self.ivars().parts.borrow();
        Some(match fold {
            Fold::Crowd(at) => parts.get(at).map(|part| Block { top: part.top + part.under, high: part.crowd, gap: part.under - CROWD })?,
            Fold::Files(at) => parts.get(at).map(|part| Block { top: part.text_top() - part.files, high: part.files, gap: 24.0 })?,
            Fold::Mail(at) => parts.get(at).map(|part| Block { top: part.top, high: if part.open { part.high + 30.0 } else { closed().0 }, gap: closed().0 - closed().1 })?,
            // From the second mail to the last closed one, which always stands there itself.
            Fold::Others => {
                let last = parts.iter().take_while(|part| !part.open).last().filter(|_| parts.len() > 2)?;
                Block { top: parts[1].top, high: last.top - parts[1].top, gap: closed().0 - closed().1 }
            }
            // A web view has no picture of the text that could move.
            Fold::Older(mail) => {
                let part = parts.iter().find(|part| part.letter.id == mail).filter(|part| part.open)?;
                let page = part.page.as_ref().filter(|page| !page.scene.unsure)?;
                let high = f64::from(page.scene.height);
                // From under the button to the end of the older mail.
                let shown = part.turn().filter(|_| page.scene.older == Some(false));
                shown.map_or(Block { top: part.text_top() + high + 10.0 + TURN, high: 0.0, gap: 0.0 }, |turn| Block { top: part.text_top() + turn + TURN, high: high - turn - TURN, gap: 0.0 })
            }
        })
    }

    /// Carries out what opens or closes something, and lets it come out from under its line while the rest of the mail makes room.
    pub fn unfold(&self, fold: Fold, change: impl FnOnce()) {
        let (state, wide) = (self.ivars(), self.frame().size.width);
        let sides = if matches!(fold, Fold::Crowd(_)) { (side(wide), wide - side(wide)) } else { (0.0, wide) };
        let seen = self.visibleRect();
        let block = self.block(fold).filter(|block| block.top < seen.origin.y + seen.size.height && block.top + block.high >= seen.origin.y);
        let was = block.filter(|_| !is_still()).map(|block| state.drawer.before(self, fold, block, sides));
        // Where it stands beyond the window, the person reads something else, and that is what stays in its place.
        state.steady.set(block.is_some());
        change();
        state.steady.set(false);
        at_once(self);
        let Some((was, now)) = was.zip(self.block(fold)) else { return };
        // The new picture is needed now, so the next frame does not have to draw it again.
        self.show_all();
        self.setNeedsDisplay(false);
        let arrow = state.press.borrow().iter().find_map(|(area, press)| match (fold, press) {
            (Fold::Crowd(at), Press::To(of)) if at == *of => Some(rect(area.origin.x + area.size.width - ARROW + 1.0, area.origin.y + 5.0, 12.0, 12.0)),
            (Fold::Older(mail), Press::Older(of)) if mail == *of => Some(rect(area.origin.x + area.size.width - button::BESIDE - 12.0, area.origin.y + 8.0, 12.0, 12.0)),
            _ => None,
        });
        themed(|t| {
            let (round, color) = if matches!(fold, Fold::Crowd(_)) { (crowd::ROUND, &t.band) } else { (0.0, &t.white) };
            state.drawer.go(self, was, now, &Look { sides, round, color, ground: &t.white, arrow });
        });
    }

    /// The card with everybody in a mail is open, and it is not known yet who of them was in Cc.
    pub fn asks_who(&self) -> Option<Fold> {
        self.ivars().parts.borrow().iter().position(|part| part.open && part.wide && !part.letter.crowd.known).map(Fold::Crowd)
    }

    /// What opens or closes is at its end at once.
    pub fn arrive(&self) {
        self.ivars().drawer.stop();
    }

    /// For the album.
    pub fn runs(&self) -> String {
        self.ivars().drawer.runs(self)
    }

    pub fn halt(&self) {
        self.ivars().drawer.halt();
    }

    /// For trials: how many times something has opened or closed with a motion.
    pub fn drawn_out(&self) -> usize {
        self.ivars().drawer.count()
    }

    fn cover(&self, more: f64, again: bool) -> NSRect {
        let seen = self.visibleRect();
        let more = seen.size.height * more;
        let ready = rect(seen.origin.x, seen.origin.y - more, seen.size.width, seen.size.height + 2.0 * more);
        tiles::show(self, ready, &|_| again, &self.apart(), &|area| self.noted(area), &|pen, dirty| self.paint(pen, dirty));
        ready
    }

    /// Whether something in the text is chosen or found. The colours of that belong to the thread of the window.
    fn is_marked(&self) -> bool {
        let state = self.ivars();
        state.chosen.get().is_some_and(|(_, a, b)| a != b) || !state.hits.borrow().is_empty()
    }

    /// What is in `area`, for any thread to draw.
    fn noted(&self, area: CGRect) -> Option<Painter> {
        let kept = (!self.is_marked()).then(|| Pen::noted(|pen| self.paint(pen, area)))??;
        Some(Arc::new(move |pen: &mut Pen, dirty| kept.draw(pen, dirty)))
    }

    /// The heights at which there is nothing but the text of a mail, and what draws them on any thread.
    fn apart(&self) -> Vec<(Range<f64>, Painter)> {
        let state = self.ivars();
        if self.is_marked() {
            return vec![];
        }
        let (white, left) = (themed(|t| t.white.clone()), self.side());
        let mut apart: Vec<(Range<f64>, Painter)> = vec![];
        for part in state.parts.borrow().iter().filter(|part| part.open && part.high > 0.0) {
            let Some(page) = part.page.clone().filter(|page| !page.scene.unsure) else { continue };
            crate::with_window(|w| {
                let (look, white, top, high) = (scenes::Look::new(&page, &w.reader.pictures, part.letter.id), white.clone(), part.text_top(), f64::from(page.scene.height));
                apart.push((top..top + high, Arc::new(move |pen: &mut Pen, dirty| {
                    pen.fill(dirty, &white);
                    scenes::draw_with(pen, &page, &look, (left, top), dirty, None, &[]);
                })));
            });
        }
        apart
    }

    pub fn ahead(&self) {
        self.ivars().ahead.set(false);
        self.cover(AHEAD, false);
    }

    /// How wide the text of a mail may be.
    pub fn room(&self) -> f32 {
        (self.frame().size.width - 2.0 * self.side()).max(100.0) as f32
    }

    fn side(&self) -> f64 {
        side(self.frame().size.width)
    }

    /// Puts another conversation on the paper, or none.
    pub fn show(&self, talk: Option<Talk>, mail: Option<u32>) {
        let state = self.ivars();
        let talk = talk.unwrap_or_default();
        let last = talk.mails.len().saturating_sub(1);
        state.subject.replace(if talk.subject.is_empty() && !talk.mails.is_empty() { "(No Subject)".into() } else { talk.subject });
        state.tags.replace(talk.tags);
        state.hits.borrow_mut().clear();
        state.mail.set(mail);
        state.fresh.set(mail);
        state.unseen.set(mail);
        state.behind.set(false);
        state.aside.set(talk.aside);
        state.down.set(talk.down);
        state.slow.set(false);
        let newest = if talk.down { 0 } else { last };
        state.chosen.set(None);
        let parts: Vec<_> = talk.mails.into_iter().enumerate()
            .map(|(at, letter)| Part { open: at == newest || letter.unread, letter, top: 0.0, high: 0.0, page: None, web: None, head: HEAD, crowd: 0.0, under: CROWD, warn: 0.0, card: 0.0, files: 0.0, wide: false, every: false, seam: (0.0, 0.0) })
            .collect();
        // Up to three closed ones stand under each other.
        state.folded.set(parts.iter().take_while(|part| !part.open).count() > 3);
        let none = parts.is_empty();
        if state.parts.replace(parts).is_empty() != none {
            crate::with_window(|w| w.panes.dress());
        }
        if let Some(web) = state.web.get() {
            web.setHidden(true);
        }
    }

    /// The answer to an invitation shows at once, before it is kept or sent.
    pub fn say(&self, mail: u32, said: Said) {
        self.ivars().parts.borrow_mut().iter_mut().filter(|part| part.letter.id == mail).for_each(|part| if let Some(meeting) = &mut part.letter.meeting { meeting.said = said });
        self.setNeedsDisplay(true);
    }

    /// The person leaves a list, or has left it: the mails of that sender say so.
    pub fn leaves(&self) {
        let mut other = false;
        crate::with_mails(|mails| {
            for part in self.ivars().parts.borrow_mut().iter_mut().filter(|part| part.letter.list.is_some()) {
                let now = Some(mails.left(part.letter.id));
                other |= std::mem::replace(&mut part.letter.list, now) != now;
            }
        });
        if other {
            self.place(false);
            self.setNeedsDisplay(true);
        }
    }

    /// Whether these are the mails that are on the paper already.
    pub fn has(&self, talk: &Talk) -> bool {
        let seen = |letter: &Letter| (letter.id, letter.fate, letter.waits.clone(), letter.meeting.clone(), letter.missing, letter.crowd.known);
        self.ivars().parts.borrow().iter().map(|part| &part.letter).map(seen).eq(talk.mails.iter().map(seen))
    }

    /// Which mail of the conversation stands for all of it.
    pub fn stand_for(&self, mail: u32) {
        self.ivars().mail.set(Some(mail));
    }

    /// The same conversation with a mail more or less. What was open and where the person reads stays as it is, and what is new is open.
    pub fn renew(&self, talk: Talk) {
        let state = self.ivars();
        let mut old = state.parts.take();
        let is_news = talk.mails.iter().any(|letter| letter.unread && old.iter().all(|part| part.letter.id != letter.id));
        let parts = talk.mails.into_iter().map(|letter| match old.iter().position(|part| part.letter.id == letter.id) {
            Some(n) => Part { letter, ..old.swap_remove(n) },
            None => Part { open: true, letter, top: 0.0, high: 0.0, page: None, web: None, head: HEAD, crowd: 0.0, under: CROWD, warn: 0.0, card: 0.0, files: 0.0, wide: false, every: false, seam: (0.0, 0.0) },
        });
        let parts = parts.collect();
        state.parts.replace(parts);
        state.tags.replace(talk.tags);
        state.aside.set(talk.aside);
        state.chosen.set(None);
        // Nobody sees a mail that comes while the window lies behind others, so that one stays unread until the person is back.
        if self.window().is_some_and(|window| window.isKeyWindow()) {
            state.fresh.set(state.mail.get());
            if is_news {
                state.unseen.set(state.mail.get());
            }
        } else if is_news {
            state.behind.set(true);
        }
    }

    /// The conversation, if a mail came into it while the window lay behind others and the person is back now.
    pub fn is_back(&self) -> Option<u32> {
        let state = self.ivars();
        state.mail.get().filter(|_| self.window().is_some_and(|window| window.isKeyWindow()) && state.behind.take())
    }

    /// The open mails, the newest first, with what is allowed for their pictures.
    pub fn opened(&self) -> Vec<(u32, bool)> {
        let mut opened: Vec<_> = self.ivars().parts.borrow().iter().filter(|part| part.open).map(|part| (part.letter.id, part.letter.outside)).collect();
        if !self.ivars().down.get() {
            opened.reverse();
        }
        opened
    }

    /// Takes a page that is ready. Says whether the mail is on the paper.
    pub fn take(&self, mail: u32, page: Arc<Page>) -> bool {
        let mut parts = self.ivars().parts.borrow_mut();
        let Some(part) = parts.iter_mut().find(|part| part.letter.id == mail) else { return false };
        part.page = Some(page);
        true
    }

    fn menu_at(&self, event: &NSEvent) -> Option<Retained<NSMenu>> {
        let mtm = self.mtm();
        let menu = NSMenu::new(mtm);
        let press = self.pressed(self.at(event)).and_then(|n| self.ivars().press.borrow().get(n).map(|(_, press)| *press));
        if let Some(Press::File(mail, n) | Press::Save(mail, n)) = press {
            return Some(files::menu(self, mail, n));
        }
        if let Some(Press::Person(at, n)) = press {
            return self.ivars().parts.borrow().get(at).and_then(|part| part.letter.crowd.menu(mtm, n));
        }
        let add = |name: &str, action, about: Option<&str>| {
            // SAFETY: the methods exist in this class and take the sender.
            let item = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(name), Some(action), &NSString::new()) };
            if let Some(about) = about {
                // SAFETY: any object may be kept with a menu item.
                unsafe { item.setRepresentedObject(Some(&NSString::from_str(about))) };
            }
            menu.addItem(&item);
        };
        let at = self.at(event);
        if let Some(mail) = self.head_at(at) {
            people(mtm, &menu, mail);
            return Some(menu);
        }
        let part = || if menu.numberOfItems() > 0 { menu.addItem(&NSMenuItem::separatorItem(mtm)) };
        let link = self.link(at);
        if let Some(address) = &link {
            add("Open Link", objc2::sel!(openLink:), Some(address));
            add("Copy Link", objc2::sel!(copyLink:), Some(address));
        }
        if let Some(name) = self.picture(at) {
            part();
            add("Copy Image", objc2::sel!(copyImage:), Some(&name));
            add("Save Image to Downloads", objc2::sel!(saveImage:), Some(&name));
        }
        let is_chosen = || self.ivars().chosen.get().is_some_and(|(_, from, till)| from != till);
        if !is_chosen() && link.is_none()
            && let Some((part, spot, true)) = self.text(at)
            && let Some((_, page, ..)) = self.under(at)
        {
            // As everywhere on the Mac, the word under the pointer is meant.
            let (from, till) = scenes::around(&page, spot, false);
            self.ivars().chosen.set(Some((part, from, till)));
            self.setNeedsDisplay(true);
        }
        if is_chosen() {
            let words = self.chosen_text().unwrap_or_default();
            let words = words.trim();
            if !words.is_empty() && words.chars().count() <= 60 && !words.contains('\n') {
                self.ivars().asked.set(event.locationInWindow());
                part();
                add(&format!("Look Up \u{201c}{words}\u{201d}"), objc2::sel!(lookUp:), Some(words));
                add("Search with Google", objc2::sel!(searchWeb:), Some(words));
            }
            part();
            add("Copy", objc2::sel!(copy:), None);
        } else {
            part();
        }
        add("Select All", objc2::sel!(selectAll:), None);
        Some(menu)
    }

    /// The colours or the settings are others now.
    pub fn redress(&self) {
        fade(self);
        self.place(false);
        self.setNeedsDisplay(true);
    }

    pub fn page(&self, mail: u32) -> Option<Arc<Page>> {
        self.ivars().parts.borrow().iter().find(|part| part.letter.id == mail).and_then(|part| part.page.clone())
    }

    /// Works out where everything stands, and keeps what the person reads where it is.
    pub fn place(&self, start: bool) {
        let state = self.ivars();
        let wide = self.frame().size.width;
        let seen = self.visibleRect();
        let anchor = self.anchor(seen.origin.y).filter(|_| !state.steady.get());
        let mut press = vec![];
        let mut last_top = 0.0;
        let (mut y, (step, disc)) = (themed(|t| headline(t).1), closed());
        {
            let mut parts = state.parts.borrow_mut();
            if !parts.is_empty() {
                y = self.place_tags(&mut press, wide) + 22.0;
            }
            if state.aside.get() > 0 {
                press.push((rect(wide - side(wide) - 140.0, y - 6.0, 130.0, 25.0), Press::All));
                y += 50.0;
            }
            let closed = parts.iter().take_while(|part| !part.open).count();
            let count = parts.len();
            for (at, part) in parts.iter_mut().enumerate() {
                (part.top, part.high) = (y, 0.0);
                if state.folded.get() && at > 0 && at + 1 < closed {
                    if at == 1 {
                        press.push((rect(side(wide) - 8.0, y - 8.0, wide - 2.0 * side(wide) + 16.0, disc + 16.0), Press::More));
                        y += step;
                    }
                    continue;
                }
                if !state.down.get() {
                    last_top = y;
                }
                let id = part.letter.id;
                if !part.open {
                    part.high = disc;
                    press.push((rect(side(wide) - 8.0, y - 8.0, wide - 2.0 * side(wide) + 16.0, disc + 16.0), Press::Toggle(at)));
                    y += step;
                    continue;
                }
                let mut toggle = None;
                themed(|t| {
                    let corner = corner(t, part, wide, y);
                    press.push((corner.reply, if part.letter.draft { Press::Edit(id) } else { Press::Reply(id) }));
                    press.extend(corner.reply_all.map(|area| (area, Press::ReplyAll(id))));
                    press.extend(corner.eye.map(|area| (area, Press::Counted(id))));
                    // Nobody answers a draft: it is written further or deleted, and all else is in the menu of its conversation.
                    press.push((corner.more, if part.letter.draft { Press::Discard(id) } else { Press::Menu(id) }));
                    press.extend(corner.code.map(|area| (area, Press::Code(id))));
                    press.extend(corner.waits.map(|area| (area, Press::Unremind(id))));
                    press.extend(corner.images.map(|area| (area, Press::Images(id))));
                    press.extend(corner.block.map(|area| (area, Press::Block(id))));
                    // While it goes on, and once it is done, the words are no button.
                    press.extend(corner.leave.filter(|_| part.letter.list.is_some_and(is_open)).map(|area| (area, Press::Leave(id))));
                    let (_, room, beside) = room_for_names(t, part, wide);
                    let long = t.note.width(&part.letter.crowd.line(&t.note, room - ARROW)).min(room - ARROW);
                    press.push((rect(side(wide) + 50.0, y + 20.0, long + ARROW + 10.0, 22.0), Press::To(at)));
                    if count > 1 {
                        // It ends before the first button, so that no ground of the one lies under the other.
                        toggle = Some(rect(side(wide) - 8.0, y - 8.0, corner.below() - side(wide), 56.0));
                    }
                    // In a narrow window the time has a line of its own there.
                    (part.head, part.crowd, part.under) = if beside && corner.low.is_none() { (HEAD, 0.0, CROWD) } else { (HEAD + 8.0, 0.0, HEAD) };
                    if part.wide {
                        let placed = part.letter.crowd.placed(t, y + part.under, side(wide), wide);
                        press.extend(placed.people.into_iter().enumerate().map(|(n, area)| (area, Press::Person(at, n))));
                        part.crowd = placed.area.size.height + part.under - CROWD;
                        part.head += part.crowd;
                    }
                    part.warn = 0.0;
                    if let Some(warning) = &part.letter.warning {
                        let card = warned(t, warning, wide, y + part.head);
                        press.extend(card.block.map(|area| (area, Press::Block(id))));
                        press.extend(card.trust.map(|area| (area, Press::Trust(id))));
                        part.warn = card.area.size.height + 16.0;
                        part.head += part.warn;
                    }
                    part.card = 0.0;
                    if let Some(meeting) = &part.letter.meeting {
                        let (area, _, buttons) = booked(t, meeting, wide, y + part.head);
                        press.extend(buttons.into_iter().map(|(area, said)| (area, Press::Answer(id, said))));
                        part.card = area.size.height + 16.0;
                        part.head += part.card;
                    }
                    part.files = 0.0;
                    if !part.letter.files.is_empty() {
                        files::learn(id);
                        let files = filed(t, part, wide, y + part.head);
                        press.extend(files.save.map(|area| (area, Press::SaveAll(id))));
                        press.extend(files.every.map(|area| (area, Press::Files(at))));
                        files::sees(id, files.cards.iter().map(|card| card.0).filter(|n| files::is_photo(&part.letter.files[*n])));
                        for (n, area) in files.cards {
                            // At the right, in the middle of the card or beside the name of the photo.
                            press.push((rect(area.origin.x + area.size.width - 42.0, area.origin.y + area.size.height - 40.0, 32.0, 32.0), Press::Save(id, n)));
                            press.push((area, Press::File(id, n)));
                        }
                        part.files = files.high + 24.0;
                        part.head += part.files;
                    }
                });
                press.extend(toggle.map(|area| (area, Press::Toggle(at))));
                let unsure = part.page.as_ref().is_some_and(|page| page.scene.unsure);
                let text = part.web.filter(|_| unsure).or_else(|| part.page.as_ref().map(|page| f64::from(page.scene.height))).unwrap_or(GUESS);
                let text = part.letter.missing.filter(|_| part.page.is_none()).map_or(text, |missing| themed(|t| {
                    let (high, again) = first_words(t, &part.letter.preview, missing, wide, y + part.head);
                    press.extend(again.map(|area| (area, Press::Again(id))));
                    high
                }));
                part.high = part.head + text;
                if let Some(folded) = part.page.as_ref().and_then(|page| page.scene.older) {
                    let room = themed(|t| t.side.width(button::shown(older(folded)))) + 2.0 * button::BESIDE + button::ARROW;
                    if folded {
                        part.seam = (part.page.as_ref().map_or(0.0, |page| f64::from(page.scene.width)), text);
                    }
                    let turn = part.turn().filter(|_| !folded);
                    press.push((rect(side(wide) - button::BESIDE, y + turn.map_or(part.high + 10.0, |turn| part.head + turn), room, TURN), Press::Older(id)));
                    part.high += if turn.is_some() { 0.0 } else { 10.0 + TURN };
                }
                y += part.high + 30.0;
            }
            state.foot.set(press.len());
            if let Some(last) = if state.down.get() { parts.first() } else { parts.last() } {
                let id = last.letter.id;
                let deeds = if last.letter.draft {
                    vec![Press::Edit(id), Press::Discard(id)]
                } else if last.letter.several {
                    // With several people both answers have their own button, and what each does is plain.
                    vec![Press::Reply(id), Press::ReplyAll(id), Press::Forward(id)]
                } else {
                    vec![Press::Reply(id), Press::Forward(id)]
                };
                let mut x = side(wide);
                for deed in deeds {
                    // As wide as its words ask for, and the short ones are alike.
                    let room = themed(|t| t.answer.width(under(&deed))).ceil() + 26.0 + 2.0 * BUTTON_AIR;
                    let area = rect(x, y, room.max(BUTTON.0), BUTTON.1);
                    x += area.size.width + 10.0;
                    press.push((area, deed));
                }
                y += BUTTON.1 + 30.0;
            }
        }
        state.press.replace(press);
        // Another mail, or something else in this one, has another place for what is still on its way.
        if start || state.drawer.going().is_some_and(|(fold, block)| self.block(fold) != Some(block)) {
            state.drawer.stop();
        }
        self.look_up();
        // SAFETY: the view is inside its scroll view for as long as the program runs.
        let window = self.enclosingScrollView().map_or(0.0, |scroll| crate::panes::seen(&scroll).height);
        self.setFrameSize(NSSize::new(wide, y.max(window)));
        let to = if start {
            // The newest mail is what the person came for, with the one before it still in view.
            if last_top > window * 0.5 { last_top - step } else { 0.0 }
        } else {
            seen.origin.y + anchor.map_or(0.0, |(part, run, was)| self.stands(part, run).map_or(0.0, |now| now - was))
        };
        if (to - seen.origin.y).abs() > 0.5 {
            self.scrollPoint(NSPoint::new(0.0, to.max(0.0)));
        }
        self.fit_web();
        self.play();
        self.setNeedsDisplay(true);
    }

    /// The first line of text on the screen: its part, its run and its height on the paper.
    fn anchor(&self, top: f64) -> Option<(usize, usize, f64)> {
        let parts = self.ivars().parts.borrow();
        let (at, part) = parts.iter().enumerate().find(|(_, part)| part.open && part.top + part.high > top)?;
        let page = part.page.as_ref().filter(|_| part.top < top)?;
        let run = page.scene.runs.iter().position(|run| part.text_top() + f64::from(run.base) > top)?;
        Some((at, run, part.text_top() + f64::from(page.scene.runs[run].base)))
    }

    fn stands(&self, part: usize, run: usize) -> Option<f64> {
        let parts = self.ivars().parts.borrow();
        let part = parts.get(part)?;
        Some(part.text_top() + f64::from(part.page.as_ref()?.scene.runs.get(run)?.base))
    }

    /// The mail that the web view shows: the newest one that needs it.
    fn in_web(&self) -> Option<usize> {
        let parts = self.ivars().parts.borrow();
        let mut fit = parts.iter().enumerate().filter(|(_, part)| part.open && part.page.as_ref().is_some_and(|page| page.scene.unsure)).map(|(at, _)| at);
        if self.ivars().down.get() { fit.next() } else { fit.next_back() }
    }

    // shortcut: one web view, so of two such mails that are open in one conversation only the newest is shown by it.
    fn fit_web(&self) {
        let state = self.ivars();
        let found = self.in_web().map(|at| {
            let part = &state.parts.borrow()[at];
            (part.letter.id, part.letter.outside, part.text_top(), part.web, part.page.clone())
        });
        let Some((mail, outside, top, high, page)) = found else { return };
        let frame = rect(self.side(), top, f64::from(self.room()), high.unwrap_or(GUESS));
        let web = state.web.get_or_init(|| Web::new(self.mtm(), self, frame));
        web.setFrame(frame);
        if high.is_none() {
            let mut body = String::new();
            crate::with_mails(|mails| body = mails.body(mail));
            if let Some(folded) = page.as_ref().and_then(|page| page.scene.older) && let Some(at) = engine::page::older::older(&body) {
                if folded { body.truncate(at) } else { body = engine::page::older::parted(&body, at) }
            }
            // Pictures that only tell the sender when a mail is opened lose their address.
            for address in page.iter().flat_map(|page| &page.scene.counted).filter(|address| address.len() > 8) {
                body = body.replace(address.as_str(), "");
            }
            web.show(mail, &body, outside);
            // Shown once its height is known.
            state.parts.borrow_mut().iter_mut().filter(|part| part.letter.id == mail).for_each(|part| part.web = Some(GUESS));
        }
    }

    /// The web view has worked out how high its mail is.
    pub fn web_height(&self, high: f64) {
        let state = self.ivars();
        let changed = {
            let at = self.in_web();
            at.is_some_and(|at| state.parts.borrow_mut()[at].web.replace(high) != Some(high))
        };
        if let Some(web) = state.web.get() {
            web.setHidden(false);
        }
        if changed {
            self.place(false);
        }
        let shown = self.in_web().map(|at| state.parts.borrow()[at].letter.id);
        if shown.is_some() && state.fresh.get() == shown {
            state.fresh.set(None);
            tell_painted(shown, false, true);
        }
    }

    pub fn web(&self) -> Option<&Web> {
        self.ivars().web.get().map(|web| &**web)
    }

    fn at(&self, event: &NSEvent) -> NSPoint {
        self.convertPoint_fromView(event.locationInWindow(), None)
    }

    fn pressed(&self, at: NSPoint) -> Option<usize> {
        let inside = |area: &CGRect| (area.origin.x..area.origin.x + area.size.width).contains(&at.x) && (area.origin.y..area.origin.y + area.size.height).contains(&at.y);
        self.ivars().press.borrow().iter().position(|(area, _)| inside(area))
    }

    /// Where the buttons in sight stand on the screen.
    pub fn buttons(&self) -> Vec<NSRect> {
        let (Some(window), seen) = (self.window(), self.visibleRect()) else { return Vec::new() };
        let press = self.ivars().press.borrow();
        press.iter().map(|(area, _)| *area).filter(|area| area.origin.y < seen.origin.y + seen.size.height && area.origin.y + area.size.height > seen.origin.y)
            .map(|area| window.convertRectToScreen(self.convertRect_toView(area, None))).collect()
    }

    /// The part under a point, with the point as its page counts.
    fn under(&self, at: NSPoint) -> Option<(usize, Arc<Page>, f64, f64)> {
        let parts = self.ivars().parts.borrow();
        let (n, part) = parts.iter().enumerate().find(|(_, part)| part.open && (part.text_top() - 10.0..part.top + part.high + 10.0).contains(&at.y))?;
        Some((n, part.page.clone().filter(|page| !page.scene.unsure)?, at.x - self.side(), at.y - part.text_top()))
    }

    fn text(&self, at: NSPoint) -> Option<(usize, Spot, bool)> {
        let (part, page, x, y) = self.under(at)?;
        scenes::nearest(&page, x, y).map(|(spot, on)| (part, spot, on))
    }

    fn link(&self, at: NSPoint) -> Option<String> {
        let (_, page, x, y) = self.under(at)?;
        scenes::link(&page, x, y).map(str::to_owned)
    }

    /// The words of the link at this place.
    fn said(&self, at: NSPoint) -> Option<String> {
        let (_, page, x, y) = self.under(at)?;
        scenes::said(&page, x, y)
    }

    /// The open mail whose head is at this place, with the names in it.
    fn head_at(&self, at: NSPoint) -> Option<u32> {
        let parts = self.ivars().parts.borrow();
        parts.iter().find(|part| part.open && (part.top - 8.0..part.top + HEAD.min(part.head) - 8.0).contains(&at.y)).map(|part| part.letter.id)
    }

    /// The picture at this place, by its name in the store.
    fn picture(&self, at: NSPoint) -> Option<String> {
        let (part, page, x, y) = self.under(at)?;
        let mail = self.ivars().parts.borrow().get(part)?.letter.id;
        scenes::picture(&page, x, y).and_then(|n| page.pictures(mail).get(n).cloned())
    }

    /// Whether this mail is open here.
    pub fn shows(&self, mail: u32) -> bool {
        self.ivars().parts.borrow().iter().any(|part| part.open && part.letter.id == mail)
    }

    /// The sizes of the files of this mail are known now, and the words over their cards may take more room.
    pub fn sized(&self, mail: u32) {
        if self.shows(mail) {
            self.place(false);
        }
    }

    /// Pictures of some senders came.
    pub fn faced(&self, is: &dyn Fn(&str) -> bool) {
        if self.ivars().parts.borrow().iter().any(|part| part.letter.who.1 && is(&part.letter.who.0)) {
            self.setNeedsDisplay(true);
        }
    }

    /// The card of this file says something else now.
    pub fn file_changed(&self, mail: u32, n: usize) {
        let areas: Vec<_> = self.ivars().press.borrow().iter().filter(|(_, press)| *press == Press::File(mail, n)).map(|(area, _)| *area).collect();
        areas.into_iter().for_each(|area| self.setNeedsDisplayInRect(area));
    }

    /// The pointer is here now: controls light up, links get a hand and text gets its beam.
    fn point(&self, at: NSPoint) {
        let press = self.pressed(at);
        self.ivars().touch.over(self, press);
        // Whoever points at a file will likely want to see it.
        if let Some(Press::File(mail, n)) = press.and_then(|n| self.ivars().press.borrow().get(n).map(|(_, press)| *press)) {
            files::ahead(mail, n);
        }
        let link = if press.is_none() { self.link(at) } else { None };
        // Where a link leads can be read before it is pressed.
        let hint = link.clone().or_else(|| press.and_then(|n| self.ivars().press.borrow().get(n).copied()).and_then(|(_, press)| hint(press)));
        self.setToolTip(hint.as_deref().map(NSString::from_str).as_deref());
        let cursor = if press.is_some() || link.is_some() {
            NSCursor::pointingHandCursor()
        } else if self.text(at).is_some_and(|(_, _, on)| on) {
            NSCursor::IBeamCursor()
        } else {
            NSCursor::arrowCursor()
        };
        cursor.set();
    }

    fn chosen_text(&self) -> Option<String> {
        let (part, a, b) = self.ivars().chosen.get()?;
        let parts = self.ivars().parts.borrow();
        let text = parts.get(part)?.page.as_ref()?.scene.copy(a.min(b), a.max(b));
        Some(text).filter(|text| !text.is_empty())
    }

    /// The whole conversation as text, for VoiceOver.
    fn spoken(&self) -> String {
        let parts = self.ivars().parts.borrow();
        let mut out = String::new();
        for part in parts.iter().filter(|part| part.high > 0.0) {
            let draft = if part.letter.draft { format!("{} from ", list::unsent(part.letter.fate)) } else { String::new() };
            out += &format!("{draft}{} {}, {}\n", part.letter.from, part.letter.address, part.letter.time);
            for line in part.letter.crowd.lines().iter().filter(|_| part.open) {
                out += &format!("{line}\n");
            }
            if !part.letter.files.is_empty() {
                out += &format!("Attachments: {}\n", part.letter.files.join(", "));
            }
            if let Some(warning) = part.letter.warning.as_ref().filter(|_| part.open) {
                out += &format!("Warning: {}. {}\n", warning.title, warning.text);
            }
            if let Some(meeting) = part.letter.meeting.as_ref().filter(|_| part.open) {
                let said = ANSWERS.iter().find(|one| one.0 == meeting.said).map_or(String::new(), |one| format!(" Your answer: {}.", one.2));
                out += &format!("{}. {}.{said}\n", meeting.title, meeting.lines.join(". "));
            }
            match part.page.as_ref().filter(|_| part.open) {
                Some(page) if !page.scene.runs.is_empty() => {
                    let last = page.scene.runs.len() - 1;
                    out += &page.scene.copy((0, 0), (last, usize::MAX));
                }
                _ => out += &part.letter.preview,
            }
            out.push('\n');
        }
        out
    }

    /// Each thing that can be pressed, for VoiceOver.
    fn marks(&self) -> Retained<NSArray> {
        let all = self.ivars().press.borrow().clone();
        marks::all(self, all.into_iter().map(|(area, press)| {
            let this = self.retain();
            About { words: self.named(press), area, is: Is::Press(Rc::new(move || {
                let middle = this.convertPoint_toView(NSPoint::new(area.origin.x + area.size.width / 2.0, area.origin.y + area.size.height / 2.0), None);
                let window = this.window().map_or(0, |window| window.windowNumber());
                let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                    NSEventType::LeftMouseDown, middle, NSEventModifierFlags::empty(), 0.0, window, None, 0, 1, 1.0,
                );
                event.inspect(|event| this.act(press, event));
            })) }
        }).collect())
    }

    /// What VoiceOver calls it.
    fn named(&self, press: Press) -> String {
        let parts = self.ivars().parts.borrow();
        let of = |mail: u32| parts.iter().map(|part| &part.letter).find(|letter| letter.id == mail);
        let file = |mail: u32, n: usize| of(mail).and_then(|letter| letter.files.get(n)).map_or("file", |name| name);
        match press {
            Press::Toggle(at) => parts.get(at).map_or(String::new(), |part| format!("{}, {}, {}", part.letter.from, part.letter.time, if part.open { "expanded" } else { "collapsed" })),
            Press::More => "Show the messages in between".into(),
            Press::All => "Show all messages of this conversation".into(),
            Press::Reply(mail) => of(mail).map_or("Reply".into(), |letter| format!("Reply to {}", letter.from)),
            Press::ReplyAll(_) => "Reply to everybody".into(),
            Press::Forward(_) => "Forward".into(),
            Press::Menu(_) => "More actions".into(),
            Press::Edit(_) => "Edit draft".into(),
            Press::Discard(_) => "Delete draft".into(),
            Press::Again(_) => AGAIN.into(),
            Press::To(at) => parts.get(at).map_or(String::new(), |part| format!("{}, show everybody", part.letter.crowd.spoken())),
            Press::Person(at, n) => parts.get(at).map_or(String::new(), |part| part.letter.crowd.person(n)),
            Press::Images(_) => "Load images".into(),
            Press::Code(mail) => of(mail).and_then(|letter| letter.code.as_deref()).map_or("Copy".into(), copy),
            Press::Unremind(_) => "Stop reminding".into(),
            Press::Older(mail) => older(parts.iter().find(|part| part.letter.id == mail).and_then(|part| part.page.as_ref()?.scene.older).unwrap_or(true)).into(),
            Press::Counted(_) => "A hidden tracking picture was not loaded".into(),
            Press::Leave(mail) => of(mail).and_then(|letter| letter.list).map_or("Unsubscribe", leaving).into(),
            Press::Block(_) => "Block".into(),
            Press::Trust(_) => TRUST.into(),
            Press::Answer(_, said) => match said { Said::Yes => "Accept", Said::Maybe => "Maybe", _ => "Decline" }.into(),
            Press::File(mail, n) => format!("Open {}", file(mail, n)),
            Press::Save(mail, n) => format!("Save {}", file(mail, n)),
            Press::SaveAll(_) => SAVE_ALL.into(),
            Press::Files(at) => every(parts.get(at).is_some_and(|part| part.every)).into(),
            Press::Unlabel(n) => format!("Remove label {}", self.ivars().tags.borrow().labels.get(n).map_or(String::new(), |tag| tag.1.clone())),
            Press::AddLabel => "Add label".into(),
            Press::Important => "Important".into(),
        }
    }

    fn act(&self, press: Press, event: &NSEvent) {
        let state = self.ivars();
        match press {
            Press::Toggle(at) => self.unfold(Fold::Mail(at), || {
                {
                    let mut parts = state.parts.borrow_mut();
                    parts[at].open = !parts[at].open;
                }
                state.folded.set(state.folded.get() && state.parts.borrow().iter().take_while(|part| !part.open).count() > 3);
                state.chosen.set(None);
                reader::of(self, |reader| reader.fill());
            }),
            Press::More => self.unfold(Fold::Others, || {
                state.folded.set(false);
                self.place(false);
            }),
            Press::All => {
                if let Some(mail) = state.mail.get() {
                    fade(self);
                    reader::of(self, |reader| reader.show(mail, true));
                }
            }
            Press::Reply(mail) => composer::open(Start::Answer(mail, false)),
            Press::ReplyAll(mail) => composer::open(Start::Answer(mail, true)),
            Press::Forward(mail) => composer::open(Start::Forward(mail)),
            Press::Menu(mail) => NSMenu::popUpContextMenu_withEvent_forView(&deed::menu(self.mtm(), &[mail], true), event, self),
            Press::Edit(mail) => composer::open(Start::Draft(mail)),
            Press::Discard(mail) => deed::discard(mail),
            Press::Again(_) => {
                fade(self);
                reader::of(self, |reader| reader.fetch_again());
            }
            Press::Files(at) => self.unfold(Fold::Files(at), || {
                {
                    let mut parts = state.parts.borrow_mut();
                    parts[at].every = !parts[at].every;
                }
                self.place(false);
            }),
            Press::To(at) => {
                let unknown = {
                    let mut parts = state.parts.borrow_mut();
                    let part = &mut parts[at];
                    part.wide = !part.wide;
                    Some(part.letter.id).filter(|_| part.wide && !part.letter.crowd.known)
                };
                self.unfold(Fold::Crowd(at), || self.place(false));
                if let Some(mail) = unknown {
                    crate::with_mails(|mails| mails.tell_apart(mail, || reader::all().iter().for_each(|reader| reader.relabel())));
                }
            }
            Press::Person(at, n) => {
                let menu = state.parts.borrow().get(at).and_then(|part| part.letter.crowd.menu(self.mtm(), n));
                let area = state.press.borrow().iter().find(|(_, one)| *one == press).map(|(area, _)| *area);
                if let Some((menu, area)) = menu.zip(area) {
                    menu.popUpMenuPositioningItem_atLocation_inView(None, NSPoint::new(area.origin.x, area.origin.y + area.size.height + 4.0), Some(self));
                }
            }
            Press::Images(mail) => {
                state.parts.borrow_mut().iter_mut().filter(|part| part.letter.id == mail).for_each(|part| (part.letter.outside, part.web) = (true, None));
                fade(self);
                reader::of(self, |reader| _ = reader.settle());
                self.place(false);
            }
            Press::Code(mail) => {
                let code = state.parts.borrow().iter().find(|part| part.letter.id == mail).and_then(|part| part.letter.code.clone());
                code.iter().for_each(|code| copy_code(code));
            }
            Press::Answer(mail, said) => deed::answer(mail, said),
            Press::Older(mail) => self.unfold(Fold::Older(mail), || {
                state.parts.borrow_mut().iter_mut().filter(|part| part.letter.id == mail).for_each(|part| part.web = None);
                reader::of(self, |reader| reader.turn_older(mail));
            }),
            Press::Counted(_) => crate::toast::show("Mailwoot did not load a hidden picture in this message. Senders use them to see when you open their mail.", None, 8.0),
            Press::Unremind(mail) => deed::act(&[mail], engine::changes::Action::Unremind),
            Press::Leave(mail) => deed::run(Deed::Leave, &[mail]),
            Press::Block(mail) => deed::run(Deed::Block, &[mail]),
            Press::Trust(mail) => {
                let mut address = String::new();
                crate::with_mails(|mails| address = mails.sender(mail).unwrap_or_default().1);
                crate::settings::change(|settings| settings.trusted.push(address));
                let images = crate::settings::with(|settings| settings.autoload_images);
                state.parts.borrow_mut().iter_mut().filter(|part| part.letter.id == mail).for_each(|part| {
                    (part.letter.outside, part.web, part.letter.warning) = (part.letter.outside || images, None, None);
                });
                fade(self);
                reader::of(self, |reader| _ = reader.settle());
                self.place(false);
            }
            Press::File(mail, n) => files::get(mail, n, Want::Look),
            Press::Save(mail, n) => files::keep(mail, n),
            Press::SaveAll(mail) => files::get(mail, 0, Want::SaveAll),
            Press::Unlabel(n) => {
                let label = state.tags.borrow().labels.get(n).map(|label| label.0);
                if let (Some(mail), Some(label)) = (state.mail.get(), label) {
                    deed::act(&[mail], if label == INBOX_TAG { Action::Archive } else { Action::Unlabel(label) });
                }
            }
            Press::AddLabel => state.mail.get().into_iter().for_each(|mail| deed::run(Deed::Labels, &[mail])),
            Press::Important => crate::keys::run(crate::keys::What::Important(false)),
        }
    }

    /// Puts the label pills behind the last line of the subject, or under it. Gives the end of all of it.
    fn place_tags(&self, press: &mut Vec<(CGRect, Press)>, wide: f64) -> f64 {
        let (state, right) = (self.ivars(), wide - side(wide));
        themed(|t| {
            let (font, top, step) = headline(t);
            let (lines, last) = Pen::end(font, &state.subject.borrow(), wide - 2.0 * side(wide));
            let (mut x, mut y) = (if lines > 4 { right } else { side(wide) + last + 12.0 }, top + step * (lines.min(4) - 1) as f64 + (step - 22.0) / 2.0);
            let mut add = |w: f64| {
                if x + w > right {
                    (x, y) = (side(wide), y + 26.0 + (step - 22.0) / 2.0);
                }
                let area = rect(x, y + 1.0, w, 20.0);
                x += w + 8.0;
                area
            };
            let tags = state.tags.borrow();
            if tags.important {
                press.push((add(20.0), Press::Important));
            }
            press.push((add(20.0), Press::AddLabel));
            let pills: Vec<_> = tags.labels.iter().map(|(_, name)| add(t.time.width(name).min(200.0) + 30.0)).collect();
            press.extend(pills.iter().enumerate().map(|(n, area)| (rect(area.origin.x + area.size.width - 20.0, area.origin.y, 20.0, 20.0), Press::Unlabel(n))));
            state.pills.replace(pills);
            y + 22.0
        })
    }

    /// Other labels are on the conversation now.
    pub fn relabel(&self, tags: Tags) {
        if *self.ivars().tags.borrow() != tags {
            self.ivars().tags.replace(tags);
            fade(self);
            self.place(false);
        }
    }

    pub fn open_all(&self) {
        self.ivars().folded.set(false);
        self.ivars().parts.borrow_mut().iter_mut().for_each(|part| part.open = true);
    }

    // shortcut: mails that only the web view can show are not searched. Ask WebKit to find words there when somebody misses it.
    fn look_up(&self) {
        let state = self.ivars();
        let needle = state.needle.borrow();
        let mut hits = vec![];
        if !needle.is_empty() {
            for (at, part) in state.parts.borrow().iter().enumerate().filter(|(_, part)| part.open) {
                hits.extend(part.page.iter().filter(|page| !page.scene.unsure).flat_map(|page| page.scene.find(&needle)).map(|(from, till)| (at, from, till)));
            }
        }
        state.hit.set(state.hit.get().min(hits.len().saturating_sub(1)));
        state.hits.replace(hits);
    }

    /// Which of how many places the search stands at.
    pub fn found(&self) -> (usize, usize) {
        (self.ivars().hit.get(), self.ivars().hits.borrow().len())
    }

    /// Marks these words, and goes to the first ones from the top of the window on.
    pub fn seek(&self, words: &str) -> (usize, usize) {
        let state = self.ivars();
        *state.needle.borrow_mut() = words.trim().into();
        self.look_up();
        let top = self.visibleRect().origin.y;
        let first = state.hits.borrow().iter().position(|(part, from, _)| self.stands(*part, from.0).is_some_and(|y| y > top)).unwrap_or(0);
        state.hit.set(first);
        self.seek_next(0)
    }

    pub fn seek_next(&self, by: isize) -> (usize, usize) {
        let state = self.ivars();
        let count = state.hits.borrow().len();
        if count > 0 {
            state.hit.set((state.hit.get() as isize + by).rem_euclid(count as isize) as usize);
            let (part, from, _) = state.hits.borrow()[state.hit.get()];
            if let Some(y) = self.stands(part, from.0) {
                let seen = self.visibleRect();
                if y - 40.0 < seen.origin.y || y + 40.0 > seen.origin.y + seen.size.height {
                    self.scrollPoint(NSPoint::new(0.0, (y - seen.size.height / 2.0).max(0.0)));
                }
            }
        }
        self.setNeedsDisplay(true);
        self.found()
    }

    fn paint(&self, pen: &Pen, dirty: CGRect) {
        let state = self.ivars();
        let wide = self.frame().size.width;
        let parts = state.parts.borrow();
        let (step, disc) = closed();
        themed(|t| {
            pen.fill(dirty, if parts.is_empty() { &t.canvas } else { &t.white });
            if parts.is_empty() {
                // The list says why there is none.
                let mut nothing = false;
                crate::with_window(|w| nothing = w.list.len() == 0);
                if nothing {
                    return;
                }
                let seen = self.visibleRect();
                let words = "No Message Selected";
                let font = if t.paper { &t.title } else { &t.subject };
                pen.text(font, &t.grey, words, (wide - font.width(words)) / 2.0, seen.origin.y + seen.size.height / 2.0 - 12.0, 24.0, wide);
                return;
            }
            let subject = state.subject.borrow();
            let (font, top, line) = headline(t);
            if dirty.origin.y < top + 4.0 * line {
                pen.paragraph(font, &t.text, &subject, side(wide), top, line, wide - 2.0 * side(wide), 4);
            }
            let press = state.press.borrow();
            if dirty.origin.y < parts[0].top {
                let tags = state.tags.borrow();
                for (n, (area, one)) in press.iter().enumerate().take_while(|(_, (area, _))| area.origin.y < parts[0].top - 20.0) {
                    let (x, y) = (area.origin.x, area.origin.y);
                    match one {
                        Press::Important => pen.icon(&t.icons.important, x + 1.0, y + 1.0, 18.0, &t.important),
                        Press::AddLabel => {
                            state.touch.draw(pen, t, n, *area, 5.0);
                            pen.icon(&t.icons.label, x + 1.0, y + 1.0, 18.0, &t.grey);
                        }
                        Press::Unlabel(label) => {
                            let Some((pill, (_, name))) = state.pills.borrow().get(*label).copied().zip(tags.labels.get(*label)) else { continue };
                            pen.round(pill, pill.size.height / 2.0, &t.pill);
                            pen.text(&t.time, &t.grey, name, pill.origin.x + 8.0, pill.origin.y, 20.0, pill.size.width - 28.0);
                            state.touch.draw(pen, t, n, *area, 10.0);
                            pen.icon(&t.icons.close, x + 4.0, y + 4.0, 12.0, &t.grey);
                        }
                        _ => {}
                    }
                }
            }
            let place = |wanted: Press| press.iter().position(|(_, one)| *one == wanted);
            if state.aside.get() > 0
                && let Some(at) = place(Press::All)
            {
                let y = press[at].0.origin.y - 5.0;
                pen.round(rect(side(wide), y, wide - 2.0 * side(wide), 35.0), 10.0, &t.band);
                let text = match state.aside.get() { 1 => "One message of this conversation is in Trash or Spam.".into(), n => format!("{n} messages of this conversation are in Trash or Spam.") };
                pen.text(&t.note, &t.grey, &text, side(wide) + 12.0, y, 35.0, wide - 2.0 * side(wide) - 170.0);
                pen.text_right(&t.note, &t.accent, "Show All", wide - side(wide) - 12.0, y, 35.0);
            }
            for (at, part) in parts.iter().enumerate() {
                let y = part.top;
                if y > dirty.origin.y + dirty.size.height || y + part.high.max(step) < dirty.origin.y {
                    continue;
                }
                if part.high == 0.0 {
                    if at == 1
                        && let Some(n) = place(Press::More)
                    {
                        state.touch.draw(pen, t, n, press[n].0, 8.0);
                        let hidden = parts.iter().filter(|part| part.high == 0.0).count().to_string();
                        pen.disc(rect(side(wide), y, disc, disc), &t.grey);
                        let font = if t.paper { &t.time } else { &t.note };
                        let w = font.width(&hidden);
                        pen.text(font, &t.on_accent, &hidden, side(wide) + (disc - w) / 2.0, y, disc, disc);
                        pen.text(&t.note, &t.grey, "more messages", side(wide) + disc + if t.paper { 12.0 } else { 16.0 }, y, disc, 200.0);
                    }
                    continue;
                }
                let letter = &part.letter;
                if let Some(n) = place(Press::Toggle(at)) {
                    state.touch.draw(pen, t, n, press[n].0, 8.0);
                }
                let (size, initial) = if part.open { (40.0, &t.initial) } else { (disc, if t.paper { &t.label } else { &t.initial }) };
                if let Some(face) = faces::face(&letter.who.0, letter.who.1) {
                    pen.face(&face, rect(side(wide), y, size, size), &t.line);
                } else {
                    pen.gradient(rect(side(wide), y, size, size), letter.disc.0, (letter.disc.1, 1.0), true, false, 1.0);
                    let w = initial.width(&letter.letter);
                    pen.text(initial, &t.on_accent, &letter.letter, side(wide) + (size - w) / 2.0, y, size, size);
                }
                let (left, right) = (side(wide) + 56.0, wide - side(wide));
                if !part.open && t.paper {
                    // Who, what and when in a line, as in a table of contents.
                    let mut end = right - pen.text_right(&t.time, &t.grey, &letter.short, right, y, disc) - 14.0;
                    if !letter.files.is_empty() {
                        pen.icon(&t.icons.clip, end - 15.0, y + (disc - 15.0) / 2.0, 15.0, &t.grey);
                        end -= CLIP;
                    }
                    let (who, color) = signed(t, letter, &t.text);
                    let left = side(wide) + disc + 12.0;
                    let used = pen.text(&t.name, color, &who, left, y, disc, (end - left).min(190.0)).min(190.0) + 12.0;
                    pen.text(&t.note, &t.grey, &letter.preview.replace('\n', " "), left + used, y, disc, end - left - used);
                    continue;
                }
                if !part.open {
                    let date = pen.text_right(&t.note, &t.grey, &letter.short, right, y + 2.0, 18.0);
                    let mut room = right - left - date - 16.0;
                    if !letter.files.is_empty() {
                        pen.icon(&t.icons.clip, right - date - CLIP, y + 3.0, 16.0, &t.grey);
                        room -= CLIP;
                    }
                    let (who, color) = signed(t, letter, &t.text);
                    pen.text(&t.strong, color, &who, left, y + 1.0, 20.0, room);
                    pen.text(&t.note, &t.grey, &letter.preview.replace('\n', " "), left, y + 21.0, 20.0, right - left);
                    continue;
                }
                for (icon, wanted) in [(&t.icons.reply, Press::Reply(letter.id)), (&t.icons.reply_all, Press::ReplyAll(letter.id)), (&t.icons.pencil, Press::Edit(letter.id)), (&t.icons.trash, Press::Discard(letter.id)), (&t.icons.more, Press::Menu(letter.id)), (&t.icons.eye, Press::Counted(letter.id))] {
                    // The first one with this meaning belongs to the head, the last mail has it again under its text.
                    if let Some(n) = place(wanted).filter(|n| *n < state.foot.get()) {
                        let area = press[n].0;
                        state.touch.draw(pen, t, n, area, 8.0);
                        pen.icon(icon, area.origin.x + 2.0, area.origin.y + 2.0, 24.0, &t.grey);
                    }
                }
                let corner = corner(t, part, wide, y);
                let code = letter.code.as_deref().map(copy).unwrap_or_default();
                let waits = letter.waits.as_deref().map(reminder).unwrap_or_default();
                for (area, words, wanted) in [(corner.code, &*code, Press::Code(letter.id)), (corner.waits, &waits, Press::Unremind(letter.id)), (corner.images, "Load Images", Press::Images(letter.id)), (corner.block, BLOCK, Press::Block(letter.id)), (corner.leave, leaving(letter.list.unwrap_or(Leaving::No)), Press::Leave(letter.id))] {
                    if let (Some(area), Some(n)) = (area, place(wanted)) {
                        pen.round(area, 14.0, &t.field);
                        state.touch.draw(pen, t, n, area, 14.0);
                        pen.text(&t.label, &t.accent, words, area.origin.x + 13.0, area.origin.y, area.size.height, area.size.width);
                    }
                }
                if let (Some(area), Some(how)) = (corner.leave, letter.list.filter(|how| !is_open(*how))) {
                    pen.text(&t.label, &t.grey, leaving(how), area.origin.x + 13.0, area.origin.y, area.size.height, area.size.width);
                }
                if let Some(warning) = &letter.warning {
                    let top = y + part.head - part.files - part.card - part.warn;
                    let Warned { area, block, trust, room } = warned(t, warning, wide, top);
                    pen.round(area, 12.0, &t.warn);
                    pen.icon(&t.icons.warning, side(wide) + 14.0, top + 12.0, 22.0, if warning.strong { &t.draft } else { &t.flagged });
                    pen.text(&t.strong, &t.text, &warning.title, side(wide) + 48.0, top + 12.0, 20.0, room);
                    pen.paragraph(&t.note, &t.text, &warning.text, side(wide) + 48.0, top + 33.0, 20.0, room, 100);
                    for (area, words, ink, wanted) in [(block, BLOCK, &t.accent, Press::Block(letter.id)), (trust, TRUST, &t.grey, Press::Trust(letter.id))] {
                        let Some((area, n)) = area.zip(place(wanted)) else { continue };
                        pen.round(area, 14.0, &t.field);
                        state.touch.draw(pen, t, n, area, 14.0);
                        pen.text(&t.label, ink, words, area.origin.x + 13.0, area.origin.y, area.size.height, area.size.width);
                    }
                }
                if let Some(meeting) = &letter.meeting {
                    let top = y + part.head - part.files - part.card;
                    let (area, title, buttons) = booked(t, meeting, wide, top);
                    pen.round(area, 12.0, &t.band);
                    let leaf = rect(side(wide) + 16.0, top + 16.0, LEAF.0, LEAF.1);
                    pen.round(leaf, 10.0, &t.white);
                    let middle = |font: &Font, color: &Color, words: &str, y: f64, high: f64| pen.text(font, color, words, leaf.origin.x + (LEAF.0 - font.width(words)) / 2.0, leaf.origin.y + y, high, LEAF.0);
                    middle(&t.label, if meeting.off { &t.grey } else { &t.draft }, &meeting.month, 5.0, 16.0);
                    middle(&t.subject, if meeting.off { &t.grey } else { &t.text }, &meeting.day, 21.0, 28.0);
                    let (x, mut line) = (leaf.origin.x + LEAF.0 + 16.0, top + 16.0);
                    let room = area.size.width - LEAF.0 - 48.0;
                    pen.paragraph(&t.strong, if meeting.off { &t.grey } else { &t.text }, &meeting.title, x, line, 20.0, room, 3);
                    line += 20.0 * title as f64 + 2.0;
                    for (n, words) in meeting.lines.iter().enumerate() {
                        // The last line says what has become of it.
                        let color = if meeting.off && n + 1 == meeting.lines.len() { &t.draft } else if n == 0 && !meeting.off { &t.text } else { &t.grey };
                        pen.paragraph(&t.note, color, words, x, line, 20.0, room, 3);
                        line += 20.0 * Pen::lines(&t.note, words, room).clamp(1, 3) as f64;
                    }
                    for ((area, said), (_, ask, done)) in buttons.into_iter().zip(ANSWERS) {
                        let (chosen, middle) = (meeting.said == said, area.origin.x + area.size.width / 2.0);
                        pen.round(area, 15.0, if chosen { &t.accent } else { &t.white });
                        if let Some(n) = place(Press::Answer(letter.id, said)) {
                            state.touch.draw(pen, t, n, area, 15.0);
                        }
                        if chosen {
                            let x = middle - (t.label.width(done) + CHECK) / 2.0;
                            pen.icon(&t.icons.check, x, area.origin.y + 8.0, 14.0, &t.on_accent);
                            pen.text(&t.label, &t.on_accent, done, x + CHECK, area.origin.y, 30.0, area.size.width);
                        } else {
                            pen.text(&t.label, &t.accent, ask, middle - t.label.width(ask) / 2.0, area.origin.y, 30.0, area.size.width);
                        }
                    }
                }
                let (room, people, beside) = room_for_names(t, part, wide);
                let time = if beside {
                    pen.text_right(&t.note, &t.grey, &letter.time, corner.left() - 12.0, y + 1.0, 20.0)
                } else {
                    pen.text(&t.note, &t.grey, &letter.time, left, y + 40.0, 20.0, wide - side(wide) - left)
                };
                if !letter.files.is_empty() {
                    // It stays beside the time, wherever that is.
                    let (x, y) = if beside { (corner.left() - 12.0 - time - CLIP, y + 3.0) } else { (left + time + 6.0, y + 42.0) };
                    pen.icon(&t.icons.clip, x, y, 16.0, &t.grey);
                }
                let (who, color) = signed(t, letter, &t.text);
                let name = pen.text(&t.strong, color, &who, left, y + 1.0, 20.0, room);
                // A name says what its writer wants. Only the address tells where a mail comes from, and its end most of all. So where there is no room for
                // all of it, its end stands there. The line below has the rest behind its arrow.
                let fits = |words: &str| t.note.width(words) <= room - name - 8.0;
                let address = if fits(&letter.address) { Some(letter.address.to_string()) } else { from_where(&letter.address, fits) };
                if let Some(address) = address.filter(|address| !address.is_empty()) {
                    pen.text(&t.note, &t.grey, &address, left + name + 8.0, y + 1.0, 20.0, room - name - 8.0);
                }
                if let Some(n) = place(Press::To(at)) {
                    state.touch.draw(pen, t, n, press[n].0, 6.0);
                    let long = pen.text(&t.note, &t.grey, &letter.crowd.line(&t.note, people - ARROW), left, y + 21.0, 20.0, people - ARROW);
                    pen.icon(if part.wide { &t.icons.up } else { &t.icons.below }, left + long + 5.0, y + 25.0, 12.0, &t.grey);
                }
                if part.wide {
                    let placed = letter.crowd.placed(t, y + part.under, side(wide), wide);
                    letter.crowd.draw(pen, t, &placed, &state.touch, place(Press::Person(at, 0)).unwrap_or(usize::MAX / 2), dirty);
                }
                for (wanted, words) in [(Press::SaveAll(letter.id), SAVE_ALL), (Press::Files(at), every(part.every))] {
                    let Some(n) = place(wanted) else { continue };
                    let area = press[n].0;
                    if wanted == Press::SaveAll(letter.id) {
                        pen.text(&t.label, &t.grey, &count_of(t, part, wide), side(wide), area.origin.y, area.size.height, area.origin.x - side(wide));
                    }
                    state.touch.draw(pen, t, n, area, 13.0);
                    pen.text(&t.label, &t.accent, words, area.origin.x + 8.0, area.origin.y, area.size.height, area.size.width);
                }
                for (file, name) in letter.files.iter().enumerate() {
                    let (Some(card), Some(save)) = (place(Press::File(letter.id, file)), place(Press::Save(letter.id, file))) else { continue };
                    let (area, button) = (press[card].0, press[save].0);
                    state.touch.draw(pen, t, card, area, 8.0);
                    pen.border(area, 8.0, &t.line);
                    let (icon, color, kind) = of_file(&engine::line::kind(name));
                    let (stage, size) = files::stage(letter.id, file);
                    let CGPoint { x, y } = area.origin;
                    let is_photo = files::is_photo(name);
                    // The words stand beside the picture of the kind, or under the photo.
                    let (from, line) = if is_photo { (x + 12.0, y + PHOTO - 42.0) } else { (x + 50.0, y + 6.0) };
                    if is_photo {
                        let inside = rect(x + 5.0, y + 5.0, area.size.width - 10.0, PHOTO - 52.0);
                        pen.round(inside, 5.0, &t.field);
                        match files::photo(letter.id, file) {
                            Some(photo) => pen.photo(&photo, inside, 5.0),
                            None => pen.icon(icon(&t.icons), x + area.size.width / 2.0 - 14.0, y + (PHOTO - 42.0) / 2.0 - 14.0, 28.0, &t.faint),
                        }
                    } else {
                        pen.round(rect(x + 9.0, y + 8.0, 32.0, 32.0), 7.0, &rgb(color));
                        pen.icon(icon(&t.icons), x + 15.0, y + 14.0, 20.0, &t.on_accent);
                    }
                    let room = area.size.width - (from - x) - 48.0;
                    pen.middle(&t.preview, &t.text, name, from, line, 18.0, room);
                    // A file that a search found says where, instead of its size.
                    let found = files::found_in(letter.id, file).filter(|(words, _)| !words.is_empty() && !matches!(stage, Stage::Coming(_) | Stage::Failed));
                    let (mut words, marks) = found.unwrap_or_else(|| (files::words(stage, size, &kind), vec![]));
                    // That it is a picture can be seen. How large it is cannot.
                    if let Some(size) = size.filter(|_| is_photo && matches!(stage, Stage::Away | Stage::Here) && marks.is_empty() && t.time.width(&words) > room) {
                        words = engine::compose::size(size as usize);
                    }
                    pen.text_with(&marks, &t.time, if stage == Stage::Failed { &t.draft } else { &t.grey }, &words, from, line + 19.0, 16.0, room);
                    if !is_photo && matches!(stage, Stage::Here | Stage::Saved) {
                        // Like the mark on a file that iCloud has brought, at the corner of its picture.
                        pen.disc(rect(x + 31.0, y + 30.0, 15.0, 15.0), &t.white);
                        pen.disc(rect(x + 32.0, y + 31.0, 13.0, 13.0), &t.accent);
                        pen.icon(&t.icons.check, x + 34.0, y + 33.0, 9.0, &t.on_accent);
                    }
                    if let Stage::Coming(percent) = stage {
                        pen.going(t, rect(button.origin.x + 7.0, button.origin.y + 7.0, 18.0, 18.0), percent, &t.accent);
                        continue;
                    }
                    state.touch.draw(pen, t, save, button, 8.0);
                    let icon = match stage {
                        Stage::Saved => &t.icons.folder,
                        Stage::Failed => &t.icons.refresh,
                        _ => &t.icons.download,
                    };
                    pen.icon(icon, button.origin.x + 6.0, button.origin.y + 6.0, 20.0, &t.grey);
                }
                if let Some(missing) = letter.missing.filter(|_| part.page.is_none()) {
                    // Most come at once, and then nobody has to read that they are coming.
                    let top = part.text_top();
                    let words = Pen::lines(&t.preview, &letter.preview, wide - 2.0 * side(wide)).clamp(1, 6);
                    pen.paragraph(&t.preview, &t.text, &letter.preview, side(wide), top, LINE, wide - 2.0 * side(wide), 6);
                    let below = top + LINE * words as f64 + 14.0;
                    if missing != Missing::Coming || state.slow.get() {
                        pen.text(&t.note, &t.grey, why(missing), side(wide), below, 20.0, wide - 2.0 * side(wide));
                    }
                    if let Some(n) = place(Press::Again(letter.id)) {
                        let area = press[n].0;
                        state.touch.draw(pen, t, n, area, area.size.height / 2.0);
                        pen.border(area, area.size.height / 2.0, &t.line);
                        pen.text(&t.label, &t.text, AGAIN, area.origin.x + (area.size.width - t.label.width(AGAIN)) / 2.0, area.origin.y, area.size.height, area.size.width);
                    }
                }
                if let Some((n, folded)) = place(Press::Older(letter.id)).zip(part.page.as_ref().and_then(|page| page.scene.older)) {
                    let area = press[n].0;
                    state.touch.draw(pen, t, n, area, 14.0);
                    let long = pen.text(&t.side, &t.grey, button::shown(older(folded)), area.origin.x + button::BESIDE, area.origin.y, area.size.height, area.size.width);
                    pen.icon(if folded { &t.icons.below } else { &t.icons.up }, area.origin.x + button::BESIDE + long + 5.0, area.origin.y + 8.0, 12.0, &t.grey);
                }
                if let Some(page) = part.page.as_ref().filter(|page| !page.scene.unsure) {
                    let now = state.hit.get();
                    let hits: Vec<_> = state.hits.borrow().iter().enumerate().filter(|(_, hit)| hit.0 == at).map(|(n, hit)| (hit.1, hit.2, n == now)).collect();
                    let chosen = state.chosen.get().filter(|(one, a, b)| *one == at && a != b).map(|(_, a, b)| (a.min(b), a.max(b)));
                    crate::with_window(|w| scenes::draw(pen, page, &w.reader.pictures, letter.id, (side(wide), part.text_top()), dirty, chosen, &hits));
                }
                if state.mail.get() == Some(letter.id) || at + 1 == parts.len() {
                    let whole = part.page.as_ref().is_some_and(|page| !page.scene.unsure);
                    let (unseen, fresh) = (state.unseen.take(), if whole { state.fresh.take() } else { None });
                    tell_painted(unseen.or(fresh), unseen.is_some(), fresh.is_some());
                }
            }
            for (n, (area, one)) in press.iter().enumerate().skip(state.foot.get()) {
                let area = *area;
                let (name, icon) = (under(one), match one {
                    Press::Edit(_) => &t.icons.pencil,
                    Press::Discard(_) => &t.icons.trash,
                    Press::Reply(_) => &t.icons.reply,
                    Press::ReplyAll(_) => &t.icons.reply_all,
                    _ => &t.icons.forward,
                });
                state.touch.draw(pen, t, n, area, area.size.height / 2.0);
                // On paper the first one is what most people want, and the others stand back.
                let main = t.paper && n == state.foot.get();
                let ink = if main { &t.on_accent } else { &t.text };
                if main {
                    pen.round(area, area.size.height / 2.0, &t.accent);
                    state.touch.draw(pen, t, n, area, area.size.height / 2.0);
                } else if t.paper {
                    pen.round(area, area.size.height / 2.0, &t.field);
                } else {
                    pen.border(area, area.size.height / 2.0, &t.line);
                }
                let words = t.answer.width(name);
                let left = area.origin.x + (area.size.width - words - 26.0) / 2.0;
                pen.icon(icon, left, area.origin.y + (area.size.height - 18.0) / 2.0, 18.0, ink);
                pen.text(&t.answer, ink, name, left + 26.0, area.origin.y, area.size.height, words + 2.0);
            }
        });
    }
}
