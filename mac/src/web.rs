//! A web view for the few mails that use what our own engine does not know, such as writing from right to left. It is made when the first
//! of them is opened, and shows nothing but the text of that mail.
use std::cell::RefCell;

use block2::Block;
use dispatch2::DispatchQueue;
use engine::message::{Message, Picture};
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSResponder, NSView};
use objc2_foundation::{NSData, NSError, NSNumber, NSObject, NSObjectProtocol, NSRect, NSString, NSURLResponse};
use objc2_web_kit::{
    WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationType, WKScriptMessage, WKScriptMessageHandler, WKURLSchemeHandler,
    WKURLSchemeTask, WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration,
};

define_class!(
    // SAFETY: NSObject has no conditions for subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "EmailWebHelper"]
    struct Helper;

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for Helper {}

    // SAFETY: the method has the signature that WebKit calls.
    unsafe impl WKNavigationDelegate for Helper {
        /// Only the text that we hand over loads here. A link that the person clicks opens in the browser.
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn may_go(&self, web: &WKWebView, going: &WKNavigationAction, answer: &Block<dyn Fn(WKNavigationActionPolicy)>) {
            // SAFETY: WebKit hands over a valid action.
            let (url, clicked) = unsafe { (going.request().URL(), going.navigationType() == WKNavigationType::LinkActivated) };
            let kind = url.as_ref().and_then(|url| url.scheme()).map(|kind| kind.to_string().to_lowercase()).unwrap_or_default();
            if let Some(url) = url.filter(|_| clicked && ["http", "https", "mailto"].contains(&&*kind)) {
                let address = url.absoluteString().map(|address| address.to_string()).unwrap_or_default();
                crate::reader::of(web, |reader| reader.paper.follow_in_web(&address));
            }
            answer.call((if kind == "about" && !clicked { WKNavigationActionPolicy::Allow } else { WKNavigationActionPolicy::Cancel },));
        }
    }

    // SAFETY: the methods have the signatures that WebKit calls.
    unsafe impl WKURLSchemeHandler for Helper {
        /// `cid:12/name` is the picture `name` that came with mail 12.
        #[unsafe(method(webView:startURLSchemeTask:))]
        fn fetch(&self, _web: &WKWebView, task: &ProtocolObject<dyn WKURLSchemeTask>) {
            // shortcut: fetched again whenever the mail is opened. Keep the pictures on the disk together with the attachments.
            // SAFETY: WebKit hands over a valid task.
            let address = unsafe { task.request() }.URL().and_then(|url| url.absoluteString()).map(|url| url.to_string()).unwrap_or_default();
            let (mail, name) = address.split_once(':').and_then(|(_, rest)| rest.split_once('/')).unwrap_or_default();
            let name = NSString::from_str(name).stringByRemovingPercentEncoding().map_or_else(|| name.to_string(), |name| name.to_string());
            let number = FETCHING.with_borrow_mut(|(last, tasks)| {
                *last += 1;
                tasks.push((*last, objc2::Message::retain(task)));
                *last
            });
            let mail = mail.parse().unwrap_or(u32::MAX);
            let give = Box::new(move |whole: Option<&Message>| {
                let found = whole.and_then(|whole| whole.picture(&name));
                DispatchQueue::main().exec_async(move || match found {
                    Some((kind, Picture::Here(bytes))) => fetched(number, Some((kind, bytes))),
                    Some((kind, Picture::There(at))) => {
                        let give = Box::new(move |bytes: Option<Vec<u8>>| DispatchQueue::main().exec_async(move || fetched(number, bytes.map(|bytes| (kind, bytes)))));
                        crate::with_mails(|mails| mails.tell(Event::Bytes(mail, at, give)));
                    }
                    None => fetched(number, None),
                });
            });
            crate::with_mails(|mails| mails.tell(Event::Whole(mail, give)));
        }

        /// After this WebKit takes no answer any more.
        #[unsafe(method(webView:stopURLSchemeTask:))]
        fn stop(&self, _web: &WKWebView, task: &ProtocolObject<dyn WKURLSchemeTask>) {
            FETCHING.with_borrow_mut(|(_, tasks)| tasks.retain(|(_, one)| !std::ptr::eq(&raw const **one, task)));
        }
    }

    // SAFETY: the method has the signature that WebKit calls.
    unsafe impl WKScriptMessageHandler for Helper {
        /// The text has become so high.
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn received(&self, _from: &WKUserContentController, message: &WKScriptMessage) {
            // SAFETY: WebKit hands over a valid message.
            if let Ok(high) = unsafe { message.body() }.downcast::<NSNumber>() {
                // SAFETY: a message has the web view that it came from.
                if let Some(web) = unsafe { message.webView() } {
                    crate::reader::of(&web, |reader| reader.web_height(high.as_f64()));
                }
            }
        }
    }
);

define_class!(
    // SAFETY: a web view may be subclassed, and only a method meant for it is overridden.
    #[unsafe(super(WKWebView))]
    #[name = "EmailWeb"]
    pub struct Web;

    impl Web {
        /// The pane around it scrolls, not the web view, which is as high as its text.
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            // SAFETY: the view is in the window, and the next one in line takes the same message.
            let next: Option<Retained<NSResponder>> = unsafe { self.nextResponder() };
            if let Some(next) = next {
                next.scrollWheel(event);
            }
        }
    }
);

type Fetching = (u64, Vec<(u64, Retained<ProtocolObject<dyn WKURLSchemeTask>>)>);

thread_local! {
    /// Pictures that WebKit waits for, under a number that threads can pass around.
    static FETCHING: RefCell<Fetching> = RefCell::default();
}

fn fetched(number: u64, found: Option<(String, Vec<u8>)>) {
    let task = FETCHING.with_borrow_mut(|(_, tasks)| tasks.iter().position(|(one, _)| *one == number).map(|at| tasks.swap_remove(at).1));
    let Some(task) = task else { return };
    // SAFETY: the calls come in the order that WebKit asks for, on the main thread, and the task was not stopped.
    unsafe {
        match (found, task.request().URL()) {
            (Some((kind, bytes)), Some(url)) => {
                let about = NSURLResponse::initWithURL_MIMEType_expectedContentLength_textEncodingName(
                    NSURLResponse::alloc(), &url, Some(&NSString::from_str(&kind)), bytes.len().cast_signed(), None,
                );
                task.didReceiveResponse(&about);
                task.didReceiveData(&NSData::with_bytes(&bytes));
                task.didFinish();
            }
            _ => task.didFailWithError(&NSError::new(-1, &NSString::from_str(crate::ID))),
        }
    }
}

/// Runs outside the mail, which may not run anything itself.
const HEIGHT: &str = "const tell = () => webkit.messageHandlers.height.postMessage(document.documentElement.offsetHeight); new ResizeObserver(tell).observe(document.documentElement); tell()";

impl Web {
    pub fn new(mtm: MainThreadMarker, into: &NSView, frame: NSRect) -> Retained<Self> {
        crate::library("WebKit");
        // SAFETY: plain set-up calls on the main thread, with objects that live as long as the program.
        unsafe {
            let setup = WKWebViewConfiguration::new(mtm);
            setup.defaultWebpagePreferences().setAllowsContentJavaScript(false);
            let link = setup.userContentController();
            let helper: Retained<Helper> = msg_send![Helper::alloc(mtm), init];
            link.addScriptMessageHandler_name(ProtocolObject::from_ref(&*helper), &NSString::from_str("height"));
            setup.setURLSchemeHandler_forURLScheme(Some(ProtocolObject::from_ref(&*helper)), &NSString::from_str("cid"));
            link.addUserScript(&WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(mtm), &NSString::from_str(HEIGHT), WKUserScriptInjectionTime::AtDocumentEnd, true,
            ));
            let web: Retained<Self> = msg_send![Self::alloc(mtm), initWithFrame: frame, configuration: &*setup];
            // The set-up holds on to the helper, which the web view itself does not.
            web.setNavigationDelegate(Some(ProtocolObject::from_ref(&*helper)));
            into.addSubview(&web);
            web
        }
    }

    /// `outside` lets it get pictures from the internet.
    pub fn show(&self, mail: u32, body: &str, outside: bool) {
        let from = if outside { "data: cid: http: https:" } else { "data: cid:" };
        let body = engine::page::tame(body).replace("\"cid:", &format!("\"cid:{mail}/")).replace("'cid:", &format!("'cid:{mail}/"));
        // In a dark window WebKit turns the colours itself, and pictures back again.
        let night = crate::draw::themed(|t| t.dark && t.adapts);
        let night = if night { "<style>html{background:#fff;filter:invert(.89) hue-rotate(180deg)}img,video{filter:invert(1) hue-rotate(180deg)}</style>" } else { "<style>html{background:#fff}</style>" };
        let page = format!("<!doctype html><meta http-equiv=\"x-dns-prefetch-control\" content=\"off\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; img-src {from}\">{}{night}{body}", crate::paper::BASE);
        // SAFETY: no address belongs to the text.
        unsafe { self.loadHTMLString_baseURL(&NSString::from_str(&page), None) };
    }
}
