//! The pane on the right. One web view shows the mail, and the neighbours of the open mail are laid out before anybody asks for them.
use std::cell::{Cell, OnceCell, RefCell};

use block2::Block;
use dispatch2::DispatchQueue;
use engine::changes::Action;
use engine::message::{Message, Picture};
use engine::place::Folder;
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions as Fit, NSEvent, NSView, NSWorkspace};
use objc2_foundation::{NSData, NSError, NSNumber, NSObject, NSObjectProtocol, NSRect, NSString, NSURLResponse};
use objc2_web_kit::{
    WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationType, WKURLSchemeHandler, WKURLSchemeTask,
    WKScriptMessage, WKScriptMessageHandler, WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration,
};

use crate::draw::{Pen, rect, themed};
use crate::page::prepare;
use crate::settings;
use crate::touch::Touch;

const BAR: f64 = 40.0;

define_class!(
    // SAFETY: NSObject has no conditions for subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "EmailPainted"]
    struct Painted;

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for Painted {}

    // SAFETY: the method has the signature that WebKit calls.
    unsafe impl WKNavigationDelegate for Painted {
        /// Only our own page loads here. A link that the person clicks opens in the browser.
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn may_go(&self, _web: &WKWebView, going: &WKNavigationAction, answer: &Block<dyn Fn(WKNavigationActionPolicy)>) {
            // SAFETY: WebKit hands over a valid action.
            let (url, clicked) = unsafe { (going.request().URL(), going.navigationType() == WKNavigationType::LinkActivated) };
            let kind = url.as_ref().and_then(|url| url.scheme()).map(|kind| kind.to_string().to_lowercase()).unwrap_or_default();
            if let Some(url) = url.filter(|_| clicked && ["http", "https", "mailto"].contains(&&*kind)) {
                NSWorkspace::sharedWorkspace().openURL(&url);
            }
            answer.call((if kind == "about" && !clicked { WKNavigationActionPolicy::Allow } else { WKNavigationActionPolicy::Cancel },));
        }
    }

    // SAFETY: the methods have the signatures that WebKit calls.
    unsafe impl WKURLSchemeHandler for Painted {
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
    unsafe impl WKScriptMessageHandler for Painted {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn received(&self, _from: &WKUserContentController, message: &WKScriptMessage) {
            // SAFETY: WebKit hands over a valid message.
            if let Ok(id) = unsafe { message.body() }.downcast::<NSNumber>() {
                crate::with_window(|w| match u32::try_from(id.as_isize()) {
                    Ok(n) => w.reader.painted(n),
                    Err(_) => w.reader.page_ready(),
                });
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
            _ => task.didFailWithError(&NSError::new(-1, &NSString::from_str("local.email"))),
        }
    }
}

/// The middle of each button on the bar, from the right: spam, unread, trash, more and a window of its own.
const BUTTONS: [f64; 5] = [237.0, 187.0, 137.0, 87.0, 36.0];

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailReaderBar"]
    #[ivars = Touch]
    pub struct Bar;

    impl Bar {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Some(pen) = Pen::current() else { return };
            let wide = self.bounds().size.width;
            themed(|t| {
                pen.fill(self.bounds(), &t.white);
                let icons = [&t.icons.spam, &t.icons.unread, &t.icons.trash, &t.icons.more, &t.icons.popout];
                for (n, (from_right, icon)) in BUTTONS.into_iter().zip(icons).enumerate() {
                    self.ivars().draw(&pen, t, n, rect(wide - from_right - 16.0, 4.0, 32.0, 32.0), 8.0);
                    pen.icon(icon, wide - from_right - 12.0, 8.0, 24.0, &t.light);
                }
                pen.fill(rect(wide - 62.0, 5.0, 1.0, 30.0), &t.line);
            });
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.ivars().over(self, self.at(event));
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().over(self, None);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.ivars().down(self, self.at(event));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let button = self.ivars().up(self, self.at(event));
            crate::with_window(|w| {
                let Some(mail) = w.reader.open.get() else { return };
                match button {
                    // In Spam the same button says that it is none.
                    Some(0) => w.act(mail, if w.place.get().folder == Folder::Spam { Action::Inbox } else { Action::Spam }),
                    Some(1) => w.act(mail, Action::Unread),
                    Some(2) => w.act(mail, Action::Trash),
                    _ => {}
                }
            });
        }
    }
);

impl Bar {
    fn at(&self, event: &NSEvent) -> Option<usize> {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        let from_right = self.bounds().size.width - at.x;
        BUTTONS.iter().position(|middle| (middle - from_right).abs() <= 18.0).filter(|_| (0.0..BAR).contains(&at.y))
    }
}

pub struct Reader {
    pub bar: Retained<Bar>,
    /// Made after the first picture, which does not need it.
    pub web: OnceCell<Retained<WKWebView>>,
    open: Cell<Option<u32>>,
    ready: Cell<bool>,
}

impl Reader {
    pub fn new(mtm: MainThreadMarker, area: NSRect) -> Self {
        let (x, y, wide) = (area.origin.x, area.origin.y, area.size.width);
        // SAFETY: the usual way to make a view.
        let bar: Retained<Bar> = unsafe { msg_send![super(Bar::alloc(mtm).set_ivars(Touch::default())), initWithFrame: rect(x, y, wide, BAR)] };
        Touch::watch(&bar);
        bar.setHidden(true);
        Self { bar, web: OnceCell::new(), open: Cell::new(None), ready: Cell::new(false) }
    }

    /// Makes the web view under the bar. A mail that is clicked before it is ready is shown as soon as it is.
    pub fn load(&self) {
        let (mtm, bar) = (self.bar.mtm(), self.bar.frame());
        // SAFETY: the bar is in the window for as long as the program runs.
        let Some(root) = (unsafe { self.bar.superview() }) else { return };
        let (x, y, wide) = (bar.origin.x, bar.origin.y + BAR, bar.size.width);
        // SAFETY: plain set-up calls on the main thread, with objects that live as long as the program.
        let web = unsafe {
            let setup = WKWebViewConfiguration::new(mtm);
            let link = setup.userContentController();
            let handler: Retained<Painted> = msg_send![Painted::alloc(mtm), init];
            link.addScriptMessageHandler_name(ProtocolObject::from_ref(&*handler), &NSString::from_str("mail"));
            setup.setURLSchemeHandler_forURLScheme(Some(ProtocolObject::from_ref(&*handler)), &NSString::from_str("cid"));
            link.addUserScript(&WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(mtm), &NSString::from_str(include_str!("reader.js")), WKUserScriptInjectionTime::AtDocumentEnd, true,
            ));
            let web = WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), rect(x, y, wide, root.frame().size.height - y), &setup);
            // The set-up holds on to the handler, which the web view itself does not.
            web.setNavigationDelegate(Some(ProtocolObject::from_ref(&*handler)));
            web.loadHTMLString_baseURL(&NSString::from_str(include_str!("reader.html")), None);
            web
        };
        web.setAutoresizingMask(Fit::ViewWidthSizable | Fit::ViewHeightSizable);
        root.addSubview(&web);
        self.web.set(web).ok();
    }

    fn run(&self, script: &str) {
        let Some(web) = self.web.get() else { return };
        // SAFETY: the script is ours and nobody waits for an answer.
        unsafe { web.evaluateJavaScript_completionHandler(&NSString::from_str(script), None) };
    }

    pub fn open(&self, mail: u32) {
        self.bar.setHidden(false);
        self.open.set(Some(mail));
        if self.ready.get() {
            self.run(&format!("{}show({mail})", prepare(mail)));
        }
    }

    /// Another list is on the screen: no mail is open, and its first one is likely to be next.
    pub fn close(&self, next: Option<u32>) {
        self.open.set(None);
        self.bar.setHidden(true);
        if self.ready.get() {
            self.run(&format!("hide();{}", next.map(prepare).unwrap_or_default()));
        }
    }

    /// Our page has loaded. A mail that was clicked before that is shown now.
    fn page_ready(&self) {
        self.ready.set(true);
        match self.open.get() {
            Some(mail) => self.open(mail),
            // The first mail takes far longer than the rest. Laying one out now makes the first click as fast as any other.
            None => crate::with_window(|w| self.close(w.list.mail(0))),
        }
    }

    /// The mail is on the screen. Now there is time to lay out the ones above and below it.
    fn painted(&self, mail: u32) {
        crate::measure::painted(mail);
        if self.open.get() == Some(mail) {
            if settings::with(|settings| settings.mark_as_read_delay) >= 0 {
                crate::with_mails(|mails| mails.act(mail, Action::Read));
            }
            crate::with_window(|w| self.run(&w.list.neighbours().into_iter().map(prepare).collect::<String>()));
        }
    }
}
