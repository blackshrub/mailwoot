//! What a pen was told to draw, kept to be drawn later by any thread. A view that has to ask the window what is in it is gone through once, on
//! the window's thread, and then all its bands are drawn at the same time.
use std::cell::RefCell;
use std::sync::{Mutex, PoisonError};

use objc2_core_foundation::{CFRetained, CGRect};
use objc2_core_graphics::CGPath;
use objc2_core_text::CTLine;

use crate::draw::Pen;

/// Letters and lines may reach a little over the area that they are meant for.
const OVER: f64 = 6.0;

type Step = Box<dyn Fn(&Pen, CGRect) + Send + Sync>;

/// The steps in their order, each with the heights between which it draws.
#[derive(Default)]
pub struct Notes(RefCell<Vec<(f64, f64, Step)>>);

/// The same once nothing is added any more.
pub struct Kept(Vec<(f64, f64, Step)>);

impl Notes {
    pub fn keep(&self, area: CGRect, step: impl Fn(&Pen, CGRect) + Send + Sync + 'static) {
        self.0.borrow_mut().push((area.origin.y - OVER, area.origin.y + area.size.height + OVER, Box::new(step)));
    }

    pub fn done(self) -> Kept {
        Kept(self.0.into_inner())
    }
}

impl Kept {
    /// Draws what lies in `dirty`.
    pub fn draw(&self, pen: &Pen, dirty: CGRect) {
        let (top, end) = (dirty.origin.y, dirty.origin.y + dirty.size.height);
        self.0.iter().filter(|(from, till, _)| *from < end && *till > top).for_each(|(.., step)| step(pen, dirty));
    }
}

/// An outline. It never changes once it is made, so any thread may read it.
pub struct Outline(CFRetained<CGPath>);

// SAFETY: as above, and counting who keeps it is safe on every thread.
unsafe impl Send for Outline {}
// SAFETY: as above.
unsafe impl Sync for Outline {}

impl Outline {
    pub fn new(path: &CFRetained<CGPath>) -> Self {
        Self(path.clone())
    }

    pub fn path(&self) -> &CGPath {
        &self.0
    }
}

/// A line of text that several threads may draw, one after the other. Core Text wants it so for its lines.
pub struct Line(Mutex<Alone>);

struct Alone(CFRetained<CTLine>);

// SAFETY: a line is only touched by whoever holds the lock, and counting who keeps it is safe on every thread.
unsafe impl Send for Alone {}

impl Line {
    pub fn new(line: &CTLine) -> Self {
        // SAFETY: the reference is valid, and this counts one more that keeps it.
        Self(Mutex::new(Alone(unsafe { CFRetained::retain(line.into()) })))
    }

    pub fn with(&self, draw: impl FnOnce(&CTLine)) {
        draw(&self.0.lock().unwrap_or_else(PoisonError::into_inner).0);
    }
}
