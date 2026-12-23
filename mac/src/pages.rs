//! Lays mails out on a thread of its own, so that no mail, however large or broken, holds up the window.
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use dispatch2::DispatchQueue;
use engine::page::layout::Sizes;
use engine::page::scene::Scene;
use engine::page::style::Color;
use engine::page::text::{Face, Fonts};
use objc2_core_foundation::CFRetained;
use objc2_core_text::CTLine;

use crate::letters::{self, Letters};
use crate::pictures::key;

/// A mail that is laid out, with its lines as Core Text draws them. A line is made when it is first seen.
pub struct Page {
    pub scene: Rc<Scene>,
    lines: Vec<OnceCell<Option<CFRetained<CTLine>>>>,
    /// Only a dark window asks for it.
    grounds: OnceCell<Vec<Option<Color>>>,
    pictures: OnceCell<Vec<String>>,
}

impl Page {
    pub fn new(scene: impl Into<Rc<Scene>>) -> Self {
        let scene = scene.into();
        let lines = scene.runs.iter().map(|_| OnceCell::new()).collect();
        Self { scene, lines, grounds: OnceCell::new(), pictures: OnceCell::new() }
    }

    /// The names of its pictures in the store. A page belongs to one mail.
    pub fn pictures(&self, mail: u32) -> &[String] {
        self.pictures.get_or_init(|| self.scene.pictures.iter().map(|address| key(mail, address)).collect())
    }

    /// What lies behind each run.
    pub fn grounds(&self) -> &[Option<Color>] {
        self.grounds.get_or_init(|| self.scene.grounds())
    }

    pub fn line(&self, run: usize) -> Option<&CFRetained<CTLine>> {
        self.lines[run].get_or_init(|| {
            let one = &self.scene.runs[run];
            letters::line(Face { family: one.family, bold: one.bold, italic: one.italic, size: one.size }, self.scene.words(run), one.spacing)
        }).as_ref()
    }
}

struct Job {
    mail: u32,
    html: String,
    width: f32,
    sizes: Sizes,
}

pub struct Pages {
    ask: Sender<Job>,
    done: Receiver<(u32, f32, Scene)>,
    /// The mails looked at last, the latest one at the end. Without their lines: those take four times as much as the rest, and go
    /// with the paper that shows them.
    kept: RefCell<Vec<(u32, f32, Rc<Scene>)>>,
}

const KEPT: usize = 24;

impl Pages {
    pub fn new() -> Self {
        let (ask, asked) = channel::<Job>();
        let (answer, done) = channel();
        std::thread::Builder::new().name("pages".into()).stack_size(8 << 20)
            .spawn(move || {
                let mut fonts = Fonts::new(Box::new(Letters::default()));
                for job in asked {
                    let scene = Scene::new(&job.html, job.width, &mut fonts, &job.sizes);
                    if answer.send((job.mail, job.width, scene)).is_err() {
                        return;
                    }
                    DispatchQueue::main().exec_async(crate::reader::laid);
                }
            })
            .expect("macOS starts a thread");
        Self { ask, done, kept: RefCell::default() }
    }

    pub fn ask(&self, mail: u32, html: String, width: f32, sizes: Sizes) {
        let _ = self.ask.send(Job { mail, html, width, sizes });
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
            let Some((mail, width, scene)) = next else { return new };
            let mut kept = self.kept.borrow_mut();
            kept.retain(|(one, ..)| *one != mail);
            if kept.len() >= KEPT {
                kept.remove(0);
            }
            kept.push((mail, width, Rc::new(scene)));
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

    pub fn get(&self, mail: u32, width: f32) -> Option<Rc<Page>> {
        self.kept.borrow().iter().find(|(one, wide, _)| *one == mail && *wide == width).map(|(.., scene)| Rc::new(Page::new(scene.clone())))
    }
}
