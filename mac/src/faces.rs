//! The pictures of senders in their discs: the logo of a company from the company itself, the photo of a person from the Contacts of this Mac, and the
//! owner's own photo from Google. The letters stand there until one is found, and stay where there is none.
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr::null_mut;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier};
use engine::face::{self, Faces, Known};
use engine::when;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::msg_send;
use objc2_core_foundation::{CFData, CFRetained};
use objc2_core_graphics::{CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, kCGColorSpaceSRGB};
use objc2_foundation::{NSArray, NSData, NSError, NSHTTPURLResponse, NSMutableURLRequest, NSString, NSURL, NSURLResponse, NSURLSession, NSURLSessionConfiguration};
use objc2_image_io::CGImageSource;

use crate::draw::rect;
use crate::{measure, settings, toast};

pub type Face = CFRetained<CGImage>;

/// So many are looked for at once, and so many wait. Whoever scrolls through years of mail wants the last ones first and never sees the others.
const AT_ONCE: usize = 4;
const WAITING: usize = 40;
/// Each takes 25 KB, so this is 6 MB when the list was scrolled for long.
const HELD: usize = 256;
/// A server that did not answer is left alone for so long.
const PAUSE: Duration = Duration::from_secs(600);
/// The largest file that is looked at.
const LARGE: usize = 4 << 20;

struct Book {
    kept: Faces,
    /// `None` for those that have none.
    held: HashMap<String, Option<Face>>,
    waits: Vec<Job>,
    busy: usize,
    tried: HashMap<String, Instant>,
    /// Came since the window was drawn last.
    came: HashSet<String>,
}

enum Job {
    /// The logo of a place.
    Logo(String),
    /// An address in Contacts.
    Person(String),
    /// The address of an account, and where Google has its photo.
    Own(String, String),
}

impl Job {
    fn name(&self) -> &str {
        match self {
            Self::Logo(name) | Self::Person(name) | Self::Own(name, _) => name,
        }
    }
}

enum Found {
    Dots(Vec<u8>),
    Nothing,
    /// Nobody answered, which says nothing about whether there is one.
    Silence,
}

thread_local! {
    static BOOK: RefCell<Option<Book>> = const { RefCell::new(None) };
    static DUE: Cell<bool> = const { Cell::new(false) };
    /// The accounts that were added before Mailwoot asked Google for the photo. Google has to hear from the person that it may show it.
    static SHY: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
    /// The person allowed it for one account, so the next one is offered too.
    static GOES_ON: Cell<bool> = const { Cell::new(false) };
}

pub fn open(folder: &Path) {
    if let Ok(kept) = Faces::open(folder) {
        BOOK.replace(Some(Book { kept, held: HashMap::new(), waits: vec![], busy: 0, tried: HashMap::new(), came: HashSet::new() }));
    }
}

/// The picture that stands for this address now. If there may be one that is not here, it is looked for. `trusted` when nothing is odd about the
/// sender: a photo or a logo beside a false one would help the lie.
pub fn face(address: &str, trusted: bool) -> Option<Face> {
    let (wanted, outside, contacts) = settings::with(|settings| (settings.profile_pictures, settings.autoload_images, settings.contact_photos));
    if !trusted || !wanted || address.is_empty() {
        return None;
    }
    let low = address.to_lowercase();
    BOOK.with_borrow_mut(|book| {
        let book = book.as_mut()?;
        book.see(&low, false, contacts).or_else(|| book.see(&face::place(&low)?, outside, false))
    })
}

/// Whether Google gives the photo of this account only after the person has allowed it.
pub fn is_shy(address: &str) -> bool {
    SHY.with_borrow(|shy| shy.contains(&address.to_lowercase()))
}

/// Says once that the photos are missing and how they come, and again for the next account after the person allowed one.
fn offer(next: bool) {
    let Some(first) = SHY.with_borrow(|shy| shy.first().cloned()) else { return };
    if !next && (settings::with(|settings| settings.photo_offered || !settings.profile_pictures) || measure::on() || !crate::in_sight()) {
        return;
    }
    settings::change(|settings| settings.photo_offered = true);
    let text = format!("Google can show your photo for {first}. It asks you once.");
    toast::show(&text, Some(("Show My Photo", Box::new(move || {
        GOES_ON.set(true);
        crate::sign_in_to(&first);
    }))), 15.0);
}

/// Google said where the photo of the owner of this address is, or that it has not been asked whether we may know.
pub fn own(address: &str, at: String) {
    let low = address.to_lowercase();
    if at.is_empty() {
        if SHY.with_borrow_mut(|shy| shy.insert(low)) {
            crate::prefs::renew();
            // All accounts have said so by then.
            crate::later(4_000, || offer(false));
        }
        return;
    }
    if SHY.with_borrow_mut(|shy| shy.remove(&low)) {
        crate::prefs::renew();
        if GOES_ON.take() {
            crate::later(1_500, || offer(true));
        }
    }
    BOOK.with_borrow_mut(|book| if let Some(book) = book
        && let (known, _) = book.kept.find(&low, now())
        // People change their photo a few times in their life.
        && (known == Known::New || book.kept.age(&low, now()) > 7 * 24 * 3600)
    {
        book.want(Job::Own(low, at));
    });
    go_on();
}

/// The account is gone from this Mac, and its photo goes with it.
pub fn forget(address: &str) {
    let low = address.to_lowercase();
    BOOK.with_borrow_mut(|book| if let Some(book) = book {
        let _ = book.kept.forget(&low);
        book.held.remove(&low);
    });
}

/// For trials: a logo for a place or an address that only exists in invented mail.
pub fn invent(place: &str, svg: &[u8]) {
    let dots = face::paint(svg).and_then(|(dots, wide, high)| face::dress(&dots, wide, high));
    BOOK.with_borrow_mut(|book| if let Some(book) = book {
        let _ = book.kept.keep(place, dots.as_deref(), now());
    });
}

fn now() -> u32 {
    when::now()
}

impl Book {
    fn see(&mut self, name: &str, outside: bool, contacts: bool) -> Option<Face> {
        if let Some(held) = self.held.get(name) {
            return held.clone();
        }
        let (known, due) = self.kept.find(name, now());
        let face = if let Known::Here(n) = known { self.kept.dots(n).and_then(|dots| image(&dots)) } else { None };
        let is_person = name.contains('@');
        let asks = if is_person { contacts && face.is_none() } else { due && outside && face::is_public(name) && !crate::is_offline() };
        if asks && self.tried.get(name).is_none_or(|at| at.elapsed() > PAUSE) {
            self.want(if is_person { Job::Person(name.into()) } else { Job::Logo(name.into()) });
        }
        // As long as the answer is open, nothing is noted.
        if face.is_some() || !asks && known == Known::Nothing {
            self.hold(name, face.clone());
        }
        face
    }

    fn hold(&mut self, name: &str, face: Option<Face>) {
        if self.held.len() >= HELD {
            self.held.clear();
        }
        self.held.insert(name.into(), face);
    }

    fn want(&mut self, job: Job) {
        self.tried.insert(job.name().into(), Instant::now());
        self.waits.push(job);
        if self.waits.len() > WAITING {
            let passed = self.waits.remove(0);
            self.tried.remove(passed.name());
        }
        if self.busy < AT_ONCE {
            // Not within the drawing that asked.
            DispatchQueue::main().exec_async(go_on);
        }
    }
}

/// Begins with the next ones, the newest first.
fn go_on() {
    loop {
        let job = BOOK.with_borrow_mut(|book| {
            let book = book.as_mut().filter(|book| book.busy < AT_ONCE)?;
            let job = book.waits.pop()?;
            book.busy += 1;
            Some(job)
        });
        let Some(job) = job else { return };
        DispatchQueue::global_queue(GlobalQueueIdentifier::QualityOfService(DispatchQoS::Utility)).exec_async(move || {
            let found = match &job {
                Job::Logo(place) => logo(place),
                Job::Person(address) => person(address).map_or(Found::Nothing, Found::Dots),
                Job::Own(_, at) => match get(at) {
                    Some((bytes, _)) => read(&bytes).map_or(Found::Nothing, Found::Dots),
                    None => Found::Silence,
                },
            };
            DispatchQueue::main().exec_async(move || {
                arrived(&job, found);
                go_on();
            });
        });
    }
}

fn arrived(job: &Job, found: Found) {
    BOOK.with_borrow_mut(|book| {
        let Some(book) = book else { return };
        book.busy -= 1;
        let name = job.name();
        let dots = match &found {
            Found::Dots(dots) => Some(&**dots),
            Found::Nothing => None,
            Found::Silence => return,
        };
        // Contacts are asked anew after each start, because the person can change them at any time.
        if !matches!(job, Job::Person(_)) {
            let _ = book.kept.keep(name, dots, now());
        }
        let face = dots.and_then(image);
        if face.is_some() {
            book.came.insert(name.into());
        }
        if face.is_some() || !book.held.contains_key(name) {
            book.hold(name, face);
        }
    });
    // Those that come close together are drawn together.
    if !DUE.replace(true) {
        crate::later(50, || {
            DUE.set(false);
            let came = BOOK.with_borrow_mut(|book| book.as_mut().map(|book| std::mem::take(&mut book.came)).unwrap_or_default());
            if !came.is_empty() {
                crate::faced(&|address| {
                    let low = address.to_lowercase();
                    came.contains(&low) || face::place(&low).is_some_and(|place| came.contains(&place))
                });
            }
        });
    }
}

/// A logo that a place publishes for its mail, or else the icon of its website.
fn logo(place: &str) -> Found {
    let published = text(&format!("default._bimi.{place}"));
    if let Ok(Some(text)) = &published
        && let Some(at) = face::published(text)
        && let Some(dots) = get(&at).and_then(|(bytes, _)| read(&bytes))
    {
        return Found::Dots(dots);
    }
    if let Some(dots) = get(&format!("https://{place}/apple-touch-icon.png")).and_then(|(bytes, _)| read(&bytes)) {
        return Found::Dots(dots);
    }
    let Some((page, base)) = get(&format!("https://{place}/")).or_else(|| get(&format!("https://www.{place}/"))) else {
        return if published.is_ok() { Found::Nothing } else { Found::Silence };
    };
    let mut all = face::icons(&String::from_utf8_lossy(&page), &base);
    all.truncate(4);
    all.push(format!("{}/favicon.ico", base.splitn(4, '/').take(3).collect::<Vec<_>>().join("/")));
    all.iter().find_map(|at| get(at).and_then(|(bytes, _)| read(&bytes))).map_or(Found::Nothing, Found::Dots)
}

thread_local! {
    static SESSION: Retained<NSURLSession> = {
        let how = NSURLSessionConfiguration::ephemeralSessionConfiguration();
        how.setHTTPCookieStorage(None);
        how.setHTTPShouldSetCookies(false);
        how.setURLCache(None);
        how.setTimeoutIntervalForRequest(8.0);
        how.setTimeoutIntervalForResource(15.0);
        NSURLSession::sessionWithConfiguration(&how)
    };
}

/// Gets a file on the thread it is called on. With the address where it really was.
fn get(at: &str) -> Option<(Vec<u8>, String)> {
    let url = NSURL::URLWithString(&NSString::from_str(at)).filter(|url| url.scheme().is_some_and(|scheme| scheme.to_string().eq_ignore_ascii_case("https")))?;
    let ask = NSMutableURLRequest::requestWithURL(&url);
    ask.setValue_forHTTPHeaderField(Some(&NSString::from_str("image/avif,image/webp,image/png,image/*;q=0.8,*/*;q=0.5")), &NSString::from_str("Accept"));
    // What every Mac says, so that the place learns nothing about this one.
    ask.setValue_forHTTPHeaderField(Some(&NSString::from_str("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)")), &NSString::from_str("User-Agent"));
    let (send, wait) = mpsc::channel();
    let block = RcBlock::new(move |data: *mut NSData, response: *mut NSURLResponse, _error: *mut NSError| {
        // SAFETY: the system hands over valid objects or nothing.
        let (data, response) = unsafe { (data.as_ref(), response.as_ref()) };
        let answer = response.and_then(|response| response.downcast_ref::<NSHTTPURLResponse>()).filter(|answer| answer.statusCode() == 200);
        let at = answer.and_then(|answer| answer.URL()).and_then(|url| url.absoluteString()).map(|at| at.to_string());
        let _ = send.send(at.zip(data.filter(|data| data.length() <= LARGE).map(NSData::to_vec)));
    });
    // SAFETY: the block takes what the system hands over and may run on any thread.
    SESSION.with(|session| unsafe { session.dataTaskWithRequest_completionHandler(&ask, &block) }.resume());
    wait.recv_timeout(Duration::from_secs(20)).ok().flatten().map(|(at, bytes)| (bytes, at))
}

/// Whatever a picture is, as the dots of its disc.
fn read(bytes: &[u8]) -> Option<Vec<u8>> {
    if face::is_drawing(bytes) {
        return face::paint_apart(&std::env::current_exe().ok()?, bytes);
    }
    // SAFETY: the data lives as long as the source.
    let source = unsafe { CGImageSource::with_data(&CFData::from_bytes(bytes), None) }?;
    // An icon file holds the same picture in several sizes.
    // SAFETY: the numbers are below the count.
    let large = (0..unsafe { source.count() }.min(20)).max_by_key(|n| unsafe { source.image_at_index(*n, None) }.map_or(0, |one| CGImage::width(Some(&one))))?;
    let small = crate::pictures::small(&source, large, 256)?;
    let (wide, high) = (CGImage::width(Some(&small)), CGImage::height(Some(&small)));
    let mut dots = vec![0_u8; wide * high * 4];
    let to = canvas(&mut dots, wide, high)?;
    CGContext::draw_image(Some(&to), rect(0.0, 0.0, wide as f64, high as f64), Some(&small));
    drop(to);
    face::dress(&dots, wide, high)
}

fn canvas(dots: &mut [u8], wide: usize, high: usize) -> Option<CFRetained<CGContext>> {
    // SAFETY: the memory is as large as the numbers say, and whoever asks lets go of the canvas before it.
    unsafe { CGBitmapContextCreate(dots.as_mut_ptr().cast(), wide, high, 8, wide * 4, CGColorSpace::with_name(Some(kCGColorSpaceSRGB)).as_deref(), CGImageAlphaInfo::PremultipliedLast.0) }
}

fn image(dots: &[u8]) -> Option<Face> {
    let mut dots = dots.to_vec();
    let to = canvas(&mut dots, face::WIDE, face::WIDE)?;
    // The picture has a copy of its own.
    CGBitmapContextCreateImage(Some(&to))
}

#[repr(C)]
struct Service([u8; 0]);

type Reply = unsafe extern "C" fn(*mut Service, u32, u32, i32, *const c_char, u16, u16, u16, *const c_void, u32, *mut c_void);

unsafe extern "C" {
    fn DNSServiceQueryRecord(service: *mut *mut Service, flags: u32, interface: u32, name: *const c_char, kind: u16, class: u16, reply: Reply, context: *mut c_void) -> i32;
    fn DNSServiceRefSockFD(service: *mut Service) -> c_int;
    fn DNSServiceProcessResult(service: *mut Service) -> i32;
    fn DNSServiceRefDeallocate(service: *mut Service);
}

#[derive(Default)]
struct Told {
    text: Option<String>,
    /// The DNS answered, if only that there is no such text.
    answered: bool,
}

const TXT: u16 = 16;

unsafe extern "C" fn told(_: *mut Service, _: u32, _: u32, error: i32, _: *const c_char, kind: u16, _: u16, size: u16, data: *const c_void, _: u32, context: *mut c_void) {
    const NO_SUCH_NAME: i32 = -65538;
    const NO_SUCH_RECORD: i32 = -65554;
    // SAFETY: `text` waits for this call with its own `Told`.
    let told = unsafe { &mut *context.cast::<Told>() };
    if error == 0 && kind == TXT && !data.is_null() {
        // SAFETY: the system says how long the answer is.
        let mut rest = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size.into()) };
        let mut all = vec![];
        // Parts of up to 255 bytes, each after its length.
        while let Some((long, after)) = rest.split_first() {
            let long = usize::from(*long).min(after.len());
            all.extend(&after[..long]);
            rest = &after[long..];
        }
        let all = String::from_utf8_lossy(&all).into_owned();
        // A name can have several texts.
        if told.text.is_none() || face::published(&all).is_some() {
            told.text = Some(all);
        }
        told.answered = true;
    } else if matches!(error, NO_SUCH_NAME | NO_SUCH_RECORD) {
        told.answered = true;
    }
}

/// The text of a name in the DNS, asked the way that the person's Mac asks everything. `Err` when there was no answer.
fn text(name: &str) -> Result<Option<String>, ()> {
    /// Says also that there is none, and stops by itself.
    const FLAGS: u32 = 0x1000 | 0x10000;
    let name = CString::new(name).map_err(drop)?;
    let (mut service, mut answer) = (null_mut(), Told::default());
    // SAFETY: as Apple's documentation shows it. The answer lives until the question is taken back.
    unsafe {
        if DNSServiceQueryRecord(&mut service, FLAGS, 0, name.as_ptr(), TXT, 1, told, (&raw mut answer).cast()) != 0 {
            return Err(());
        }
        let mut ear = libc::pollfd { fd: DNSServiceRefSockFD(service), events: libc::POLLIN, revents: 0 };
        let end = Instant::now() + Duration::from_secs(4);
        while !answer.answered && Instant::now() < end {
            if libc::poll(&mut ear, 1, 1000) > 0 && DNSServiceProcessResult(service) != 0 {
                break;
            }
        }
        DNSServiceRefDeallocate(service);
    }
    if answer.answered { Ok(answer.text) } else { Err(()) }
}

/// A class of Contacts. The framework is only loaded for people who want its photos.
fn contacts(name: &CStr) -> Option<&'static AnyClass> {
    // SAFETY: loading a framework of the system by its path.
    unsafe { libc::dlopen(c"/System/Library/Frameworks/Contacts.framework/Contacts".as_ptr(), libc::RTLD_LAZY) };
    AnyClass::get(name)
}

fn person(address: &str) -> Option<Vec<u8>> {
    let (store, contact) = (contacts(c"CNContactStore")?, contacts(c"CNContact")?);
    // SAFETY: the methods and their types are those of Apple's headers.
    let photo = unsafe {
        let allowed: isize = msg_send![store, authorizationStatusForEntityType: 0_isize];
        // Everything, or the people that the person chose.
        if !matches!(allowed, 3 | 4) {
            return None;
        }
        let store: Retained<AnyObject> = msg_send![store, new];
        let who: Retained<AnyObject> = msg_send![contact, predicateForContactsMatchingEmailAddress: &*NSString::from_str(address)];
        let keys = NSArray::from_retained_slice(&[NSString::from_str("thumbnailImageData")]);
        let found: Option<Retained<NSArray<AnyObject>>> = msg_send![&store, unifiedContactsMatchingPredicate: &*who, keysToFetch: &*keys, error: null_mut::<*mut NSError>()];
        found?.to_vec().into_iter().find_map(|one| -> Option<Retained<NSData>> { msg_send![&one, thumbnailImageData] })?
    };
    read(&photo.to_vec())
}

/// Asks macOS whether the photos in Contacts may be used. It asks the person once and remembers what they said.
pub fn ask(then: fn(bool)) {
    let Some(store) = contacts(c"CNContactStore") else { return then(false) };
    // SAFETY: the method and the block have the types of Apple's headers. The block may run on any thread.
    unsafe {
        let store: Retained<AnyObject> = msg_send![store, new];
        // It has to live until the person has answered.
        let alive = store.clone();
        let block = RcBlock::new(move |yes: Bool, _error: *mut NSError| {
            let _ = &alive;
            let yes = yes.as_bool();
            DispatchQueue::main().exec_async(move || {
                BOOK.with_borrow_mut(|book| if let Some(book) = book {
                    book.held.clear();
                    book.tried.retain(|name, _| !name.contains('@'));
                });
                then(yes);
            });
        });
        let () = msg_send![&store, requestAccessForEntityType: 0_isize, completionHandler: &*block];
    }
}
