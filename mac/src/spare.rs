//! Pictures whose memory macOS may take back while nobody draws them. What is on the screen is drawn already, so the dots of a picture are only needed
//! again when its part of the mail is drawn anew. Until then they wait in memory that does not count as used. Mostly they are still there. If not, the
//! picture comes from the disk or from the mail again.
use std::ffi::c_void;
use std::ops::Deref;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, PoisonError};

use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{CGDataProvider, CGImage};

/// A smaller one is not worth the calls.
const LEAST: usize = 64 << 10;

unsafe extern "C" {
    fn vm_purgable_control(task: libc::mach_port_t, address: usize, control: i32, state: *mut i32) -> i32;
}

/// Asks for memory that can be given back (`VM_FLAGS_PURGABLE`).
const CAN_GO: i32 = 2;
/// The names of macOS for the states of such memory.
const NEEDED: i32 = 0;
const SPARE: i32 = 1;
const EMPTY: i32 = 2;

struct Dots {
    at: *mut c_void,
    size: usize,
    /// How many draw it now, and whether macOS has taken it.
    now: Mutex<(usize, bool)>,
}

// SAFETY: the memory is written once, before anybody else knows it, and after that only read.
unsafe impl Send for Dots {}
// SAFETY: as above, and the rest is behind a lock.
unsafe impl Sync for Dots {}

impl Dots {
    fn new(bytes: &[u8]) -> Option<Self> {
        let size = bytes.len();
        // SAFETY: asks for memory of its own. With `MAP_ANON` macOS takes flags in the place of the file.
        let at = unsafe { libc::mmap(null_mut(), size, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANON, CAN_GO, 0) };
        if at == libc::MAP_FAILED {
            return None;
        }
        // SAFETY: the memory is as large as the bytes, and new.
        unsafe { at.copy_from_nonoverlapping(bytes.as_ptr().cast(), size) };
        let one = Self { at, size, now: Mutex::new((0, false)) };
        // Memory that cannot be given back is of no use here.
        one.turn(SPARE).map(|_| one)
    }

    /// Gives the memory another state, and says which one it had.
    fn turn(&self, state: i32) -> Option<i32> {
        let mut state = state;
        // SAFETY: the memory is ours, and 0 sets its state.
        #[expect(deprecated, reason = "libc has no other name for this task")]
        let done = unsafe { vm_purgable_control(libc::mach_task_self(), self.at as usize, 0, &raw mut state) };
        (done == 0).then_some(state)
    }

    /// Keeps the dots there until `leave`. `false` when macOS has taken them.
    fn need(&self) -> bool {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        if now.0 == 0 && !now.1 {
            now.1 = self.turn(NEEDED).is_none_or(|was| was == EMPTY);
        }
        now.0 += usize::from(!now.1);
        !now.1
    }

    fn leave(&self) {
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        now.0 -= 1;
        if now.0 == 0 {
            self.turn(SPARE);
        }
    }
}

impl Drop for Dots {
    fn drop(&mut self) {
        // SAFETY: it came from `mmap` with this size.
        unsafe { libc::munmap(self.at, self.size) };
    }
}

/// Core Graphics needs the memory of a picture no more.
unsafe extern "C-unwind" fn free(dots: *mut c_void, _: std::ptr::NonNull<c_void>, _: usize) {
    // SAFETY: `spare` gave it a count of its own.
    drop(unsafe { Arc::from_raw(dots.cast_const().cast::<Dots>()) });
}

#[derive(Clone)]
pub struct Spare {
    image: CFRetained<CGImage>,
    /// None for one that is always there.
    dots: Option<Arc<Dots>>,
}

// SAFETY: Core Graphics never changes a picture once it is made, and any thread may draw it.
unsafe impl Send for Spare {}
// SAFETY: as above.
unsafe impl Sync for Spare {}

/// A picture while it is needed.
pub struct Needed<'a>(&'a Spare);

impl Deref for Needed<'_> {
    type Target = CGImage;

    fn deref(&self) -> &CGImage {
        &self.0.image
    }
}

impl Drop for Needed<'_> {
    fn drop(&mut self) {
        self.0.dots.iter().for_each(|dots| dots.leave());
    }
}

impl Spare {
    /// The same picture, dot for dot, in memory that macOS may take back.
    pub fn new(image: CFRetained<CGImage>) -> Self {
        let spare = spare(&image);
        spare.unwrap_or(Self { image, dots: None })
    }

    /// The picture for as long as it is being drawn into memory. `None` when macOS has taken it.
    pub fn need(&self) -> Option<Needed<'_>> {
        // Made only when the dots are there, because dropping it gives them back.
        self.dots.as_ref().is_none_or(|dots| dots.need()).then(|| Needed(self))
    }

    /// The picture for somebody who may look at its dots at any later time, such as a printer. From now on they stay.
    pub fn keep(&self) -> Option<&CGImage> {
        self.dots.as_ref().is_none_or(|dots| dots.need()).then_some(&*self.image)
    }
}

fn spare(image: &CGImage) -> Option<Spare> {
    let image = Some(image);
    if CGImage::is_mask(image) || !CGImage::decode(image).is_null() || CGImage::bytes_per_row(image) * CGImage::height(image) < LEAST {
        return None;
    }
    let bytes = CGDataProvider::data(CGImage::data_provider(image).as_deref())?;
    // SAFETY: nobody changes the bytes.
    let dots = Arc::new(Dots::new(unsafe { bytes.as_bytes_unchecked() })?);
    // SAFETY: the memory lives until `free` is called, and the numbers are those of the picture that the bytes are from.
    let image = unsafe {
        let from = CGDataProvider::with_data(Arc::into_raw(dots.clone()).cast_mut().cast(), dots.at, dots.size, Some(free))?;
        CGImage::new(
            CGImage::width(image), CGImage::height(image), CGImage::bits_per_component(image), CGImage::bits_per_pixel(image), CGImage::bytes_per_row(image),
            CGImage::color_space(image).as_deref(), CGImage::bitmap_info(image), Some(&from), null(), CGImage::should_interpolate(image), CGImage::rendering_intent(image),
        )?
    };
    Some(Spare { image, dots: Some(dots) })
}
