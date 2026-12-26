//! The window that adds an account. For a new person it is the first window of the program, and the one with the mail takes its place as soon as
//! there is an account. Google and Microsoft ask for the password on their own page in the browser. For every other address the person types it
//! here, and the servers are found from the address. Only when nothing is found they are asked for.
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use engine::imap::find::{self, Why};
use engine::imap::{Guard, Host, Service};
use engine::microsoft::Way;
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSButton, NSColor, NSControlSize, NSFont, NSImageView, NSProgressIndicator, NSProgressIndicatorStyle, NSTextAlignment, NSTextContent, NSTextContentTypePassword,
    NSTextContentTypeUsername, NSTextField, NSWindow, NSWindowStyleMask, NSWindowTitleVisibility, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSSize, NSString, NSURL};

use crate::button::{self, Button, Style};
use crate::draw::{Font, rect};
use crate::forms::{Form, Page, STEP};
use crate::touch::fade;
use crate::notify;
use crate::with_mails;

const WIDE: f64 = 480.0;
const HIGH: f64 = 440.0;
/// The edges of what the person fills in.
const FROM: f64 = 60.0;
const TILL: f64 = WIDE - FROM;
/// So high is a button that signs in at Google or Microsoft.
const TALL: f64 = 40.0;

#[derive(Clone, Copy, PartialEq)]
enum Who {
    Google,
    Microsoft,
    /// The same page, for somebody who wants IMAP there.
    Imap,
}

impl Who {
    fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::Microsoft | Self::Imap => "Microsoft",
        }
    }
}

#[derive(Clone, PartialEq)]
enum Step {
    Start,
    /// The person is in the browser.
    Away(Who),
    /// The browser is done, and the mail is being opened.
    Arrived(Who),
    /// An address and its password, with what went wrong the last time.
    Address(Option<(String, String)>),
    Looking,
    /// Nobody knows the servers of this address.
    Servers(Option<(String, String)>),
    /// The administrator of a company has to approve this app first.
    Approval(String, String),
    /// This address is at Google or at Microsoft, and there is a second way in.
    Ways(String, String, Who),
    /// The person chose IMAP, and it is off at Outlook.com.
    Shut(String, String),
    /// The mail is here, and Mailwoot may not tell about the next one yet.
    Offer,
    /// macOS asks the person now.
    Asked,
    /// Only System Settings can turn notifications on now.
    Off,
    /// What happened, what helps, and where it goes on. Without that the person starts over.
    Trouble(String, String, Option<Who>),
}

/// What the person has typed so far. It stays when something goes wrong.
struct Typed {
    address: String,
    word: String,
    user: String,
    incoming: Host,
    outgoing: Host,
    /// The servers that Mailwoot wrote there.
    guess: (Host, Host),
    /// The person named the servers.
    by_hand: bool,
    /// This account is here already and only needs its password.
    again: bool,
}

impl Typed {
    fn new(address: &str) -> Self {
        let (incoming, outgoing) = blank();
        Self { address: address.into(), word: String::new(), user: String::new(), guess: blank(), incoming, outgoing, by_hand: false, again: !address.is_empty() }
    }

    fn has_address(&self) -> bool {
        self.address.trim().split_once('@').is_some_and(|(name, domain)| !name.is_empty() && domain.contains('.') && !domain.ends_with('.') && !domain.contains(['@', ' ']))
    }

    fn is_whole(&self) -> bool {
        let is_host = |host: &Host| !host.name.trim().is_empty() && host.port != 0;
        self.has_address() && !self.word.is_empty() && (!self.by_hand || is_host(&self.incoming) && is_host(&self.outgoing))
    }
}

fn blank() -> (Host, Host) {
    let host = |port| Host { name: String::new(), port, guard: Guard::Tls };
    (host(993), host(465))
}

struct Welcome {
    window: Retained<NSWindow>,
    page: Retained<Page>,
    /// There was no account yet when it opened.
    first: bool,
    /// On whose page the person signs in. Nothing when they typed a password here.
    who: Cell<Option<Who>>,
    typed: RefCell<Typed>,
}

thread_local! {
    static OPEN: RefCell<Option<Rc<Welcome>>> = const { RefCell::new(None) };
}

fn with(f: impl FnOnce(&Welcome)) {
    if let Some(welcome) = OPEN.with_borrow(Clone::clone) {
        f(&welcome);
    }
}

pub fn is_open() -> bool {
    OPEN.with_borrow(Option::is_some)
}

/// Whether the window with the mail waits for this one.
pub fn is_first() -> bool {
    OPEN.with_borrow(|open| open.as_ref().is_some_and(|open| open.first))
}

fn make(mtm: MainThreadMarker, title: &str, high: f64) -> Welcome {
    let how = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable | NSWindowStyleMask::FullSizeContentView;
    // SAFETY: the usual way to make a window. `OPEN` holds it, so AppKit may not release it as well.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), rect(0.0, 0.0, WIDE, high), how, NSBackingStoreType::Buffered, false);
        window.setReleasedWhenClosed(false);
        window
    };
    window.setTitle(&NSString::from_str(title));
    window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    window.setTitlebarAppearsTransparent(true);
    window.setMovableByWindowBackground(true);
    window.setAutorecalculatesKeyViewLoop(true);
    let page = Page::new(mtm, WIDE);
    page.setWantsLayer(true);
    window.setContentView(Some(&page));
    Welcome { window, page, first: false, who: Cell::new(None), typed: RefCell::new(Typed::new("")) }
}

/// Shows the window, in front of everything else.
pub fn open() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if !is_open() {
        let first = !crate::has_accounts();
        let welcome = make(mtm, if first { "Welcome to Mailwoot" } else { "Add Account" }, HIGH);
        welcome.window.center();
        OPEN.set(Some(Rc::new(Welcome { first, ..welcome })));
        with(|welcome| welcome.show(&Step::Start));
    }
    with(|welcome| welcome.window.makeKeyAndOrderFront(None));
}

/// Asks for the password of an account that is here already.
pub fn again(address: &str, service: &str) {
    open();
    with(|welcome| {
        welcome.typed.replace(Typed::new(address));
        welcome.show(&Step::Address(Some((format!("Sign In to {service} Again"), format!("{service} no longer takes the password that Mailwoot has. The mail on this Mac stays.")))));
    });
}

pub fn closed(window: &NSWindow) {
    if OPEN.with_borrow(|open| open.as_ref().is_some_and(|open| &*open.window == window)) {
        OPEN.take();
        with_mails(|mails| mails.tell(Event::Unjoin));
    }
}

/// The browser is done. The window says so at once, because the first look at a mailbox can take seconds.
pub fn arrived() {
    with(|welcome| welcome.show(&Step::Arrived(welcome.who.get().unwrap_or(Who::Google))));
}

/// Signing in in the browser came to nothing. Without a reason the person changed their mind.
pub fn ended(why: &str) {
    with(|welcome| welcome.show(&if why.is_empty() { Step::Start } else { Step::Trouble("The account was not added".into(), why.into(), welcome.who.get()) }));
}

/// Puts what the administrator has to read into the clipboard.
pub fn copy_request() {
    let mut request = None;
    with_mails(|mails| request = mails.request());
    if let Some(request) = request {
        crate::paper::keep(&request);
    }
}

/// The page of Outlook.com with the switch for IMAP.
pub fn open_outlook() {
    crate::paper::open_page("https://outlook.live.com/mail/0/options/mail/forwarding");
}

/// Whether every text and button of the window has its own place in it, for the tour.
pub fn is_tidy() -> bool {
    let mut tidy = false;
    with(|welcome| {
        let all: Vec<_> = welcome.page.subviews().to_vec().iter().map(|view| view.frame()).collect();
        let over = |a: &objc2_foundation::NSRect, b: &objc2_foundation::NSRect| {
            a.origin.y + 1.0 < b.origin.y + b.size.height && b.origin.y + 1.0 < a.origin.y + a.size.height && a.origin.x + 1.0 < b.origin.x + b.size.width && b.origin.x + 1.0 < a.origin.x + a.size.width
        };
        let high = welcome.window.contentView().map_or(HIGH, |view| view.frame().size.height);
        tidy = all.iter().enumerate().all(|(n, one)| one.origin.y + one.size.height <= high && !all[n + 1..].iter().any(|other| over(one, other)));
    });
    tidy
}

/// Shows the page with this address and a password on it, for the tour.
pub fn typed(address: &str) {
    with(|welcome| {
        welcome.typed.replace(Typed { word: "a word".into(), ..Typed::new("") });
        welcome.change(|typed| typed.address = address.into());
        welcome.show(&Step::Address(None));
    });
}

fn button_of(name: &str) -> Option<Retained<NSButton>> {
    let mut found = None;
    with(|welcome| found = welcome.page.subviews().to_vec().into_iter().filter_map(|view| view.downcast::<NSButton>().ok()).find(|button| button.title().to_string() == name && !button.isHidden()));
    found
}

/// Presses a button of the window, for the tour.
pub fn press(name: &str) {
    if let Some(button) = button_of(name) {
        // SAFETY: the method takes any sender.
        unsafe { button.performClick(None) };
    }
}

/// Whether the window has this button and it can be pressed, for the tour.
pub fn can(name: &str) -> bool {
    button_of(name).is_some_and(|button| button.isEnabled())
}

/// Whether the person names the servers now, and how the one for incoming mail is called, for the tour.
pub fn server() -> Option<String> {
    let mut found = None;
    with(|welcome| found = Some(welcome.typed.borrow()).filter(|typed| typed.by_hand).map(|typed| typed.incoming.name.clone()));
    found
}

/// The servers of this address did not let the person in, or were not found.
pub fn refused(address: &str, why: &Why) {
    let (title, text) = why.words(address);
    let mut known = false;
    with_mails(|mails| known = mails.has_microsoft());
    with(|welcome| {
        let by_hand = welcome.typed.borrow().by_hand;
        welcome.show(&match why {
            Why::Google => Step::Ways(title, text, Who::Google),
            Why::Company => Step::Approval(title, text),
            Why::Closed(_) => Step::Shut(title, text),
            Why::Microsoft if known => Step::Ways(title, text, Who::Microsoft),
            Why::Microsoft => Step::Trouble(title, "Mailwoot cannot sign in to Microsoft yet. That comes with a later version.".into(), None),
            Why::Here(_) | Why::Homeless(_) => Step::Trouble(title, text, None),
            Why::Unknown => {
                welcome.change(|typed| typed.address = address.into());
                welcome.guess(find::servers(address));
                Step::Servers(Some((title, text)))
            }
            // Whoever came from Microsoft's page typed no password here. What always works there is the first thing to try.
            _ if welcome.who.get().is_some() => Step::Trouble(title, text, Some(Who::Microsoft)),
            _ if by_hand => Step::Servers(Some((title, text))),
            _ => Step::Address(Some((title, text))),
        });
    });
}

/// Offers to turn notifications on. It hangs on the window with the mail, so that nobody can miss it.
pub fn offer(asks: bool) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if !offers() {
        done();
        crate::with_window(|w| {
            let welcome = make(mtm, "Notifications", 400.0);
            // While a sheet hangs on a window, macOS does not end the program and does not say so.
            welcome.window.setPreventsApplicationTerminationWhenModal(false);
            w.window.beginSheet_completionHandler(&welcome.window, None);
            OPEN.set(Some(Rc::new(welcome)));
        });
    }
    with(|welcome| welcome.show(&if asks { Step::Offer } else { Step::Off }));
}

/// Whether the offer hangs on the window with the mail.
pub fn offers() -> bool {
    OPEN.with_borrow(|open| open.as_ref().is_some_and(|open| open.window.sheetParent().is_some()))
}

/// macOS puts its question. The page says where to look for it.
pub fn go_on() {
    if offers() {
        go(Step::Asked);
        notify::turn_on();
    }
}

/// The page while macOS asks, for the tour.
pub fn show_asked() {
    go(Step::Asked);
}

/// There is an account now.
pub fn done() {
    if let Some(welcome) = OPEN.take() {
        welcome.window.sheetParent().inspect(|over| over.endSheet(&welcome.window));
        welcome.window.orderOut(None);
    }
}

fn begin(who: Who) {
    let mut answer = Ok(());
    with(|welcome| {
        welcome.who.set(Some(who));
        // The address that turned out to be there need not be typed again.
        let address = Some(welcome.typed.borrow().address.trim().to_string()).filter(|address| !address.is_empty());
        with_mails(|mails| answer = match who {
            Who::Google => mails.sign_in(address.as_deref()),
            Who::Microsoft => mails.sign_in_microsoft(Way::Graph, address.as_deref()),
            Who::Imap => mails.sign_in_microsoft(Way::Imap, address.as_deref()),
        });
        welcome.show(&match answer {
            Ok(()) => Step::Away(who),
            Err(why) => Step::Trouble("The account was not added".into(), why, Some(who)),
        });
    });
}

fn join() {
    with(|welcome| {
        let typed = welcome.typed.borrow();
        if !typed.is_whole() {
            return;
        }
        let trimmed = |host: &Host| Host { name: host.name.trim().into(), ..host.clone() };
        let service = typed.by_hand.then(|| Service { name: String::new(), user: typed.user.trim().into(), sender: String::new(), incoming: trimmed(&typed.incoming), outgoing: trimmed(&typed.outgoing), ..Service::default() });
        let is_open = |host: &Host| host.guard == Guard::None && !host.is_here();
        if service.as_ref().is_some_and(|service| is_open(&service.incoming) || is_open(&service.outgoing)) {
            drop(typed);
            return welcome.show(&Step::Servers(Some(("This Connection Is Not Safe".into(), "Without encryption everybody on the way can read your password. Choose SSL/TLS or STARTTLS. None works only for a server on this Mac.".into()))));
        }
        welcome.who.set(None);
        with_mails(|mails| mails.tell(Event::Join(typed.address.trim().into(), typed.word.clone(), service)));
        drop(typed);
        welcome.show(&Step::Looking);
    });
}

/// Goes to another step without anything that went wrong.
fn go(step: Step) {
    with(|welcome| {
        if step == Step::Start {
            welcome.typed.replace(Typed::new(""));
        }
        welcome.typed.borrow_mut().by_hand = matches!(step, Step::Servers(_));
        welcome.show(&step);
    });
}

/// The person names the servers, with these to begin with.
fn by_hand(guess: impl FnOnce(&str) -> (Host, Host)) {
    with(|welcome| {
        let guess = guess(&welcome.typed.borrow().address);
        welcome.guess(guess);
    });
    go(Step::Servers(None));
}

fn stop() {
    with_mails(|mails| mails.tell(Event::Unjoin));
    with(|welcome| {
        let by_hand = welcome.typed.borrow().by_hand;
        welcome.show(&if by_hand { Step::Servers(None) } else { Step::Address(None) });
    });
}

/// Where somebody makes a password for mail apps at the service of this address. Empty when none is wanted there.
fn page_of(address: &str) -> &'static str {
    find::page(address.trim(), "")
}

fn browse(page: &str) {
    if let Some(page) = NSURL::URLWithString(&NSString::from_str(page)) {
        NSWorkspace::sharedWorkspace().openURL(&page);
    }
}

impl Welcome {
    /// Writes these servers in the form. What the person typed there stays.
    fn guess(&self, guess: (Host, Host)) {
        let mut typed = self.typed.borrow_mut();
        typed.by_hand = true;
        if typed.incoming.name.trim().is_empty() || (&typed.incoming, &typed.outgoing) == (&typed.guess.0, &typed.guess.1) {
            (typed.incoming, typed.outgoing) = guess.clone();
            typed.guess = guess;
        }
    }

    fn change(&self, change: impl FnOnce(&mut Typed)) {
        change(&mut self.typed.borrow_mut());
    }

    fn show(&self, step: &Step) {
        let (page, mtm) = (&self.page, self.page.mtm());
        page.clear();
        let mut form = Form::new(page);
        // Words of the system, so that VoiceOver, the dark theme and more contrast come with them. Gives where they end.
        let label = |text: &str, font: &NSFont| {
            let label = NSTextField::wrappingLabelWithString(&NSString::from_str(text), mtm);
            label.setFont(Some(font));
            label.setMaximumNumberOfLines(8);
            label
        };
        let words = |text: &str, font: &NSFont, color: &NSColor, y: f64, wide: f64| {
            let label = label(text, font);
            label.setTextColor(Some(color));
            label.setAlignment(NSTextAlignment::Center);
            label.setSelectable(false);
            let high = |wide: f64| label.sizeThatFits(NSSize::new(wide, 1000.0)).height.ceil();
            // Lines of about the same length, so that no word stands alone in the last one. A text that ends after so many lines would count as one
            // that fits, however narrow it is.
            label.setMaximumNumberOfLines(0);
            let wide = crate::draw::narrowest(wide, |less| high(less) <= high(wide));
            label.setMaximumNumberOfLines(8);
            let high = high(wide);
            label.setFrame(rect((WIDE - wide) / 2.0, y, wide, high));
            page.addSubview(&label);
            y + high
        };
        let button = |name: &str, area: (f64, f64, f64), main: bool, then: Box<dyn Fn()>| {
            // SAFETY: the target is set below, and none is needed before that.
            let button = unsafe { NSButton::buttonWithTitle_target_action(&NSString::from_str(name), None, None, mtm) };
            button.setControlSize(NSControlSize::Large);
            if main {
                button.setKeyEquivalent(&NSString::from_str("\r"));
            }
            button.setFrame(rect(area.0, area.1, area.2, 36.0));
            Form::new(page).listen_to(&button, move |_| then());
            page.addSubview(&button);
            button
        };
        // A smaller way out, which looks like a link.
        let link = |name: &str, area: (f64, f64, f64), then: Box<dyn Fn()>| {
            let link = button(name, area, false, then);
            link.setBordered(false);
            link.setControlSize(NSControlSize::Regular);
            link.setFrameSize(NSSize::new(area.2, 22.0));
            link.setContentTintColor(Some(&NSColor::linkColor()));
            link
        };
        let middle = |wide: f64, y: f64| ((WIDE - wide) / 2.0, y, wide);
        // Signs in at Google or Microsoft, with their marks. Return goes to the first one, and none is in the accent colour, because both ask to be shown alike.
        let sign_in = |all: &[Who], y: f64| {
            let words = |who: &Who| format!("Continue with {}", who.name());
            let font = Font::sign_in();
            let widest = all.iter().map(|who| font.width(&words(who))).fold(0.0, f64::max);
            for (n, who) in all.iter().enumerate() {
                let (who, service) = (*who, if *who == Who::Google { button::Service::Google } else { button::Service::Microsoft });
                let area = rect((WIDE - 260.0) / 2.0, y + n as f64 * (TALL + 10.0), 260.0, TALL);
                page.addSubview(&Button::new(mtm, area, None, &words(&who), "", Style::SignIn(service, widest), false, move || begin(who)));
            }
            let first = all[0];
            page.on_return(move || begin(first));
            // A button of the system has four points of air in its frame.
            y + all.len() as f64 * (TALL + 10.0) - 4.0
        };
        let icon = |side: f64, y: f64| {
            if let Some(icon) = NSApplication::sharedApplication(mtm).applicationIconImage() {
                let picture = NSImageView::imageViewWithImage(&icon, mtm);
                picture.setFrame(rect((WIDE - side) / 2.0, y, side, side));
                page.addSubview(&picture);
            }
        };
        let wheel = |y: f64| {
            let wheel = NSProgressIndicator::new(mtm);
            wheel.setStyle(NSProgressIndicatorStyle::Spinning);
            wheel.setControlSize(NSControlSize::Small);
            wheel.setFrame(rect((WIDE - 16.0) / 2.0, y, 16.0, 16.0));
            // SAFETY: the method takes any sender.
            unsafe { wheel.startAnimation(None) };
            page.addSubview(&wheel);
        };
        // SAFETY: constants that AppKit has had since macOS 10.11.
        let (large, title) = unsafe { (NSFont::systemFontOfSize_weight(26.0, objc2_app_kit::NSFontWeightBold), NSFont::systemFontOfSize_weight(20.0, objc2_app_kit::NSFontWeightBold)) };
        let (text, plain, small) = (NSFont::systemFontOfSize(15.0), NSFont::systemFontOfSize(13.0), NSFont::systemFontOfSize(12.0));
        let (ink, grey) = (NSColor::labelColor(), NSColor::secondaryLabelColor());
        // The page with one thing to say.
        let head = |name: &str, about: &str| {
            icon(112.0, 44.0);
            let end = words(name, &large, &ink, 170.0, 420.0);
            words(about, &text, &grey, (end + 6.0).max(210.0), 360.0)
        };
        // The page with a trouble, which has more to say. It looks like the one for an address, which can have a trouble too.
        let trouble = |name: &str, about: &str| {
            icon(64.0, 30.0);
            let end = words(name, &title, &ink, 102.0, 420.0);
            words(about, &plain, &grey, end + 6.0, 380.0) + 24.0
        };
        let mut starts: Option<Retained<NSTextField>> = None;
        let whole = |button: &Retained<NSButton>| {
            let button = button.clone();
            move || with(|welcome| button.setEnabled(welcome.typed.borrow().is_whole()))
        };
        match step {
            Step::Start => {
                let mut known = false;
                with_mails(|mails| known = mails.has_microsoft());
                let end = if self.first { head("Welcome to Mailwoot", "All your mail in one fast app.") } else { head("Add an Account", "Where is your mail?") };
                let y = sign_in(if known { &[Who::Google, Who::Microsoft] } else { &[Who::Google] }, end + 22.0);
                button("Another Email Address", middle(260.0, y), false, Box::new(|| go(Step::Address(None))));
                let own = if known { "Google and Microsoft ask for your password on their own pages" } else { "Google asks for your password on its own page" };
                words(&format!("{own}, so Mailwoot never sees it. Your mail is kept on this Mac."), &small, &grey, y + 48.0, 380.0);
            }
            Step::Away(who) => {
                let who = *who;
                let end = head("Continue in Your Browser", &format!("Sign in on {}'s page. Your mail opens here as soon as you are done.", who.name()));
                wheel(end + 20.0);
                button("Open the Page Again", middle(200.0, end + 58.0), false, Box::new(move || begin(who)));
                button("Back", middle(200.0, end + 102.0), false, Box::new(|| go(Step::Start)));
            }
            Step::Arrived(who) => {
                let end = head("Signing In", &format!("{} let you in. Mailwoot opens your mail now.", who.name()));
                wheel(end + 20.0);
                button("Back", middle(200.0, end + 58.0), false, Box::new(|| {
                    with_mails(|mails| mails.tell(Event::Unjoin));
                    go(Step::Start);
                }));
            }
            Step::Offer => {
                if let Some(picture) = crate::tile::picture("3") {
                    let picture = NSImageView::imageViewWithImage(&picture, mtm);
                    picture.setFrame(rect((WIDE - 112.0) / 2.0, 44.0, 112.0, 112.0));
                    page.addSubview(&picture);
                }
                let end = words("Know When Mail Comes", &large, &ink, 170.0, 420.0);
                let end = words("With notifications on, Mailwoot shows each new mail as it comes in and plays a sound.", &text, &grey, (end + 6.0).max(210.0), 360.0);
                // Apple wants a single button where its own question comes next, so that the answer is given there.
                button("Continue", middle(260.0, end + 26.0), true, Box::new(go_on));
                words("macOS asks for your answer next.", &small, &grey, end + 76.0, 380.0);
            }
            Step::Asked => {
                let end = head("macOS Asks You Now", "Look at the top right of your screen and choose Allow. If you see no question there, open System Settings.");
                wheel(end + 20.0);
                button("Open System Settings", middle(260.0, end + 54.0), false, Box::new(notify::open_settings));
            }
            Step::Off => {
                let end = head("Notifications Are Off", "Without them it is easy to miss new mail. To turn them on, switch on \u{201c}Allow notifications\u{201d} for Mailwoot in System Settings.");
                button("Open System Settings", middle(260.0, end + 26.0), true, Box::new(notify::open_settings));
                button("Keep Them Off", middle(260.0, end + 66.0), false, Box::new(notify::keep_off));
            }
            Step::Looking => {
                let typed = self.typed.borrow();
                let service = find::called(typed.address.trim()).map_or_else(|| "your mail service".to_string(), String::from);
                let address = typed.address.trim();
                let end = head("Signing In", &if typed.by_hand { format!("Mailwoot signs in to {} as {address}.", typed.incoming.name.trim()) } else { format!("Mailwoot looks for the servers of {service} and signs in as {address}.") });
                wheel(end + 20.0);
                button("Cancel", middle(200.0, end + 58.0), false, Box::new(stop));
            }
            Step::Approval(name, why) => {
                let end = trouble(name, why);
                let known = std::rc::Rc::new(std::cell::RefCell::new(objc2::rc::Weak::<NSButton>::default()));
                let pressed = known.clone();
                let copy = button("Copy Request for Administrator", middle(280.0, end), true, Box::new(move || {
                    copy_request();
                    if let Some(button) = pressed.borrow().load() {
                        button.setTitle(&NSString::from_str("Copied. Paste It Into a Message"));
                    }
                }));
                *known.borrow_mut() = objc2::rc::Weak::from_retained(&copy);
                button("Back", middle(280.0, end + 44.0), false, Box::new(|| go(Step::Start)));
            }
            Step::Shut(name, why) => {
                let end = trouble(name, why);
                let y = sign_in(&[Who::Microsoft], end);
                button("Open Outlook Settings", middle(260.0, y), false, Box::new(open_outlook));
                button("Try IMAP Again", middle(260.0, y + 38.0), false, Box::new(|| begin(Who::Imap)));
                button("Back", middle(260.0, y + 76.0), false, Box::new(|| go(Step::Start)));
            }
            Step::Ways(name, why, who) => {
                let end = trouble(name, why);
                let y = sign_in(&[*who], end);
                match who {
                    // The mail can be somewhere else, so nothing is written there.
                    Who::Google => button("Enter Server Settings", middle(260.0, y), false, Box::new(|| by_hand(|_| blank()))),
                    _ => button("Use IMAP Instead", middle(260.0, y), false, Box::new(|| begin(Who::Imap))),
                };
                button("Back", middle(260.0, y + 38.0), false, Box::new(|| go(Step::Address(None))));
            }
            Step::Trouble(name, why, next) => {
                let end = trouble(name, why);
                match *next {
                    Some(who) => {
                        let y = sign_in(&[who], end);
                        button("Back", middle(260.0, y), false, Box::new(|| go(Step::Start)));
                    }
                    None => _ = button("Back", middle(260.0, end), true, Box::new(|| go(Step::Start))),
                }
            }
            Step::Address(trouble) => {
                let typed = self.typed.borrow();
                let (name, about) = trouble.clone().unwrap_or_else(|| ("Add Your Email Address".into(), "Mailwoot finds the servers of your mail service by itself.".into()));
                // What a service says can be long. The icon makes room for it, so that every button stays in the window.
                let high = |text: &str, font: &NSFont, wide: f64| label(text, font).sizeThatFits(NSSize::new(wide, 1000.0)).height.ceil();
                let below = 26.0 + 2.0 * STEP + 44.0 + 44.0 + 22.0 + 16.0;
                let top = if 102.0 + high(&name, &title, 420.0) + high(&about, &plain, 380.0) + below <= HIGH { icon(64.0, 30.0); 102.0 } else { 44.0 };
                let top = words(&name, &title, &ink, top, 420.0);
                form.y = words(&about, &plain, &grey, top + 6.0, 380.0) + 20.0;
                (form.x, form.column) = (FROM, 104.0);
                let y = form.y + 2.0 * STEP + 44.0;
                let main = button(if typed.again { "Sign In" } else { "Add Account" }, (TILL - 150.0, y, 150.0), true, Box::new(join));
                button(if typed.again { "Cancel" } else { "Back" }, (FROM, y, 110.0), false, Box::new(|| {
                    let mut again = false;
                    with(|welcome| again = welcome.typed.borrow().again);
                    if again { with(|welcome| welcome.window.performClose(None)) } else { go(Step::Start) }
                }));
                // Some services want a password that is made only for mail apps, and that is said before somebody tries the other one.
                let help = link("", (FROM + 104.0, form.y + 2.0 * STEP, TILL - FROM - 104.0), Box::new(|| with(|welcome| browse(page_of(&welcome.typed.borrow().address)))));
                help.setAlignment(NSTextAlignment::Left);
                // For an address whose mail is not where Mailwoot would look for it.
                let servers = link("Enter Server Settings", middle(180.0, y + 44.0), Box::new(|| by_hand(find::servers)));
                servers.setHidden(typed.again);
                let tell = whole(&main);
                let renew = Rc::new(move |address: &str| {
                    let is_known = !page_of(address).is_empty();
                    help.setHidden(!is_known);
                    help.setTitle(&NSString::from_str(&format!("{} wants an app password. Get one", find::called(address.trim()).unwrap_or("This service"))));
                    with(|welcome| servers.setEnabled(welcome.typed.borrow().has_address()));
                    tell();
                });
                let on_address = renew.clone();
                let address = form.field("Email Address", &typed.address, "name@example.com", TILL, move |new| {
                    with(|welcome| welcome.change(|typed| typed.address.clone_from(&new)));
                    on_address(&new);
                });
                address.setEnabled(!typed.again);
                // SAFETY: constants of AppKit, with which macOS offers what the person keeps in Passwords.
                unsafe { address.setContentType(Some(NSTextContentTypeUsername)) };
                let tell = whole(&main);
                let word = form.secret("Password", &typed.word, "", TILL, move |new| {
                    with(|welcome| welcome.change(|typed| typed.word = new));
                    tell();
                });
                // SAFETY: see above.
                unsafe { word.setContentType(Some(NSTextContentTypePassword)) };
                main.setEnabled(typed.is_whole());
                let now = typed.address.clone();
                starts = Some(if typed.has_address() { word } else { address });
                drop(typed);
                renew(&now);
            }
            Step::Servers(trouble) => {
                let typed = self.typed.borrow();
                let (name, about) = trouble.clone().unwrap_or_else(|| ("The Servers of Your Mail".into(), "The help pages of your mail service name them, often under IMAP.".into()));
                let top = words(&name, &title, &ink, 44.0, 420.0);
                form.y = words(&about, &plain, &grey, top + 6.0, 400.0) + 18.0;
                (form.x, form.column) = (24.0, 78.0);
                let till = WIDE - 24.0;
                let y = (form.y + 4.0 * STEP + 14.0).max(330.0);
                let main = button("Add Account", (till - 150.0, y, 150.0), true, Box::new(join));
                button("Back", (24.0, y, 110.0), false, Box::new(|| go(Step::Address(None))));
                let guards = [Guard::Tls, Guard::Start, Guard::None];
                let names = ["SSL/TLS", "STARTTLS", "None"].map(String::from);
                for (label, host, out) in [("Incoming", &typed.incoming, false), ("Outgoing", &typed.outgoing, true)] {
                    let of = move |typed: &mut Typed, change: &dyn Fn(&mut Host)| change(if out { &mut typed.outgoing } else { &mut typed.incoming });
                    let line = form.y;
                    let tell = whole(&main);
                    let field = form.field(label, &host.name, if out { "smtp.example.com" } else { "imap.example.com" }, till - 170.0, move |new| {
                        with(|welcome| welcome.change(|typed| of(typed, &|host| host.name.clone_from(&new))));
                        tell();
                    });
                    starts = starts.or(Some(field));
                    let (x, next) = (form.x, form.y);
                    (form.x, form.y) = (till - 164.0, line);
                    let tell = whole(&main);
                    let port = form.field("", &host.port.to_string(), "Port", till - 120.0, move |new| {
                        with(|welcome| welcome.change(|typed| of(typed, &|host| host.port = new.trim().parse().unwrap_or(0))));
                        tell();
                    });
                    let menu = form.menu(rect(till - 114.0, line - 1.0, 114.0, 26.0), if out { "Security of the outgoing server" } else { "Security of the incoming server" }, &names, guards.iter().position(|guard| *guard == host.guard).unwrap_or(0), move |n| {
                        let usual = |guard| match (guard, out) {
                            (Guard::Tls, false) => 993,
                            (_, false) => 143,
                            (Guard::Tls, true) => 465,
                            (_, true) => 587,
                        };
                        let mut now = 0;
                        // A port that somebody typed stays.
                        with(|welcome| welcome.change(|typed| of(typed, &|host| {
                            if [0, usual(Guard::Tls), usual(Guard::Start)].contains(&host.port) {
                                host.port = usual(guards[n]);
                            }
                            host.guard = guards[n];
                        })));
                        with(|welcome| now = if out { welcome.typed.borrow().outgoing.port } else { welcome.typed.borrow().incoming.port });
                        port.setStringValue(&NSString::from_str(&now.to_string()));
                    });
                    // It is as wide as its longest name, and ends where the fields under it end.
                    let (frame, seen) = (menu.frame(), menu.alignmentRectForFrame(menu.frame()));
                    menu.setFrameOrigin(NSPoint::new(frame.origin.x + till - seen.origin.x - seen.size.width, frame.origin.y));
                    (form.x, form.y) = (x, next);
                }
                form.field("User Name", &typed.user, typed.address.trim(), till, |new| with(|welcome| welcome.change(|typed| typed.user = new)));
                let tell = whole(&main);
                form.secret("Password", &typed.word, "", till, move |new| {
                    with(|welcome| welcome.change(|typed| typed.word = new));
                    tell();
                });
                main.setEnabled(typed.is_whole());
            }
        }
        fade(page);
        self.window.makeFirstResponder(starts.as_ref().map(|field| &***field as _).or(Some(page)));
    }
}
