//! Lays mails out: the short one that somebody waits for at once, and the rest on a thread of its own, so that no large mail holds up the window.
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};
use std::time::{Duration, Instant};

use dispatch2::DispatchQueue;
use engine::page::frame::Shade;
use engine::page::layout::Sizes;
use engine::page::older::{older, parted};
use engine::page::scene::Scene;
use engine::page::style::Color;
use engine::page::text::{Face, Fonts};
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGImage, CGImageAlphaInfo};
use objc2_core_text::CTLine;

use crate::letters;
use crate::pictures::key;

/// A line as Core Text draws it, or `None` when there is nothing to draw.
struct Shaped(Option<CFRetained<CTLine>>);

// SAFETY: a line never changes, and `Page::with_line` lets only one thread at a time use it, as Apple's Core Text guide asks.
unsafe impl Send for Shaped {}
// SAFETY: as above.
unsafe impl Sync for Shaped {}

/// A picture without a colour of its own.
pub struct Mask(pub CFRetained<CGImage>);

// SAFETY: Core Graphics never changes a picture once it is made, and any thread may draw it.
unsafe impl Send for Mask {}
// SAFETY: as above.
unsafe impl Sync for Mask {}

fn mask(shade: &Shade) -> Option<CFRetained<CGImage>> {
    let mut dots = shade.dots.clone();
    let space = CGColorSpace::new_device_gray();
    // SAFETY: the memory is as large as the numbers say and outlives the context. The picture made from it has a copy of its own.
    let to = unsafe { CGBitmapContextCreate(dots.as_mut_ptr().cast(), shade.wide, shade.high, 8, shade.wide, space.as_deref(), CGImageAlphaInfo::None.0) }?;
    CGBitmapContextCreateImage(Some(&to))
}

/// A mail that is laid out, with its lines as Core Text draws them. A line is made when it is first seen. Several threads may draw it at once.
pub struct Page {
    pub scene: Arc<Scene>,
    lines: Vec<RwLock<Option<Shaped>>>,
    /// Only a dark window asks for it.
    grounds: OnceLock<Vec<Option<Color>>>,
    pictures: OnceLock<Vec<String>>,
    shades: OnceLock<Vec<Option<Mask>>>,
}

impl Page {
    pub fn new(scene: impl Into<Arc<Scene>>) -> Self {
        let scene = scene.into();
        let lines = scene.runs.iter().map(|_| RwLock::new(None)).collect();
        Self { scene, lines, grounds: OnceLock::new(), pictures: OnceLock::new(), shades: OnceLock::new() }
    }

    /// The names of its pictures in the store. A page belongs to one mail.
    pub fn pictures(&self, mail: u32) -> &[String] {
        self.pictures.get_or_init(|| self.scene.pictures.iter().map(|address| key(mail, address)).collect())
    }

    /// The shadows of its boxes, as masks that a colour is painted through.
    pub fn shades(&self) -> &[Option<Mask>] {
        self.shades.get_or_init(|| self.scene.shades.iter().map(|shade| mask(shade).map(Mask)).collect())
    }

    /// What lies behind each item.
    pub fn grounds(&self) -> &[Option<Color>] {
        self.grounds.get_or_init(|| self.scene.grounds())
    }

    /// Does something with the line of a run, if it has one. Another thread that wants the same line waits for that long.
    pub fn with_line<R>(&self, run: usize, f: impl FnOnce(&CTLine) -> R) -> Option<R> {
        // It locks for writing also to read, because a line belongs to one thread at a time.
        let mut line = self.lines[run].write().unwrap_or_else(PoisonError::into_inner);
        let shaped = line.get_or_insert_with(|| {
            let one = &self.scene.runs[run];
            Shaped(letters::line(Face { family: one.family, bold: one.bold, italic: one.italic, size: one.size }, self.scene.words(run), one.spacing))
        });
        shaped.0.as_deref().map(f)
    }
}

struct Job {
    mail: u32,
    html: String,
    width: f32,
    sizes: Sizes,
    /// Older mail under this one can be told from it, and is left out.
    tells: bool,
    folds: bool,
}

/// Longer mails are laid out on the other thread, also when somebody waits for them.
const AT_ONCE: usize = 64 << 10;

/// What measures the words. It lays out one page at a time, on whichever thread has it.
struct Desk(Fonts);

// SAFETY: what is in it are typefaces and a language of macOS, which any thread may use, and the lock around it lets in one at a time.
unsafe impl Send for Desk {}

impl Job {
    fn lay(mut self, desk: &mut Desk) -> (u32, f32, Scene) {
        let older = if self.tells { older(&self.html) } else { None };
        match older {
            Some(at) if self.folds => self.html.truncate(at),
            Some(at) => self.html = parted(&self.html, at),
            None => {}
        }
        let mut scene = Scene::new(&self.html, self.width, &mut desk.0, &self.sizes);
        scene.older = older.map(|_| self.folds);
        (self.mail, self.width, scene)
    }
}

pub struct Pages {
    desk: Arc<Mutex<Desk>>,
    /// The mails that the person wants to see with the older mail under them.
    whole: RefCell<HashSet<u32>>,
    ask: Sender<Job>,
    done: Receiver<(u32, f32, Scene)>,
    /// The mails looked at last, the latest one at the end. Without their lines: those take four times as much as the rest, and go
    /// with the paper that shows them.
    kept: RefCell<Vec<(u32, f32, Arc<Scene>)>>,
}

const KEPT: usize = 24;

impl Pages {
    pub fn new() -> Self {
        let (ask, asked) = channel::<Job>();
        let (answer, done) = channel();
        let desk = Arc::new(Mutex::new(Desk(letters::fonts())));
        let shared = desk.clone();
        std::thread::Builder::new().name("pages".into()).stack_size(8 << 20)
            .spawn(move || {
                engine::haste(engine::Haste::Now);
                for job in asked {
                    let page = job.lay(&mut shared.lock().unwrap_or_else(PoisonError::into_inner));
                    if answer.send(page).is_err() {
                        return;
                    }
                    DispatchQueue::main().exec_async(crate::reader::laid);
                }
            })
            .expect("macOS starts a thread");
        Self { desk, whole: RefCell::default(), ask, done, kept: RefCell::default() }
    }

    /// `tells` is false for a mail that is about the older one under it. `now` is for a page that somebody waits for: to wake another thread
    /// and to be woken by it takes several times as long as most pages do.
    pub fn ask(&self, mail: u32, html: String, width: f32, sizes: Sizes, tells: bool, now: bool) {
        let folds = !self.whole.borrow().contains(&mail);
        let job = Job { mail, html, width, sizes, tells, folds };
        if now && job.html.len() <= AT_ONCE && let Ok(mut desk) = self.desk.try_lock() {
            let page = job.lay(&mut desk);
            // What the other thread finished before this is older.
            self.collect(None);
            self.keep(page);
        } else {
            let _ = self.ask.send(job);
        }
    }

    fn keep(&self, (mail, width, scene): (u32, f32, Scene)) {
        let mut kept = self.kept.borrow_mut();
        kept.retain(|(one, ..)| *one != mail);
        if kept.len() >= KEPT {
            kept.remove(0);
        }
        kept.push((mail, width, Arc::new(scene)));
    }

    /// From now on the mail comes with the older mail under it, or without. Its page has to be laid out again.
    pub fn turn(&self, mail: u32, whole: bool) {
        if whole { self.whole.borrow_mut().insert(mail) } else { self.whole.borrow_mut().remove(&mail) };
        self.kept.borrow_mut().retain(|(one, ..)| *one != mail);
    }

    /// The pages that were laid out since the last time. Waits for the one of `mail` up to `wait`.
    pub fn collect(&self, mut wait: Option<(u32, Duration)>) -> Vec<u32> {
        let mut new = vec![];
        let start = Instant::now();
        loop {
            let next = match wait {
                Some((_, most)) => self.done.recv_timeout(most.saturating_sub(start.elapsed())).ok(),
                None => self.done.try_recv().ok(),
            };
            let Some(page) = next else { return new };
            let mail = page.0;
            self.keep(page);
            new.push(mail);
            if wait.is_some_and(|(wanted, _)| wanted == mail) {
                wait = None;
            }
        }
    }

    /// Nobody sees the window. The page on the paper stays, all others are laid out again when they are needed.
    pub fn rest(&self) {
        self.kept.borrow_mut().clear();
    }

    pub fn get(&self, mail: u32, width: f32) -> Option<Arc<Page>> {
        self.kept.borrow().iter().find(|(one, wide, _)| *one == mail && *wide == width).map(|(.., scene)| Arc::new(Page::new(scene.clone())))
    }
}
