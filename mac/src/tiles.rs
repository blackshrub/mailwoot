//! The pictures of our views, made by ourselves. AppKit would keep eight bytes for each point of light, also for plain white.
//! A view says `wantsUpdateLayer` and calls `show`, which draws it in bands and keeps of each band only what `engine::runs` finds in it.
use std::collections::VecDeque;
use std::ffi::c_void;
use std::ops::Range;
use std::ptr::{from_ref, null_mut};
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Release};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use dispatch2::{DispatchQoS, DispatchQueue, DispatchRetained, GlobalQueueIdentifier};
use engine::runs::{Run, split};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSView;
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CGAffineTransform, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo, kCGColorSpaceSRGB};
use objc2_foundation::NSString;
use objc2_io_surface::{
    IOSurfaceLockOptions, IOSurfacePurgeabilityState, IOSurfaceRef, kIOSurfaceBytesPerElement, kIOSurfaceColorSpace, kIOSurfaceHeight, kIOSurfacePixelFormat, kIOSurfaceWidth,
};
use objc2_quartz_core::{CALayer, CATransaction};

use crate::draw::{Pen, letters, missed, rect, rgb};
use crate::measure::{self, lap, part};

/// The height of a band. A view that is hardly higher is one band, so that nothing in it is drawn twice.
const BAND: f64 = 128.0;
const NAME: &str = "band ";

/// Memory to draw in. It comes from the system and goes back to it at once: `malloc` would keep blocks of this size for later.
struct Canvas(*mut u32, usize);

// SAFETY: nothing else knows the memory, so it may go from thread to thread.
unsafe impl Send for Canvas {}

impl Canvas {
    /// All zero.
    fn new(size: usize) -> Option<Self> {
        // SAFETY: asks for memory of its own at any place.
        let at = unsafe { libc::mmap(null_mut(), size * 4, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
        (at != libc::MAP_FAILED).then_some(Self(at.cast(), size))
    }

    /// Its first part, or all of it.
    fn first(&mut self, size: usize) -> &mut [u32] {
        // SAFETY: the memory is this large and has only this owner.
        unsafe { std::slice::from_raw_parts_mut(self.0, size.min(self.1)) }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: it came from `mmap` with this size.
        unsafe { libc::munmap(self.0.cast(), self.1 * 4) };
    }
}

/// What is kept of a band. A part of one colour has no picture.
pub struct Band {
    n: usize,
    rows: usize,
    ground: u32,
    parts: Vec<(Run, Option<CFRetained<IOSurfaceRef>>)>,
}

// SAFETY: a surface may be used on any thread, and a band is only ever in the hands of one.
unsafe impl Send for Band {}

impl Band {
    fn new(n: usize, rows: usize, wide: usize, canvas: &mut Canvas) -> Self {
        let pixels = &*canvas.first(wide * rows);
        let (ground, runs) = split(pixels, wide);
        let parts = runs.into_iter().filter_map(|run| {
            let picture = if run.flat.is_none() { Some(keep(pixels, wide, &run)?) } else { None };
            Some((run, picture))
        }).collect();
        Self { n, rows, ground, parts }
    }
}

/// Draws a part of a view on any thread.
pub type Painter = Arc<dyn Fn(&mut Pen, CGRect) + Send + Sync>;

/// Canvases that are free again.
type Pool = Mutex<Vec<Canvas>>;

/// A view and its bands, in points and in points of light.
#[derive(Clone, Copy)]
struct Sheet {
    size: CGSize,
    band: f64,
    scale: f64,
    wide: usize,
    high: usize,
}

impl Sheet {
    fn new(size: CGSize, scale: f64) -> Self {
        let band = if size.height <= 2.0 * BAND { size.height.ceil().max(1.0) } else { BAND };
        // A band ends with a whole point of light, also where the interface is shown larger, or there would be a seam to the next one.
        let high = (band * scale - 0.01).ceil();
        Self { size, band: high / scale, scale, wide: (size.width * scale).round() as usize, high: high as usize }
    }

    fn draw(&self, n: usize, free: &Pool, paint: &dyn Fn(&mut Pen, CGRect)) -> Option<Canvas> {
        let need = self.wide * self.high;
        let old = {
            let mut free = free.lock().unwrap_or_else(PoisonError::into_inner);
            free.iter().position(|one| one.1 >= need).map(|at| free.swap_remove(at))
        };
        let mut canvas = old.map(|mut old| {
            old.first(need).fill(0);
            old
        }).or_else(|| Canvas::new(need))?;
        let top = n as f64 * self.band;
        // SAFETY: the memory is as large as the numbers say and outlives the context, which goes at the end of this turn.
        let to = unsafe {
            let how = CGImageAlphaInfo::PremultipliedFirst.0 | 2 << 12;
            CGBitmapContextCreate(canvas.first(need).as_mut_ptr().cast(), self.wide, self.high, 8, self.wide * 4, CGColorSpace::with_name(Some(kCGColorSpaceSRGB)).as_deref(), how)
        }?;
        CGContext::concat_ctm(Some(&to), CGAffineTransform { a: self.scale, b: 0.0, c: 0.0, d: -self.scale, tx: 0.0, ty: self.high as f64 + top * self.scale });
        paint(&mut Pen::on(to), rect(0.0, top, self.size.width, self.band));
        Some(canvas)
    }

    /// Keeps what is needed of a band.
    fn cut(&self, n: usize, free: &Pool, mut canvas: Canvas) -> Band {
        let rows = self.high.min(((self.size.height - n as f64 * self.band) * self.scale).ceil() as usize);
        let band = Band::new(n, rows, self.wide, &mut canvas);
        free.lock().unwrap_or_else(PoisonError::into_inner).push(canvas);
        band
    }
}

/// How long after the press a thread that was woken early looks for work, and how long after it did some.
const LOOKS: Duration = Duration::from_millis(8);
const STAYS: Duration = Duration::from_micros(800);

/// Threads that were woken early are not all gone yet.
static AWAKE: AtomicBool = AtomicBool::new(false);
/// Somebody calls for them. They all look at this, and at the calls only when it says so.
static CALLED: AtomicBool = AtomicBool::new(false);
static CALLS: Mutex<Calls> = Mutex::new(Calls { looking: 0, waiting: vec![] });

/// How many of them have nothing to do, and the turns that call for one of them each. There are never more calls than threads to answer them.
struct Calls {
    looking: usize,
    waiting: Vec<Arc<Work>>,
}

fn calls() -> MutexGuard<'static, Calls> {
    CALLS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Somebody presses something, and in a moment there is much to draw. A processor that sleeps takes milliseconds to wake up, so threads that
/// will draw are woken now, while the window's thread finds out what there is to show.
pub fn wake() {
    // Each of them has a fast core for itself for as long as it looks, and the engine and the window need the rest.
    let hands = crew() / 2;
    if hands == 0 || measure::asleep() || AWAKE.swap(true, AcqRel) {
        return;
    }
    let pressed = Instant::now();
    others().exec_async(move || {
        // One call for all of them. It ends when the last one has gone.
        // SAFETY: `look` takes the moment of the press, which stays here until then.
        unsafe { DispatchQueue::apply_f(hands, Some(&others()), from_ref(&pressed).cast_mut().cast(), look) };
        AWAKE.store(false, Release);
    });
}

/// What each of these threads does.
unsafe extern "C-unwind" fn look(pressed: *mut c_void, _: usize) {
    // SAFETY: `wake` hands over this moment and nothing else.
    let mut till = unsafe { *pressed.cast::<Instant>() } + LOOKS;
    calls().looking += 1;
    loop {
        if !CALLED.load(Acquire) && Instant::now() < till {
            (0..64).for_each(|_| std::hint::spin_loop());
            continue;
        }
        let mut all = calls();
        let work = all.waiting.pop();
        CALLED.store(!all.waiting.is_empty(), Release);
        if work.is_none() && Instant::now() < till {
            continue;
        }
        all.looking -= 1;
        drop(all);
        let Some(work) = work else { return };
        while work.one(true) {}
        till = Instant::now() + STAYS;
        calls().looking += 1;
    }
}

/// The bands of one turn that any thread may draw. The window's thread draws those that need the window. Each comes back with its place in the row.
struct Work {
    left: Mutex<Left>,
    free: Pool,
    done: Sender<(usize, Option<Band>)>,
}

#[derive(Default)]
struct Left {
    jobs: VecDeque<(usize, Sheet, usize, Painter)>,
    given: usize,
    /// How many threads help now.
    hands: usize,
}

impl Work {
    fn new(done: Sender<(usize, Option<Band>)>) -> Arc<Self> {
        Arc::new(Self { left: Mutex::default(), free: Mutex::default(), done })
    }

    fn left(&self) -> MutexGuard<'_, Left> {
        self.left.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// More for the same threads. However often it is called, there are never more of them than the fast cores, and each has one canvas.
    fn add(self: &Arc<Self>, jobs: impl IntoIterator<Item = (Sheet, usize, Painter)>) {
        let mut left = self.left();
        for (sheet, n, paint) in jobs {
            let at = left.given;
            left.jobs.push_back((at, sheet, n, paint));
            left.given += 1;
        }
        // The thread that asks helps as well, once it is done with its own.
        let more = left.jobs.len().min(crew()).saturating_sub(left.hands);
        left.hands += more;
        drop(left);
        // Whoever is awake already comes at once.
        let mut all = calls();
        let awake = more.min(all.looking - all.waiting.len());
        if awake > 0 {
            all.waiting.extend((0..awake).map(|_| self.clone()));
            CALLED.store(true, Release);
        }
        drop(all);
        for _ in awake..more {
            let work = self.clone();
            others().exec_async(move || while work.one(true) {});
        }
    }

    /// Draws the next band. `false` when nothing is left, and then this pair of hands goes.
    fn one(&self, hands: bool) -> bool {
        let mut left = self.left();
        let Some((at, sheet, n, paint)) = left.jobs.pop_front() else {
            left.hands -= usize::from(hands);
            return false;
        };
        drop(left);
        // What only the window's thread can draw is left to it.
        let canvas = sheet.draw(n, &self.free, &*paint).filter(|_| !missed());
        let _ = self.done.send((at, canvas.map(|canvas| sheet.cut(n, &self.free, canvas))));
        true
    }

    /// Draws until nothing is left.
    fn help(&self) {
        while self.one(false) {}
    }
}

/// How many threads help. Only the fast cores count: a band on a thrifty one would be the last to be ready, and each needs a canvas of its own.
fn crew() -> usize {
    static CREW: OnceLock<usize> = OnceLock::new();
    *CREW.get_or_init(|| {
        let (mut fast, mut size) = (0_i32, size_of::<i32>());
        // SAFETY: the name ends with a zero, and the answer fits into the number.
        let known = unsafe { libc::sysctlbyname(c"hw.perflevel0.logicalcpu".as_ptr(), (&raw mut fast).cast(), &raw mut size, null_mut(), 0) } == 0;
        let cores = if known && fast > 0 { fast as usize } else { std::thread::available_parallelism().map_or(2, |cores| cores.get()) };
        cores.saturating_sub(1).max(1)
    })
}

fn others() -> DispatchRetained<DispatchQueue> {
    DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(DispatchQoS::UserInteractive))
}

/// Views of one band each that several threads draw, while the window's thread may still do something else.
pub struct Ahead {
    work: Arc<Work>,
    ready: Receiver<(usize, Option<Band>)>,
}

impl Ahead {
    pub fn new(views: Vec<(CGSize, f64, Painter)>) -> Self {
        let (done, ready) = channel();
        let work = Work::new(done);
        work.add(views.into_iter().map(|(size, scale, paint)| (Sheet::new(size, scale), 0, paint)));
        Self { work, ready }
    }

    /// Helps with what is left. A view that has to be drawn by the window's thread comes back as `None`.
    pub fn finish(self) -> Vec<Option<Band>> {
        let mut all: Vec<Option<Band>> = (0..self.work.left().given).map(|_| None).collect();
        self.work.help();
        for (at, band) in self.ready.iter().take(all.len()) {
            all[at] = band;
        }
        all
    }
}

impl Drop for Ahead {
    /// Nobody waits for the rest any more.
    fn drop(&mut self) {
        self.work.left().jobs.clear();
    }
}

/// How many points of light the screen has for a point of this view, which are more where the interface is shown larger.
pub fn dots(view: &NSView) -> f64 {
    if view.window().is_none() { 2.0 } else { view.convertSizeToBacking(CGSize::new(1.0, 1.0)).width.abs() }
}

/// Puts a band that is ready into its view, in place of the old one.
pub fn put(view: &NSView, band: &Band) {
    if let Some(layer) = view.layer() {
        let sheet = Sheet::new(view.bounds().size, dots(view));
        change(&layer, |_| true, std::slice::from_ref(band), sheet);
    }
}

/// Gets ready what the first picture asks macOS for the first time: the system font, its letters and a surface. On a thread of its own this
/// takes nothing from the start.
pub fn warm() {
    engine::haste(engine::Haste::Now);
    let (sheet, free) = (Sheet::new(CGSize::new(512.0, BAND), 2.0), Pool::default());
    if let Some(canvas) = sheet.draw(0, &free, &|pen, _| letters(pen)) {
        sheet.cut(0, &free, canvas);
    }
}

/// Has every band ready that `area` of a flipped view touches, and lets go of the others. `again` says between which heights the ones that are
/// there are old.
/// `apart` says for which heights of the view a painter needs nothing of the window: such bands are drawn on several threads at once.
/// What `apart` has no drawing for is drawn here by `paint`, or goes to the other threads too where `noted` can tell them about it.
pub fn show(view: &NSView, area: CGRect, again: &dyn Fn(Range<f64>) -> bool, apart: &[(Range<f64>, Painter)], noted: &dyn Fn(CGRect) -> Option<Painter>, paint: &dyn Fn(&mut Pen, CGRect)) {
    let (Some(layer), size) = (view.layer(), view.bounds().size) else { return };
    lap("before drawing");
    let sheet = Sheet::new(size, dots(view));
    let end = (area.origin.y + area.size.height).min(size.height);
    let wanted = (area.origin.y.max(0.0) / sheet.band) as usize..if sheet.wide == 0 { 0 } else { (end.max(0.0) / sheet.band).ceil() as usize };
    let there = bands(&layer);
    let missing: Vec<usize> = wanted.clone().filter(|n| {
        let top = *n as f64 * sheet.band;
        again(top..top + sheet.band) || !there.iter().any(|(one, _)| one == n)
    }).collect();
    let painter = |n: usize| {
        let (top, end) = (n as f64 * sheet.band, ((n + 1) as f64 * sheet.band).min(size.height));
        apart.iter().find(|(area, _)| missing.len() > 1 && area.start <= top && end <= area.end).map(|(_, painter)| painter.clone())
    };
    let (mut own, mut shared) = (vec![], vec![]);
    for n in &missing {
        match painter(*n) {
            Some(painter) => shared.push((sheet, *n, painter)),
            None => own.push(*n),
        }
    }
    let (done, cut) = channel();
    let work = Work::new(done);
    work.add(shared);
    // The others are at it already while this thread takes its notes.
    if let (Some(first), Some(last), true) = (own.first(), own.last(), missing.len() > 1) {
        let (top, end) = (*first as f64 * sheet.band, (last + 1) as f64 * sheet.band);
        if let Some(painter) = part("notes", || noted(rect(0.0, top, size.width, end - top))) {
            work.add(own.drain(..).map(|n| (sheet, n, painter.clone())));
        }
    }
    let mut new = vec![];
    for n in &own {
        let Some(canvas) = part("draw", || sheet.draw(*n, &work.free, paint)) else {
            let _ = work.done.send((0, None));
            continue;
        };
        if missing.len() == 1 {
            new.push(part("cut", || sheet.cut(*n, &work.free, canvas)));
        } else {
            // While this thread draws the next band, others look for what to keep of the last one.
            let (work, n) = (work.clone(), *n);
            others().exec_async(move || _ = work.done.send((0, Some(sheet.cut(n, &work.free, canvas)))));
        }
    }
    part("help", || work.help());
    let left = missing.len() - new.len();
    part("cut", || new.extend(cut.iter().take(left).filter_map(|(_, band)| band)));
    // A symbol that nobody has asked macOS for yet comes only to the window's thread. A band with one is empty so far, and is drawn here.
    let lacking: Vec<usize> = missing.iter().copied().filter(|n| !new.iter().any(|band| band.n == *n)).collect();
    part("again", || new.extend(lacking.into_iter().filter_map(|n| Some(sheet.cut(n, &work.free, sheet.draw(n, &work.free, paint)?)))));
    part("layers", || change(&layer, |n| missing.contains(&n) || !wanted.contains(&n), &new, sheet));
    lap("bands");
}

/// Takes the bands away that `goes` names, and hangs up the new ones.
fn change(layer: &CALayer, goes: impl Fn(usize) -> bool, new: &[Band], sheet: Sheet) {
    CATransaction::begin();
    // Otherwise every new picture would fade in.
    CATransaction::setDisableActions(true);
    bands(layer).iter().filter(|(n, _)| goes(*n)).for_each(|(_, one)| one.removeFromSuperlayer());
    for one in new {
        hang(layer, one, one.n as f64 * sheet.band, sheet.size.width, sheet.scale);
    }
    CATransaction::commit();
}

fn hang(layer: &CALayer, band: &Band, top: f64, wide: f64, scale: f64) {
    let name = NSString::from_str(&format!("{NAME}{}", band.n));
    let add = |one: &CALayer, area: CGRect, under: f64| {
        one.setFrame(area);
        one.setName(Some(&name));
        // Also under the views inside this one.
        one.setZPosition(under);
        layer.addSublayer(one);
    };
    let colored = |color: u32| {
        let one = CALayer::new();
        one.setBackgroundColor(Some(&rgb(color & 0xff_ffff)));
        one.setOpaque(true);
        one
    };
    if band.ground != 0 {
        add(&colored(band.ground), rect(0.0, top, wide, band.rows as f64 / scale), -2.0);
    }
    for (run, picture) in &band.parts {
        let one = match (run.flat, picture) {
            (Some(color), _) => colored(color),
            (None, Some(picture)) => {
                let one = CALayer::new();
                // SAFETY: a layer takes a surface as its picture.
                unsafe { one.setContents(Some(&*from_ref(&**picture).cast::<AnyObject>())) };
                one.setOpaque(run.solid);
                one
            }
            (None, None) => continue,
        };
        let (x, y) = (run.from as f64 / scale, top + run.top as f64 / scale);
        add(&one, rect(x, y, (run.till - run.from) as f64 / scale, (run.bottom - run.top) as f64 / scale), -1.0);
    }
}

/// A picture of what stands in `area` of a view now. It stays as it is when the view draws itself again.
pub fn still(view: &NSView, area: CGRect) -> Retained<CALayer> {
    let still = CALayer::new();
    still.setAnchorPoint(CGPoint::new(0.0, 0.0));
    still.setFrame(area);
    still.setMasksToBounds(true);
    let (top, end) = (area.origin.y, area.origin.y + area.size.height);
    for (_, one) in view.layer().map(|layer| bands(&layer)).unwrap_or_default() {
        let place = one.frame();
        if place.origin.y >= end || place.origin.y + place.size.height <= top {
            continue;
        }
        let copy = CALayer::new();
        copy.setFrame(rect(place.origin.x - area.origin.x, place.origin.y - top, place.size.width, place.size.height));
        // SAFETY: the picture is one that a layer has already, and nobody writes into it any more.
        unsafe { copy.setContents(one.contents().as_deref()) };
        copy.setBackgroundColor(one.backgroundColor().as_deref());
        copy.setOpaque(one.isOpaque());
        copy.setZPosition(one.zPosition());
        still.addSublayer(&copy);
    }
    still
}

/// Lets go of all of it. The view draws itself again when it is told to.
pub fn drop_all(view: &NSView) {
    view.layer().inspect(|layer| bands(layer).iter().for_each(|(_, one)| one.removeFromSuperlayer()));
}

/// The pictures of a view, for `empty`.
pub fn pictures(view: &NSView) -> Vec<Retained<AnyObject>> {
    // SAFETY: a layer tells its picture at any time.
    view.layer().map(|layer| bands(&layer)).unwrap_or_default().iter().filter_map(|(_, one)| unsafe { one.contents() }).collect()
}

/// Empties pictures that hang nowhere any more. macOS holds on to what it showed last for as long as nobody sees the window, and that counts as
/// memory of this program. Nobody may show them again.
pub fn empty(pictures: &[Retained<AnyObject>]) {
    for one in pictures {
        // SAFETY: `hang` gives bands nothing but surfaces. The old state is of no interest.
        unsafe { (*Retained::as_ptr(one).cast::<IOSurfaceRef>()).set_purgeable(IOSurfacePurgeabilityState::PurgeableEmpty.0, null_mut()) };
    }
}

/// Whether something is drawn at this height of a view.
pub fn covers(view: &NSView, y: f64) -> bool {
    let all = view.layer().map(|layer| bands(&layer)).unwrap_or_default();
    all.iter().map(|(_, one)| one.frame()).any(|area| (area.origin.y..area.origin.y + area.size.height).contains(&y))
}

/// How far to the right the pictures of a view reach.
pub fn reach(view: &NSView) -> f64 {
    let all = view.layer().map(|layer| bands(&layer)).unwrap_or_default();
    all.iter().map(|(_, one)| one.frame()).map(|area| area.origin.x + area.size.width).fold(0.0, f64::max)
}

fn bands(layer: &CALayer) -> Vec<(usize, Retained<CALayer>)> {
    // SAFETY: the list is copied before anything in it changes.
    let all = unsafe { layer.sublayers() }.map(|all| all.to_vec()).unwrap_or_default();
    all.into_iter().filter_map(|one| Some((one.name()?.to_string().strip_prefix(NAME)?.parse().ok()?, one))).collect()
}

fn keep(pixels: &[u32], wide: usize, run: &Run) -> Option<CFRetained<IOSurfaceRef>> {
    let (across, down) = (run.till - run.from, run.bottom - run.top);
    let number = |n: usize| CFNumber::new_i64(n as i64);
    let (bytes, name) = if run.gray { (1, b"L008") } else { (4, b"BGRA") };
    // SAFETY: the names are always there. The memory is locked while it is written, and each row lies inside it.
    unsafe {
        let keys = [kIOSurfaceWidth, kIOSurfaceHeight, kIOSurfaceBytesPerElement, kIOSurfacePixelFormat];
        let values = [number(across), number(down), number(bytes), number(u32::from_be_bytes(*name) as usize)];
        let picture = IOSurfaceRef::new(CFDictionary::from_slices(&keys, &values.each_ref().map(|value| &**value)).as_opaque())?;
        if !run.gray && let Some(space) = CGColorSpace::with_name(Some(kCGColorSpaceSRGB)).and_then(|space| space.property_list()) {
            // Without this the colours would be those of the display, which are stronger.
            picture.set_value(kIOSurfaceColorSpace, &space);
        }
        picture.lock(IOSurfaceLockOptions::empty(), null_mut());
        for y in 0..down {
            let from = &pixels[(run.top + y) * wide + run.from..][..across];
            let to = picture.base_address().as_ptr().cast::<u8>().add(y * picture.bytes_per_row());
            if run.gray {
                std::slice::from_raw_parts_mut(to, across).iter_mut().zip(from).for_each(|(to, from)| *to = *from as u8);
            } else {
                std::ptr::copy_nonoverlapping(from.as_ptr(), to.cast(), across);
            }
        }
        picture.unlock(IOSurfaceLockOptions::empty(), null_mut());
        Some(picture)
    }
}
