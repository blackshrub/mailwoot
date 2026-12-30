//! The pane on the right: the conversation. Our own engine lays the mails out and the pane draws them, so no
//! browser is needed, and the neighbours of the open mail are laid out before anybody asks for them.
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use engine::changes::Action;
use engine::page::layout::Sizes;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAnimatablePropertyContainer, NSAutoresizingMaskOptions as Fit, NSBackingStoreType, NSScrollView, NSView, NSWindow, NSWindowOrderingMode, NSWindowStyleMask};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::composer::{self, Start};
use crate::draw::rect;
use crate::find::{self, Finder};
use crate::header::Header;
use crate::measure::part;
use crate::panes;
use crate::pages::Pages;
use crate::paper::{BASE, Paper};
use crate::pictures::Pictures;
use crate::settings;
use crate::stack::Stack;
use crate::touch::{come, fade, glide};

/// So long the window waits for a page before it shows the head of the mail without it. Nearly every page takes less than one.
const PATIENCE: Duration = Duration::from_millis(12);

pub struct Reader {
    pub scroll: Retained<NSScrollView>,
    pub paper: Retained<Paper>,
    /// One set for all readers, so that a mail that opens in a window of its own is laid out already.
    pub pictures: Rc<Pictures>,
    pages: Rc<Pages>,
    /// The window of its own, if this is not the pane beside the list.
    window: Option<Retained<NSWindow>>,
    /// The toolbar of that window. The one of the window with the list belongs to that window.
    header: Option<Retained<Header>>,
    finder: RefCell<Option<Retained<Finder>>>,
    /// What the finder stands on in the window.
    under: RefCell<Option<Retained<NSView>>>,
    stack: RefCell<Option<Retained<Stack>>>,
    open: Cell<Option<u32>>,
    /// Nothing is on the paper, and that is drawn already.
    empty: Cell<bool>,
    /// Its mails in Trash and Spam show as well.
    all: Cell<bool>,
    /// The width that the pages on the paper were laid out for.
    room: Cell<f32>,
    /// With how many pictures each page was asked for last.
    asked: RefCell<HashMap<u32, usize>>,
    /// Mails whose first picture was looked at, to know whose logo it is.
    seen_logo: RefCell<HashSet<u32>>,
}

thread_local! {
    /// The windows with one conversation each.
    static POPPED: RefCell<Vec<Rc<Reader>>> = const { RefCell::new(vec![]) };
}

/// Every reader: the pane beside the list, and the windows of their own.
pub fn all() -> Vec<Rc<Reader>> {
    let mut all = POPPED.with_borrow(Vec::clone);
    crate::with_window(|w| all.insert(0, w.reader.clone()));
    all
}

/// The names of all pictures that some window shows.
fn seen() -> HashSet<String> {
    let mut seen = composer::seen();
    seen.extend(crate::prefs::seen_pictures());
    for reader in all() {
        for (mail, _) in reader.paper.opened() {
            seen.extend(reader.paper.page(mail).iter().flat_map(|page| page.pictures(mail).iter().cloned()));
        }
    }
    seen
}

/// The reader that a view belongs to.
pub fn of(view: &NSView, f: impl FnOnce(&Reader)) {
    if let Some(reader) = all().into_iter().find(|reader| view.isDescendantOf(&reader.paper) || reader.finder.borrow().as_ref().is_some_and(|finder| view.isDescendantOf(finder))) {
        f(&reader);
    }
}

fn popped_front() -> Option<Rc<Reader>> {
    POPPED.with_borrow(|all| all.iter().find(|reader| reader.window.as_ref().is_some_and(|window| window.isKeyWindow())).cloned())
}

/// The mail that is open in this window.
pub fn open_in(window: &NSWindow) -> Option<u32> {
    all().iter().find(|reader| reader.paper.window().is_some_and(|own| std::ptr::eq(&*own, window)))?.open.get()
}

/// The mail in the window in front, if that one has a conversation of its own.
pub fn front() -> Option<u32> {
    popped_front()?.open.get()
}

/// The reader that the person looks at.
pub fn with_front(f: impl FnOnce(&Reader)) {
    match popped_front() {
        Some(reader) => f(&reader),
        None => crate::with_window(|w| f(&w.reader)),
    }
}

pub fn is_popped() -> bool {
    POPPED.with_borrow(|all| !all.is_empty())
}

/// Shows a conversation in a window of its own.
pub fn popout(mail: u32) {
    if let Some(there) = POPPED.with_borrow(|all| all.iter().find(|reader| reader.open.get() == Some(mail)).cloned()) {
        return there.window.iter().for_each(|window| window.makeKeyAndOrderFront(None));
    }
    let (mut made, mut subject, mut draft) = (None, String::new(), false);
    crate::with_mails(|mails| if let Some((_, words, _)) = mails.brief(mail) {
        (subject, draft) = (words, mails.is_draft(mail));
    });
    if draft {
        return composer::open(Start::Draft(mail));
    }
    crate::with_window(|w| {
        let mtm = w.window.mtm();
        let others = POPPED.with_borrow(Vec::len) as f64 * 24.0;
        let around = w.window.frame();
        let (wide, high) = (around.size.width.min(860.0), around.size.height.min(760.0));
        let area = rect(around.origin.x + (around.size.width - wide) / 2.0 + others, around.origin.y + (around.size.height - high) / 2.0 - others, wide, high);
        let how = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable | NSWindowStyleMask::Resizable;
        // SAFETY: the usual way to make a window. `POPPED` holds it until it is closed, so AppKit may not release it as well.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), area, how, NSBackingStoreType::Buffered, false);
            window.setReleasedWhenClosed(false);
            window
        };
        window.setTitle(&NSString::from_str(if subject.is_empty() { "(No Subject)" } else { &subject }));
        window.setMinSize(NSSize::new(480.0, 320.0));
        let root = crate::root(mtm, wide, high);
        window.setContentView(Some(&root));
        let reader = Rc::new(Reader::beside(mtm, rect(0.0, 0.0, wide, high), w.reader.pictures.clone(), w.reader.pages.clone(), Some(window)));
        reader.scroll.setAutoresizingMask(Fit::ViewWidthSizable | Fit::ViewHeightSizable);
        // The toolbar has taken its part of the window by now.
        reader.scroll.setFrame(root.bounds());
        root.addSubview(&reader.scroll);
        made = Some(reader);
    });
    let Some(reader) = made else { return };
    // Known before it opens anything, because its paper asks for its reader.
    POPPED.with_borrow_mut(|all| all.push(reader.clone()));
    reader.open(mail);
    if let Some(window) = &reader.window {
        window.makeFirstResponder(Some(&reader.paper));
        window.makeKeyAndOrderFront(None);
    }
}

/// A window was closed. If it was one of these, it goes.
pub fn closed(window: &NSWindow) {
    let gone = POPPED.with_borrow_mut(|all| all.iter().position(|reader| reader.window.as_deref().is_some_and(|own| std::ptr::eq(own, window))).map(|n| all.remove(n)));
    // Its views may still be at work in the call that closed it.
    if let Some(gone) = gone {
        let gone = dispatch2::MainThreadBound::new(gone, MainThreadMarker::new().expect("windows live on the main thread"));
        dispatch2::DispatchQueue::main().exec_async(move || drop(gone));
    }
}

/// These conversations have left their place, so nobody needs their windows any more.
pub fn gone(mails: &[u32]) {
    let open: Vec<_> = POPPED.with_borrow(|all| all.iter().filter(|reader| reader.open.get().is_some_and(|mail| mails.contains(&mail))).filter_map(|reader| reader.window.clone()).collect());
    open.iter().for_each(|window| window.close());
}

/// A page was laid out on the other thread.
pub fn laid() {
    crate::with_window(|w| _ = w.reader.pages.collect(None));
    all().iter().for_each(|reader| reader.renew());
}

/// Some pictures have come.
pub fn pictured() {
    all().iter().for_each(|reader| reader.pictured());
    composer::pictured();
    crate::prefs::pictured();
}

/// Whether only the first words of this mail are on this Mac.
fn is_missing(mail: u32) -> bool {
    let mut missing = false;
    crate::with_mails(|mails| missing = mails.missing(mail).is_some());
    missing
}

fn fetch(mail: u32) {
    crate::later(400, || all().iter().for_each(|reader| reader.paper.slow()));
    crate::with_mails(|mails| mails.fetch(mail, || all().iter().for_each(|reader| reader.relabel())));
}

impl Reader {
    pub fn new(mtm: MainThreadMarker, area: NSRect, data: PathBuf) -> Self {
        crate::faces::open(&data);
        Self::beside(mtm, area, Rc::new(Pictures::new(data)), Rc::new(Pages::new()), None)
    }

    fn beside(mtm: MainThreadMarker, area: NSRect, pictures: Rc<Pictures>, pages: Rc<Pages>, window: Option<Retained<NSWindow>>) -> Self {
        let header = window.as_deref().map(|window| Header::new(window, None));
        let (scroll, paper) = Paper::new(mtm, area);
        panes::enlarge(&scroll);
        let room = Cell::new(paper.room());
        Self { scroll, paper, pictures, pages, window, header, finder: RefCell::default(), under: RefCell::default(), stack: RefCell::default(), open: Cell::new(None), empty: Cell::new(false), all: Cell::new(false), room, asked: RefCell::default(), seen_logo: RefCell::default() }
    }

    /// The buttons of the toolbar need a conversation to work on.
    fn has_mail(&self, open: bool) {
        match &self.header {
            Some(header) => header.opened(open),
            None => crate::with_window(|w| w.header.opened(open)),
        }
    }

    pub fn open(&self, mail: u32) {
        part("toolbar", || self.has_mail(true));
        self.open.set(Some(mail));
        self.empty.set(false);
        self.stand();
        self.stop_seeking();
        self.pictures.retry();
        crate::with_mails(|mails| mails.fetch_again());
        self.show(mail, false);
        // After the mail is there, so that nothing empty shows in between.
        crate::subs::settle();
    }

    /// Puts the conversation of a mail on the paper. `all` brings the mails in Trash and Spam with it.
    pub fn show(&self, mail: u32, all: bool) {
        self.all.set(all);
        self.seen_logo.borrow_mut().clear();
        part("conversation", || crate::with_mails(|mails| self.paper.show(Some(mails.talk(mail, all)), Some(mail))));
        crate::files::let_go();
        self.bring(true);
    }

    /// Another list is on the screen: no mail is open, and its first one is likely to be next.
    pub fn close(&self, next: Option<u32>) {
        // While somebody types a search, every key brings another list. An empty pane stays as it is then.
        if !self.empty.replace(true) {
            self.clear();
        }
        self.has_mail(false);
        next.into_iter().for_each(|mail| self.prepare(mail));
    }

    fn clear(&self) {
        self.open.set(None);
        self.stop_seeking();
        self.paper.show(None, None);
        crate::files::let_go();
        self.paper.place(true);
        self.stand();
        self.pictures.retry();
        self.settle();
    }

    /// Where the mail lies over the list, it is only there while one is open. The panes go along with its toolbar.
    pub fn stand(&self) {
        if self.window.is_some() {
            return;
        }
        let away = panes::kind() == panes::Kind::Off && self.open.get().is_none();
        if self.scroll.isHidden() != away {
            self.scroll.setHidden(away);
        }
        crate::with_window(|w| {
            w.header.place();
            w.veil();
        });
    }

    /// Fills the open mails with their pages, after one more was opened.
    pub fn fill(&self) {
        self.bring(false);
    }

    fn bring(&self, start: bool) {
        // The window may have got another width before anybody could tell this reader, as it does when it opens as the person left it.
        self.room.set(self.paper.room());
        let opened = self.paper.opened();
        part("page", || {
            for (n, (mail, _)) in opened.iter().enumerate() {
                match self.pages.get(*mail, self.room.get()) {
                    Some(page) => _ = self.paper.take(*mail, page),
                    None if is_missing(*mail) => fetch(*mail),
                    None => self.ask(*mail, Sizes::default(), n == 0),
                }
            }
            if let Some((newest, _)) = opened.first()
                && !is_missing(*newest)
                && self.pages.get(*newest, self.room.get()).is_none()
            {
                self.collect(Some((*newest, PATIENCE)));
            }
            // The page that was laid out right here has to go on the paper too.
            self.collect(None);
        });
        part("place", || self.paper.place(start));
        part("pictures", || self.settle());
    }

    fn ask(&self, mail: u32, sizes: Sizes, now: bool) {
        self.asked.borrow_mut().insert(mail, sizes.len());
        crate::with_mails(|mails| {
            let handed = mails.brief(mail).is_some_and(|(_, subject, _)| ["fw:", "fwd:"].iter().any(|start| subject.trim_start().get(..start.len()).is_some_and(|had| had.eq_ignore_ascii_case(start))));
            self.pages.ask(mail, format!("<!doctype html>{BASE}{}", mails.body(mail)), self.room.get(), sizes, !handed, now);
        });
    }

    /// Shows the older mail under a mail, or leaves it out again.
    pub fn turn_older(&self, mail: u32) {
        let Some((page, folded)) = self.paper.page(mail).and_then(|page| Some((page.clone(), page.scene.older?))) else { return };
        self.pages.turn(mail, folded);
        self.ask(mail, self.pictures.sizes(mail, &page.scene.pictures), false);
        self.collect(Some((mail, PATIENCE)));
        self.paper.place(false);
        self.settle();
    }

    /// Lays a mail out that nobody has asked for yet. Its pictures stay away until then, because fetching them tells the sender.
    fn prepare(&self, mail: u32) {
        self.room.set(self.paper.room());
        if is_missing(mail) {
            fetch(mail);
        } else if self.pages.get(mail, self.room.get()).is_none() {
            self.ask(mail, Sizes::default(), false);
        }
    }

    /// Takes the pages that are ready. Says whether one of them is on the paper.
    fn collect(&self, wait: Option<(u32, Duration)>) -> bool {
        self.pages.collect(wait);
        let mut on = false;
        for (mail, _) in self.paper.opened() {
            // Another reader may have taken it from the thread, so what counts is whether it is another page than the one on the paper.
            let old = self.paper.page(mail);
            if let Some(page) = self.pages.get(mail, self.room.get()).filter(|page| old.is_none_or(|old| !Arc::ptr_eq(&old.scene, &page.scene))) {
                on |= self.paper.take(mail, page);
            }
        }
        on
    }

    /// Puts on the paper what was laid out for it.
    fn renew(&self) {
        if self.collect(None) {
            fade(&self.paper);
            self.paper.place(false);
            self.settle();
        }
    }

    /// Asks for the pictures of the open mails, and lays a mail out again once more of their sizes are known. Says whether it did.
    pub fn settle(&self) -> Option<u32> {
        let (mut again, mut warned) = (None, false);
        for (mail, outside) in self.paper.opened() {
            let Some(page) = self.paper.page(mail).filter(|page| !page.scene.unsure) else { continue };
            self.pictures.fetch(mail, &page.scene.pictures, outside);
            let sizes = self.pictures.sizes(mail, &page.scene.pictures);
            if self.asked.borrow().get(&mail).is_none_or(|known| *known < sizes.len()) {
                self.ask(mail, sizes, false);
                again = Some(mail);
            }
            if !self.seen_logo.borrow().contains(&mail) && let Some(print) = self.pictures.first(mail, &page.scene.pictures) {
                self.seen_logo.borrow_mut().insert(mail);
                let mut warning = None;
                crate::with_mails(|mails| warning = mails.wears(mail, print));
                warned |= warning.is_some_and(|warning| self.paper.warn(mail, warning));
            }
        }
        if warned {
            fade(&self.paper);
            self.paper.place(false);
        }
        self.pictures.tidy(&seen());
        again
    }

    fn pictured(&self) {
        if let Some(mail) = self.settle()
            && self.collect(Some((mail, PATIENCE)))
        {
            self.paper.place(false);
        }
        fade(&self.paper);
        self.paper.play();
    }

    /// The pane has another width.
    pub fn resized(&self) {
        if self.room.replace(self.paper.room()) == self.paper.room() {
            // On paper the text keeps its width, but its column stands in the middle, so everything beside and under it moves.
            return self.paper.place(false);
        }
        let opened = self.paper.opened();
        for (mail, _) in &opened {
            let sizes = self.paper.page(*mail).map(|page| self.pictures.sizes(*mail, &page.scene.pictures)).unwrap_or_default();
            self.ask(*mail, sizes, false);
        }
        if let Some((newest, _)) = opened.first() {
            self.collect(Some((*newest, PATIENCE)));
        }
        self.paper.place(false);
    }

    /// The mail is on the screen. With `first` it was not there before, and counts as read now. With `whole` its text is there too, and there is time to lay
    /// out the ones above and below it.
    pub fn painted(&self, mail: u32, first: bool, whole: bool) {
        if whole && self.window.is_none() {
            crate::measure::painted(mail);
        }
        if self.open.get() != Some(mail) {
            return;
        }
        if first {
            match settings::with(|settings| settings.mark_as_read_delay) {
                0 => crate::with_mails(|mails| mails.act(&[mail], Action::Read)),
                1.. => self.read_later(mail),
                _ => {}
            }
        }
        if whole && self.window.is_none() {
            crate::with_window(|w| w.list.neighbours().into_iter().for_each(|mail| self.prepare(mail)));
        }
    }

    /// The person is back at the window, and sees what came into the open conversation meanwhile.
    pub fn back(&self) {
        if let Some(mail) = self.paper.is_back() {
            self.painted(mail, true, false);
        }
    }

    /// The person wants a mail to count as read only after a while, if it is still open then.
    fn read_later(&self, mail: u32) {
        let wait = Duration::from_millis(settings::with(|settings| settings.mark_as_read_delay).unsigned_abs());
        let _ = dispatch2::DispatchQueue::main().after(dispatch2::DispatchTime::try_from(wait).unwrap_or(dispatch2::DispatchTime::NOW), move || {
            if all().iter().any(|reader| reader.open.get() == Some(mail)) {
                crate::with_mails(|mails| mails.act(&[mail], Action::Read));
            }
        });
    }

    /// The mail that is open.
    pub fn opened(&self) -> Option<u32> {
        self.open.get()
    }

    /// Asks once more for the text that did not come.
    pub fn fetch_again(&self) {
        crate::with_mails(|mails| mails.fetch_again());
        self.relabel();
    }

    /// The open conversation may have other labels now, or an answer that came or was sent.
    pub fn relabel(&self) {
        let Some(mail) = self.open.get() else { return };
        let (mut other, asked) = (false, self.paper.asks_who());
        crate::with_mails(|mails| {
            let talk = mails.talk(mail, self.all.get());
            other = !talk.mails.is_empty() && !self.paper.has(&talk);
            if other { self.paper.renew(talk) } else { self.paper.relabel(talk.tags) }
        });
        match asked {
            // Who was in Cc is known now, so the open card gets another height.
            Some(fold) if other => self.paper.unfold(fold, || self.bring(false)),
            _ if other => {
                fade(&self.paper);
                self.bring(false);
            }
            _ => {}
        }
    }

    /// `mail` goes, and another one of the same conversation stands for it from now on.
    pub fn stand_for(&self, mail: u32, other: u32) {
        if self.open.get() == Some(mail) {
            self.open.set(Some(other));
            self.paper.stand_for(other);
        }
    }

    /// Neither a mail nor something about picked ones stands in the pane.
    pub fn is_free(&self) -> bool {
        self.open.get().is_none() && self.stack.borrow().is_none()
    }

    /// So many conversations are picked in the list.
    pub fn picked(&self, count: usize) {
        self.count(count);
        crate::subs::settle();
    }

    fn count(&self, count: usize) {
        if count > 0 && self.window.is_none() && panes::kind() == panes::Kind::Off {
            // The list has all the room, and the person goes on picking in it. The toolbar says how many there are.
            crate::with_window(|w| w.tell());
            return self.has_mail(true);
        }
        if count == 0 {
            if let Some(stack) = self.stack.take() {
                stack.removeFromSuperview();
                self.has_mail(self.open.get().is_some());
            }
            return;
        }
        // SAFETY: the pane has been in its window since it was made.
        let Some(root) = (unsafe { self.scroll.superview() }) else { return };
        let stack = self.stack.borrow_mut().get_or_insert_with(|| {
            let stack = Stack::new(self.scroll.mtm(), self.scroll.frame());
            root.addSubview_positioned_relativeTo(&stack, objc2_app_kit::NSWindowOrderingMode::Above, Some(&self.scroll));
            come(&stack);
            stack
        }).clone();
        crate::with_window(|w| stack.show(count, &w.list.meant()));
        self.has_mail(true);
    }

    /// Opens the field that looks for words in the conversation.
    pub fn find(&self) {
        // SAFETY: the pane has been in its window since it was made.
        let Some(root) = (unsafe { self.scroll.superview() }).filter(|_| self.open.get().is_some()) else { return };
        let finder = self.finder.borrow_mut().get_or_insert_with(|| {
            let (mtm, wide) = (self.scroll.mtm(), root.bounds().size.width);
            let finder = Finder::new(mtm, NSPoint::new(wide - find::WIDE - 16.0, 4.0));
            let strip = find::Strip::new(mtm, wide);
            strip.addSubview(&crate::glass::under(&finder));
            root.addSubview_positioned_relativeTo(&strip, NSWindowOrderingMode::Below, Some(&self.scroll));
            self.under.replace(Some(strip.into_super()));
            self.lower(find::ROOM, || ());
            finder
        }).clone();
        self.paper.open_all();
        // What the later mails quote stands in the ones before them. Only what the first one quotes is nowhere else.
        if let Some((first, _)) = self.paper.opened().last() {
            self.pages.turn(*first, true);
        }
        self.fill();
        finder.focus();
        finder.says(self.paper.seek(&finder.typed()));
    }

    pub fn seek(&self, words: &str) {
        let found = self.paper.seek(words);
        if let Some(finder) = &*self.finder.borrow() {
            finder.says(found);
        }
    }

    pub fn seek_next(&self, by: isize) {
        let found = self.paper.seek_next(by);
        if let Some(finder) = &*self.finder.borrow() {
            finder.says(found);
        }
    }

    /// The mail goes down from the upper edge of its pane, or back up to it. What stands under it comes out, and is covered again.
    fn lower(&self, by: f64, then: impl Fn() + 'static) {
        // SAFETY: the pane has been in its window since it was made.
        let Some(pane) = (unsafe { self.scroll.superview() }).map(|root| root.bounds()) else { return then() };
        let (scroll, to) = (self.scroll.clone(), NSRect::new(NSPoint::new(0.0, by), NSSize::new(pane.size.width, pane.size.height - by)));
        glide(if by > 0.0 { 0.15 } else { 0.12 }, move || scroll.animator().setFrame(to), then);
    }

    pub fn stop_seeking(&self) {
        let Some(under) = self.under.take() else { return };
        self.finder.take();
        self.paper.seek("");
        self.lower(0.0, move || under.removeFromSuperview());
        if let Some(window) = self.paper.window() {
            window.makeFirstResponder(Some(&self.paper));
        }
    }

    /// Everything looks different now.
    pub fn redress(&self) {
        self.paper.redress();
        if let Some(stack) = &*self.stack.borrow() {
            stack.setNeedsDisplay(true);
        }
        if let Some(mail) = self.open.get() {
            self.show(mail, false);
        }
    }

    /// Closes the window, if it has one of its own.
    pub fn close_window(&self) -> bool {
        self.window.iter().for_each(|window| window.performClose(None));
        self.window.is_some()
    }

    /// The window is out of sight for a while, or back in it.
    pub fn rest(&self) {
        // Other windows show pictures from the same store.
        if is_popped() || composer::busy() {
            return;
        }
        self.pages.rest();
        self.pictures.rest();
        self.paper.play();
    }

    /// For trials: so far down the mail, and up again from its end.
    pub fn scroll_to(&self, y: f64) {
        let end = (self.paper.frame().size.height - crate::panes::seen(&self.scroll).height).max(1.0);
        let turn = y % (2.0 * end);
        self.paper.scrollPoint(objc2_foundation::NSPoint::new(0.0, if turn > end { 2.0 * end - turn } else { turn }));
    }

    pub fn ahead(&self) {
        self.paper.ahead();
    }

    pub fn wake(&self) {
        self.settle();
    }

    pub fn web_height(&self, high: f64) {
        self.paper.web_height(high);
    }
}
