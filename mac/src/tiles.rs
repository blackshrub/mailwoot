//! The pictures of our views, made by ourselves. AppKit would keep eight bytes for each point of light, also for plain white.
//! A view says `wantsUpdateLayer` and calls `show`, which draws it in bands and keeps of each band only what `engine::runs` finds in it.
use std::ops::Range;
use std::ptr::{from_ref, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier};
use engine::runs::{Run, split};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSView;
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CGAffineTransform, CGRect, CGSize};
use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo, kCGColorSpaceSRGB};
use objc2_foundation::NSString;
use objc2_io_surface::{
    IOSurfaceLockOptions, IOSurfaceRef, kIOSurfaceBytesPerElement, kIOSurfaceColorSpace, kIOSurfaceHeight, kIOSurfacePixelFormat, kIOSurfaceWidth,
};
use objc2_quartz_core::{CALayer, CATransaction};

use crate::draw::{Pen, letters, rect, rgb};
use crate::measure::part;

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

    fn all(&mut self) -> &mut [u32] {
        // SAFETY: the memory is this large and has only this owner.
        unsafe { std::slice::from_raw_parts_mut(self.0, self.1) }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: it came from `mmap` with this size.
        unsafe { libc::munmap(self.0.cast(), self.1 * 4) };
    }
}

/// What is kept of a band. A part of one colour has no picture.
struct Band {
    n: usize,
    rows: usize,
    ground: u32,
    parts: Vec<(Run, Option<CFRetained<IOSurfaceRef>>)>,
}

// SAFETY: a surface may be used on any thread, and a band is only ever in the hands of one.
unsafe impl Send for Band {}

impl Band {
    fn new(n: usize, rows: usize, wide: usize, canvas: &mut Canvas) -> Self {
        let pixels = &canvas.all()[..wide * rows];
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

/// The bands of one turn, and who draws them. The window's thread draws those that need the window. All the others are for whoever has time.
struct Work {
    wide: usize,
    high: usize,
    size: CGSize,
    band: f64,
    scale: f64,
    shared: Vec<(usize, Painter)>,
    next: AtomicUsize,
    /// Canvases that are free again.
    free: Mutex<Vec<Canvas>>,
    done: Sender<Option<Band>>,
}

impl Work {
    fn draw(&self, n: usize, paint: &dyn Fn(&mut Pen, CGRect)) -> Option<Canvas> {
        let old = self.free.lock().unwrap_or_else(PoisonError::into_inner).pop();
        let mut canvas = old.map(|mut old| {
            old.all().fill(0);
            old
        }).or_else(|| Canvas::new(self.wide * self.high))?;
        let top = n as f64 * self.band;
        // SAFETY: the memory is as large as the numbers say and outlives the context, which goes at the end of this turn.
        let to = unsafe {
            let how = CGImageAlphaInfo::PremultipliedFirst.0 | 2 << 12;
            CGBitmapContextCreate(canvas.all().as_mut_ptr().cast(), self.wide, self.high, 8, self.wide * 4, CGColorSpace::with_name(Some(kCGColorSpaceSRGB)).as_deref(), how)
        }?;
        CGContext::concat_ctm(Some(&to), CGAffineTransform { a: self.scale, b: 0.0, c: 0.0, d: -self.scale, tx: 0.0, ty: self.high as f64 + top * self.scale });
        paint(&mut Pen::on(to), rect(0.0, top, self.size.width, self.band));
        Some(canvas)
    }

    /// Keeps what is needed of a band.
    fn cut(&self, n: usize, mut canvas: Canvas) -> Band {
        let rows = self.high.min(((self.size.height - n as f64 * self.band) * self.scale).ceil() as usize);
        let band = Band::new(n, rows, self.wide, &mut canvas);
        self.free.lock().unwrap_or_else(PoisonError::into_inner).push(canvas);
        band
    }

    /// Draws shared bands until none is left.
    fn help(&self) {
        while let Some((n, paint)) = self.shared.get(self.next.fetch_add(1, Ordering::Relaxed)) {
            let _ = self.done.send(self.draw(*n, &**paint).map(|canvas| self.cut(*n, canvas)));
        }
    }
}

/// Gets ready what the first picture asks macOS for the first time: the system font, its letters and a surface. On a thread of its own this
/// takes nothing from the start.
pub fn warm() {
    engine::haste(engine::Haste::Now);
    let size = CGSize::new(512.0, BAND);
    let work = Work { wide: 1024, high: 256, size, band: BAND, scale: 2.0, shared: vec![], next: AtomicUsize::new(0), free: Mutex::default(), done: channel().0 };
    if let Some(canvas) = work.draw(0, &|pen, _| letters(pen)) {
        work.cut(0, canvas);
    }
}

/// Has every band ready that `area` of a flipped view touches, and lets go of the others. With `again` the ones that are there are old.
/// `apart` says for which heights of the view a painter needs nothing of the window: such bands are drawn on several threads at once.
pub fn show(view: &NSView, area: CGRect, again: bool, apart: &[(Range<f64>, Painter)], paint: &dyn Fn(&mut Pen, CGRect)) {
    let (Some(layer), size) = (view.layer(), view.bounds().size) else { return };
    let scale = view.window().map_or(2.0, |window| window.backingScaleFactor());
    let band = if size.height <= 2.0 * BAND { size.height.ceil().max(1.0) } else { BAND };
    let (wide, high) = ((size.width * scale).round() as usize, (band * scale) as usize);
    let end = (area.origin.y + area.size.height).min(size.height);
    let wanted = (area.origin.y.max(0.0) / band) as usize..if wide == 0 { 0 } else { (end.max(0.0) / band).ceil() as usize };
    let there = bands(&layer);
    let missing: Vec<usize> = wanted.clone().filter(|n| again || !there.iter().any(|(one, _)| one == n)).collect();
    let painter = |n: usize| {
        let (top, end) = (n as f64 * band, ((n + 1) as f64 * band).min(size.height));
        apart.iter().find(|(area, _)| missing.len() > 1 && area.start <= top && end <= area.end).map(|(_, painter)| painter.clone())
    };
    let (mut own, mut shared) = (vec![], vec![]);
    for n in &missing {
        match painter(*n) {
            Some(painter) => shared.push((*n, painter)),
            None => own.push(*n),
        }
    }
    let (done, cut) = channel();
    let work = Arc::new(Work { wide, high, size, band, scale, shared, next: AtomicUsize::new(0), free: Mutex::default(), done });
    let others = || DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(DispatchQoS::UserInteractive));
    // This thread helps as well, once it is done with its own.
    for _ in 0..work.shared.len().min(std::thread::available_parallelism().map_or(1, |cores| cores.get() - 1)) {
        let work = work.clone();
        others().exec_async(move || work.help());
    }
    let mut new = vec![];
    for n in &own {
        let Some(canvas) = part("draw", || work.draw(*n, paint)) else {
            let _ = work.done.send(None);
            continue;
        };
        if missing.len() == 1 {
            new.push(part("cut", || work.cut(*n, canvas)));
        } else {
            // While this thread draws the next band, others look for what to keep of the last one.
            let (work, n) = (work.clone(), *n);
            others().exec_async(move || _ = work.done.send(Some(work.cut(n, canvas))));
        }
    }
    part("help", || work.help());
    let left = missing.len() - new.len();
    part("cut", || new.extend(cut.iter().take(left).flatten()));
    part("layers", || {
        CATransaction::begin();
        // Otherwise every new picture would fade in.
        CATransaction::setDisableActions(true);
        there.iter().filter(|(n, _)| again || !wanted.contains(n)).for_each(|(_, one)| one.removeFromSuperlayer());
        for one in new {
            hang(&layer, &one, one.n as f64 * band, size.width, scale);
        }
        CATransaction::commit();
    });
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

/// Lets go of all of it. The view draws itself again when it is told to.
pub fn drop_all(view: &NSView) {
    view.layer().inspect(|layer| bands(layer).iter().for_each(|(_, one)| one.removeFromSuperlayer()));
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
