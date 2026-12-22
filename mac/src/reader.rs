//! The pane on the right: its bar of buttons, and the conversation under it. Our own engine lays the mails out and the pane draws them, so no
//! browser is needed, and the neighbours of the open mail are laid out before anybody asks for them.
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use engine::changes::Action;
use engine::page::layout::Sizes;
use engine::place::Folder;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSScrollView, NSView};
use objc2_foundation::NSRect;

use crate::composer::{self, Start};
use crate::draw::{rect, themed};
use crate::pages::Pages;
use crate::paper::{BASE, Paper};
use crate::pictures::Pictures;
use crate::settings;
use crate::tiles;
use crate::touch::{Touch, fade};

const BAR: f64 = 40.0;
/// So long the window waits for a page before it shows the head of the mail without it. Nearly every page takes less than one.
const PATIENCE: Duration = Duration::from_millis(12);

/// The middle of each button on the bar, from the right: spam, unread, trash, more and a window of its own.
const BUTTONS: [f64; 5] = [237.0, 187.0, 137.0, 87.0, 36.0];

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailReaderBar"]
    #[ivars = Touch]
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
                    for (n, (from_right, icon)) in BUTTONS.into_iter().zip(icons).enumerate() {
                        self.ivars().draw(pen, t, n, rect(wide - from_right - 16.0, 4.0, 32.0, 32.0), 8.0);
                        pen.icon(icon, wide - from_right - 12.0, 8.0, 24.0, &t.light);
                    }
                    pen.fill(rect(wide - 62.0, 5.0, 1.0, 30.0), &t.line);
                });
            });
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.ivars().over(self, self.at(event));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().over(self, None);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().down(self, self.at(event));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let button = self.ivars().up(self, self.at(event));
            crate::with_window(|w| {
                let Some(mail) = w.reader.open.get() else { return };
                match button {
                    // In Spam the same button says that it is none.
                    Some(0) => w.act(mail, if w.place.get().folder == Folder::Spam { Action::Inbox } else { Action::Spam }),
                    Some(1) => w.act(mail, Action::Unread),
                    Some(2) => w.act(mail, Action::Trash),
                    _ => {}
                }
            });
        }
    }
);

impl Bar {
    fn at(&self, event: &NSEvent) -> Option<usize> {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        let from_right = self.bounds().size.width - at.x;
        BUTTONS.iter().position(|middle| (middle - from_right).abs() <= 18.0).filter(|_| (0.0..BAR).contains(&at.y))
    }
}

pub struct Reader {
    pub bar: Retained<Bar>,
    pub scroll: Retained<NSScrollView>,
    pub paper: Retained<Paper>,
    pub pictures: Pictures,
    pages: Pages,
    open: Cell<Option<u32>>,
    /// The width that the pages on the paper were laid out for.
    room: Cell<f32>,
    /// With how many pictures each page was asked for last.
    asked: RefCell<HashMap<u32, usize>>,
}

impl Reader {
    pub fn new(mtm: MainThreadMarker, area: NSRect, data: PathBuf) -> Self {
        let (x, y, wide) = (area.origin.x, area.origin.y, area.size.width);
        // SAFETY: the usual way to make a view.
        let bar: Retained<Bar> = unsafe { msg_send![super(Bar::alloc(mtm).set_ivars(Touch::default())), initWithFrame: rect(x, y, wide, BAR)] };
        Touch::watch(&bar);
        bar.setHidden(true);
        let (scroll, paper) = Paper::new(mtm, rect(x, y + BAR, wide, area.size.height - BAR));
        let room = Cell::new(paper.room());
        Self { bar, scroll, paper, pictures: Pictures::new(data), pages: Pages::new(), open: Cell::new(None), room, asked: RefCell::default() }
    }

    pub fn open(&self, mail: u32) {
        self.bar.setHidden(false);
        self.open.set(Some(mail));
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
        let mut on = false;
        for mail in self.pages.collect(wait) {
            if let Some(page) = self.pages.get(mail, self.room.get()) {
                on |= self.paper.take(mail, page);
            }
        }
        on
    }

    /// A page was laid out on the other thread.
    pub fn laid(&self) {
        if self.collect(None) {
            fade(&self.paper);
            self.paper.place(false);
            self.settle();
        }
    }

    /// Asks for the pictures of the open mails, and lays a mail out again once more of their sizes are known. Says whether it did.
    fn settle(&self) -> Option<u32> {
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

    /// Some pictures have come.
    pub fn pictured(&self) {
        if let Some(mail) = self.settle()
            && self.collect(Some((mail, PATIENCE)))
        {
            self.paper.place(false);
        }
        fade(&self.paper);
        composer::pictured();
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
        crate::measure::painted(mail);
        if self.open.get() == Some(mail) {
            if settings::with(|settings| settings.mark_as_read_delay) >= 0 {
                crate::with_mails(|mails| mails.act(mail, Action::Read));
            }
            crate::with_window(|w| w.list.neighbours().into_iter().for_each(|mail| self.prepare(mail)));
        }
    }

    /// Starts an answer to a mail, or hands it on.
    pub fn answer(&self, mail: u32, forward: bool) {
        composer::open(if forward { Start::Forward(mail) } else { Start::Answer(mail, settings::with(|settings| settings.reply_all)) });
    }

    /// The window is out of sight for a while, or back in it.
    pub fn rest(&self) {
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
