//! The pane on the right: its bar of buttons, and the conversation under it. Our own engine lays the mails out and the pane draws them, so no
//! browser is needed, and the neighbours of the open mail are laid out before anybody asks for them.
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use engine::changes::Action;
use engine::page::layout::Sizes;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions as Fit, NSBackingStoreType, NSEvent, NSScrollView, NSView, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::composer::{self, Start};
use crate::deed::{self, Deed};
use crate::draw::{rect, themed};
use crate::find::{self, Finder};
use crate::pages::Pages;
use crate::paper::{BASE, Paper};
use crate::pictures::Pictures;
use crate::settings;
use crate::stack::Stack;
use crate::tiles;
use crate::touch::{Touch, fade};

const BAR: f64 = 40.0;
/// So long the window waits for a page before it shows the head of the mail without it. Nearly every page takes less than one.
const PATIENCE: Duration = Duration::from_millis(12);

/// The middle of each button on the bar, from the right: spam, unread, trash, more and a window of its own.
const BUTTONS: [f64; 5] = [237.0, 187.0, 137.0, 87.0, 36.0];
const HINTS: [&str; 5] = ["Mark as Spam", "Mark as Unread", "Trash", "More", "Open in New Window"];

#[derive(Default)]
pub struct BarState {
    touch: Touch,
    /// It stands in a window of its own, which cannot be opened once more.
    popped: bool,
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailReaderBar"]
    #[ivars = BarState]
    pub struct Bar;

    impl Bar {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn wants_layer(&self) -> bool {
            true
        }

        #[unsafe(method(updateLayer))]
        fn update_layer(&self) {
            tiles::show(self, self.bounds(), true, &|pen, _| {
                let wide = self.bounds().size.width;
                themed(|t| {
                    pen.fill(self.bounds(), &t.white);
                    let icons = [&t.icons.spam, &t.icons.unread, &t.icons.trash, &t.icons.more, &t.icons.popout];
                    for (n, (from_right, icon)) in BUTTONS.into_iter().zip(icons).enumerate().take(self.count()) {
                        self.ivars().touch.draw(pen, t, n, rect(wide - from_right - 16.0, 4.0, 32.0, 32.0), 8.0);
                        pen.icon(icon, wide - from_right - 12.0, 8.0, 24.0, &t.light);
                    }
                    if !self.ivars().popped {
                        pen.fill(rect(wide - 62.0, 5.0, 1.0, 30.0), &t.line);
                    }
                });
            });
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            let at = self.at(event);
            self.ivars().touch.over(self, at);
            self.setToolTip(at.map(|at| NSString::from_str(HINTS[at])).as_deref());
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().touch.over(self, None);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().touch.down(self, self.at(event));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let button = self.ivars().touch.up(self, self.at(event));
            let mut open = None;
            of(self, |reader| open = reader.open.get());
            let (Some(button), Some(mail)) = (button, open) else { return };
            // In Spam and in Trash the same button takes it out again.
            match button {
                0 => deed::run(Deed::Spam, &[mail]),
                1 => deed::run(Deed::Read, &[mail]),
                2 => deed::run(Deed::Trash, &[mail]),
                3 => {
                    let menu = deed::menu(self.mtm(), &[mail], true);
                    let foot = NSPoint::new(self.bounds().size.width - BUTTONS[3] - 16.0, BAR);
                    menu.popUpMenuPositioningItem_atLocation_inView(None, foot, Some(self));
                }
                _ => popout(mail),
            }
        }
    }
);

impl Bar {
    fn count(&self) -> usize {
        BUTTONS.len() - usize::from(self.ivars().popped)
    }

    fn at(&self, event: &NSEvent) -> Option<usize> {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        let from_right = self.bounds().size.width - at.x;
        BUTTONS.iter().position(|middle| (middle - from_right).abs() <= 18.0).filter(|at_| (0.0..BAR).contains(&at.y) && *at_ < self.count())
    }
}

pub struct Reader {
    pub bar: Retained<Bar>,
    pub scroll: Retained<NSScrollView>,
    pub paper: Retained<Paper>,
    /// One set for all readers, so that a mail that opens in a window of its own is laid out already.
    pub pictures: Rc<Pictures>,
    pages: Rc<Pages>,
    /// The window of its own, if this is not the pane beside the list.
    window: Option<Retained<NSWindow>>,
    finder: RefCell<Option<Retained<Finder>>>,
    stack: RefCell<Option<Retained<Stack>>>,
    open: Cell<Option<u32>>,
    /// The width that the pages on the paper were laid out for.
    room: Cell<f32>,
    /// With how many pictures each page was asked for last.
    asked: RefCell<HashMap<u32, usize>>,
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

/// The reader that a view belongs to.
pub fn of(view: &NSView, f: impl FnOnce(&Reader)) {
    if let Some(reader) = all().into_iter().find(|reader| view.isDescendantOf(&reader.paper) || view.isDescendantOf(&reader.bar) || reader.finder.borrow().as_ref().is_some_and(|finder| view.isDescendantOf(finder))) {
        f(&reader);
    }
}

fn popped_front() -> Option<Rc<Reader>> {
    POPPED.with_borrow(|all| all.iter().find(|reader| reader.window.as_ref().is_some_and(|window| window.isKeyWindow())).cloned())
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
        reader.bar.setAutoresizingMask(Fit::ViewWidthSizable);
        reader.scroll.setAutoresizingMask(Fit::ViewWidthSizable | Fit::ViewHeightSizable);
        root.addSubview(&reader.bar);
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
}

impl Reader {
    pub fn new(mtm: MainThreadMarker, area: NSRect, data: PathBuf) -> Self {
        Self::beside(mtm, area, Rc::new(Pictures::new(data)), Rc::new(Pages::new()), None)
    }

    fn beside(mtm: MainThreadMarker, area: NSRect, pictures: Rc<Pictures>, pages: Rc<Pages>, window: Option<Retained<NSWindow>>) -> Self {
        let (x, y, wide) = (area.origin.x, area.origin.y, area.size.width);
        // SAFETY: the usual way to make a view.
        let bar: Retained<Bar> = unsafe { msg_send![super(Bar::alloc(mtm).set_ivars(BarState { popped: window.is_some(), touch: Touch::default() })), initWithFrame: rect(x, y, wide, BAR)] };
        Touch::watch(&bar);
        bar.setHidden(true);
        let (scroll, paper) = Paper::new(mtm, rect(x, y + BAR, wide, area.size.height - BAR));
        let room = Cell::new(paper.room());
        Self { bar, scroll, paper, pictures, pages, window, finder: RefCell::default(), stack: RefCell::default(), open: Cell::new(None), room, asked: RefCell::default() }
    }

    pub fn open(&self, mail: u32) {
        self.bar.setHidden(false);
        self.open.set(Some(mail));
        self.stop_seeking();
        self.pictures.retry();
        self.show(mail, false);
    }

    /// Puts the conversation of a mail on the paper. `all` brings the mails in Trash and Spam with it.
    pub fn show(&self, mail: u32, all: bool) {
        crate::with_mails(|mails| self.paper.show(Some(mails.talk(mail, all)), Some(mail)));
        self.bring(true);
    }

    /// Another list is on the screen: no mail is open, and its first one is likely to be next.
    pub fn close(&self, next: Option<u32>) {
        self.open.set(None);
        self.stop_seeking();
        self.bar.setHidden(true);
        self.paper.show(None, None);
        self.paper.place(true);
        next.into_iter().for_each(|mail| self.prepare(mail));
    }

    /// Fills the open mails with their pages, after one more was opened.
    pub fn fill(&self) {
        self.bring(false);
    }

    fn bring(&self, start: bool) {
        let opened = self.paper.opened();
        for (mail, _) in &opened {
            match self.pages.get(*mail, self.room.get()) {
                Some(page) => { self.paper.take(*mail, page); }
                None => self.ask(*mail, Sizes::default()),
            }
        }
        if let Some((newest, _)) = opened.first()
            && self.pages.get(*newest, self.room.get()).is_none()
        {
            self.collect(Some((*newest, PATIENCE)));
        }
        self.paper.place(start);
        self.settle();
    }

    fn ask(&self, mail: u32, sizes: Sizes) {
        self.asked.borrow_mut().insert(mail, sizes.len());
        crate::with_mails(|mails| self.pages.ask(mail, format!("<!doctype html>{BASE}{}", mails.body(mail)), self.room.get(), sizes));
    }

    /// Lays a mail out that nobody has asked for yet. Its pictures stay away until then, because fetching them tells the sender.
    fn prepare(&self, mail: u32) {
        if self.pages.get(mail, self.room.get()).is_none() {
            self.ask(mail, Sizes::default());
        }
    }

    /// Takes the pages that are ready. Says whether one of them is on the paper.
    fn collect(&self, wait: Option<(u32, Duration)>) -> bool {
        self.pages.collect(wait);
        let mut on = false;
        for (mail, _) in self.paper.opened() {
            // Another reader may have taken it from the thread, so what counts is whether it is another page than the one on the paper.
            let old = self.paper.page(mail);
            if let Some(page) = self.pages.get(mail, self.room.get()).filter(|page| old.is_none_or(|old| !Rc::ptr_eq(&old.scene, &page.scene))) {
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
        let mut again = None;
        for (mail, outside) in self.paper.opened() {
            let Some(page) = self.paper.page(mail).filter(|page| !page.scene.unsure) else { continue };
            self.pictures.fetch(mail, &page.scene.pictures, outside);
            let sizes = self.pictures.sizes(mail, &page.scene.pictures);
            if self.asked.borrow().get(&mail).is_none_or(|known| *known < sizes.len()) {
                self.ask(mail, sizes);
                again = Some(mail);
            }
        }
        again
    }

    fn pictured(&self) {
        if let Some(mail) = self.settle()
            && self.collect(Some((mail, PATIENCE)))
        {
            self.paper.place(false);
        }
        fade(&self.paper);
    }

    /// The pane has another width.
    pub fn resized(&self) {
        if self.room.replace(self.paper.room()) == self.paper.room() {
            return;
        }
        let opened = self.paper.opened();
        for (mail, _) in &opened {
            let sizes = self.paper.page(*mail).map(|page| self.pictures.sizes(*mail, &page.scene.pictures)).unwrap_or_default();
            self.ask(*mail, sizes);
        }
        if let Some((newest, _)) = opened.first() {
            self.collect(Some((*newest, PATIENCE)));
        }
        self.paper.place(false);
    }

    /// The mail is on the screen. Now there is time to lay out the ones above and below it.
    pub fn painted(&self, mail: u32) {
        if self.window.is_none() {
            crate::measure::painted(mail);
        }
        if self.open.get() == Some(mail) {
            match settings::with(|settings| settings.mark_as_read_delay) {
                0 => crate::with_mails(|mails| mails.act(&[mail], Action::Read)),
                1.. => self.read_later(mail),
                _ => {}
            }
            if self.window.is_some() {
                return;
            }
            crate::with_window(|w| w.list.neighbours().into_iter().for_each(|mail| self.prepare(mail)));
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

    /// The labels of the open conversation may be others now.
    pub fn relabel(&self) {
        if let Some(mail) = self.open.get() {
            crate::with_mails(|mails| self.paper.relabel(mails.tags(mail)));
        }
    }

    /// So many conversations are picked in the list.
    pub fn picked(&self, count: usize) {
        if count == 0 {
            if let Some(stack) = self.stack.take() {
                stack.removeFromSuperview();
            }
            return;
        }
        // SAFETY: the pane has been in its window since it was made.
        let Some(root) = (unsafe { self.bar.superview() }) else { return };
        let stack = self.stack.borrow_mut().get_or_insert_with(|| {
            let (bar, pane) = (self.bar.frame(), self.scroll.frame());
            let stack = Stack::new(self.bar.mtm(), rect(bar.origin.x, bar.origin.y, bar.size.width, bar.size.height + pane.size.height));
            root.addSubview_positioned_relativeTo(&stack, objc2_app_kit::NSWindowOrderingMode::Above, Some(&self.scroll));
            stack
        }).clone();
        crate::with_window(|w| stack.show(count, &w.list.meant()));
    }

    /// Opens the field that looks for words in the conversation.
    pub fn find(&self) {
        // SAFETY: the pane has been in its window since it was made.
        let Some(root) = (unsafe { self.bar.superview() }).filter(|_| self.open.get().is_some()) else { return };
        let finder = self.finder.borrow_mut().get_or_insert_with(|| {
            let pane = self.scroll.frame();
            let finder = Finder::new(self.bar.mtm(), NSPoint::new(pane.origin.x + pane.size.width - find::WIDE - 16.0, pane.origin.y + 4.0));
            root.addSubview(&finder);
            finder
        }).clone();
        self.paper.open_all();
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

    pub fn stop_seeking(&self) {
        let Some(finder) = self.finder.take() else { return };
        self.paper.seek("");
        finder.removeFromSuperview();
        if let Some(window) = self.paper.window() {
            window.makeFirstResponder(Some(&self.paper));
        }
    }

    /// Everything looks different now.
    pub fn redress(&self) {
        self.bar.setNeedsDisplay(true);
        self.paper.redress();
        if let Some(stack) = &*self.stack.borrow() {
            stack.setNeedsDisplay(true);
        }
        if let Some(mail) = self.open.get() {
            self.show(mail, false);
        }
    }

    /// Starts an answer to a mail, or hands it on.
    pub fn answer(&self, mail: u32, forward: bool) {
        composer::open(if forward { Start::Forward(mail) } else { Start::Answer(mail, settings::with(|settings| settings.reply_all)) });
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
    }

    /// For trials: so far down the mail, and up again from its end.
    pub fn scroll_to(&self, y: f64) {
        let end = (self.paper.frame().size.height - self.scroll.contentSize().height).max(1.0);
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
