//! The pictures of mails: from the internet, sent along with the mail, or written into its text.
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use block2::RcBlock;
use dispatch2::{DispatchQoS, DispatchQueue, DispatchTime, GlobalQueueIdentifier};
use engine::logo::{self, Print};
use engine::message::{Message, Picture as Sent};
use engine::page::{inside, layout::Sizes};
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::{AnyThread, msg_send, sel};
use objc2_core_foundation::{CFBoolean, CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_graphics::{CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, CGInterpolationQuality};
use crate::draw::rect;
use crate::spare::Spare;
use objc2_foundation::{
    NSData, NSError, NSHTTPURLResponse, NSMutableURLRequest, NSString, NSURL, NSURLCache, NSURLRequestCachePolicy, NSURLResponse, NSURLSession, NSURLSessionConfiguration,
};
use objc2_image_io::{
    CGImageSource, kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceShouldCacheImmediately,
    kCGImageSourceThumbnailMaxPixelSize,
};

pub struct Picture {
    pub image: Spare,
    /// In points, as the mail counts.
    pub size: (f32, f32),
    /// The whole file of one that moves.
    pub moves: Option<Vec<u8>>,
    /// What it is known by, for the logos of senders.
    print: Option<Print>,
}

enum State {
    Coming,
    Here(Picture),
    Gone,
}

pub struct Pictures {
    all: RefCell<HashMap<String, (u64, State)>>,
    /// Counts the times that pictures were asked for, to know which were not looked at for long.
    clock: Cell<u64>,
    session: Retained<NSURLSession>,
    /// Hosts that answer over HTTP/3. Asking them that way from the first request on saves a round trip or two.
    quick: Arc<Mutex<(PathBuf, HashSet<String>)>>,
    due: Cell<bool>,
}

/// No pane shows more dots side by side than this, so a photo is made smaller while it is decoded.
const WIDEST: usize = 2000;

/// A name of its own for each picture. What comes with a mail is only known within it, and what is written into the text can be megabytes long.
pub fn key(mail: u32, address: &str) -> String {
    match address.get(..4) {
        Some(kind) if kind.eq_ignore_ascii_case("cid:") => format!("cid:{mail}/{}", &address[4..]),
        Some(kind) if kind.eq_ignore_ascii_case("data") => {
            let mut sum = DefaultHasher::new();
            address.hash(&mut sum);
            format!("data:{mail}/{:x}/{}", sum.finish(), address.len())
        }
        _ => address.into(),
    }
}

impl Pictures {
    pub fn new(data: PathBuf) -> Self {
        let how = NSURLSessionConfiguration::ephemeralSessionConfiguration();
        how.setHTTPCookieStorage(None);
        how.setHTTPShouldSetCookies(false);
        how.setTimeoutIntervalForRequest(20.0);
        how.setTimeoutIntervalForResource(120.0);
        // For hosts that only speak HTTP/1.1. The others send everything over one connection.
        how.setHTTPMaximumConnectionsPerHost(12);
        // A picture in a mail does not change under its address, so a copy on the disk is as good as the original.
        how.setRequestCachePolicy(NSURLRequestCachePolicy::ReturnCacheDataElseLoad);
        let place = NSURL::fileURLWithPath(&NSString::from_str(&data.join("pictures").to_string_lossy()));
        how.setURLCache(Some(&NSURLCache::initWithMemoryCapacity_diskCapacity_directoryURL(NSURLCache::alloc(), 4 << 20, 1 << 30, Some(&place))));
        // SAFETY: only asked of a macOS that knows it. The first request to a known host then travels with the greeting.
        unsafe {
            if msg_send![&how, respondsToSelector: sel!(setEnablesEarlyData:)] {
                let () = msg_send![&how, setEnablesEarlyData: true];
            }
        }
        let file = data.join("quick-hosts");
        let known = std::fs::read_to_string(&file).unwrap_or_default().lines().map(str::to_owned).collect();
        Self {
            all: RefCell::default(),
            clock: Cell::new(0),
            session: NSURLSession::sessionWithConfiguration(&how),
            quick: Arc::new(Mutex::new((file, known))),
            due: Cell::new(false),
        }
    }

    /// The sizes of those that are there, for the layout.
    pub fn sizes(&self, mail: u32, addresses: &[String]) -> Sizes {
        let all = self.all.borrow();
        addresses.iter().filter_map(|address| match all.get(&key(mail, address)) {
            Some((_, State::Here(picture))) => Some((address.clone(), picture.size)),
            _ => None,
        }).collect()
    }

    /// The first picture of a mail that could be a logo. `None` as long as one before it is on its way.
    pub fn first(&self, mail: u32, addresses: &[String]) -> Option<Print> {
        let all = self.all.borrow();
        addresses.iter().take(6).map(|address| match all.get(&key(mail, address)) {
            Some((_, State::Here(picture))) => Ok(picture.print),
            Some((_, State::Gone)) => Ok(None),
            _ => Err(()),
        }).take_while(Result::is_ok).find_map(|picture| picture.ok()?)
    }

    /// `name` is what `key` made of its address.
    pub fn with<R>(&self, name: &str, f: impl FnOnce(&Picture) -> R) -> Option<R> {
        match self.all.borrow().get(name) {
            Some((_, State::Here(picture))) => Some(f(picture)),
            _ => None,
        }
    }

    /// The pictures of a mail are drawn by somebody who may look at them at any later time.
    pub fn keep(&self, names: &[String]) {
        names.iter().for_each(|name| _ = self.with(name, |picture| _ = picture.image.keep()));
    }

    /// Forgets those that macOS has taken, so that they are fetched again.
    pub fn lose(&self) {
        self.all.borrow_mut().retain(|_, (_, state)| !matches!(state, State::Here(picture) if picture.image.need().is_none()));
    }

    /// Gets those that are not there yet. `outside` allows the internet, which tells the sender that the mail was opened.
    pub fn fetch(&self, mail: u32, addresses: &[String], outside: bool) {
        let now = self.clock.get();
        for address in addresses {
            let name = key(mail, address);
            if let Some((used, _)) = self.all.borrow_mut().get_mut(&name) {
                *used = now;
                continue;
            }
            let small = address.get(..8).unwrap_or(address).to_ascii_lowercase();
            if small.starts_with("data:") {
                self.coming(&name, now);
                let address = address.clone();
                DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(DispatchQoS::UserInitiated)).exec_async(move || come(name, inside(&address)));
            } else if small.starts_with("cid:") {
                self.coming(&name, now);
                sent(mail, address[4..].into(), name);
            } else if outside && (small.starts_with("http://") || small.starts_with("https://") || small.starts_with("//")) {
                self.coming(&name, now);
                self.load(if small.starts_with("//") { format!("https:{address}") } else { address.clone() }, name);
            }
        }
    }

    /// For measuring: those that are written into the text, at once.
    pub fn now(&self, mail: u32, addresses: &[String]) {
        for address in addresses {
            if let Some(picture) = inside(address).and_then(|bytes| decode(&bytes)) {
                self.all.borrow_mut().insert(key(mail, address), (0, State::Here(picture)));
            }
        }
    }

    fn coming(&self, name: &str, now: u64) {
        self.all.borrow_mut().insert(name.into(), (now, State::Coming));
    }

    /// Lets go of the decoded pictures of mails that are not open any more. They come back from the disk or from the mail within a frame or two.
    pub fn tidy(&self, seen: &HashSet<String>) {
        let now = self.clock.get();
        self.all.borrow_mut().retain(|name, (used, state)| *used >= now || !matches!(state, State::Here(_)) || seen.contains(name));
    }

    fn load(&self, address: String, name: String) {
        // Mails write addresses with signs that do not belong there, such as spaces.
        let url = NSURL::URLWithString(&NSString::from_str(&address)).or_else(|| NSURL::URLWithString(&NSString::from_str(&address.replace(' ', "%20"))));
        let Some(url) = url else { return come(name, None) };
        let host = url.host().map(|host| host.to_string()).unwrap_or_default();
        let ask = NSMutableURLRequest::requestWithURL(&url);
        ask.setValue_forHTTPHeaderField(Some(&NSString::from_str("image/avif,image/webp,image/png,image/*;q=0.8,*/*;q=0.5")), &NSString::from_str("Accept"));
        // What every Mac says, so that the sender learns nothing about this one.
        ask.setValue_forHTTPHeaderField(Some(&NSString::from_str("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)")), &NSString::from_str("User-Agent"));
        let quick = self.quick.clone();
        ask.setAssumesHTTP3Capable(quick.lock().is_ok_and(|quick| quick.1.contains(&host)));
        let name = Cell::new(Some(name));
        let block = RcBlock::new(move |data: *mut NSData, response: *mut NSURLResponse, _error: *mut NSError| {
            // SAFETY: the system hands over valid objects or nothing.
            let (data, response) = unsafe { (data.as_ref(), response.as_ref()) };
            let answer = response.and_then(|response| response.downcast_ref::<NSHTTPURLResponse>());
            if answer.and_then(|answer| answer.valueForHTTPHeaderField(&NSString::from_str("Alt-Svc"))).is_some_and(|other| other.to_string().contains("h3=")) {
                remember(&quick, &host);
            }
            let good = answer.is_some_and(|answer| answer.statusCode() == 200);
            if let Some(name) = name.take() {
                come(name, data.filter(|_| good).map(NSData::to_vec));
            }
        });
        // SAFETY: the block takes what the system hands over and may run on any thread.
        unsafe { self.session.dataTaskWithRequest_completionHandler(&ask, &block) }.resume();
    }

    /// A picture has arrived, or is not to be had. All that come within one frame are shown together.
    fn arrived(&self, name: String, picture: Option<Picture>) {
        let used = self.clock.get();
        self.all.borrow_mut().insert(name, (used, picture.map_or(State::Gone, State::Here)));
        if !self.due.replace(true) {
            let soon = DispatchTime::try_from(Duration::from_millis(16)).unwrap_or(DispatchTime::NOW);
            let _ = DispatchQueue::main().after(soon, || crate::with_window(|w| {
                w.reader.pictures.due.set(false);
                crate::reader::pictured();
            }));
        }
    }

    /// Nobody sees the window: every picture goes. They come back from the disk.
    pub fn rest(&self) {
        self.all.borrow_mut().retain(|_, (_, state)| matches!(state, State::Coming));
    }

    /// What did not come is asked for again when the mail is opened next, as after a time without a network.
    pub fn retry(&self) {
        // All mails of one conversation count as used now, so that none of them pushes out the pictures of another.
        self.clock.set(self.clock.get() + 1);
        self.all.borrow_mut().retain(|_, (_, state)| !matches!(state, State::Gone));
    }
}

fn remember(quick: &Mutex<(PathBuf, HashSet<String>)>, host: &str) {
    let Ok(mut quick) = quick.lock() else { return };
    if quick.1.len() < 5000 && quick.1.insert(host.into()) {
        let lines: Vec<&str> = quick.1.iter().map(String::as_str).collect();
        let _ = std::fs::write(&quick.0, lines.join("\n"));
    }
}

/// Decodes on the thread it is called on, and hands the picture to the window.
fn come(name: String, bytes: Option<Vec<u8>>) {
    let picture = bytes.and_then(|bytes| decode(&bytes));
    DispatchQueue::main().exec_async(move || crate::with_window(|w| w.reader.pictures.arrived(name, picture)));
}

/// A picture that came with the mail. Large ones have to be fetched from Gmail.
fn sent(mail: u32, called: String, name: String) {
    let called = NSString::from_str(&called).stringByRemovingPercentEncoding().map_or(called, |called| called.to_string());
    let give = Box::new(move |whole: Option<&Message>| match whole.and_then(|whole| whole.picture(&called)) {
        Some((_, Sent::Here(bytes))) => come(name, Some(bytes)),
        Some((_, Sent::There(at))) => {
            DispatchQueue::main().exec_async(move || crate::with_mails(|mails| mails.tell(Event::Bytes(mail, at, Box::new(move |bytes| come(name, bytes))))));
        }
        None => come(name, None),
    });
    crate::with_mails(|mails| mails.tell(Event::Whole(mail, give)));
}

/// A photo in at most so many dots a side, for the card of its file or the disc of a person.
pub fn small(source: &CGImageSource, n: usize, most: i64) -> Option<CFRetained<CGImage>> {
    // SAFETY: the options go with the types that ImageIO asks for.
    unsafe {
        let (yes, most) = (CFBoolean::new(true), CFNumber::new_i64(most));
        let keys: [&CFString; 4] = [kCGImageSourceShouldCacheImmediately, kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize];
        let values: [&CFType; 4] = [yes.as_ref(), yes.as_ref(), yes.as_ref(), most.as_ref()];
        source.thumbnail_at_index(n, Some(CFDictionary::from_slices(&keys, &values).as_opaque()))
    }
}

fn decode(bytes: &[u8]) -> Option<Picture> {
    // SAFETY: the options go with the types that ImageIO asks for.
    unsafe {
        let source = CGImageSource::with_data(&CFData::from_bytes(bytes), None)?;
        let yes = CFBoolean::new(true);
        let options = |most: Option<&CFNumber>| {
            let mut keys: Vec<&CFString> = vec![kCGImageSourceShouldCacheImmediately];
            let mut values: Vec<&CFType> = vec![yes.as_ref()];
            if let Some(most) = most {
                keys.extend([kCGImageSourceCreateThumbnailFromImageAlways, kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize]);
                values.extend([yes.as_ref(), yes.as_ref(), most.as_ref() as &CFType]);
            }
            CFDictionary::from_slices(&keys, &values)
        };
        // Nothing is decoded for this first one. It only tells the size.
        let about = source.image_at_index(0, None)?;
        let (wide, high) = (CGImage::width(Some(&about)), CGImage::height(Some(&about)));
        let most = CFNumber::new_i64((wide.max(high) * WIDEST / wide.max(1)) as i64);
        let image = if wide <= WIDEST {
            source.image_at_index(0, Some(options(None).as_opaque()))?
        } else {
            source.thumbnail_at_index(0, Some(options(Some(&most)).as_opaque()))?
        };
        let size = (wide as f32, high as f32);
        // A photo is no logo, and bringing it down would take longer.
        let print = (wide <= 1400 && high <= 500).then(|| gray(&image)).flatten().and_then(|gray| logo::print(&gray, size));
        // shortcut: one that lets the ground through stays still, because the first picture is drawn under it. Leave that out of the drawing when somebody
        // misses such a one.
        let moves = (bytes.starts_with(b"GIF8") && bytes.len() < 12 << 20 && source.count() > 1 && is_full(&image)).then(|| bytes.to_vec());
        Some(Picture { image: Spare::new(image), size, moves, print })
    }
}

/// Whether nothing shows through the picture.
fn is_full(image: &CGImage) -> bool {
    const SIDE: usize = 64;
    let mut dots = [0_u8; SIDE * SIDE];
    // SAFETY: the dots are one byte each and outlive the canvas.
    let Some(to) = (unsafe { CGBitmapContextCreate(dots.as_mut_ptr().cast(), SIDE, SIDE, 8, SIDE, None, CGImageAlphaInfo::Only.0) }) else { return false };
    CGContext::draw_image(Some(&to), rect(0.0, 0.0, SIDE as f64, SIDE as f64), Some(image));
    drop(to);
    dots.iter().all(|dot| *dot > 250)
}

/// The picture in so few shades and dots that two copies of it look the same.
fn gray(image: &CGImage) -> Option<[u8; logo::WIDE * logo::HIGH]> {
    let mut dots = [255_u8; logo::WIDE * logo::HIGH];
    let space = CGColorSpace::new_device_gray();
    // SAFETY: the dots are one byte each and outlive the canvas.
    let to = unsafe { CGBitmapContextCreate(dots.as_mut_ptr().cast(), logo::WIDE, logo::HIGH, 8, logo::WIDE, space.as_deref(), CGImageAlphaInfo::None.0) }?;
    CGContext::set_interpolation_quality(Some(&to), CGInterpolationQuality::High);
    CGContext::draw_image(Some(&to), rect(0.0, 0.0, logo::WIDE as f64, logo::HIGH as f64), Some(image));
    drop(to);
    Some(dots)
}
