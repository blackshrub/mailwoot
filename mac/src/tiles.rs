//! The pictures of our views, made by ourselves. AppKit would keep eight bytes for each point of light, also for plain white.
//! A view says `wantsUpdateLayer` and calls `show`, which draws it in bands and keeps of each band only what `engine::runs` finds in it.
use std::ptr::{from_ref, null_mut};

use engine::runs::{Run, split};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSView;
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CGAffineTransform, CGRect};
use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo, kCGColorSpaceSRGB};
use objc2_foundation::NSString;
use objc2_io_surface::{
    IOSurfaceLockOptions, IOSurfaceRef, kIOSurfaceBytesPerElement, kIOSurfaceColorSpace, kIOSurfaceHeight, kIOSurfacePixelFormat, kIOSurfaceWidth,
};
use objc2_quartz_core::{CALayer, CATransaction};

use crate::draw::{Pen, rect, rgb};

/// The height of a band. A view that is hardly higher is one band, so that nothing in it is drawn twice.
const BAND: f64 = 128.0;
const NAME: &str = "band ";

/// Has every band ready that `area` of a flipped view touches, and lets go of the others. With `again` the ones that are there are old.
pub fn show(view: &NSView, area: CGRect, again: bool, paint: &dyn Fn(&mut Pen, CGRect)) {
    let (Some(layer), size) = (view.layer(), view.bounds().size) else { return };
    let scale = view.window().map_or(2.0, |window| window.backingScaleFactor());
    let band = if size.height <= 2.0 * BAND { size.height.ceil().max(1.0) } else { BAND };
    let (wide, high) = ((size.width * scale).round() as usize, (band * scale) as usize);
    let end = (area.origin.y + area.size.height).min(size.height);
    let wanted = (area.origin.y.max(0.0) / band) as usize..if wide == 0 { 0 } else { (end.max(0.0) / band).ceil() as usize };
    CATransaction::begin();
    // Otherwise every new picture would fade in.
    CATransaction::setDisableActions(true);
    let mut there = vec![];
    for (n, one) in bands(&layer) {
        if again || !wanted.contains(&n) { one.removeFromSuperlayer() } else { there.push(n) }
    }
    let mut pixels = vec![];
    for n in wanted.filter(|n| !there.contains(n)) {
        pixels.clear();
        pixels.resize(wide * high, 0_u32);
        let top = n as f64 * band;
        // SAFETY: the memory is as large as the numbers say and outlives the context.
        let Some(to) = (unsafe {
            let how = CGImageAlphaInfo::PremultipliedFirst.0 | 2 << 12;
            CGBitmapContextCreate(pixels.as_mut_ptr().cast(), wide, high, 8, wide * 4, CGColorSpace::with_name(Some(kCGColorSpaceSRGB)).as_deref(), how)
        }) else { continue };
        CGContext::concat_ctm(Some(&to), CGAffineTransform { a: scale, b: 0.0, c: 0.0, d: -scale, tx: 0.0, ty: high as f64 + top * scale });
        paint(&mut Pen::on(to), rect(0.0, top, size.width, band));
        let rows = high.min(((size.height - top) * scale).ceil() as usize);
        let (ground, runs) = split(&pixels[..wide * rows], wide);
        let name = NSString::from_str(&format!("{NAME}{n}"));
        let add = |one: &CALayer, area: CGRect, under: f64| {
            one.setFrame(area);
            one.setName(Some(&name));
            // Also under the views inside this one.
            one.setZPosition(under);
            layer.addSublayer(one);
        };
        if ground != 0 {
            let one = CALayer::new();
            one.setBackgroundColor(Some(&rgb(ground & 0xff_ffff)));
            one.setOpaque(true);
            add(&one, rect(0.0, top, size.width, rows as f64 / scale), -2.0);
        }
        for run in runs {
            let Some(picture) = keep(&pixels, wide, &run) else { continue };
            let one = CALayer::new();
            // SAFETY: a layer takes a surface as its picture.
            unsafe { one.setContents(Some(&*from_ref(&*picture).cast::<AnyObject>())) };
            one.setOpaque(run.solid);
            let (x, y) = (run.from as f64 / scale, top + run.top as f64 / scale);
            add(&one, rect(x, y, (run.till - run.from) as f64 / scale, (run.bottom - run.top) as f64 / scale), -1.0);
        }
    }
    CATransaction::commit();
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
