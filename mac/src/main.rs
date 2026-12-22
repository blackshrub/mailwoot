//! A mail window for the Mac in one native program.
mod button;
mod composer;
mod draw;
mod editor;
mod header;
mod icons;
mod list;
mod measure;
mod mails;
mod moment;
mod net;
mod notify;
mod gallery;
mod letters;
mod pages;
mod paper;
mod pictures;
mod quiet;
mod scenes;
mod web;
mod reader;
mod settings;
mod sidebar;
mod tiles;
mod toast;
mod touch;

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::time::Duration;

use block2::{Block, RcBlock};
use dispatch2::{DispatchQueue, DispatchTime};
use engine::changes::Action;
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, class, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSApplicationDidHideNotification, NSApplicationDidUnhideNotification, NSAutoresizingMaskOptions as Fit, NSBackingStoreType, NSColor, NSMenu,
    NSMenuItem, NSModalResponse, NSScreen, NSView, NSWindow, NSWindowButton, NSWindowDidChangeOcclusionStateNotification, NSWindowDidDeminiaturizeNotification,
    NSWindowDidMiniaturizeNotification, NSWindowOcclusionState, NSWindowStyleMask, NSWindowWillCloseNotification, NSWindowTitleVisibility,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol, NSPoint, NSSize, NSString};

use crate::draw::rect;
use crate::header::Header;
use crate::list::{List, Shown};
use crate::mails::{Answer, Found, Mails, Place, START, title};
use crate::reader::Reader;
use crate::sidebar::{Places, Shadow, Sidebar};

pub struct Window {
    pub window: Retained<NSWindow>,
    pub header: Retained<Header>,
    pub places: Retained<Places>,
    pub list: Retained<List>,
    pub reader: Reader,
    /// Where the person is, or was before they started to search.
    place: Cell<Place>,
    /// The conversation to open as soon as the list with it is there.
    wanted: RefCell<Vec<u32>>,
    searches: Cell<u64>,
    /// The person is putting a conversation away, so the next one may open.
    acting: Cell<bool>,
}

impl Window {
    pub fn place(&self) -> Place {
        self.place.get()
    }

    pub fn go(&self, place: Place) {
        self.place.set(place);
        self.header.write("");
        self.header.name(title(place));
        with_mails(|mails| mails.list(place, ""));
    }

    /// Shows what fits the text. Without a text the place from before comes back.
    pub fn search(&self, text: &str) {
        let place = self.place.get();
        if text.trim().is_empty() {
            self.header.name(title(place));
        } else {
            let named = text.split_once("in:").map(|(_, rest)| rest.trim_start().trim_start_matches('"'));
            let named = named.map_or("", |rest| rest.split(['"', ' ', ')']).next().unwrap_or_default());
            self.header.name(&format!("Searching {}", if named.is_empty() && place.account.is_none() { "All" } else { named }));
        }
        let text = text.trim().to_string();
        with_mails(|mails| mails.list(place, &text));
        // What is on this Mac shows at once. Gmail is asked about the rest when the person stops typing for a moment.
        let number = self.searches.get() + 1;
        self.searches.set(number);
        let ask = move || with_window(|w| {
            if w.searches.get() == number {
                with_mails(|mails| mails.tell(Event::Search(text.clone(), place.account)));
            }
        });
        let _ = DispatchQueue::main().after(DispatchTime::try_from(Duration::from_millis(300)).expect("a moment fits"), ask);
    }

    /// Lets the person sign in to one more account, or again to one that they have.
    fn sign_in(&self) {
        with_mails(|mails| {
            if let Err(trouble) = mails.sign_in() {
                self.alert("The account could not be added", &trouble, None);
            }
        });
    }

    fn open(&self, n: usize) {
        self.list.show_from(n);
        self.list.choose(n);
    }

    /// Brings the window up, with the conversation of a mail if there is one to open.
    fn come_up(&self, mail: Option<u32>) {
        let mut conversation = None;
        with_mails(|mails| conversation = mail.and_then(|mail| mails.conversation(mail)));
        let Some((account, mails)) = conversation else { return };
        if let Some(n) = self.list.find(&mails) {
            self.open(n);
        } else {
            *self.wanted.borrow_mut() = mails;
            self.places.choose(Place { account: Some(account), ..START });
        }
    }

    /// Does something with the conversation of a mail. The list shows it at once, and Gmail soon after.
    pub fn act(&self, mail: u32, action: Action) {
        self.acting.set(true);
        with_mails(|mails| mails.act(mail, action));
    }

    /// Hangs on the window while mail keeps coming. macOS shows several one after the other.
    fn alert(&self, title: &str, text: &str, again: Option<(&str, fn())>) {
        // Its animation held up the first picture for half a second in every trial.
        if measure::on() {
            return eprintln!("{title}: {text}");
        }
        let alert = NSAlert::new(self.window.mtm());
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(text));
        if let Some((again, _)) = again {
            alert.addButtonWithTitle(&NSString::from_str(again));
            alert.addButtonWithTitle(&NSString::from_str("Cancel"));
        }
        let again = again.map(|(_, then)| then);
        let chosen = RcBlock::new(move |button: NSModalResponse| {
            if let Some(then) = again.filter(|_| button == NSAlertFirstButtonReturn) {
                then();
            }
        });
        alert.beginSheetModalForWindow_completionHandler(&self.window, Some(&chosen));
    }

    fn listed(&self, found: Found) {
        let took = found.took;
        let next = self.acting.take() && settings::with(|settings| settings.action_after_remove != "return");
        match self.list.show(found) {
            Shown::Same => {}
            Shown::Gone(n) if next && self.list.len() > 0 => {
                let before = settings::with(|settings| settings.action_after_remove == "previous");
                self.list.choose(n.saturating_sub(before.into()).min(self.list.len() - 1));
            }
            Shown::Gone(_) | Shown::Other => self.reader.close(self.list.mail(0)),
        }
        measure::listed(took);
        if let Some(n) = self.list.find(&self.wanted.take()) {
            self.open(n);
        }
    }
}

/// Something the person has to know, with a button that helps if there is one.
struct Word {
    title: String,
    text: String,
    help: Option<(&'static str, fn())>,
}

/// Tells it now, or as soon as there is a window again.
fn say(title: &str, text: &str, help: Option<(&'static str, fn())>) {
    let mut told = false;
    with_window(|w| {
        w.alert(title, text, help);
        told = true;
    });
    if !told {
        UNTOLD.with_borrow_mut(|all| {
            all.retain(|word| word.title != title);
            all.push(Word { title: title.into(), text: text.into(), help });
        });
    }
}

/// The engine has something. Runs on the main thread soon after, also when there is no window.
pub fn take_answers() {
    while take_answer(Duration::ZERO) {}
}

fn take_answer(wait: Duration) -> bool {
    let mut answer = None;
    with_mails(|mails| answer = mails.answered(wait));
    match answer {
        Some(Answer::List(found)) => with_window(|w| w.listed(found)),
        Some(Answer::Counts(counts)) => {
            badge(counts.unread.iter().sum());
            with_window(|w| w.places.count(counts));
        }
        Some(Answer::Accounts(accounts)) => {
            with_mails(|mails| *mails.accounts.borrow_mut() = accounts);
            with_window(|w| w.places.fit());
            notify::allow();
        }
        Some(Answer::New(mails)) => notify::came(mails),
        Some(Answer::Sent(marker)) => composer::sent(&marker),
        Some(Answer::Unsent(marker, why)) => {
            if !composer::unsent(&marker, &why) {
                let why = if why.is_empty() { "Nobody knows whether it went out. Look in Sent before you send it again." } else { &why };
                say("A mail was not sent", &format!("{why} It is among the drafts."), None);
            }
        }
        // Edison's words.
        Some(Answer::SignIn(address)) => say(&format!("Cannot authenticate with {address}"), "", Some(("Reconnect", || with_window(Window::sign_in)))),
        Some(Answer::Trouble(trouble)) => say("Pulse Mail needs your attention", &trouble, None),
        None => return false,
    }
    true
}

/// The unread mail of all Inboxes on the icon in the Dock. From Edison's `badge-store.es6`.
fn badge(unread: u32) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let text = match unread {
        0 => None,
        _ if settings::with(|settings| settings.count_badge == "hide") => None,
        1..100 => Some(unread.to_string()),
        _ => Some("99+".into()),
    };
    NSApplication::sharedApplication(mtm).dockTile().setBadgeLabel(text.as_deref().map(NSString::from_str).as_deref());
}

/// What the person said about notifications, or macOS for them. The number on the icon hangs on it too.
fn may_notify(yes: bool) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    if yes {
        let tile = NSApplication::sharedApplication(mtm).dockTile();
        let label = tile.badgeLabel();
        tile.setBadgeLabel(None);
        tile.setBadgeLabel(label.as_deref());
    } else if !settings::with(|settings| settings.knows_silence) {
        let text = "macOS holds back notifications from Pulse Mail, and the unread number on its Dock icon. Choose Pulse Mail in System Settings and turn on Allow Notifications.";
        say("Notifications are off", text, Some(("Open Settings", notify::open_settings)));
    }
    if settings::with(|settings| settings.knows_silence) == yes {
        settings::change(|settings| settings.knows_silence = !yes);
    }
}

thread_local! {
    static MAILS: OnceCell<Mails> = const { OnceCell::new() };
    static WINDOW: OnceCell<Window> = const { OnceCell::new() };
    static UNTOLD: RefCell<Vec<Word>> = const { RefCell::new(vec![]) };
}

pub fn with_mails(f: impl FnOnce(&Mails)) {
    MAILS.with(|m| {
        if let Some(m) = m.get() {
            f(m);
        }
    });
}

pub fn with_window(f: impl FnOnce(&Window)) {
    WINDOW.with(|w| {
        if let Some(w) = w.get() {
            f(w);
        }
    });
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailRoot"]
    struct Root;

    impl Root {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

define_class!(
    // SAFETY: NSObject has no conditions for subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "EmailDelegate"]
    struct Delegate;

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: the methods have the signatures that AppKit calls.
    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationWillFinishLaunching:))]
        fn launching(&self, _note: &NSNotification) {
            measure::mark("app starts");
        }

        #[unsafe(method(applicationDidFinishLaunching:))]
        fn launched(&self, _note: &NSNotification) {
            let mtm = self.mtm();
            measure::mark("app ready");
            if !quiet::on() {
                NSApplication::sharedApplication(mtm).activate();
            }
            // Now that the app is active, the window can take the keyboard.
            with_window(|w| w.window.makeKeyAndOrderFront(None));
            // Answers that came before the window was there.
            take_answers();
            net::watch(|online| with_mails(|mails| mails.tell(Event::Online(online))));
            notify::listen(self);
            notify::stay_awake();
            with_mails(Mails::go_online);
            // Without a window nobody looks, and Gmail is asked less often.
            front();
            measure::log("ready");
            measure::start(mtm);
        }

        #[unsafe(method(applicationDidBecomeActive:))]
        fn to_front(&self, _note: &NSNotification) {
            front();
        }

        #[unsafe(method(applicationDidResignActive:))]
        fn to_back(&self, _note: &NSNotification) {
            front();
        }

        /// Closing the window leaves the program running, as in Edison, so that new mail is still told. The Dock icon brings the window back.
        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _app: &NSApplication, visible: bool) -> bool {
            if !visible {
                bring();
            }
            true
        }
    }

    impl Delegate {
        /// A window is covered, hidden, closed or put into the Dock, or seen again. Also when the display goes off or the Mac wakes up. Some of
        /// these come before the change and not after it.
        #[unsafe(method(covered:))]
        fn covered(&self, note: &NSNotification) {
            measure::log(&format!("{} {}", note.name(), in_sight()));
            DispatchQueue::main().exec_async(front);
        }

        #[unsafe(method(addAccount:))]
        fn add_account(&self, _sender: Option<&NSObject>) {
            bring();
            with_window(Window::sign_in);
        }

        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn shows(&self, _center: &NSObject, _notification: &NSObject, how: &Block<dyn Fn(usize)>) {
            const SOUND_LIST_BANNER: usize = 1 << 1 | 1 << 3 | 1 << 4;
            how.call((SOUND_LIST_BANNER,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn clicked(&self, _center: &NSObject, response: &NSObject, done: &Block<dyn Fn()>) {
            let mail = notify::clicked(response);
            DispatchQueue::main().exec_async(move || {
                bring();
                with_window(|w| w.come_up(mail));
            });
            done.call(());
        }
    }
);

/// The window is asked and not the app: the app counts as seen for as long as its menu bar is.
fn in_sight() -> bool {
    let mut seen = false;
    with_window(|w| seen = w.window.isVisible() && w.window.occlusionState().contains(NSWindowOcclusionState::Visible));
    seen
}

/// New mail is asked for more often while the person looks at the window.
fn front() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let seen = in_sight();
    with_mails(|mails| mails.tell(Event::Front(NSApplication::sharedApplication(mtm).isActive() && seen)));
    look(seen);
    quiet::look();
}

/// The window, in front of everything else. Makes it if the program ran without one.
fn bring() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    NSApplication::sharedApplication(mtm).activate();
    let mut there = false;
    with_window(|_| there = true);
    if !there {
        show(mtm);
    }
    with_window(|w| w.window.makeKeyAndOrderFront(None));
    measure::log(if there { "window back" } else { "window made" });
}

/// So long the window has to be out of sight before it lets go of what it has drawn.
const UNSEEN: u64 = 20;

thread_local! {
    /// Counts how often the window came into sight or went out of it, and whether it is at rest.
    static SIGHT: Cell<(u32, bool)> = const { Cell::new((0, false)) };
}

/// Drawing the window again takes a few milliseconds, and keeping its pictures takes many times the memory of the mail itself. So a window that
/// nobody sees keeps none.
fn look(seen: bool) {
    let (turn, rests) = SIGHT.get();
    SIGHT.set((turn + 1, rests && !seen));
    if seen && rests {
        with_window(|w| {
            w.window.contentView().inspect(|root| each(root, &|view| view.setNeedsDisplay(true)));
            w.reader.wake();
        });
    } else if !seen && !rests {
        // Trials do not wait that long.
        let unseen = option("--unseen").and_then(|seconds| seconds.parse().ok()).unwrap_or(UNSEEN);
        let soon = DispatchTime::try_from(Duration::from_secs(unseen)).unwrap_or(DispatchTime::NOW);
        // Asked again then: a window that is seen after all must never stay empty.
        let _ = DispatchQueue::main().after(soon, move || if SIGHT.get() == (turn + 1, false) && !in_sight() {
            SIGHT.set((turn + 1, true));
            measure::log("rests");
            with_window(|w| {
                w.reader.rest();
                // SAFETY: a layer may lose its picture at any time.
                w.window.contentView().inspect(|root| each(root, &|view| {
                    tiles::drop_all(view);
                    view.layer().inspect(|layer| unsafe { layer.setContents(None) });
                }));
            });
            // Without this macOS holds on to the pictures until the window is seen again.
            // SAFETY: the method takes nothing and gives nothing back.
            let () = unsafe { msg_send![class!(CATransaction), flush] };
            engine::give_back();
        });
    }
}

/// Whether everything that was drawn is given back, because nobody sees the window.
fn rests() -> bool {
    SIGHT.get().1
}

fn each(view: &NSView, f: &dyn Fn(&NSView)) {
    f(view);
    view.subviews().to_vec().iter().for_each(|view| each(view, f));
}

/// Puts the window on the screen. macOS takes a tenth of a second to get an app going, so this happens before that and not after it.
fn show(mtm: MainThreadMarker) {
    WINDOW.with(|w| w.set(build(mtm)).ok());
    measure::mark("window made");
    with_window(|w| w.header.name(title(START)));
    // The first picture has mail in it: what was there last time, or on the very first start the real list. A program that ran without a window
    // for hours asks for the list of now.
    let mut kept = None;
    with_mails(|mails| if quiet::on() { mails.list(START, "") } else { kept = mails.first() });
    if let Some((found, counts)) = kept {
        with_window(|w| {
            w.list.show(found);
            w.places.count(counts);
        });
    } else {
        let (since, mut empty) = (std::time::Instant::now(), true);
        while empty && let Some(left) = Duration::from_millis(1500).checked_sub(since.elapsed()) && take_answer(left) {
            with_window(|w| empty = w.list.len() == 0);
        }
        with_mails(|mails| mails.counts(None));
    }
    with_window(|w| {
        w.window.makeKeyAndOrderFront(None);
        w.window.makeFirstResponder(Some(&w.list));
        measure::mark("list filled");
        w.window.displayIfNeeded();
        // SAFETY: the method takes nothing and gives nothing back.
        let () = unsafe { msg_send![class!(CATransaction), flush] };
        measure::mark("picture sent");
        measure::proof(&w.window);
    });
    DispatchQueue::main().exec_async(|| {
        measure::mark("reader starts");
        with_window(|w| w.reader.close(w.list.mail(0)));
        measure::mark("reader made");
        UNTOLD.take().into_iter().for_each(|word| say(&word.title, &word.text, word.help));
    });
}

fn build(mtm: MainThreadMarker) -> Window {
    let area = NSScreen::mainScreen(mtm).map_or(rect(0.0, 0.0, 1440.0, 900.0), |s| s.visibleFrame());
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable
        | NSWindowStyleMask::FullSizeContentView;
    // SAFETY: the usual way to make a window. It is kept for as long as the program runs, so AppKit may not release it.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), area, style, NSBackingStoreType::Buffered, false);
        window.setReleasedWhenClosed(false);
        window
    };
    // Not in the window itself, but Mission Control and the Dock show it.
    window.setTitle(&NSString::from_str("Pulse Mail"));
    window.setTitlebarAppearsTransparent(true);
    window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    window.setBackgroundColor(Some(&NSColor::whiteColor()));
    window.setMinSize(NSSize::new(1100.0, 500.0));

    let (wide, high) = (area.size.width, area.size.height);
    // SAFETY: the usual way to make a view.
    let root: Retained<Root> = unsafe { msg_send![Root::alloc(mtm), initWithFrame: rect(0.0, 0.0, wide, high)] };
    root.setWantsLayer(true);
    window.setContentView(Some(&root));

    let top = header::HEIGHT;
    let middle = sidebar::WIDTH + list::WIDTH;
    let add = |view: &NSView, fit: Fit| {
        view.setAutoresizingMask(fit);
        root.addSubview(view);
    };
    let (scroll, list) = List::new(mtm, rect(sidebar::WIDTH, top, list::WIDTH, high - top));
    add(&scroll, Fit::ViewHeightSizable);
    add(&header::Line::new(mtm, rect(middle, top, 1.0, high - top)), Fit::ViewHeightSizable);
    let mut data = PathBuf::new();
    with_mails(|mails| data = mails.dir().into());
    let reader = Reader::new(mtm, rect(middle + 1.0, top, wide - middle - 1.0, high - top), data);
    add(&reader.bar, Fit::ViewWidthSizable);
    add(&reader.scroll, Fit::ViewWidthSizable | Fit::ViewHeightSizable);
    let header = Header::new(mtm, rect(sidebar::WIDTH, 0.0, wide - sidebar::WIDTH, top));
    add(&header, Fit::ViewWidthSizable);
    let (sidebar, places) = Sidebar::new(mtm, rect(0.0, 0.0, sidebar::WIDTH, high));
    add(&sidebar, Fit::ViewHeightSizable);
    add(&Shadow::new(mtm, rect(sidebar::WIDTH, 0.0, 14.0, high)), Fit::ViewHeightSizable);

    let buttons = [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton];
    for (n, button) in buttons.into_iter().enumerate() {
        if let Some(button) = window.standardWindowButton(button) {
            button.setFrameOrigin(NSPoint::new(9.0 + 20.0 * n as f64, button.frame().origin.y));
        }
    }
    Window { window, header, places, list, reader, place: Cell::new(START), wanted: RefCell::default(), searches: Cell::new(0), acting: Cell::new(false) }
}

fn menu(app: &NSApplication, mtm: MainThreadMarker) {
    let bar = NSMenu::new(mtm);
    let app_menu: &[(&str, Sel, &str)] = &[("Add Account...", sel!(addAccount:), ""), ("Close Window", sel!(performClose:), "w"), ("Quit Pulse Mail", sel!(terminate:), "q")];
    // Without these entries the usual keys do nothing in the search field.
    let edit: &[(&str, Sel, &str)] = &[
        ("Undo", sel!(undo:), "z"), ("Redo", sel!(redo:), "Z"), ("Cut", sel!(cut:), "x"), ("Copy", sel!(copy:), "c"), ("Paste", sel!(paste:), "v"),
        ("Select All", sel!(selectAll:), "a"),
    ];
    for (name, entries) in [("Pulse Mail", app_menu), ("Edit", edit)] {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(name));
        for (title, action, key) in entries {
            // SAFETY: every action exists on objects in the responder chain.
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(title), Some(*action), &NSString::from_str(key))
            };
            menu.addItem(&item);
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
    }
    app.setMainMenu(Some(&bar));
}

/// What follows `name` on the command line.
pub fn option(name: &str) -> Option<String> {
    std::env::args().skip_while(|a| a != name).nth(1)
}

fn main() {
    // Trial only: fills a folder with invented mail and stops.
    if let Some(dir) = option("--sample") {
        let count = option("--count").and_then(|n| n.parse().ok()).unwrap_or(230_000);
        sample::fill(dir.as_ref(), count, engine::when::now()).expect("the folder can be filled");
        // One look at it, so that the trial starts as it would on any other day.
        let mails = Mails::open(dir.into(), START).expect("the new folder can be opened");
        while !matches!(mails.answered(Duration::from_secs(60)), Some(Answer::Counts(_)) | None) {}
        return;
    }
    if let Some(from) = option("--pages") {
        gallery::run(MainThreadMarker::new().expect("main runs on the main thread"), from.into(), option("--out").unwrap_or_default().into());
    }
    let dir = option("--data").map_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support/local.email"), PathBuf::from);
    settings::open(&dir);
    measure::mark("program");
    let mtm = MainThreadMarker::new().expect("main runs on the main thread");
    let mails = Mails::open(dir, START).expect("the mail on this Mac can be opened");
    measure::mark("mail opened");
    MAILS.with(|m| m.set(mails).ok());

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    menu(&app, mtm);
    // SAFETY: the usual way to make an object.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(mtm), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    if quiet::on() {
        measure::log("runs without a window");
    } else {
        show(mtm);
    }
    // SAFETY: `covered:` exists above and takes a notification. The delegate lives as long as the program.
    unsafe {
        for change in [
            NSWindowDidChangeOcclusionStateNotification, NSWindowWillCloseNotification, NSWindowDidMiniaturizeNotification, NSWindowDidDeminiaturizeNotification,
            NSApplicationDidHideNotification, NSApplicationDidUnhideNotification,
        ] {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&delegate, sel!(covered:), Some(change), None);
        }
    }
    app.run();
}
