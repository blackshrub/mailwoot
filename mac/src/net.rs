//! What the engine needs from macOS: requests through the system's own network code, which speaks HTTP/2 and HTTP/3 over one shared
//! connection, a word when the network comes and goes, and the Keychain.
use std::ffi::{c_int, c_void};
use std::ptr::{null, null_mut};
use std::sync::{Mutex, PoisonError};

use block2::{Block, RcBlock};
use dispatch2::DispatchQueue;
use engine::face::is_outside;
use engine::sync::{Method, Reply};
use engine::worker::{Done, Keys, Request};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, class, define_class, msg_send};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSError, NSHTTPURLResponse, NSMutableURLRequest, NSNumber, NSString, NSURL, NSURLRequest, NSURLResponse, NSURLSession, NSURLSessionConfiguration, NSURLSessionDelegate, NSURLSessionTask,
    NSURLSessionTaskDelegate,
};

#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_path_monitor_create() -> *mut AnyObject;
    fn nw_path_monitor_set_update_handler(monitor: *mut AnyObject, handler: &Block<dyn Fn(*mut AnyObject)>);
    fn nw_path_monitor_set_queue(monitor: *mut AnyObject, queue: &DispatchQueue);
    fn nw_path_monitor_start(monitor: *mut AnyObject);
    fn nw_path_get_status(path: *mut AnyObject) -> c_int;
    fn nw_path_is_expensive(path: *mut AnyObject) -> bool;
    fn nw_path_is_constrained(path: *mut AnyObject) -> bool;
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecClass: &'static NSString;
    static kSecClassGenericPassword: &'static NSString;
    static kSecAttrService: &'static NSString;
    static kSecReturnData: &'static NSString;
    static kSecValueData: &'static NSString;
    fn SecItemCopyMatching(query: &NSDictionary<NSString, AnyObject>, result: *mut *mut NSData) -> i32;
    fn SecItemAdd(item: &NSDictionary<NSString, AnyObject>, result: *mut *mut AnyObject) -> i32;
    fn SecItemDelete(query: &NSDictionary<NSString, AnyObject>) -> i32;
    fn SecItemUpdate(query: &NSDictionary<NSString, AnyObject>, change: &NSDictionary<NSString, AnyObject>) -> i32;
    fn SecCertificateCreateWithData(allocator: *const c_void, data: &NSData) -> *mut AnyObject;
    fn SecPolicyCreateSSL(server: u8, host: &NSString) -> *mut AnyObject;
    fn SecTrustCreateWithCertificates(certificates: &NSArray<AnyObject>, policy: &AnyObject, trust: *mut *mut AnyObject) -> i32;
    fn SecTrustEvaluateWithError(trust: &AnyObject, error: *mut *mut NSError) -> bool;
}

/// Whether macOS takes these certificates for this host, as Safari does. What the person or their company allowed on this Mac counts as well.
pub fn trusts(certificates: &[&[u8]], host: &str) -> bool {
    // SAFETY: everything that is created here belongs to us, and the system reads what the names say.
    unsafe {
        let all: Vec<_> = certificates.iter().filter_map(|one| Retained::from_raw(SecCertificateCreateWithData(null(), &NSData::with_bytes(one)))).collect();
        let Some(policy) = Retained::from_raw(SecPolicyCreateSSL(1, &NSString::from_str(host))) else { return false };
        let mut trust = null_mut();
        let code = SecTrustCreateWithCertificates(&NSArray::from_retained_slice(&all), &policy, &mut trust);
        let trust = Retained::from_raw(trust);
        all.len() == certificates.len() && code == 0 && trust.is_some_and(|trust| SecTrustEvaluateWithError(&trust, null_mut()))
    }
}

unsafe extern "C" {
    fn CC_SHA256(data: *const u8, length: u32, digest: *mut u8) -> *mut u8;
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut digest = [0; 32];
    // SAFETY: the system writes 32 bytes and reads as many as it is told.
    unsafe { CC_SHA256(data.as_ptr(), data.len() as u32, digest.as_mut_ptr()) };
    digest
}

/// The files on their way, each by the address it is asked from.
static FILES: Mutex<Vec<(String, Retained<NSURLSessionTask>)>> = Mutex::new(vec![]);

/// How many bytes of the answer are here, and how many it has if the server told. `at` is the name that Gmail has for the file.
pub fn received(at: &str) -> Option<(i64, Option<i64>)> {
    let files = FILES.lock().unwrap_or_else(PoisonError::into_inner);
    let (_, task) = files.iter().find(|(url, _)| url.ends_with(at))?;
    Some((task.countOfBytesReceived(), Some(task.countOfBytesExpectedToReceive()).filter(|all| *all > 0)))
}

define_class!(
    // SAFETY: NSObject asks nothing of the classes under it.
    #[unsafe(super(NSObject))]
    #[name = "EmailOutside"]
    /// Goes along when a server on the internet sends a request on, but not into the network at home or to this Mac.
    struct Outside;

    // SAFETY: nothing in it needs more.
    unsafe impl NSObjectProtocol for Outside {}

    // SAFETY: the same.
    unsafe impl NSURLSessionDelegate for Outside {}

    // SAFETY: the method takes what the system hands over, and answers once.
    unsafe impl NSURLSessionTaskDelegate for Outside {
        #[unsafe(method(URLSession:task:willPerformHTTPRedirection:newRequest:completionHandler:))]
        fn goes_on(&self, _session: &NSURLSession, _task: &NSURLSessionTask, _answer: &NSHTTPURLResponse, next: &NSURLRequest, then: &Block<dyn Fn(*mut NSURLRequest)>) {
            let host = next.URL().and_then(|url| url.host()).map(|host| host.to_string()).unwrap_or_default();
            then.call((if is_outside(&host) { std::ptr::from_ref(next).cast_mut() } else { null_mut() },));
        }
    }
);

/// For addresses that a mail or a stranger's page names, which may only lead out to the internet.
pub fn outside(how: &NSURLSessionConfiguration) -> Retained<NSURLSession> {
    // SAFETY: the usual way to make an object, and the session keeps it.
    let guard: Retained<Outside> = unsafe { msg_send![super(Outside::alloc().set_ivars(())), init] };
    let (guard, queue): (&ProtocolObject<dyn NSURLSessionDelegate>, Option<&AnyObject>) = (ProtocolObject::from_ref(&*guard), None);
    // SAFETY: the method takes these three, and makes a queue of its own where it gets none.
    unsafe { msg_send![class!(NSURLSession), sessionWithConfiguration: how, delegate: guard, delegateQueue: queue] }
}

/// Carries the requests of all accounts. Nothing is kept on disk: no cookies, no cache.
pub fn sender() -> impl Fn(Request, Done) {
    let how = NSURLSessionConfiguration::ephemeralSessionConfiguration();
    how.setURLCache(None);
    how.setHTTPCookieStorage(None);
    how.setHTTPShouldSetCookies(false);
    // A minute without a single byte. The whole of a large mail may take longer.
    how.setTimeoutIntervalForRequest(60.0);
    how.setTimeoutIntervalForResource(900.0);
    let session = NSURLSession::sessionWithConfiguration(&how);
    move |request, done| {
        let Some(url) = NSURL::URLWithString(&NSString::from_str(&request.url)) else { return done(Reply::Unsent) };
        let asked = NSMutableURLRequest::requestWithURL(&url);
        asked.setHTTPMethod(&NSString::from_str(match request.method {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
        }));
        let head = |name: &str, value: &str| asked.setValue_forHTTPHeaderField(Some(&NSString::from_str(value)), &NSString::from_str(name));
        if !request.token.is_empty() {
            head("Authorization", &format!("Bearer {}", request.token));
        }
        for (name, value) in &request.more {
            head(name, value);
        }
        let harmless = request.method == Method::Get;
        if let Some(body) = request.body {
            head("Content-Type", request.kind);
            asked.setHTTPBody(Some(&NSData::with_bytes(&body)));
        }
        let done = std::cell::Cell::new(Some(done));
        let file = harmless.then(|| request.url.clone()).filter(|url| url.contains("/attachments/"));
        let over = file.clone();
        let block = RcBlock::new(move |data: *mut NSData, response: *mut NSURLResponse, error: *mut NSError| {
            if let Some(url) = &over {
                FILES.lock().unwrap_or_else(PoisonError::into_inner).retain(|(one, _)| one != url);
            }
            // SAFETY: the system hands over valid objects or nothing.
            let (data, response, error) = unsafe { (data.as_ref(), response.as_ref(), error.as_ref()) };
            let reply = match (response.and_then(|response| response.downcast_ref::<NSHTTPURLResponse>()), error) {
                (Some(response), None) => Reply::Answer(response.statusCode() as u16, data.map(NSData::to_vec).unwrap_or_default()),
                // No such host, no way to it, no network, or no safe connection: Gmail never saw it.
                (_, Some(error)) if harmless || matches!(error.code(), -1003 | -1004 | -1006 | -1206..=-1200) => Reply::Unsent,
                _ => Reply::Lost,
            };
            if let Some(done) = done.take() {
                done(reply);
            }
        });
        // SAFETY: the block takes what the system hands over, and `Done` may run on any thread.
        let task = unsafe { session.dataTaskWithRequest_completionHandler(&asked, &block) };
        if let Some(url) = file {
            FILES.lock().unwrap_or_else(PoisonError::into_inner).push((url, task.clone().into_super()));
        }
        task.resume();
    }
}

/// Says whether there is a network, and whether it is one to be careful with: the phone of the person, or one where they chose Low Data Mode. Now and
/// after each change, for as long as the program runs.
pub fn watch(tell: impl Fn(bool, bool) + 'static) {
    const NONE: c_int = 2;
    // SAFETY: as Apple's documentation shows it. The monitor is never given back, so it stays valid.
    unsafe {
        let monitor = nw_path_monitor_create();
        nw_path_monitor_set_update_handler(monitor, &RcBlock::new(move |path: *mut AnyObject| {
            tell(nw_path_get_status(path) != NONE, nw_path_is_expensive(path) || nw_path_is_constrained(path));
        }));
        nw_path_monitor_set_queue(monitor, DispatchQueue::main());
        nw_path_monitor_start(monitor);
    }
}

/// All keys are one entry, so macOS asks for permission at most once.
fn entry() -> (Vec<&'static NSString>, Vec<Retained<AnyObject>>) {
    let name = if crate::option("--keychain").is_some() { "com.mailwoot.trial accounts".into() } else { format!("{} accounts", crate::ID) };
    // SAFETY: the names are there as long as the program runs.
    unsafe { (vec![kSecClass, kSecAttrService], vec![kSecClassGenericPassword.into(), NSString::from_str(&name).into()]) }
}

fn with(name: &'static NSString, value: Retained<AnyObject>) -> Retained<NSDictionary<NSString, AnyObject>> {
    let (mut names, mut values) = entry();
    names.push(name);
    values.push(value);
    NSDictionary::from_retained_objects(&names, &values)
}

const NOT_THERE: i32 = -25300;

/// `None` when macOS or the person does not let us read them. The app that made the entry reads it without a question, and so does each later
/// version, because macOS goes by the signature. An entry of a copy with another signature, such as one built from source, brings up the question
/// each time it is read. So it is asked once: after that the entry is made anew and belongs to this signature. Without `asks` no question comes up,
/// and `None` also means that the Mac is locked.
pub fn keys(asks: bool) -> Option<Keys> {
    if is_trial() {
        return Some(KNOWN.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_default());
    }
    let (code, mut keys) = without_question(read);
    if code != 0 && code != NOT_THERE {
        crate::measure::log(&format!("the sign-in is locked: {code}"));
        if !asks {
            return None;
        }
        keys = read().1;
        keys.as_ref().inspect(|keys| _ = renew(keys));
    }
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner).clone_from(&keys);
    keys
}

/// A copy with a folder of its own for the mail never touches the Keychain: the entry there is the one of the person's own Mailwoot. macOS would ask
/// about each start of such a copy, and whoever says yes hands it their accounts.
pub fn is_trial() -> bool {
    crate::option("--data").is_some()
}

/// The keys as this program has read or written them last, so that it never asks for them a second time.
static KNOWN: Mutex<Option<Keys>> = Mutex::new(None);

/// Makes the entry anew, so that it belongs to this signature. Taking out an entry needs no permission.
fn renew(keys: &Keys) -> bool {
    // The worker keeps all keys and hands them over with each change, so what fails twice here is made good then.
    forget() && (add(keys) || add(keys))
}

/// Carries this out with an error in the place of a question. Where macOS has no such switch any more, it asks as always.
fn without_question<T>(what: impl FnOnce() -> T) -> T {
    type Switch = unsafe extern "C" fn(u8) -> i32;
    // SAFETY: the name ends with a zero, and the type is the one in Apple's header.
    let switch = unsafe { std::mem::transmute::<*mut c_void, Option<Switch>>(libc::dlsym(libc::RTLD_DEFAULT, c"SecKeychainSetUserInteractionAllowed".as_ptr())) };
    // SAFETY: the switch takes a yes or a no.
    let set = |on: bool| if let Some(switch) = switch { _ = unsafe { switch(on.into()) } };
    set(false);
    let done = what();
    set(true);
    done
}

/// For trials, with an entry of their own: whether what one signature has kept can be used by another without a question.
pub fn try_keychain(step: &str) {
    let mine = || Keys::from([("trial".to_owned(), "key".to_owned())]);
    let done = without_question(|| match step {
        "make" => renew(&mine()),
        "read" => read().1 == Some(mine()),
        "change" => change(&mine()),
        "forget" => forget(),
        _ => false,
    });
    println!("{}", if done { "done" } else { "macOS asks" });
}

fn read() -> (i32, Option<Keys>) {
    let mut found = null_mut();
    // SAFETY: the entry holds data, and what comes back belongs to us.
    let (code, data) = unsafe {
        let code = SecItemCopyMatching(&with(kSecReturnData, NSNumber::new_bool(true).into()), &mut found);
        (code, Retained::from_raw(found))
    };
    let keys = match data {
        Some(data) if code == 0 => serde_json::from_slice(&data.to_vec()).ok(),
        _ => (code == NOT_THERE).then(Keys::new),
    };
    (code, keys)
}

/// Adds these to the ones that are kept already, and takes those out that are empty. Says no when macOS did not take them.
pub fn keep(more: &Keys) -> bool {
    let (code, found) = if is_trial() { (0, keys(false)) } else { without_question(read) };
    let is_ours = code == 0 || code == NOT_THERE;
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner).clone();
    // Never over keys that could not be read: every one of them would mean signing in again.
    let Some(mut keys) = (if is_ours { found } else { known().or_else(|| keys(true)) }) else { return false };
    keys.extend(more.clone());
    keys.retain(|_, key| !key.is_empty());
    let done = is_trial() || if is_ours { change(&keys) || add(&keys) } else { renew(&keys) };
    *KNOWN.lock().unwrap_or_else(PoisonError::into_inner) = Some(keys);
    done
}

fn change(keys: &Keys) -> bool {
    let (names, values) = entry();
    // SAFETY: both hold what their names say.
    unsafe { SecItemUpdate(&NSDictionary::from_retained_objects(&names, &values), &NSDictionary::from_retained_objects(&[kSecValueData], &[packed(keys).into()])) == 0 }
}

fn add(keys: &Keys) -> bool {
    // SAFETY: the entry holds what its names say.
    unsafe { SecItemAdd(&with(kSecValueData, packed(keys).into()), null_mut()) == 0 }
}

/// Takes every key out, for whoever wants to start as new. Says no when macOS kept them.
pub fn forget() -> bool {
    if is_trial() {
        return true;
    }
    let (names, values) = entry();
    // SAFETY: the entry holds what its names say.
    matches!(unsafe { SecItemDelete(&NSDictionary::from_retained_objects(&names, &values)) }, 0 | NOT_THERE)
}

fn packed(keys: &Keys) -> Retained<NSData> {
    NSData::with_bytes(&serde_json::to_vec(keys).expect("text can be written as JSON"))
}
