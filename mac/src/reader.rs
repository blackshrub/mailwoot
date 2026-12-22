//! The pane on the right. One web view shows the mail, and the neighbours of the open mail are laid out before anybody asks for them.
use std::cell::{Cell, OnceCell};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions as Fit, NSView};
use objc2_foundation::{NSNumber, NSObject, NSObjectProtocol, NSRect, NSString};
use objc2_web_kit::{
    WKScriptMessage, WKScriptMessageHandler, WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration,
};

use crate::draw::{Pen, rect, themed};
use crate::page::prepare;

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

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailReaderBar"]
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
                let icons = [(237.0, &t.icons.spam), (187.0, &t.icons.unread), (137.0, &t.icons.trash), (87.0, &t.icons.more), (36.0, &t.icons.popout)];
                for (from_right, icon) in icons {
                    pen.icon(icon, wide - from_right - 12.0, 8.0, 24.0, &t.light);
                }
                pen.fill(rect(wide - 62.0, 5.0, 1.0, 30.0), &t.line);
            });
        }
    }
);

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
        let bar: Retained<Bar> = unsafe { msg_send![Bar::alloc(mtm), initWithFrame: rect(x, y, wide, BAR)] };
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
            link.addUserScript(&WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(mtm), &NSString::from_str(include_str!("reader.js")), WKUserScriptInjectionTime::AtDocumentEnd, true,
            ));
            let web = WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), rect(x, y, wide, root.frame().size.height - y), &setup);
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
            crate::with_window(|w| self.run(&w.list.neighbours().into_iter().map(prepare).collect::<String>()));
        }
    }
}
