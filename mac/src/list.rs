//! The list of conversations. Only the rows near the screen exist. Each is one layer that is drawn once and then only moved, so scrolling
//! costs almost nothing however long the list is.
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashSet;
use std::ptr::{NonNull, null_mut};
use std::sync::Arc;
use std::time::Duration;

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime};
use engine::changes::Action;
use engine::heights::{HEADING, Heights, LINE};
use engine::index::{DRAFT, FLAGGED, INBOX, Row as RowOf, TRASH, UNREAD, place_of};
use engine::line::{self, Card, Line};
use engine::when;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAnimatablePropertyContainer, NSAutoresizingMaskOptions, NSDragOperation, NSDraggingContext, NSDraggingItem, NSDraggingSession, NSDraggingSource, NSEvent, NSEventMask, NSEventModifierFlags, NSEventPhase,
    NSColor, NSFont, NSFontWeightSemibold, NSLineBreakMode, NSMenu, NSMenuItem, NSPasteboardItem, NSScrollElasticity, NSScrollView, NSScrollerStyle, NSTextField, NSView, NSViewBoundsDidChangeNotification,
    NSViewFrameDidChangeNotification, NSViewLayerContentsRedrawPolicy, NSWindowOrderingMode,
};
use objc2_foundation::{NSArray, NSNotification, NSNotificationCenter, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use crate::button::{Button, Style};
use crate::deed::{self, Deed};
use crate::draw::{Pen, Theme, Worn, rect, rgb, rgba, themed};
use crate::faces::{self, Face};
use crate::files::{self, Stage, Want};
use crate::icons::of_file;
use crate::mails::Found;
use crate::measure::part;
use crate::panes;
use crate::settings;
use crate::tiles::{self, Ahead, Band, Painter};
use crate::touch::{Touch, fade, glide, slide, spring, stop};

mod card;

/// So wide the list is until the person moves its edge.
pub const WIDTH: f64 = 420.0;
/// Where everything stands side by side: the first line of a row is so much lower, the names have so much room, and the subject comes after them.
const LOWER: f64 = 7.0;
const NAMES: f64 = 200.0;
const GAP: f64 = 16.0;
/// A row until it is laid out.
const ROW: f64 = 126.0;
/// Rows kept ready above and below the part that is visible.
const AHEAD: f64 = 260.0;

pub struct RowState {
    /// Its place in the list, and what it shows.
    n: Cell<usize>,
    thread: Cell<u32>,
    line: RefCell<Arc<Line>>,
    /// It shows something else now and has not been drawn since, and the picture of it that is ready.
    waits: Cell<bool>,
    ready: RefCell<Option<(Look, Band)>>,
    /// The colour of its account, where mail of several accounts is together.
    bar: Cell<Option<u32>>,
    marks: RefCell<Vec<String>>,
    selected: Cell<bool>,
    /// It is one of several that the person has picked.
    picked: Cell<bool>,
    /// The part of it under the pointer, if the pointer is on this row.
    over: Cell<Option<usize>>,
    down: Cell<bool>,
    /// The line under it would touch a coloured ground.
    bare: Cell<bool>,
}

/// The parts of a row: its quick buttons from the left, the ring that picks it, and all the rest.
const RING: usize = 8;
const REST: usize = 9;
/// From this number on they are the cards of its files.
const FILE: usize = 10;
/// The room for "+12" behind the cards.
const MORE: f64 = 34.0;
/// The middles of the four quick buttons, from the right edge.
const QUICK: [f64; 4] = [144.0, 109.0, 74.0, 39.0];
/// Between the edges of the list and the coloured ground of a chosen row, and where the words start.
const EDGE: f64 = 8.0;
const TEXT: f64 = 70.0;
/// What a row carries while it is dragged.
pub const DRAG: &str = "com.mailwoot.app.conversations";

thread_local! {
    /// The keys go to the list, so that its chosen row stands out more than when they go elsewhere.
    static KEYS: Cell<bool> = const { Cell::new(true) };
}

/// What the person can do with a row: only one that stands for a draft has the flag of a draft.
fn meant_by(row: &RowOf) -> u16 {
    let mut flags = row.flags;
    if flags & DRAFT != 0 {
        crate::with_mails(|mails| flags = mails.meant_by(row));
    }
    flags
}

/// The quick buttons that a row has now, with their middles. They stand together at the right, without a hole for one that cannot be done.
fn quick(flags: u16, wide: f64) -> Vec<(Deed, f64)> {
    let named = settings::with(|settings| if settings.quick_actions { settings.quick.clone() } else { Default::default() });
    let deeds: Vec<Deed> = named.iter().filter_map(|name| Deed::named(name)).filter(|deed| deed.fits(&[0], flags, flags, Some(0))).collect();
    let first = QUICK.len() - deeds.len();
    deeds.into_iter().zip(&QUICK[first..]).map(|(deed, x)| (deed, wide - x)).collect()
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailRow"]
    #[ivars = RowState]
    pub struct Row;

    impl Row {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// macOS asks the view under the pointer, which is the row and not the list. Without this the first click in a window behind is lost.
        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(isOpaque))]
        fn is_opaque(&self) -> bool {
            true
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_layer(&self) -> bool {
            true
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            let look = self.look();
            if self.ivars().waits.get() && self.ivars().ready.borrow().is_none() {
                part("rows", || self.draw_together());
            }
            self.ivars().waits.set(false);
            match self.ivars().ready.take() {
                Some((one, band)) if one == look => tiles::put(self, &band),
                _ => tiles::show(self, self.bounds(), &|_| true, &[], &|_| None, &|pen, _| look.draw(pen)),
            }
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_element(&self) -> bool {
            !self.isHidden() && self.ivars().n.get() != usize::MAX
        }

        #[unsafe(method_id(accessibilityRole))]
        fn role(&self) -> Retained<NSString> {
            NSString::from_str("AXButton")
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn label(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str(&words(&self.ivars().line.borrow())))
        }

        #[unsafe(method(isAccessibilitySelected))]
        fn is_selected(&self) -> bool {
            self.ivars().selected.get()
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            let n = self.ivars().n.get();
            crate::with_window(|w| w.list.choose(n));
            true
        }
    }
);

impl Row {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RowState { n: Cell::new(usize::MAX), thread: Cell::new(u32::MAX), line: RefCell::default(), waits: Cell::new(false), ready: RefCell::default(), bar: Cell::new(None), marks: RefCell::default(), selected: Cell::new(false), picked: Cell::new(false), over: Cell::new(None), down: Cell::new(false), bare: Cell::new(false) });
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, WIDTH, ROW)] };
        this.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::OnSetNeedsDisplay);
        this
    }

    /// Shows whether the pointer is on it.
    fn point(&self, over: Option<usize>, down: bool) {
        let state = self.ivars();
        let (was, held) = (state.over.replace(over), state.down.replace(down));
        if (was, held) == (over, down) {
            return;
        }
        self.setNeedsDisplay(true);
    }
}

/// What a row says about a mail in it that is not sent yet.
fn drafted(mail: &Line) -> Option<String> {
    mail.draft.then(|| unsent((mail.leaves, mail.stuck)))
}

/// What is said of a mail that is not sent: when it leaves, or that it should have, or that it is a draft.
pub fn unsent((leaves, stuck): (Option<u32>, bool)) -> String {
    match leaves {
        _ if stuck => "Not Sent".into(),
        Some(when) => format!("Sends {}", when::in_mail(when, when::now())),
        None => "Draft".into(),
    }
}

/// What VoiceOver says about a row.
fn words(mail: &Line) -> String {
    let state = [(mail.unread, "Unread"), (mail.flagged, "Flagged"), (mail.pinned, "Pinned")];
    let state = state.into_iter().filter(|(on, _)| *on).map(|(_, word)| word.to_string()).chain(drafted(mail));
    let date = when::in_list(mail.date, when::now());
    let count = mail.count.trim_matches(['(', ')']);
    let count = (!count.is_empty()).then(|| format!("{count} messages"));
    let names = mail.files.iter().map(|card| &*card.name).collect::<Vec<_>>().join(", ");
    let files = match mail.filed { 0 => None, 1 => Some(format!("Attachment: {names}")), more => Some(format!("{more} attachments: {names}")) };
    state.chain([mail.names.clone(), mail.subject.clone(), date]).chain(count).chain(files).chain([mail.preview.clone()]).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")
}

/// All that a row looks like, so that any thread can draw it.
#[derive(Clone, PartialEq)]
struct Look {
    line: Arc<Line>,
    theme: Worn,
    marks: Vec<String>,
    /// The colour of its account, and the quick buttons with their middles.
    bar: Option<u32>,
    quick: Vec<(Deed, f64)>,
    /// How far the files on its cards are.
    stages: Vec<Stage>,
    selected: bool,
    picked: bool,
    over: Option<usize>,
    down: bool,
    bare: bool,
    /// The list has the keyboard.
    keys: bool,
    /// Everything stands side by side, because the list has the whole width.
    wide: bool,
    lines: u8,
    cards: bool,
    pictures: bool,
    face: Option<Face>,
    size: NSSize,
    scale: f64,
}

impl Row {
    fn look(&self) -> Look {
        let (state, size) = (self.ivars(), self.frame().size);
        let line = state.line.borrow().clone();
        let quick = if state.over.get().is_some() { quick(line.flags, size.width) } else { vec![] };
        let (lines, bars, cards, pictures) = settings::with(|settings| (settings.lines(), settings.account_colors, settings.attachment_cards, settings.profile_pictures));
        let stages = if cards { line.files.iter().map(|card| files::stage(card.mail, card.n).0).collect() } else { vec![] };
        let face = faces::face(&line.who.1, line.trusted);
        Look {
            line,
            face,
            stages,
            theme: Worn::now(),
            marks: state.marks.borrow().clone(),
            bar: state.bar.get().filter(|color| bars && *color != settings::NO_COLOR),
            quick,
            selected: state.selected.get(),
            picked: state.picked.get(),
            over: state.over.get(),
            down: state.down.get(),
            bare: state.bare.get(),
            keys: KEYS.get(),
            wide: panes::is_wide(),
            lines,
            cards,
            pictures,
            size,
            scale: tiles::dots(self),
        }
    }

    /// Draws every row that waits, on several threads at once. Each takes its picture when macOS asks for it.
    fn draw_together(&self) {
        // SAFETY: a row has the list above it, and nobody changes the views meanwhile.
        let Some(list) = unsafe { self.superview() }.and_then(|above| above.downcast::<List>().ok()) else { return };
        if !list.ivars().ahead.borrow().as_ref().is_some_and(|(rows, _)| rows.iter().any(|(row, _)| std::ptr::eq(&raw const **row, self))) {
            list.draw_ahead();
        }
        let Some((rows, ahead)) = list.ivars().ahead.take() else { return };
        for ((row, look), band) in rows.into_iter().zip(ahead.finish()) {
            row.ivars().ready.replace(band.map(|band| (look, band)));
        }
    }
}

impl Look {
    /// Where the words begin.
    fn start(&self) -> f64 {
        if self.pictures { TEXT } else { 28.0 }
    }

    /// Where the cards of its files stand. One always shows, and more of them as long as there is room.
    /// Each with the name as it fits. As many as there is room for, and then their names are as long as the rest of the room allows.
    fn files(&self, t: &Theme) -> Vec<(NSRect, String)> {
        if !self.cards || self.line.files.is_empty() {
            return vec![];
        }
        let (mut x, right) = (self.start(), self.size.width - 2.0 * EDGE);
        // Right under the words, also where those need less room than there is.
        let words = &self.line.preview;
        let (most, room) = (usize::from(self.lines), right - x);
        // Measured only where a line can be left over.
        let short = most > 1 && words.len() < 400 && t.preview.width(words) <= room * (most - 1) as f64;
        let used = if words.is_empty() { 0 } else if short { Pen::lines(&t.preview, words, room).min(most) } else { most };
        let top = if self.wide { 50.0 } else { 65.0 + LINE * used as f64 } - if t.paper { if self.wide { 8.0 } else { 12.0 } } else { 0.0 };
        // How high a card is, the letters on it, what it needs beside its name, and the room between two.
        let (high, font, beside, gap) = if t.paper { (24.0, &t.time, 36.0, 6.0) } else { (28.0, &t.preview, 42.0, 8.0) };
        if self.wide {
            x += NAMES + GAP;
        }
        let mut room = right - x;
        let mut all: Vec<(NSRect, String)> = vec![];
        for (n, card) in self.line.files.iter().enumerate() {
            let name = line::cut(&card.name, 13);
            let wide = font.width(&name) + beside;
            // The number of the others needs its place too.
            let rest = if self.line.filed > n + 1 { MORE } else { 0.0 };
            if n > 0 && wide + rest > room {
                break;
            }
            all.push((rect(0.0, top, wide.min(room), high), name));
            room -= wide + gap;
        }
        let mut spare = room + gap - if self.line.filed > all.len() { MORE } else { 0.0 };
        for ((area, name), card) in all.iter_mut().zip(&self.line.files) {
            if *name != card.name && spare > 6.0 {
                let most = area.size.width - beside + spare;
                // The longest name that fits, found by halves.
                let (mut fits, mut over) = (13, card.name.chars().count() + 1);
                while over - fits > 1 {
                    let half = usize::midpoint(fits, over);
                    if font.width(&line::cut(&card.name, half)) <= most { fits = half } else { over = half }
                }
                *name = line::cut(&card.name, fits);
                let wide = font.width(name) + beside;
                spare -= wide - area.size.width;
                area.size.width = wide;
            }
            area.origin.x = x;
            x += area.size.width + gap;
        }
        all
    }

    fn draw(&self, pen: &mut Pen) {
        if self.theme.wear().paper {
            return self.draw_card(pen);
        }
        let (mail, selected, over, t) = (&*self.line, self.selected || self.picked, self.over, self.theme.wear());
        let (wide, height) = (self.size.width, self.size.height);
        let (text, down) = (self.start(), if self.wide { LOWER } else { 0.0 });
        pen.fill(rect(0.0, 0.0, wide, height), &t.canvas);
        let ground = rect(EDGE, 1.0, wide - 2.0 * EDGE, height - 3.0);
        // On the accent colour everything is white, and a little less so what matters less.
        let bright = selected && self.keys;
        let soft = rgba(0xffffff, 0.85);
        let (ink, grey, accent) = if bright { (&t.on_accent, &soft, &t.on_accent) } else { (&t.text, &t.grey, &t.accent) };
        if selected {
            pen.round(ground, 12.0, if bright { &t.select } else { &t.idle });
        } else {
            if over.is_some() {
                pen.round(ground, 12.0, &t.over);
            }
            if !self.bare {
                pen.fill(rect(text, height - 1.0, wide - text - 2.0 * EDGE, 1.0), &t.line);
            }
        }
        let ringed = over.is_some() || self.picked;
        // In a low row the ring takes the place of the picture.
        if self.pictures && !(self.wide && ringed) {
            let disc = if self.wide { rect(24.0, 10.0, 34.0, 34.0) } else { rect(22.0, 12.0, 38.0, 38.0) };
            if let Some(face) = &self.face {
                pen.face(face, disc, &t.line);
            } else {
                pen.gradient(disc, mail.colors.0, (mail.colors.1, 1.0), true, false, 1.0);
                pen.text(&t.initial, &t.on_accent, &mail.letter, 41.0 - t.initial.width(&mail.letter) / 2.0, disc.origin.y, disc.size.height, 38.0);
            }
        }
        if ringed {
            let top = if self.wide { 18.0 } else if self.pictures && height >= 80.0 { 58.0 } else if self.pictures { 52.0 } else { 36.0 };
            let ring = rect(if self.pictures { 32.0 } else { 10.0 }, top, 18.0, 18.0);
            if self.picked {
                pen.disc(ring, accent);
                pen.icon(&t.icons.check, ring.origin.x + 3.0, ring.origin.y + 3.0, 12.0, if bright { &t.accent } else { &t.on_accent });
            } else {
                if over == Some(RING) {
                    pen.disc(ring, &t.down);
                }
                pen.border(ring, 9.0, grey);
            }
        }
        // What nobody has read yet, and what has a flag, shows at the very edge.
        if (mail.unread || mail.flagged) && (self.pictures || !self.wide || !ringed) {
            pen.disc(rect(EDGE + 3.0, if self.wide { 23.0 } else if self.pictures { 27.0 } else { 16.0 }, 8.0, 8.0), if mail.flagged { &t.flagged } else { accent });
        }

        let mut right = wide - 2.0 * EDGE;
        if let Some(color) = self.bar {
            pen.round(rect(right - 3.0, 11.0 + down, 3.0, 18.0), 1.5, &crate::draw::account(color, t.dark));
            right -= 9.0;
        }
        if mail.pinned && over.is_none() {
            right -= 16.0;
            pen.icon(&t.icons.pin, right, 12.0 + down, 15.0, accent);
            right -= 6.0;
        }
        if over.is_some() {
            // The time gives way to the buttons.
            for (n, (deed, x)) in self.quick.iter().enumerate() {
                if over == Some(n) {
                    pen.disc(rect(x - 16.0, 4.0 + down, 32.0, 32.0), if self.down || selected { &t.down } else { &t.over });
                }
                pen.icon(deed.icon(mail.flags)(&t.icons), x - 9.0, 11.0 + down, 18.0, grey);
                right = right.min(x - 20.0);
            }
        } else {
            right -= pen.text_right(&t.time, grey, &when::in_list(mail.date, when::now()), right, 13.0 + down, 14.0) + 12.0;
        }
        let head = if mail.unread { &t.strong } else { &t.plain };
        let (mut x, end) = (text, right);
        if self.wide {
            right = right.min(text + NAMES);
        }
        let draft = drafted(mail).unwrap_or_default();
        for (text, font) in [(mail.count.as_str(), &t.plain), (&*draft, &t.preview)] {
            right -= if text.is_empty() { 0.0 } else { font.width(text) + 4.0 };
        }
        x += pen.text(head, ink, &mail.names, x, 11.5 + down, 18.0, right - x);
        if !mail.count.is_empty() {
            x += 4.0 + pen.text(&t.plain, grey, &mail.count, x + 4.0, 11.5 + down, 18.0, 60.0);
        }
        if mail.draft {
            pen.text(&t.preview, if bright { ink } else if mail.leaves.is_some() && !mail.stuck { &t.accent } else { &t.draft }, &draft, x + 4.0, 11.5 + down, 18.0, 200.0);
        }

        // The subject has a line of its own, or it stands beside the names with the mail after it.
        let (clip, text, y, right) = (!mail.files.is_empty(), if self.wide { text + NAMES + GAP } else { text }, if self.wide { 18.5 } else { 35.5 }, if self.wide { end } else { wide - 2.0 * EDGE });
        // The marks of a search are made for dark words.
        if !bright {
            pen.1.clone_from(&self.marks);
        }
        let ahead = if mail.important { 22.0 } else { 0.0 };
        if mail.important {
            pen.icon(&t.icons.important, text - 1.0, y + 0.5, 18.0, &t.important);
        }
        let used = pen.text(if mail.unread { &t.chosen } else { &t.side }, ink, &mail.subject, text + ahead, y, 18.0, right - text - ahead - if clip { 24.0 + if self.bar.is_some() && !self.wide { 9.0 } else { 0.0 } } else { 0.0 });
        if clip {
            // Under the end of the time, also where the colour of the account stands beside that.
            pen.icon(&t.icons.clip, right - 15.0 - if self.bar.is_some() && !self.wide { 9.0 } else { 0.0 }, y + 0.5, 16.0, grey);
        }
        if self.wide {
            let (x, end) = (text + ahead + used + 10.0, right - if clip { 24.0 } else { 0.0 });
            if end - x > 40.0 {
                pen.text(&t.preview, grey, &mail.preview, x, y, 18.0, end - x);
            }
        } else if self.lines > 0 {
            pen.paragraph(&t.preview, grey, &mail.preview, text, 57.5, LINE, right - text, self.lines.into());
        }
        let marks = std::mem::take(&mut pen.1);
        let files = self.files(t);
        if let Some((last, _)) = files.last().filter(|_| mail.filed > files.len()) {
            pen.text(&t.preview, if bright { ink } else { &t.grey }, &format!("+{}", mail.filed - files.len()), last.origin.x + last.size.width + 8.0, last.origin.y + 5.0, 18.0, MORE);
        }
        for (n, (((area, name), card), stage)) in files.into_iter().zip(&mail.files).zip(&self.stages).enumerate() {
            let NSPoint { x, y } = area.origin;
            if over == Some(FILE + n) {
                pen.round(area, 14.0, if self.down { &t.down } else { &t.over });
            }
            pen.border(area, 14.0, if bright { grey } else { &t.line });
            let (icon, color, _) = of_file(&line::kind(&card.name));
            match stage {
                Stage::Coming(percent) => pen.going(t, rect(x + 12.0, y + 7.0, 14.0, 14.0), *percent, accent),
                Stage::Failed => pen.icon(&t.icons.warning, x + 11.0, y + 6.0, 16.0, if bright { grey } else { &t.draft }),
                _ if bright => pen.icon(icon(&t.icons), x + 11.0, y + 6.0, 16.0, grey),
                _ => pen.icon(icon(&t.icons), x + 11.0, y + 6.0, 16.0, &rgb(color)),
            }
            pen.1.clone_from(&marks);
            pen.text(&t.preview, if bright { ink } else { &t.grey }, &name, x + 32.0, y + 5.0, 18.0, area.size.width - 40.0);
            pen.1.clear();
        }
    }
}

/// A swipe that is under way.
#[derive(Clone, Copy)]
struct Swipe {
    n: usize,
    mail: u32,
    /// How far the fingers have taken it.
    x: f64,
    /// How fast they are, in points a second, and when that was.
    speed: f64,
    time: f64,
    /// What happens when they let go now.
    does: Option<Action>,
}

/// The first bit of a swipe moves nothing, and from here on letting go does the short or the long action. From Edison's `swipe-container.jsx`.
const SLACK: f64 = 25.0;
const SHORT: f64 = 66.0;
const LONG: f64 = SHORT * 1.6;

/// What an action looks like behind a row, with Edison's words and colours.
fn look(action: Action) -> (&'static str, u32) {
    match action {
        Action::Archive => ("Archive", 0x61d570),
        Action::Trash => ("Trash", 0xe55049),
        Action::Flag => ("Flag", 0xec994d),
        Action::Unflag => ("Unflag", 0xec994d),
        Action::Unread => ("Unread", 0x0098ff),
        _ => ("Read", 0x0098ff),
    }
}

/// The action behind the row, whether letting go does it, and whether the row went to the right.
#[derive(Default)]
pub struct UnderState(Cell<Option<(Action, bool, bool)>>);

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailUnderRow"]
    #[ivars = UnderState]
    pub struct Under;

    impl Under {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let (Some(pen), Some((action, sure, right))) = (Pen::current(), self.ivars().0.get()) else { return };
            let (name, color) = look(action);
            let (wide, middle) = (self.bounds().size.width, self.bounds().size.height / 2.0);
            themed(|t| {
                if sure { pen.fill(self.bounds(), &rgb(color)) } else { pen.fill(self.bounds(), &t.pill) }
                let icon = match action {
                    Action::Archive => &t.icons.archive,
                    Action::Trash => &t.icons.trash,
                    Action::Flag | Action::Unflag => &t.icons.flag,
                    Action::Unread => &t.icons.unread,
                    _ => &t.icons.read,
                };
                // White does not show on the ground that says that letting go does nothing yet.
                let ink = if sure { &t.on_accent } else { &t.grey };
                let long = t.swipe.width(name);
                // The symbol stands over its word, both in the middle of what the shortest swipe that counts opens. A row of one line has them side by side.
                let across = if right { SHORT / 2.0 + 4.0 } else { wide - SHORT / 2.0 - 4.0 };
                if middle >= 30.0 {
                    pen.icon(icon, across - 14.0, middle - 25.0, 28.0, ink);
                    pen.text(&t.swipe, ink, name, across - long / 2.0, middle + 6.0, 16.0, 96.0);
                } else {
                    let x = if right { 14.0 } else { wide - 14.0 - long - 30.0 };
                    pen.icon(icon, x, middle - 12.0, 24.0, ink);
                    pen.text(&t.swipe, ink, name, x + 30.0, middle - 8.0, 16.0, 96.0);
                }
            });
        }
    }
);

/// What became of the list on the screen.
pub enum Shown {
    /// Another one took its place.
    Other,
    /// It is a newer state of the same one.
    Same,
    /// The same, but the open conversation is no longer in it. It was here.
    Gone(usize),
}

#[derive(Default)]
pub struct ListState {
    found: RefCell<Found>,
    rows: RefCell<Vec<Retained<Row>>>,
    /// Rows that other threads draw already, before macOS asks for them.
    ahead: RefCell<Option<(Vec<(Retained<Row>, Look)>, Ahead)>>,
    /// A row that was let go of is on its way back.
    returning: Cell<bool>,
    /// The width that the rows were laid out for.
    wide: Cell<f64>,
    selected: Cell<Option<usize>>,
    swipe: Cell<Option<Swipe>>,
    /// The fingers on the trackpad move sideways, so nothing scrolls until they are back.
    sideways: Cell<bool>,
    under: OnceCell<Retained<Under>>,
    /// The conversations that are picked together, by their numbers. With one or none of them the open one counts alone.
    picked: RefCell<HashSet<u32>>,
    /// Where a range starts that is picked with Shift.
    from: Cell<usize>,
    /// The row under the pointer.
    over: Cell<Option<usize>>,
    /// A button of a row, or a place, that the pointer went down on.
    held: Cell<Option<(usize, usize, NSPoint)>>,
    /// Counts the scrolls, so that only the last one looks for the pointer again.
    turn: Cell<u32>,
    /// The line over the mails that fit what a sentence means.
    heading: OnceCell<Retained<NSTextField>>,
    /// Mails that came in and are not in the list yet, and the rows over the part on the screen that stand for such mails.
    coming: RefCell<Vec<u32>>,
    above: RefCell<Vec<usize>>,
    /// Says how many those are, and goes to them.
    fresh: OnceCell<Retained<Button>>,
}

/// How high the button for new mail is, and how far under the top of the list it stands.
const FRESH: (f64, f64) = (28.0, 10.0);

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailList"]
    #[ivars = ListState]
    pub struct List;

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for List {}

    impl List {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(becomeFirstResponder))]
        fn gets_keys(&self) -> bool {
            self.has_keys(true);
            true
        }

        #[unsafe(method(resignFirstResponder))]
        fn loses_keys(&self) -> bool {
            self.has_keys(false);
            true
        }

        /// AppKit asks for more than the visible part when it has time, so that fast scrolling finds rows ready.
        #[unsafe(method(prepareContentInRect:))]
        fn prepare_content(&self, _area: NSRect) {
            let ready = self.lay_out();
            // SAFETY: the method of the superclass takes the same rectangle.
            unsafe { msg_send![super(self), prepareContentInRect: ready] }
        }

        /// The rows are as wide as the list, whoever made it wider or narrower.
        #[unsafe(method(setFrameSize:))]
        fn set_size(&self, size: NSSize) {
            let was = self.wide();
            // SAFETY: the method of the class above takes the same size.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            if was != size.width {
                self.lay_out();
            }
        }

        #[unsafe(method(scrolled:))]
        fn scrolled(&self, _note: &NSNotification) {
            self.lay_out();
            self.tell_new();
            // While rows run under the pointer none of them lights up.
            self.point(None, false);
            let turn = self.ivars().turn.get().wrapping_add(1);
            self.ivars().turn.set(turn);
            let soon = DispatchTime::try_from(Duration::from_millis(120)).unwrap_or(DispatchTime::NOW);
            let _ = DispatchQueue::main().after(soon, move || crate::with_window(|w| if w.list.ivars().turn.get() == turn { w.list.look() }));
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.point(self.under(event), false);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.point(None, false);
        }

        /// A click that brings the window to the front opens the mail under it as well. What changes a mail takes a click of its own.
        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, event: Option<&NSEvent>) -> bool {
            event.and_then(|event| self.under(event)).is_some_and(|(_, part)| part >= REST)
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let state = self.ivars();
            if let Some(window) = self.window() {
                window.makeFirstResponder(Some(self));
            }
            let Some((n, part)) = self.under(event) else { return };
            state.held.set(Some((n, part, event.locationInWindow())));
            if part != REST {
                return self.point(Some((n, part)), true);
            }
            let how = event.modifierFlags();
            if how.contains(NSEventModifierFlags::Command) {
                self.toggle(n);
            } else if how.contains(NSEventModifierFlags::Shift) {
                self.pick_to(n);
            } else if !self.is_picked(n) {
                // One of several picked ones may be the start of a drag, so that waits for the button to come up.
                self.clear();
                // The first click of two may have brought a row in sight that was cut off, and then another one is under the pointer now.
                let twice = event.clickCount() == 2;
                let n = self.chosen().filter(|chosen| twice && chosen.abs_diff(n) == 1).unwrap_or(n);
                self.choose(n);
                if twice && let Some(mail) = self.mail(n) {
                    deed::run(Deed::Popout, &[mail]);
                }
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            let Some((n, REST, from)) = self.ivars().held.get() else { return };
            let at = event.locationInWindow();
            if (at.x - from.x).hypot(at.y - from.y) > 5.0 {
                self.ivars().held.set(None);
                self.drag(n, event);
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let state = self.ivars();
            let (Some((n, part, _)), at) = (state.held.take(), self.under(event)) else { return };
            self.point(at, false);
            if at != Some((n, part)) {
                return;
            }
            let plain = !event.modifierFlags().intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Shift);
            match part {
                RING => self.toggle(n),
                REST if plain && self.is_picked(n) => {
                    self.clear();
                    self.choose(n);
                    self.reveal(n);
                }
                // The edge of the list may cut the row that was pressed. The rest of it comes in sight once the button is up.
                REST if plain => self.reveal(n),
                REST => {}
                card @ FILE.. => {
                    if let Some(card) = self.card(n, card) {
                        files::get(card.mail, card.n, Want::Look);
                    }
                }
                button => {
                    let row = state.found.borrow().rows.get(n).copied();
                    if let Some(row) = row && let Some((deed, _)) = quick(meant_by(&row), 0.0).get(button) {
                        deed::run(*deed, &[row.mail]);
                    }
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

        #[unsafe(method(selectAll:))]
        fn select_all(&self, _sender: Option<&AnyObject>) {
            self.select(None);
        }

        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn drags_as(&self, _session: &NSDraggingSession, context: NSDraggingContext) -> NSDragOperation {
            // Conversations mean nothing to other programs.
            if context == NSDraggingContext::WithinApplication { NSDragOperation::Move } else { NSDragOperation::None }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let how = event.modifierFlags();
            match event.keyCode() {
                // With Shift held the arrows pick one more.
                key @ (125 | 126) if how.contains(NSEventModifierFlags::Shift) => self.pick_step(if key == 125 { 1 } else { -1 }),
                _ if crate::keys::down(event) => {}
                // SAFETY: hands a key we do not use to the superclass.
                _ => unsafe { msg_send![super(self), keyDown: event] },
            }
        }
    }

    // SAFETY: the one method that the protocol asks for is above.
    unsafe impl NSDraggingSource for List {}
);

impl List {
    /// Whether what is typed goes to the list.
    pub fn has_keys(&self, yes: bool) {
        if KEYS.replace(yes) != yes {
            self.ivars().rows.borrow().iter().filter(|row| row.ivars().selected.get() || row.ivars().picked.get()).for_each(|row| row.setNeedsDisplay(true));
        }
    }

    fn wide(&self) -> f64 {
        self.frame().size.width
    }

    fn menu_at(&self, event: &NSEvent) -> Option<Retained<NSMenu>> {
        let (n, part) = self.under(event)?;
        if let Some(card) = self.card(n, part) {
            return Some(files::menu(self, card.mail, card.n));
        }
        // As in the Finder: the picked ones when it is one of them, else this one alone.
        let mails = if self.is_picked(n) { self.meant() } else { vec![self.mail(n)?] };
        Some(deed::menu(self.mtm(), &mails, false))
    }

    /// The row under the pointer and the part of it.
    fn under(&self, event: &NSEvent) -> Option<(usize, usize)> {
        self.part(self.convertPoint_fromView(event.locationInWindow(), None))
    }

    fn part(&self, at: NSPoint) -> Option<(usize, usize)> {
        let found = self.ivars().found.borrow();
        let n = found.heights.at(at.y);
        let row = found.rows.get(n)?;
        let y = at.y - found.heights.top(n);
        if !(0.0..self.wide()).contains(&at.x) || y < 0.0 || y >= found.heights.end(n) - found.heights.top(n) {
            return None;
        }
        let (wide, pictures, paper) = (panes::is_wide(), settings::with(|settings| settings.profile_pictures), settings::is_paper());
        let down = if wide { if paper { card::LOWER } else { LOWER } } else { 0.0 };
        let part = if (4.0 + down..36.0 + down).contains(&y) { quick(meant_by(row), self.wide()).iter().position(|(_, x)| (at.x - x).abs() <= 17.0) } else { None };
        let ring = if paper {
            crate::paper::crosses(card::ring(wide, pictures, found.heights.end(n) - found.heights.top(n)), rect(at.x, y, 0.1, 0.1))
        } else if wide { (if pictures { 22.0..60.0 } else { 4.0..26.0 }).contains(&at.x) && (8.0..46.0).contains(&y) } else if pictures { (22.0..60.0).contains(&at.x) && (50.0..80.0).contains(&y) } else { (4.0..26.0).contains(&at.x) && (30.0..60.0).contains(&y) };
        let part = part.or(ring.then_some(RING)).or_else(|| {
            let look = self.row(n).filter(|_| y >= if wide { 50.0 } else { 57.0 } - if paper { 8.0 } else { 0.0 })?.look();
            themed(|t| look.files(t)).iter().position(|(area, _)| (area.origin.x..area.origin.x + area.size.width).contains(&at.x) && (area.origin.y..area.origin.y + area.size.height).contains(&y)).map(|n| FILE + n)
        });
        Some((n, part.unwrap_or(REST)))
    }

    /// The file that a part of a row stands for.
    fn card(&self, n: usize, part: usize) -> Option<Card> {
        let row = self.row(n)?;
        let line = row.ivars().line.borrow();
        line.files.get(part.checked_sub(FILE)?).cloned()
    }

    /// The file under the pointer.
    fn pointed(&self) -> Option<Card> {
        let n = self.ivars().over.get()?;
        self.card(n, self.row(n)?.ivars().over.get()?)
    }

    /// Pictures of some senders came.
    pub fn faced(&self, is: &dyn Fn(&str) -> bool) {
        let rows = self.ivars().rows.borrow();
        rows.iter().filter(|row| row.ivars().line.borrow().trusted && is(&row.ivars().line.borrow().who.1)).for_each(|row| row.setNeedsDisplay(true));
    }

    /// The card of a file of this mail says something else now.
    pub fn file_changed(&self, mail: u32) {
        let rows = self.ivars().rows.borrow();
        rows.iter().filter(|row| row.ivars().line.borrow().files.iter().any(|card| card.mail == mail)).for_each(|row| row.setNeedsDisplay(true));
    }

    /// The files that have the words of the search are known for the conversations of these mails.
    pub fn cited(&self, mails: &[u32]) {
        let (rows, found) = (self.ivars().rows.borrow(), self.ivars().found.borrow());
        for row in rows.iter().map(|row| (row, row.ivars())) {
            if let Some(is) = found.rows.get(row.1.n.get()).filter(|is| mails.contains(&is.mail)) {
                let mut line = Line::default();
                crate::with_mails(|mails| line = mails.line(*is));
                files::cite(&mut line, is.mail);
                *row.1.line.borrow_mut() = Arc::new(line);
                row.1.ready.take();
                row.1.waits.set(true);
                row.0.setNeedsDisplay(true);
            }
        }
        drop((rows, found));
        self.look();
    }

    /// For trials: the middle of the first card of a row, in its window.
    pub fn first_card(&self, n: usize) -> Option<NSPoint> {
        let area = themed(|t| self.row(n)?.look().files(t).first().map(|(area, _)| *area))?;
        let top = self.ivars().found.borrow().heights.top(n);
        Some(self.convertPoint_toView(NSPoint::new(area.origin.x + 20.0, top + area.origin.y + 14.0), None))
    }

    /// Lights up what is under the pointer now, after the rows have moved.
    fn look(&self) {
        let Some(window) = self.window().filter(|window| window.isKeyWindow()) else { return };
        let at = self.convertPoint_fromView(window.mouseLocationOutsideOfEventStream(), None);
        let seen = self.visibleRect();
        let inside = (seen.origin.y..seen.origin.y + seen.size.height).contains(&at.y);
        self.point(self.part(at).filter(|_| inside), false);
    }

    fn point(&self, over: Option<(usize, usize)>, down: bool) {
        let was = self.ivars().over.replace(over.map(|(n, _)| n));
        if let Some(row) = was.filter(|was| over.is_none_or(|(n, _)| n != *was)).and_then(|was| self.row(was)) {
            row.point(None, false);
        }
        let Some((n, part)) = over else {
            self.join();
            if was.is_some() {
                self.setToolTip(None);
            }
            return;
        };
        if let Some(row) = self.row(n) {
            let same = row.ivars().over.get() == Some(part);
            row.point(Some(part), down);
            self.join();
            let flags = row.ivars().line.borrow().flags;
            let card = self.card(n, part);
            // Whoever rests on a file will likely want to see it. On its way down the list the pointer only passes over them.
            if let Some((mail, file)) = card.as_ref().filter(|_| !same).map(|card| (card.mail, card.n)) {
                crate::later(150, move || crate::with_window(|w| if w.list.pointed().is_some_and(|card| (card.mail, card.n) == (mail, file)) { files::ahead(mail, file) }));
            }
            let hint = card.map(|card| files::stage(card.mail, card.n).1.map_or(card.name.clone(), |size| format!("{}, {}", card.name, engine::compose::size(size as usize)))).or_else(|| quick(flags, 0.0).get(part).map(|(deed, _)| deed.name(flags, flags).to_string())).map(|hint| NSString::from_str(&hint));
            self.setToolTip(hint.as_deref());
        }
    }

    /// Leaves out the lines that would touch the ground of a chosen row or of the one under the pointer.
    fn join(&self) {
        let rows = self.ivars().rows.borrow();
        let lit = |row: &RowState| row.selected.get() || row.picked.get() || row.over.get().is_some();
        let grounds: Vec<usize> = rows.iter().map(|row| row.ivars()).filter(|row| lit(row)).map(|row| row.n.get()).collect();
        for row in rows.iter() {
            let n = row.ivars().n.get();
            let bare = grounds.contains(&n) || n.checked_add(1).is_some_and(|next| grounds.contains(&next));
            if row.ivars().bare.replace(bare) != bare {
                row.setNeedsDisplay(true);
            }
        }
    }

    fn is_picked(&self, n: usize) -> bool {
        let found = self.ivars().found.borrow();
        found.rows.get(n).is_some_and(|row| self.ivars().picked.borrow().contains(&row.thread))
    }

    /// The conversations that a command is for: the picked ones, or the open one.
    pub fn meant(&self) -> Vec<u32> {
        let (found, picked) = (self.ivars().found.borrow(), self.ivars().picked.borrow());
        let mails: Vec<u32> = found.rows.iter().filter(|row| picked.contains(&row.thread)).map(|row| row.mail).collect();
        if mails.is_empty() { self.ivars().selected.get().and_then(|n| found.rows.get(n)).map(|row| row.mail).into_iter().collect() } else { mails }
    }

    /// Picks other rows, shows it on them and tells the reader how many there are.
    fn pick(&self, change: impl FnOnce(&mut HashSet<u32>, &[RowOf])) {
        let state = self.ivars();
        change(&mut state.picked.borrow_mut(), &state.found.borrow().rows);
        self.show_picked();
    }

    fn show_picked(&self) {
        let state = self.ivars();
        for row in state.rows.borrow().iter() {
            let picked = self.is_picked(row.ivars().n.get());
            if row.ivars().picked.replace(picked) != picked {
                row.setNeedsDisplay(true);
            }
        }
        self.join();
        let count = state.picked.borrow().len();
        crate::with_window(|w| w.reader.picked(count));
    }

    /// Takes a row to the picked ones, or away from them. The open one is the first of them.
    fn toggle(&self, n: usize) {
        let state = self.ivars();
        state.from.set(n);
        let open = state.selected.get();
        self.pick(|picked, rows| {
            if picked.is_empty() && let Some(open) = open.filter(|open| *open != n).and_then(|open| rows.get(open)) {
                picked.insert(open.thread);
            }
            if let Some(row) = rows.get(n) && !picked.remove(&row.thread) {
                picked.insert(row.thread);
            }
        });
    }

    pub fn toggle_open(&self) {
        if let Some(n) = self.ivars().selected.get() {
            // The open one alone may be picked too.
            self.pick(|picked, rows| if !picked.remove(&rows[n].thread) { _ = picked.insert(rows[n].thread) });
        }
    }

    fn pick_to(&self, n: usize) {
        let from = if self.ivars().picked.borrow().is_empty() { self.ivars().selected.get().unwrap_or(n) } else { self.ivars().from.get() };
        self.ivars().from.set(from);
        self.pick(|picked, rows| {
            picked.clear();
            picked.extend(rows[from.min(n)..=from.max(n).min(rows.len().saturating_sub(1))].iter().map(|row| row.thread));
        });
    }

    fn pick_step(&self, by: isize) {
        let state = self.ivars();
        let Some(last) = self.len().checked_sub(1) else { return };
        let from = if state.picked.borrow().is_empty() { state.selected.get().unwrap_or(0) } else { state.from.get() };
        // The far end of the range is the picked row that is furthest from its start.
        let end = {
            let found = state.found.borrow();
            let picked = state.picked.borrow();
            let far = |n: &usize| picked.contains(&found.rows[*n].thread);
            let (first, end) = ((0..found.rows.len()).find(far).unwrap_or(from), (0..found.rows.len()).rfind(far).unwrap_or(from));
            if first < from { first } else { end }
        };
        let to = end.saturating_add_signed(by).min(last);
        self.reveal(to);
        self.pick_to(to);
    }

    /// All rows, or those that have a flag or do not have it.
    pub fn select(&self, which: Option<(u16, bool)>) {
        self.pick(|picked, rows| {
            picked.clear();
            picked.extend(rows.iter().filter(|row| which.is_none_or(|(flag, on)| (row.flags & flag != 0) == on)).map(|row| row.thread));
        });
    }

    /// Lets go of the picked ones. Says whether there were any.
    pub fn clear(&self) -> bool {
        let had = !self.ivars().picked.borrow().is_empty();
        if had {
            self.pick(|picked, _| picked.clear());
        }
        had
    }

    pub fn open_chosen(&self) {
        let chosen = self.ivars().selected.get().unwrap_or(0);
        self.clear();
        self.choose(chosen);
        crate::with_window(|w| {
            w.window.makeFirstResponder(Some(&w.reader.paper));
        });
    }

    /// Lets the person drop these conversations on a place in the sidebar.
    fn drag(&self, n: usize, event: &NSEvent) {
        let mails = if self.is_picked(n) { self.meant() } else { self.mail(n).into_iter().collect() };
        if mails.is_empty() {
            return;
        }
        self.point(None, false);
        let board = NSPasteboardItem::new();
        let named = mails.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        board.setString_forType(&NSString::from_str(&named), &NSString::from_str(DRAG));
        let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), ProtocolObject::from_ref(&*board));
        // What moves with the pointer is an envelope with their number.
        let (words, at) = (if mails.len() == 1 { "1 message".into() } else { format!("{} messages", mails.len()) }, self.convertPoint_fromView(event.locationInWindow(), None));
        let wide = themed(|t| t.side.width(&words)) + 46.0;
        let picture = crate::draw::picture(wide, 34.0, move |pen| themed(|t| {
            pen.round(rect(0.0, 0.0, wide, 34.0), 8.0, &t.accent);
            pen.icon(&t.icons.email, 10.0, 8.0, 18.0, &t.on_accent);
            pen.text(&t.side, &t.on_accent, &words, 34.0, 0.0, 34.0, wide);
        }));
        // SAFETY: a picture is one of the kinds of content that this method takes.
        unsafe { item.setDraggingFrame_contents(rect(at.x + 6.0, at.y + 6.0, wide, 34.0), Some(&picture)) };
        self.beginDraggingSessionWithItems_event_source(&NSArray::from_retained_slice(&[item]), event, ProtocolObject::from_ref(self));
    }

    /// Puts the heading over the mails that do not have the words that were typed, or takes it away.
    fn head(&self) {
        let (state, found) = (self.ivars(), self.ivars().found.borrow());
        let Some((top, (_, said))) = found.heights.heading().zip(found.alike.as_ref()) else {
            if let Some(label) = state.heading.get() {
                label.setHidden(true);
            }
            return;
        };
        let label = state.heading.get_or_init(|| {
            let label = NSTextField::labelWithString(&NSString::new(), self.mtm());
            // SAFETY: the system gives this number.
            label.setFont(Some(&NSFont::systemFontOfSize_weight(12.0, unsafe { NSFontWeightSemibold })));
            label.setTextColor(Some(&NSColor::secondaryLabelColor()));
            label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
            label.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
            self.addSubview(&label);
            label
        });
        let said = NSString::from_str(said);
        label.setStringValue(&said);
        // What does not fit into the line can still be read.
        label.setToolTip(Some(&said));
        label.setFrame(rect(2.0 * EDGE, top + HEADING - 22.0, self.wide() - 4.0 * EDGE, 16.0));
        label.setHidden(false);
    }

    /// How many of the mails do not have the words that were typed, but what they mean.
    pub fn alike(&self) -> usize {
        let found = self.ivars().found.borrow();
        found.alike.as_ref().map_or(0, |(from, _)| found.rows.len() - from)
    }

    /// Everything looks different now, such as after a change in the settings.
    pub fn redraw(&self) {
        {
            let mut found = self.ivars().found.borrow_mut();
            let (lines, cards) = settings::looks();
            found.heights = Heights::new(&found.rows, lines, cards, crate::mails::sizes()).parted(found.alike.as_ref().map(|(from, _)| *from));
        }
        let end = self.ivars().found.borrow().heights.top(self.len()).max(1.0);
        self.setFrameSize(NSSize::new(self.wide(), end));
        self.head();
        for row in self.ivars().rows.borrow().iter() {
            row.ivars().n.set(usize::MAX);
        }
        self.lay_out();
        for row in self.ivars().rows.borrow().iter() {
            row.setNeedsDisplay(true);
        }
    }

    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> (Retained<NSScrollView>, Retained<Self>) {
        let this = Self::alloc(mtm).set_ivars(ListState::default());
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: rect(0.0, 0.0, frame.size.width, 1.0)] };
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
        scroll.setAutomaticallyAdjustsContentInsets(false);
        scroll.setHasVerticalScroller(true);
        scroll.setScrollerStyle(NSScrollerStyle::Overlay);
        scroll.setVerticalScrollElasticity(NSScrollElasticity::Allowed);
        scroll.setDrawsBackground(false);
        this.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        scroll.setDocumentView(Some(&this));
        let clip = scroll.contentView();
        clip.setPostsBoundsChangedNotifications(true);
        clip.setPostsFrameChangedNotifications(true);
        let object: &AnyObject = &clip;
        // SAFETY: `scrolled:` exists above and takes a notification. The list lives as long as the program.
        unsafe {
            for change in [NSViewBoundsDidChangeNotification, NSViewFrameDidChangeNotification] {
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&this, sel!(scrolled:), Some(change), Some(object));
            }
        }
        let under = Under::alloc(mtm).set_ivars(UnderState::default());
        // SAFETY: the usual way to make a view.
        let under: Retained<Under> = unsafe { msg_send![super(under), initWithFrame: rect(0.0, 0.0, WIDTH, ROW)] };
        under.setHidden(true);
        Touch::watch(&this, false);
        this.addSubview_positioned_relativeTo(&under, NSWindowOrderingMode::Below, None);
        this.ivars().under.set(under).ok();
        // A view that overrides `scrollWheel:` loses AppKit's fast scrolling, so swipes are picked out before they get there.
        let list = this.clone();
        let first = RcBlock::new(move |event: NonNull<NSEvent>| {
            // SAFETY: AppKit hands over a valid event.
            if list.swiped(unsafe { event.as_ref() }) { null_mut() } else { event.as_ptr() }
        });
        // SAFETY: the block gives back the event that it got, or null. It stays for as long as the program runs.
        std::mem::forget(unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::ScrollWheel, &first) });
        (scroll, this)
    }

    fn row(&self, n: usize) -> Option<Retained<Row>> {
        self.ivars().rows.borrow().iter().find(|row| row.ivars().n.get() == n).cloned()
    }

    /// Whether this event belongs to a swipe over a row and not to scrolling.
    fn swiped(&self, event: &NSEvent) -> bool {
        let (state, phase) = (self.ivars(), event.phase());
        if phase.contains(NSEventPhase::Began) {
            let at = self.convertPoint_fromView(event.locationInWindow(), None);
            let n = state.found.borrow().heights.at(at.y);
            let seen = self.visibleRect();
            let here = event.window(self.mtm()) == self.window()
                && (seen.origin.x..seen.origin.x + seen.size.width).contains(&at.x)
                && (seen.origin.y..seen.origin.y + seen.size.height).contains(&at.y)
                && self.contains(n, at.y);
            let sideways = event.scrollingDeltaX().abs() > event.scrollingDeltaY().abs();
            state.sideways.set(here && sideways && settings::with(|settings| settings.swipe_actions));
            state.swipe.set(self.mail(n).filter(|_| state.sideways.get()).map(|mail| Swipe { n, mail, x: 0.0, speed: 0.0, time: event.timestamp(), does: None }));
        }
        if !state.sideways.get() || phase.is_empty() && event.momentumPhase().is_empty() {
            return false;
        }
        if phase.intersects(NSEventPhase::Ended | NSEventPhase::Cancelled) {
            if phase.contains(NSEventPhase::Cancelled) {
                // macOS took the fingers for something else. Nobody let go here.
                state.swipe.set(state.swipe.get().map(|swipe| Swipe { does: None, ..swipe }));
            }
            self.let_go();
        } else if !phase.is_empty() && let Some(mut swipe) = state.swipe.get() {
            let speed = event.scrollingDeltaX() / if event.isDirectionInvertedFromDevice() { 3.0 } else { -3.0 };
            // The last events count most, and one alone may be uneven.
            let long = (event.timestamp() - swipe.time).max(0.001);
            (swipe.speed, swipe.time) = (swipe.speed * 0.4 + speed / long * 0.6, event.timestamp());
            self.pull(swipe, speed);
        }
        true
    }

    /// Moves the row with the fingers and shows what letting go would do.
    fn pull(&self, mut swipe: Swipe, speed: f64) {
        let state = self.ivars();
        let (Some(row), Some(under)) = (self.row(swipe.n), state.under.get()) else { return };
        let slack = |x: f64| (x.abs() - SLACK).max(0.0).copysign(x);
        swipe.x = (swipe.x + speed).clamp(-self.wide() - SLACK, self.wide() + SLACK);
        let (x, ahead) = (slack(swipe.x), slack(swipe.x) + speed * 8.0);
        let right = x > 0.0;
        let of = state.found.borrow().rows[swipe.n];
        let flags = meant_by(&of);
        let named = |name: &str| match name {
            // A draft can only be deleted.
            name if flags & DRAFT != 0 && name != "trash" => None,
            "archive" if flags & INBOX != 0 => Some(Action::Archive),
            "trash" if flags & TRASH == 0 => Some(Action::Trash),
            "read" => Some(if flags & UNREAD == 0 { Action::Unread } else { Action::Read }),
            "flag" => Some(if flags & FLAGGED == 0 { Action::Flag } else { Action::Unflag }),
            _ => None,
        };
        let (short, long) = settings::with(|s| if right { (named(&s.right_short_action), named(&s.right_long_action)) } else { (named(&s.left_short_action), named(&s.left_long_action)) });
        let action = if x.abs() > LONG { long.or(short) } else { short.or(long) };
        let sure = ahead.abs() > SHORT && (ahead > 0.0) == right;
        swipe.does = action.filter(|_| sure && x != 0.0);
        state.swipe.set(Some(swipe));
        // Without an action on this side the row stays.
        let x = if action.is_some() { x } else { 0.0 };
        let place = row.frame();
        row.setFrameOrigin(NSPoint::new(x, place.origin.y));
        let shown = action.filter(|_| x != 0.0).map(|action| (action, sure, right));
        if under.ivars().0.replace(shown) != shown {
            under.setFrame(rect(0.0, place.origin.y, self.wide(), place.size.height));
            fade(under);
        }
        under.setHidden(shown.is_none());
    }

    /// The fingers are up. A row that leaves the list goes on with their speed until it is out, and any other one springs back while its mail
    /// changes already.
    fn let_go(&self) {
        let state = self.ivars();
        let Some(swipe) = state.swipe.take() else { return };
        let Some(row) = self.row(swipe.n) else { return };
        let (x, y) = (row.frame().origin.x, row.frame().origin.y);
        if let Some(action @ (Action::Archive | Action::Trash)) = swipe.does {
            let way = self.wide() - x.abs();
            let to = NSPoint::new(self.wide().copysign(swipe.x), y);
            return glide((way / swipe.speed.abs().max(1.0)).clamp(0.08, 0.16), move || row.animator().setFrameOrigin(to), move || deed::act(&[swipe.mail], action));
        }
        row.setFrameOrigin(NSPoint::new(0.0, y));
        state.returning.set(true);
        spring(&row, x, swipe.speed, || crate::with_window(|w| {
            let state = w.list.ivars();
            state.returning.set(false);
            if state.swipe.get().is_none() {
                state.under.get().expect("made with the list").setHidden(true);
            }
        }));
        if let Some(action) = swipe.does {
            deed::act(&[swipe.mail], action);
        }
    }

    /// Shows another list from its top. A newer state of the same list keeps what is open and what is on the screen in place, and the rows that
    /// stay glide from where they were to where they are.
    pub fn show(&self, found: Found) -> Shown {
        let state = self.ivars();
        let (mut top, chosen, seen) = (0.0, state.selected.get(), self.visibleRect().origin.y);
        let mut swipe = state.swipe.take();
        let same = {
            let old = state.found.borrow();
            let same = !old.rows.is_empty() && old.number == found.number;
            let now = |n: usize| old.rows.get(n).and_then(|was| place_of(*was, &found.rows));
            state.selected.set(state.selected.get().filter(|_| same).and_then(now));
            // New mail does not take the row out of the fingers.
            swipe = swipe.filter(|_| same).and_then(|swipe| now(swipe.n).map(|n| Swipe { n, ..swipe }));
            let mut coming = state.coming.take();
            let mut above = vec![];
            if same && seen > 0.0 {
                let first = old.heights.at(seen);
                let place = now(first);
                // Whoever has the first row in sight is at the beginning, and sees there what comes in.
                if first > 0 || place == Some(0) {
                    top = place.map_or(seen, |n| found.heights.top(n) + seen - old.heights.top(first));
                    // What nobody has scrolled to since then still counts.
                    coming.extend(state.above.borrow().iter().filter_map(|n| old.rows.get(*n)).map(|row| row.mail));
                    let upper = found.rows.iter().take(place.unwrap_or(first)).enumerate();
                    above = if coming.is_empty() { above } else { upper.filter(|(_, row)| coming.contains(&row.mail)).map(|(n, _)| n).collect() };
                }
            }
            state.above.replace(above);
            same
        };
        self.setFrameSize(NSSize::new(self.wide(), found.heights.top(found.rows.len()).max(1.0)));
        files::search(&found.marks);
        let old = state.found.replace(found);
        for row in state.rows.borrow().iter() {
            row.ivars().n.set(usize::MAX);
        }
        state.held.set(None);
        if let Some(under) = state.under.get().filter(|_| !state.returning.get()) {
            under.setHidden(true);
        }
        {
            let (found, mut picked) = (state.found.borrow(), state.picked.borrow_mut());
            if !same { picked.clear() } else if !picked.is_empty() { picked.retain(|thread| found.rows.iter().any(|row| row.thread == *thread)) }
        }
        self.scroll_to(top);
        self.head();
        self.lay_out();
        if let Some(swipe) = swipe {
            self.pull(swipe, 0.0);
        }
        self.show_picked();
        self.look();
        if same {
            self.move_from(&old, seen.max(0.0));
        }
        self.draw_ahead();
        self.tell_new();
        match (same, chosen, state.selected.get()) {
            (false, ..) => Shown::Other,
            (true, Some(n), None) => Shown::Gone(n),
            _ => Shown::Same,
        }
    }

    /// These mails just came in. The list that has them comes a moment later.
    pub fn came(&self, mails: &[u32]) {
        self.ivars().coming.borrow_mut().extend(mails);
    }

    /// Where the person has scrolled down, new mail would come in without a trace. A button says so until they have been there.
    fn tell_new(&self) {
        let state = self.ivars();
        let first = state.found.borrow().heights.at(self.visibleRect().origin.y.max(0.0));
        let count = {
            let mut above = state.above.borrow_mut();
            above.retain(|n| *n < first);
            above.len()
        };
        if count == 0 {
            return state.fresh.get().into_iter().for_each(|button| button.is_there(false));
        }
        let Some(scroll) = self.enclosingScrollView() else { return };
        let button = state.fresh.get_or_init(|| {
            let go = || crate::with_window(|w| w.list.scroll_to(0.0));
            let button = Button::new(self.mtm(), rect(0.0, FRESH.1, 100.0, FRESH.0), Some((|icons| &icons.up, 14.0)), "", "Show the newest mail", Style::Full, false, go);
            button.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMaxXMargin);
            button.setHidden(true);
            // Beside what scrolls, so it stays where it is and goes with the list when a mail lies over that.
            scroll.addSubview(&button);
            button
        });
        button.says(&if count == 1 { "1 New Message".into() } else { format!("{count} New Messages") });
        let (wide, room) = (scroll.bounds().size.width, button.room());
        button.setFrame(rect(((wide - room) / 2.0).round(), FRESH.1, room, FRESH.0));
        button.is_there(true);
    }

    /// For the tour: what the button for new mail says, and a press on it.
    pub fn fresh(&self) -> Option<String> {
        self.ivars().fresh.get().filter(|button| !button.isHidden()).map(|button| button.words())
    }

    pub fn press_fresh(&self) {
        self.ivars().fresh.get().inspect(|button| _ = button.accessibilityPerformPress());
    }

    /// Lets the rows on the screen come from their places in the list from before, which was scrolled to `seen`. A row that is new shows as
    /// the others uncover it.
    fn move_from(&self, old: &Found, seen: f64) {
        /// Further than this from its place a mail is looked for as new, and so many changes at once are no longer something to follow.
        const NEAR: usize = 40;
        let state = self.ivars();
        let found = state.found.borrow();
        if old.rows.len().abs_diff(found.rows.len()) > NEAR {
            return;
        }
        let here = self.visibleRect();
        for row in state.rows.borrow().iter() {
            let n = row.ivars().n.get();
            // One under the fingers is where they are.
            let Some(is) = found.rows.get(n).filter(|_| state.swipe.get().is_none_or(|swipe| swipe.n != n)) else { continue };
            let from = n.saturating_sub(NEAR);
            let Some(was) = old.rows.iter().skip(from).take(2 * NEAR).position(|was| was.thread == is.thread) else { continue };
            let by = (old.heights.top(from + was) - seen) - (found.heights.top(n) - here.origin.y);
            if by.abs() > 0.5 {
                // One from far away only comes from the edge.
                let by = by.clamp(-here.size.height, here.size.height);
                slide(row, NSPoint::new(0.0, found.heights.top(n) + by), 0.2);
            }
        }
    }

    /// Gives every place near the screen a row and returns the part that is ready.
    pub fn lay_out(&self) -> NSRect {
        let (state, wide) = (self.ivars(), self.wide());
        if state.wide.replace(wide) != wide {
            // The person has moved the line between the panes.
            state.rows.borrow().iter().for_each(|row| row.ivars().n.set(usize::MAX));
        }
        let found = state.found.borrow();
        let (seen, dots) = (self.visibleRect(), tiles::dots(self));
        // Rows begin at a whole point of light, also where the interface is shown larger, or their letters would blur.
        let sharp = |y: f64| (y * dots).round() / dots;
        let first = found.heights.at((seen.origin.y - AHEAD).max(0.0));
        let last = (found.heights.at(seen.origin.y + seen.size.height + AHEAD) + 1).min(found.rows.len());
        let mut rows = state.rows.borrow_mut();
        let (mut missing, mut free) = ((first..last).collect::<Vec<_>>(), Vec::new());
        for (slot, row) in rows.iter().enumerate() {
            let n = row.ivars().n.get();
            if (first..last).contains(&n) { missing.retain(|&m| m != n) } else { free.push(slot) }
        }
        crate::with_mails(|mails| {
            let mut uncited = vec![];
            for n in missing {
                // A conversation keeps its row, because that may be on its way.
                let own = free.iter().position(|&slot| rows[slot].ivars().thread.get() == found.rows[n].thread);
                let slot = own.map(|at| free.swap_remove(at)).or_else(|| free.pop()).unwrap_or_else(|| {
                    let row = Row::new(self.mtm());
                    self.addSubview(&row);
                    rows.push(row);
                    rows.len() - 1
                });
                let (row, top, end) = (&rows[slot], sharp(found.heights.top(n)), sharp(found.heights.end(n)));
                let shown = row.ivars();
                shown.n.set(n);
                if shown.thread.replace(found.rows[n].thread) != found.rows[n].thread {
                    stop(row);
                }
                shown.selected.set(state.selected.get() == Some(n));
                shown.picked.set(state.picked.borrow().contains(&found.rows[n].thread));
                row.point(None, false);
                let mut line = mails.line(found.rows[n]);
                if files::cite(&mut line, found.rows[n].mail) {
                    uncited.push(found.rows[n].mail);
                }
                shown.bar.set(found.place.account.is_none().then(|| mails.color(line.account)));
                *shown.line.borrow_mut() = Arc::new(line);
                shown.waits.set(true);
                shown.ready.take();
                shown.marks.borrow_mut().clone_from(&found.marks);
                row.setFrame(rect(0.0, top, wide, end - top));
                row.setHidden(false);
                row.setNeedsDisplay(true);
            }
            if !uncited.is_empty() {
                mails.cited(found.marks.clone(), uncited);
            }
        });
        // A shorter list leaves rows over that must not stay on the screen.
        for slot in free {
            rows[slot].ivars().n.set(usize::MAX);
            rows[slot].setHidden(true);
        }
        drop(rows);
        self.join();
        let top = found.heights.top(first);
        rect(0.0, top, wide, found.heights.top(last) - top)
    }

    fn contains(&self, n: usize, y: f64) -> bool {
        let found = self.ivars().found.borrow();
        n < found.rows.len() && (found.heights.top(n)..found.heights.end(n)).contains(&y)
    }

    /// How the mails begin whose rows are on the screen, for the tour.
    pub fn beginnings(&self) -> Vec<String> {
        self.on_screen(|line| line.preview.clone())
    }

    /// The subjects of the rows on the screen, for the album.
    pub fn subjects(&self) -> Vec<String> {
        self.on_screen(|line| line.subject.clone())
    }

    /// For the album: a row as far to the side as fingers have moved it, or back in its place.
    pub fn pulled(&self, n: usize, by: f64) {
        let state = self.ivars();
        let begun = state.swipe.get().or_else(|| self.mail(n).map(|mail| Swipe { n, mail, x: 0.0, speed: 0.0, time: 0.0, does: None }));
        begun.into_iter().for_each(|swipe| self.pull(swipe, by));
        if by < 0.0 {
            state.swipe.set(None);
        }
    }

    /// Whether the fingers still have a row, and whether the first mail in the list is flagged, for the tour.
    pub fn swiping(&self) -> (bool, bool) {
        let state = self.ivars();
        let moved = state.swipe.get().and_then(|swipe| self.row(swipe.n)).is_some_and(|row| row.frame().origin.x > 0.0);
        (moved, state.found.borrow().rows.first().is_some_and(|row| meant_by(row) & FLAGGED != 0))
    }

    /// Whether a row on the screen says that there is a draft, for the tour.
    pub fn has_draft(&self) -> bool {
        self.on_screen(|line| line.draft).contains(&true)
    }

    fn on_screen<T>(&self, tell: impl Fn(&Line) -> T) -> Vec<T> {
        let seen = self.visibleRect();
        let rows = self.ivars().rows.borrow();
        let on = |row: &&Retained<Row>| !row.isHidden() && row.frame().origin.y < seen.origin.y + seen.size.height && row.frame().origin.y + row.frame().size.height > seen.origin.y;
        let mut rows: Vec<_> = rows.iter().filter(on).collect();
        rows.sort_by_key(|row| row.ivars().n.get());
        rows.into_iter().map(|row| tell(&row.ivars().line.borrow())).collect()
    }

    /// The row on the screen whose subject has these words, for the album.
    pub fn holding(&self, words: &str) -> Option<usize> {
        let rows = self.ivars().rows.borrow();
        rows.iter().filter(|row| !row.isHidden() && row.ivars().line.borrow().subject.contains(words)).map(|row| row.ivars().n.get()).min()
    }

    /// Whether the row with these words has the dot of an unread mail, and how many mails it says that there are, for the tour.
    pub fn dot(&self, words: &str) -> Option<(bool, String)> {
        self.on_screen(|line| line.subject.contains(words).then(|| (line.unread, line.count.clone()))).into_iter().flatten().next()
    }

    /// The middle of a row, for the tour.
    pub fn middle(&self, n: usize) -> NSPoint {
        let found = self.ivars().found.borrow();
        NSPoint::new(self.wide() / 2.0, (found.heights.top(n) + found.heights.end(n)) / 2.0)
    }

    /// The row that is marked, whose mail is open where one is.
    pub fn chosen(&self) -> Option<usize> {
        self.ivars().selected.get()
    }

    pub fn len(&self) -> usize {
        self.ivars().found.borrow().rows.len()
    }

    /// The mail that stands for line `n`.
    pub fn mail(&self, n: usize) -> Option<u32> {
        self.ivars().found.borrow().rows.get(n).map(|row| row.mail)
    }

    /// The line of a conversation, which shows one of these mails.
    pub fn find(&self, mails: &[u32]) -> Option<usize> {
        self.ivars().found.borrow().rows.iter().position(|row| mails.contains(&row.mail))
    }

    /// The mails below and above the open one, which are likely next.
    pub fn neighbours(&self) -> Vec<u32> {
        let Some(n) = self.ivars().selected.get() else { return vec![] };
        [Some(n + 1), n.checked_sub(1)].into_iter().flatten().filter_map(|n| self.mail(n)).collect()
    }

    pub fn choose(&self, n: usize) {
        let Some(mail) = self.mail(n) else { return };
        self.mark(n);
        crate::with_window(|w| part("reader", || w.reader.open(mail)));
    }

    /// Goes to a row. Where the mail would lie over the list and none is open, the row is only marked, and Return opens it.
    pub fn go(&self, n: usize) {
        let mut opens = true;
        crate::with_window(|w| opens = panes::kind() != panes::Kind::Off || w.reader.opened().is_some());
        if opens {
            self.choose(n);
        } else if self.mail(n).is_some() {
            self.mark(n);
            crate::with_window(|w| w.header.opened(true));
        }
    }

    /// Lets other threads draw every row that waits, while this one goes on. Each row takes its picture when macOS asks for it.
    fn draw_ahead(&self) {
        let state = self.ivars();
        let rows = state.rows.borrow();
        let waiting = rows.iter().filter(|row| row.ivars().waits.get() && row.ivars().n.get() != usize::MAX && row.ivars().ready.borrow().is_none());
        let looks: Vec<_> = waiting.map(|row| (row.clone(), row.look())).collect();
        let work = looks.iter().map(|(_, look)| look.clone()).map(|look| (look.size, look.scale, Arc::new(move |pen: &mut Pen, _| look.draw(pen)) as Painter)).collect();
        state.ahead.replace((!looks.is_empty()).then(|| (looks, Ahead::new(work))));
    }

    fn mark(&self, n: usize) {
        let before = self.ivars().selected.replace(Some(n));
        for row in self.ivars().rows.borrow().iter() {
            let state = row.ivars();
            if state.n.get() == n || Some(state.n.get()) == before {
                state.selected.set(state.n.get() == n);
                // The one before and the new one are drawn at the same time.
                state.waits.set(true);
                row.setNeedsDisplay(true);
            }
        }
        self.join();
        self.draw_ahead();
        if objc2_app_kit::NSWorkspace::sharedWorkspace().isVoiceOverEnabled() && let Some(row) = self.ivars().rows.borrow().iter().find(|row| row.ivars().n.get() == n) {
            crate::toast::speak(self, &words(&row.ivars().line.borrow()));
        }
    }

    /// The mail over the list is closed: the keys and the eyes are at its row again.
    pub fn back(&self) {
        if let Some(n) = self.ivars().selected.get() {
            self.reveal(n);
            crate::with_window(|w| w.header.opened(true));
        }
        self.window().inspect(|window| _ = window.makeFirstResponder(Some(self)));
    }

    pub fn step(&self, by: isize) {
        let Some(last) = self.len().checked_sub(1) else { return };
        let next = self.ivars().selected.get().map_or(0, |now| now.saturating_add_signed(by).min(last));
        part("list", || self.reveal(next));
        self.go(next);
    }

    pub fn reveal(&self, n: usize) {
        let (top, bottom) = {
            let found = self.ivars().found.borrow();
            (found.heights.top(n), found.heights.end(n))
        };
        self.scrollRectToVisible(rect(0.0, top, 1.0, bottom - top));
    }

    pub fn show_from(&self, n: usize) {
        let top = self.ivars().found.borrow().heights.top(n);
        self.scroll_to(top);
    }

    pub fn scroll_to(&self, y: f64) {
        self.scrollPoint(NSPoint::new(0.0, y));
    }

    pub fn rows(&self) -> usize {
        self.ivars().rows.borrow().len()
    }
}
