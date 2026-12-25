//! Leaves a list on the page of the sender, when that is the only way they offer: the page opens where nobody sees it, without cookies and
//! without a trace afterwards, and `visit.js` does there what the person would do. What it cannot do, such as signing in, stays theirs.
use std::cell::RefCell;
use std::time::{Duration, Instant};

use block2::RcBlock;
use engine::face::{host, is_outside};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSError, NSString, NSURL, NSURLRequest};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration, WKWebsiteDataStore};

use crate::draw::rect;

const SCRIPT: &str = include_str!("visit.js");
/// The page may still be building itself for so long after it came, or after something on it was pressed.
const STILL: Duration = Duration::from_secs(4);
const LONG: Duration = Duration::from_secs(20);

struct Visit {
    number: u64,
    web: Retained<WKWebView>,
    /// Whose mail shall stop.
    address: String,
    pressed: Vec<String>,
    since: Instant,
    last: Instant,
    then: Box<dyn FnOnce(bool)>,
}

thread_local! {
    static NOW: RefCell<(u64, Vec<Visit>)> = const { RefCell::new((0, vec![])) };
}

/// Goes there for this address. `then` hears whether the page said that it is done.
pub fn start(url: &str, address: String, then: impl FnOnce(bool) + 'static) {
    let there = NSURL::URLWithString(&NSString::from_str(url)).filter(|_| is_outside(host(url)) || crate::net::is_trial());
    let (Some(mtm), Some(url)) = (MainThreadMarker::new(), there) else { return then(false) };
    crate::library("WebKit");
    // SAFETY: called on the main thread, with values that the methods are documented to take.
    let web = unsafe {
        let how = WKWebViewConfiguration::new(mtm);
        how.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
        let web = WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), rect(0.0, 0.0, 900.0, 900.0), &how);
        web.loadRequest(&NSURLRequest::requestWithURL(&url));
        web
    };
    let number = NOW.with_borrow_mut(|(last, all)| {
        *last += 1;
        all.push(Visit { number: *last, web, address, pressed: vec![], since: Instant::now(), last: Instant::now(), then: Box::new(then) });
        *last
    });
    crate::later(600, move || look(number));
}

/// Looks at the page, and again until something is clear.
fn look(number: u64) {
    let asked = NOW.with_borrow(|(_, all)| {
        let visit = all.iter().find(|visit| visit.number == number)?;
        // As JSON the words of the page cannot become a part of the script.
        let call = format!("({})({}, {})", SCRIPT.trim_end(), serde_json::json!(visit.address), serde_json::json!(visit.pressed));
        Some((visit.web.clone(), call, visit.since.elapsed() > LONG))
    });
    let Some((web, script, late)) = asked else { return };
    // SAFETY: plain questions to a view that is there.
    let (busy, place) = unsafe { (web.isLoading(), web.URL()) };
    // It may have sent us on to a place at home, where nobody has a list.
    let home = place.as_ref().and_then(|url| url.host()).is_some_and(|host| !is_outside(&host.to_string())) && !crate::net::is_trial();
    // Nobody answers there, or it takes too long.
    if late || home || !busy && place.is_none() {
        return end(number, false);
    }
    let heard = RcBlock::new(move |said: *mut AnyObject, _trouble: *mut NSError| {
        // SAFETY: WebKit hands over a valid object or nothing.
        let said = unsafe { said.as_ref() }.and_then(|said| said.downcast_ref::<NSString>()).map(NSString::to_string).unwrap_or_default();
        hear(number, &said);
    });
    // SAFETY: the block takes what WebKit hands over.
    unsafe { web.evaluateJavaScript_completionHandler(&NSString::from_str(&script), Some(&heard)) };
}

fn hear(number: u64, said: &str) {
    let mut wait = 300;
    let stuck = NOW.with_borrow_mut(|(_, all)| {
        let visit = all.iter_mut().find(|visit| visit.number == number)?;
        if let Some(words) = said.strip_prefix("pressed ") {
            visit.pressed.push(words.into());
            visit.last = Instant::now();
            wait = 700;
        }
        Some(said == "stuck" && visit.last.elapsed() > STILL)
    });
    match stuck {
        None => {}
        Some(_) if said == "left" => end(number, true),
        Some(true) => end(number, false),
        Some(false) => crate::later(wait, move || look(number)),
    }
}

fn end(number: u64, left: bool) {
    let visit = NOW.with_borrow_mut(|(_, all)| all.iter().position(|visit| visit.number == number).map(|at| all.swap_remove(at)));
    if let Some(visit) = visit {
        // SAFETY: ends whatever still loads.
        unsafe { visit.web.stopLoading() };
        (visit.then)(left);
    }
}
