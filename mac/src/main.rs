//! A mail window for the Mac in one native program.
mod bar;
mod button;
mod composer;
mod deed;
mod demo;
mod draw;
mod editor;
mod files;
mod find;
mod forms;
mod glass;
mod header;
mod icons;
mod keys;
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
mod picker;
mod pictures;
mod prefs;
mod print;
mod quiet;
mod scenes;
mod web;
mod reader;
mod settings;
mod sidebar;
mod source;
mod stack;
mod tiles;
mod toast;
mod touch;
mod tour;

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use block2::{Block, RcBlock};
use dispatch2::{DispatchQueue, DispatchTime, MainThreadBound};
use engine::changes::Action;
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, Message, class, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSApplicationTerminateReply, NSApplicationDidHideNotification, NSApplicationDidUnhideNotification, NSAutoresizingMaskOptions as Fit, NSBackingStoreType, NSEventModifierFlags as Held, NSLayoutConstraint, NSMenu,
    NSMenuItem, NSModalResponse, NSRunningApplication, NSScreen, NSSplitViewController, NSSplitViewItem, NSSystemColorsDidChangeNotification, NSText, NSTextField, NSTitlebarSeparatorStyle, NSView, NSViewController, NSWindow, NSWindowDidBecomeKeyNotification, NSWindowDidResignKeyNotification, NSWindowDidChangeOcclusionStateNotification, NSWindowDidDeminiaturizeNotification,
    NSWindowDidMiniaturizeNotification, NSWindowOcclusionState, NSWindowStyleMask, NSWindowWillCloseNotification,
};
use objc2_foundation::{NSArray, NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol, NSSize, NSString, NSUserDefaults, ns_string};

use crate::draw::rect;
use crate::header::Header;
use crate::list::{List, Shown};
use crate::mails::{Answer, Found, Mails, Place, START};
use crate::reader::Reader;
use crate::sidebar::Places;

pub struct Window {
    pub window: Retained<NSWindow>,
    pub header: Retained<Header>,
    pub places: Retained<Places>,
    pub list: Retained<List>,
    pub reader: Rc<Reader>,
    /// Where the person is, or was before they started to search.
    place: Cell<Place>,
    /// The conversation to open as soon as the list with it is there.
    wanted: RefCell<Vec<u32>>,
    /// The same after a search, without moving the list more than needed.
    back: RefCell<Vec<u32>>,
    searches: Cell<u64>,
    /// What was open when the person started to search. `None` while there is no search.
    before: Cell<Option<Option<u32>>>,
    /// The person is putting a conversation away, so the next one may open.
    acting: Cell<bool>,
}

impl Window {
    pub fn place(&self) -> Place {
        self.place.get()
    }

    /// What we draw ourselves: the places, the list and the mail. The toolbar and what lies behind the places belong to macOS.
    fn panes(&self) -> Vec<Retained<NSView>> {
        [&**self.places as &NSView, &self.list, &self.reader.scroll].into_iter().filter_map(ground).collect()
    }

    /// The small line under the name of the place says how much of it is unread.
    fn tell(&self) {
        let unread = self.places.unread(self.place()).filter(|n| *n > 0 && self.header.typed().trim().is_empty());
        self.header.tell(&unread.map(|n| format!("{n} unread")).unwrap_or_default());
    }

    pub fn go(&self, place: Place) {
        self.place.set(place);
        self.before.set(None);
        self.header.write("");
        with_mails(|mails| {
            self.header.name(&mails.title(place));
            mails.list(place, "");
        });
        self.tell();
    }

    /// Shows what fits the text. Without a text the place from before comes back.
    pub fn search(&self, text: &str) {
        let place = self.place.get();
        if text.trim().is_empty() {
            // What is open in the results, or else what was open before them, stays chosen in the list.
            let open = self.before.take().and_then(|before| self.reader.opened().or(before));
            with_mails(|mails| {
                self.header.name(&mails.title(place));
                if let Some((_, all)) = open.and_then(|mail| mails.conversation(mail)) {
                    *self.back.borrow_mut() = all;
                }
            });
        } else {
            if self.before.get().is_none() {
                self.before.set(Some(self.reader.opened()));
            }
            self.back.take();
            let named = text.split_once("in:").map(|(_, rest)| rest.trim_start().trim_start_matches('"'));
            let named = named.map_or("", |rest| rest.split(['"', ' ', ')']).next().unwrap_or_default());
            self.header.name(&format!("Searching {}", if named.is_empty() && place.account.is_none() { "All" } else { named }));
        }
        self.tell();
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

    /// Does something with the conversations of these mails. The list shows it at once, and Gmail soon after.
    pub fn act(&self, mails: &[u32], action: Action) {
        self.acting.set(true);
        with_mails(|all| all.act(mails, action));
        if matches!(action, Action::Archive | Action::Trash | Action::Spam | Action::Move(..) | Action::Snooze(_)) {
            reader::gone(mails);
        }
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
            Shown::Same => reader::all().iter().for_each(|reader| reader.relabel()),
            Shown::Gone(n) if next && self.list.len() > 0 => {
                let before = settings::with(|settings| settings.action_after_remove == "previous");
                self.list.choose(n.saturating_sub(before.into()).min(self.list.len() - 1));
            }
            Shown::Gone(_) | Shown::Other => self.reader.close(self.list.mail(0)),
        }
        measure::listed(took);
        if let Some(n) = self.list.find(&self.wanted.take()) {
            self.open(n);
        } else if let Some(n) = self.list.find(&self.back.take()) {
            self.list.reveal(n);
            self.list.choose(n);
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
            with_window(|w| {
                w.places.count(counts);
                w.tell();
            });
        }
        Some(Answer::Accounts(mut accounts)) => {
            prefs::left(&accounts);
            settings::with(|settings| settings.dress(&mut accounts));
            with_mails(|mails| *mails.accounts.borrow_mut() = accounts);
            with_window(|w| w.places.fit());
            menu();
            prefs::renew();
            // The question of macOS would lie over the video.
            if !demo::on() {
                notify::allow();
            }
        }
        Some(Answer::Labels) => {
            with_mails(Mails::forget_labels);
            // The open one may be gone.
            let mut gone = false;
            with_window(|w| if let Place { account: Some(account), folder: engine::place::Folder::Label(label) } = w.place() {
                with_mails(|mails| gone = !mails.labels(account).iter().any(|one| one.0 == label));
                if gone {
                    w.places.choose(Place { account: Some(account), ..START });
                }
            });
            with_window(|w| w.places.fit());
            reader::all().iter().for_each(|reader| reader.relabel());
            picker::arrived();
            prefs::renew();
        }
        Some(Answer::New(mails)) => notify::came(mails),
        Some(Answer::Sent(marker)) => composer::sent(&marker),
        Some(Answer::Late(marker)) => {
            composer::sent(&marker);
            toast::show("Too late to take back. The mail has been sent.", None, 6.0);
        }
        Some(Answer::Unsent(marker, why)) => {
            if !composer::unsent(&marker, &why) {
                let why = if why.is_empty() { "Nobody knows whether it went out. Look in Sent before you send it again." } else { &why };
                say("A mail was not sent", &format!("{why} It is among the drafts."), None);
            }
        }
        // Edison's words.
        Some(Answer::SignIn(address)) => say(&format!("Cannot authenticate with {address}"), "", Some(("Reconnect", || with_window(Window::sign_in)))),
        Some(Answer::Trouble(trouble)) => say("Mailwoot needs your attention", &trouble, None),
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
        let text = "macOS holds back notifications from Mailwoot, and the unread number on its Dock icon. Choose Mailwoot in System Settings and turn on Allow Notifications.";
        say("Notifications are off", text, Some(("Open Settings", notify::open_settings)));
    }
    if settings::with(|settings| settings.knows_silence) == yes {
        settings::change(|settings| settings.knows_silence = !yes);
    }
}

thread_local! {
    static MAILS: OnceCell<Mails> = const { OnceCell::new() };
    static WINDOW: OnceCell<Window> = const { OnceCell::new() };
    /// The engine has saved everything that it was told before the end.
    static SAVED: Cell<bool> = const { Cell::new(false) };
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
    pub struct Root;

    impl Root {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(viewDidChangeEffectiveAppearance))]
        fn look_changed(&self) {
            // Comes for each window while macOS is still at it.
            DispatchQueue::main().exec_async(dress);
        }

        /// In a text field the letters are meant, and everywhere else what was done with the mail.
        #[unsafe(method(undo:))]
        fn undo(&self, _sender: Option<&NSObject>) {
            let Some(window) = self.window() else { return };
            if window.firstResponder().is_some_and(|there| there.downcast::<NSText>().is_ok()) {
                if let Some(undo) = window.undoManager().filter(|undo| undo.canUndo()) {
                    undo.undo();
                }
            } else {
                keys::run(keys::What::Undo);
            }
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
            deed::tell_blocked();
            with_mails(Mails::go_online);
            files::tidy();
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

        /// What is being written is kept before the program ends, and what was just sent goes out.
        #[unsafe(method(applicationShouldTerminate:))]
        fn may_end(&self, app: &NSApplication) -> NSApplicationTerminateReply {
            if !composer::busy() {
                return NSApplicationTerminateReply::TerminateNow;
            }
            composer::finish();
            let app = MainThreadBound::new(app.retain(), self.mtm());
            // The engine takes one thing after the other, so once it gets here it has saved all of it.
            with_mails(|mails| mails.tell(Event::Reached(Box::new(|| DispatchQueue::main().exec_async(|| SAVED.set(true))))));
            end_soon(app, 0);
            NSApplicationTerminateReply::TerminateLater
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
            // SAFETY: the name lives as long as the program.
            if &*note.name() == unsafe { NSWindowWillCloseNotification } && let Some(window) = note.object().and_then(|window| window.downcast::<NSWindow>().ok()) {
                reader::closed(&window);
                prefs::closed(&window);
            }
            DispatchQueue::main().exec_async(front);
        }

        /// Another window, or another app, has the keyboard now.
        #[unsafe(method(keyed:))]
        fn keyed(&self, _note: &NSNotification) {
            with_window(|w| {
                let there = w.window.firstResponder().is_some_and(|there| std::ptr::eq(Retained::as_ptr(&there).cast::<List>(), &*w.list));
                w.list.has_keys(there && w.window.isKeyWindow());
            });
        }

        /// The person has chosen another accent colour for their Mac.
        #[unsafe(method(recoloured:))]
        fn recoloured(&self, _note: &NSNotification) {
            DispatchQueue::main().exec_async(dress);
        }

        #[unsafe(method(addAccount:))]
        fn add_account(&self, _sender: Option<&NSObject>) {
            bring();
            with_window(Window::sign_in);
        }

        #[unsafe(method(deed:))]
        fn deed(&self, item: &NSMenuItem) {
            if let Some(deed) = deed::ALL.get(item.tag() as usize) {
                deed::run(*deed, &deed::targets(item));
            }
        }

        /// One of the commands that also have keys.
        #[unsafe(method(command:))]
        fn command(&self, item: &NSMenuItem) {
            if let Some(key) = keys::KEYS.get(item.tag() as usize) {
                bring();
                keys::run(key.what);
            }
        }

        #[unsafe(method(goToAccount:))]
        fn go_to_account(&self, item: &NSMenuItem) {
            bring();
            let mut account = None;
            with_mails(|mails| account = (item.tag() as usize).checked_sub(1).and_then(|n| mails.accounts.borrow().get(n).map(|own| own.id)));
            with_window(|w| w.places.choose(Place { account, ..START }));
        }

        #[unsafe(method(messageViewer:))]
        fn message_viewer(&self, _sender: Option<&NSObject>) {
            bring();
        }

        #[unsafe(method(showSettings:))]
        fn show_settings(&self, _sender: Option<&NSObject>) {
            prefs::open(prefs::last(), None);
        }

        #[unsafe(method(showTemplates:))]
        fn show_templates(&self, _sender: Option<&NSObject>) {
            prefs::open(prefs::Tab::Templates, None);
        }

        #[unsafe(method(openPage:))]
        fn open_page(&self, item: &NSMenuItem) {
            if let Some((_, url)) = PAGES.get(item.tag() as usize) && let Some(url) = objc2_foundation::NSURL::URLWithString(&NSString::from_str(url)) {
                objc2_app_kit::NSWorkspace::sharedWorkspace().openURL(&url);
            }
        }

        /// The words of an entry follow the conversations that it would work on.
        #[unsafe(method(validateMenuItem:))]
        fn validate(&self, item: &NSMenuItem) -> bool {
            item.action() != Some(sel!(deed:)) || deed::validate(item)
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

/// Ends the program as soon as everything is saved and sent, or after ten seconds. What did not go out by then leaves after the next start.
fn end_soon(app: MainThreadBound<Retained<NSApplication>>, turn: u32) {
    if turn >= 100 || SAVED.get() && !composer::leaving() {
        let mtm = MainThreadMarker::new().expect("the main queue runs on the main thread");
        return app.get(mtm).replyToApplicationShouldTerminate(true);
    }
    let _ = DispatchQueue::main().after(DispatchTime::try_from(Duration::from_millis(100)).unwrap_or(DispatchTime::NOW), move || end_soon(app, turn + 1));
}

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
            w.panes().iter().for_each(|pane| each(pane, &|view| view.setNeedsDisplay(true)));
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
                w.panes().iter().for_each(|pane| each(pane, &|view| {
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

/// Takes on the light or the dark look, as the person or their Mac wants it.
pub fn dress() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    let (theme, adapts) = settings::with(|settings| (settings.theme.clone(), settings.adaptive_color));
    // SAFETY: the names live as long as the program.
    let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let wanted = match &*theme {
        "light" => Some(light),
        "dark" => Some(dark),
        _ => None,
    };
    let now = app.appearance().map(|look| look.name());
    if now.as_deref() != wanted {
        app.setAppearance(wanted.and_then(NSAppearance::appearanceNamed).as_deref());
    }
    let best = app.effectiveAppearance().bestMatchFromAppearancesWithNames(&NSArray::from_slice(&[light, dark]));
    if draw::dress(best.as_deref() == Some(dark), adapts) {
        redraw();
    }
}

/// A setting was changed: everything that hangs on one looks at it again.
pub fn settle() {
    dress();
    with_mails(Mails::dress);
    menu();
    with_window(|w| {
        w.places.fit();
        // The heights of the rows may be others now.
        let (place, typed) = (w.place(), w.header.typed());
        with_mails(|mails| {
            if typed.trim().is_empty() {
                w.header.name(&mails.title(place));
            }
            mails.list(place, typed.trim());
        });
    });
    redraw();
}

/// The same when nothing more was changed for a moment.
pub fn settle_soon() {
    thread_local! {
        static TURN: Cell<u32> = const { Cell::new(0) };
    }
    let turn = TURN.get() + 1;
    TURN.set(turn);
    let _ = DispatchQueue::main().after(DispatchTime::try_from(Duration::from_millis(400)).unwrap_or(DispatchTime::NOW), move || if TURN.get() == turn { settle() });
}

/// Draws everything again, because the look or a setting changed.
pub fn redraw() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let ground = draw::themed(|t| t.ground());
    for window in NSApplication::sharedApplication(mtm).windows().to_vec() {
        let Some(root) = window.contentView() else { continue };
        let mut mail = root.downcast_ref::<Root>().is_some();
        with_window(|w| mail |= w.window == window);
        if mail || composer::is_ground(&root) || prefs::is_it(&window) {
            window.setBackgroundColor(Some(&ground));
        }
        each(&root, &|view| {
            tiles::drop_all(view);
            view.setNeedsDisplay(true);
        });
    }
    with_window(|w| {
        w.list.redraw();
        w.places.fit();
    });
    reader::all().iter().for_each(|reader| reader.redress());
}

/// Puts the window on the screen. macOS takes a tenth of a second to get an app going, so this happens before that and not after it.
fn show(mtm: MainThreadMarker) {
    WINDOW.with(|w| w.set(build(mtm)).ok());
    measure::mark("window made");
    with_window(|w| w.header.name("All Inboxes"));
    // The first picture has mail in it: what was there last time, or on the very first start the real list. A program that ran without a window
    // for hours asks for the list of now.
    let mut kept = None;
    with_mails(|mails| if quiet::on() { mails.list(START, "") } else { kept = mails.first() });
    if let Some((found, counts)) = kept {
        with_window(|w| {
            w.list.show(found);
            w.places.count(counts);
            w.tell();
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
        with_window(|w| w.header.late());
        UNTOLD.take().into_iter().for_each(|word| say(&word.title, &word.text, word.help));
    });
}

/// An empty ground for a window, with its first point at the top left.
pub fn root(mtm: MainThreadMarker, wide: f64, high: f64) -> Retained<Root> {
    // SAFETY: the usual way to make a view.
    let root: Retained<Root> = unsafe { msg_send![Root::alloc(mtm), initWithFrame: rect(0.0, 0.0, wide, high)] };
    root.setWantsLayer(true);
    root
}

/// The window that the person works in, or the one with the mail.
pub fn with_front_window(f: impl FnOnce(&NSWindow)) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    match NSApplication::sharedApplication(mtm).keyWindow().filter(|window| window.sheetParent().is_none()) {
        Some(window) => f(&window),
        None => with_window(|w| f(&w.window)),
    }
}

/// Asks with these buttons, the first one being the usual one, and one to cancel. `then` gets the number of the button.
pub fn ask(title: &str, text: &str, buttons: &[String], then: impl Fn(usize) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(text));
    buttons.iter().for_each(|name| _ = alert.addButtonWithTitle(&NSString::from_str(name)));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    let count = buttons.len();
    let chosen = RcBlock::new(move |button: NSModalResponse| {
        let n = (button - NSAlertFirstButtonReturn) as usize;
        if n < count {
            then(n);
        }
    });
    with_front_window(|window| alert.beginSheetModalForWindow_completionHandler(window, Some(&chosen)));
}

/// Asks for a line of text.
pub fn prompt(title: &str, value: &str, button: &str, then: impl Fn(String) + 'static) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.addButtonWithTitle(&NSString::from_str(button));
    alert.addButtonWithTitle(&NSString::from_str("Cancel"));
    let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), rect(0.0, 0.0, 260.0, 24.0));
    field.setStringValue(&NSString::from_str(value));
    alert.setAccessoryView(Some(&field));
    alert.window().setInitialFirstResponder(Some(&field));
    let chosen = RcBlock::new(move |button: NSModalResponse| {
        let typed = field.stringValue().to_string().trim().to_string();
        if button == NSAlertFirstButtonReturn && !typed.is_empty() {
            then(typed);
        }
    });
    with_front_window(|window| alert.beginSheetModalForWindow_completionHandler(window, Some(&chosen)));
}

/// The ground that a view of ours stands on, inside whatever AppKit has put around it.
pub fn ground(view: &NSView) -> Option<Retained<NSView>> {
    // SAFETY: the views above it stay for as long as this one is in them.
    let mut at = unsafe { view.superview() };
    while let Some(up) = at.take_if(|up| up.downcast_ref::<Root>().is_none()) {
        // SAFETY: as above.
        at = unsafe { up.superview() };
    }
    at
}

/// One of the panes side by side, with a ground that ends under the toolbar.
pub fn pane(mtm: MainThreadMarker, wide: f64, high: f64) -> (Retained<NSViewController>, Retained<Root>) {
    let (whole, ground) = (NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, 0.0, wide, high)), root(mtm, wide, high));
    ground.setTranslatesAutoresizingMaskIntoConstraints(false);
    whole.addSubview(&ground);
    let free = whole.safeAreaLayoutGuide();
    NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
        ground.topAnchor().constraintEqualToAnchor(&free.topAnchor()),
        ground.bottomAnchor().constraintEqualToAnchor(&whole.bottomAnchor()),
        ground.leadingAnchor().constraintEqualToAnchor(&whole.leadingAnchor()),
        ground.trailingAnchor().constraintEqualToAnchor(&whole.trailingAnchor()),
    ]));
    let keeper = NSViewController::new(mtm);
    keeper.setView(&whole);
    (keeper, ground)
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
    window.setBackgroundColor(Some(&draw::themed(|t| t.ground())));
    window.setMinSize(NSSize::new(900.0, 500.0));

    let (high, rest) = (area.size.height, (area.size.width - sidebar::WIDTH - list::WIDTH).max(300.0));
    let ((side, at_side), (middle, at_list), (right, at_mail)) = (pane(mtm, sidebar::WIDTH, high), pane(mtm, list::WIDTH, high), pane(mtm, rest, high));
    let all = Fit::ViewWidthSizable | Fit::ViewHeightSizable;
    let add = |ground: &Root, view: &NSView| {
        view.setAutoresizingMask(all);
        ground.addSubview(view);
    };
    let (scroll, places) = Places::new(mtm, rect(0.0, 0.0, sidebar::WIDTH, high));
    add(&at_side, &scroll);
    let (scroll, list) = List::new(mtm, rect(0.0, 0.0, list::WIDTH, high));
    add(&at_list, &scroll);
    let mut data = PathBuf::new();
    with_mails(|mails| data = mails.dir().into());
    let reader = Rc::new(Reader::new(mtm, rect(0.0, 0.0, rest, high), data));
    add(&at_mail, &reader.scroll);

    measure::mark("our views");
    let panes = NSSplitViewController::new(mtm);
    let items = [
        (if measure::without("sidebar") { NSSplitViewItem::splitViewItemWithViewController(&side) } else { NSSplitViewItem::sidebarWithViewController(&side) }, 200.0, Some(340.0)),
        (NSSplitViewItem::contentListWithViewController(&middle), 320.0, Some(640.0)),
        (NSSplitViewItem::splitViewItemWithViewController(&right), 340.0, None),
    ];
    for (item, least, most) in &items {
        item.setMinimumThickness(*least);
        if let Some(most) = most {
            item.setMaximumThickness(*most);
        }
        item.setTitlebarSeparatorStyle(if most == &Some(340.0) { NSTitlebarSeparatorStyle::None } else { NSTitlebarSeparatorStyle::Line });
        panes.addSplitViewItem(item);
    }
    let split = panes.splitView();
    if measure::with("sized") {
        panes.setPreferredContentSize(area.size);
    }
    let early = measure::with("early").then(|| Header::new(&window, Some(split.clone())));
    window.setContentViewController(Some(&panes));
    measure::mark("panes");
    let header = early.unwrap_or_else(|| Header::new(&window, Some(split.clone())));
    measure::mark("toolbar");
    // The window takes the size of what it holds, and here it is the other way round.
    window.setFrame_display(area, false);
    measure::mark("frame");
    // As wide as the person left them, and the first time as we think best. A trial starts the same each time, or its figures say nothing.
    let trial = measure::on() || option("--tour").is_some();
    let kept = "NSSplitView Subview Frames mail";
    if trial || NSUserDefaults::standardUserDefaults().objectForKey(&NSString::from_str(kept)).is_none() {
        window.layoutIfNeeded();
        measure::mark("laid out");
        split.setPosition_ofDividerAtIndex(sidebar::WIDTH, 0);
        split.setPosition_ofDividerAtIndex(sidebar::WIDTH + list::WIDTH, 1);
    }
    if !trial {
        split.setAutosaveName(Some(ns_string!("mail")));
        window.setFrameAutosaveName(ns_string!("mail"));
    }
    Window { window, header, places, list, reader, place: Cell::new(START), wanted: RefCell::default(), back: RefCell::default(), before: Cell::new(None), searches: Cell::new(0), acting: Cell::new(false) }
}

/// Pages of this project.
const PAGES: [(&str, &str); 3] = [
    ("Help Center", "https://github.com/blackshrub/mailwoot#readme"), ("Report Bug", "https://github.com/blackshrub/mailwoot/issues"),
    ("View License", "https://github.com/blackshrub/mailwoot/blob/main/LICENSE"),
];

/// The menu bar after a change of the accounts or the keys. macOS puts entries of its own into it, and would do so once more in a new one.
fn renew_menu(bar: &NSMenu, accounts: impl Fn() -> Vec<Retained<NSMenuItem>>) {
    for menu in bar.itemArray().to_vec().iter().filter_map(|holder| holder.submenu()) {
        let mut at = None;
        for (n, item) in menu.itemArray().to_vec().iter().enumerate() {
            let (action, tag) = (item.action(), item.tag() as usize);
            if action == Some(sel!(deed:)) {
                deed::ALL.get(tag).inspect(|deed| keys::show(item, keys::of(**deed)));
            } else if action == Some(sel!(command:)) {
                keys::KEYS.get(tag).inspect(|key| keys::show(item, key.keys()));
            } else if action == Some(sel!(goToAccount:)) {
                at.get_or_insert(n);
                menu.removeItem(item);
            }
        }
        if let Some(at) = at {
            accounts().iter().enumerate().for_each(|(n, item)| menu.insertItem_atIndex(item, (at + n) as isize));
        }
    }
}

/// Makes the menu bar, or brings it up to date.
pub fn menu() {
    use deed::Deed;
    use engine::place::Folder;
    use keys::What;
    enum Entry {
        Line,
        /// A method that some object in the window or the app has, with its key.
        Do(&'static str, Sel, &'static str, Held),
        Deed(Deed),
        Key(&'static str, What),
        Page(usize),
        Grey(String),
        Services,
        Accounts,
    }
    use Entry::{Accounts, Do, Grey, Key, Line, Page, Services};
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    let (none, cmd) = (Held::empty(), Held::Command);
    let more = |held: Held| Held::Command | held;
    let make = |title: &str, action: Option<Sel>| {
        // SAFETY: every action exists on the delegate or on objects in the responder chain.
        unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(title), action, &NSString::new()) }
    };
    let accounts = || {
        let mut names = vec!["All Accounts".to_string()];
        with_mails(|mails| names.extend(mails.accounts.borrow().iter().map(|own| own.name.clone())));
        names.iter().enumerate().map(|(n, name)| {
            let item = make(name, Some(sel!(goToAccount:)));
            item.setTag(n as isize);
            if n < 9 {
                item.setKeyEquivalent(&NSString::from_str(&(n + 1).to_string()));
            }
            item
        }).collect::<Vec<_>>()
    };
    if let Some(bar) = app.mainMenu() {
        return renew_menu(&bar, accounts);
    }
    let bar = NSMenu::new(mtm);
    let menus = [
        ("Mailwoot", vec![
            Do("About Mailwoot", sel!(orderFrontStandardAboutPanel:), "", none), Page(2), Grey(format!("Version {}", env!("CARGO_PKG_VERSION"))), Line,
            Do("Settings\u{2026}", sel!(showSettings:), ",", cmd), Do("Add Account\u{2026}", sel!(addAccount:), "", none), Line, Services, Line,
            Do("Hide Mailwoot", sel!(hide:), "h", cmd), Do("Hide Others", sel!(hideOtherApplications:), "h", more(Held::Option)), Do("Show All", sel!(unhideAllApplications:), "", none), Line,
            Do("Quit Mailwoot", sel!(terminate:), "q", cmd),
        ]),
        ("File", vec![Key("New Email", What::New), Key("Check for Mail", What::Refresh), Line, Do("Close Window", sel!(performClose:), "w", cmd), Entry::Deed(Deed::Print)]),
        ("Edit", vec![
            Do("Undo", sel!(undo:), "z", cmd), Do("Redo", sel!(redo:), "z", more(Held::Shift)), Line, Do("Cut", sel!(cut:), "x", cmd), Do("Copy", sel!(copy:), "c", cmd),
            Do("Paste", sel!(paste:), "v", cmd), Do("Paste without Style", sel!(pasteAsPlainText:), "v", more(Held::Option | Held::Shift)), Do("Select All", sel!(selectAll:), "a", cmd), Line,
            Entry::Deed(Deed::Find), Key("Search All Emails", What::Search), Line,
            Do("Start Dictation\u{2026}", sel!(startDictation:), "", none), Do("Emoji & Symbols", sel!(orderFrontCharacterPalette:), " ", more(Held::Control)),
        ]),
        ("View", vec![
            Key("Previous Message", What::Step(-1)), Key("Next Message", What::Step(1)), Line, Key("Go to All Inboxes", What::Go(Folder::Inbox)), Key("Go to Unread", What::Go(Folder::Unread)),
            Key("Go to Sent", What::Go(Folder::Sent)), Line, Do("Show Sidebar", sel!(toggleSidebar:), "s", more(Held::Control)),
        ]),
        ("Thread", vec![
            Entry::Deed(Deed::Reply), Entry::Deed(Deed::ReplyAll), Entry::Deed(Deed::Forward), Line, Entry::Deed(Deed::Archive), Entry::Deed(Deed::Flag), Entry::Deed(Deed::Trash), Entry::Deed(Deed::Move),
            Entry::Deed(Deed::Labels), Entry::Deed(Deed::Snooze), Entry::Deed(Deed::Pin), Line, Entry::Deed(Deed::Read), Entry::Deed(Deed::Spam), Entry::Deed(Deed::Block), Entry::Deed(Deed::Leave), Line,
            Entry::Deed(Deed::Popout), Entry::Deed(Deed::CopyLink), Entry::Deed(Deed::Pdf), Entry::Deed(Deed::Original),
        ]),
        ("Window", vec![
            Do("Minimize", sel!(performMiniaturize:), "m", cmd), Do("Zoom", sel!(performZoom:), "m", more(Held::Control | Held::Option)), Line, Do("Message Viewer", sel!(messageViewer:), "0", cmd), Line,
            Accounts, Do("Add Account\u{2026}", sel!(addAccount:), "", none), Line, Do("Bring All to Front", sel!(arrangeInFront:), "", none),
        ]),
        ("Help", vec![Page(0), Page(1)]),
    ];
    for (name, entries) in menus {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(name));
        for entry in entries {
            let item = match entry {
                Line => NSMenuItem::separatorItem(mtm),
                Do(title, action, key, held) => {
                    let item = make(title, Some(action));
                    item.setKeyEquivalent(&NSString::from_str(key));
                    item.setKeyEquivalentModifierMask(held);
                    item
                }
                Entry::Deed(deed) => {
                    let item = make(deed.name(0, 0), Some(sel!(deed:)));
                    item.setTag(deed.tag());
                    keys::show(&item, keys::of(deed));
                    item
                }
                Key(title, what) => {
                    let item = make(title, Some(sel!(command:)));
                    if let Some(n) = keys::KEYS.iter().position(|key| key.what == what) {
                        item.setTag(n as isize);
                        keys::show(&item, keys::KEYS[n].keys());
                        deed::picture(&item, match what {
                            What::New => "square.and.pencil",
                            What::Refresh => "arrow.clockwise",
                            What::Search => "text.magnifyingglass",
                            What::Step(by) => if by < 0 { "chevron.up" } else { "chevron.down" },
                            What::Go(Folder::Inbox) => "tray.2",
                            What::Go(Folder::Unread) => "envelope.badge",
                            _ => "paperplane",
                        });
                    }
                    item
                }
                Page(n) => {
                    let item = make(PAGES[n].0, Some(sel!(openPage:)));
                    item.setTag(n as isize);
                    item
                }
                Grey(title) => make(&title, None),
                Services => {
                    let (item, services) = (make("Services", None), NSMenu::new(mtm));
                    item.setSubmenu(Some(&services));
                    app.setServicesMenu(Some(&services));
                    item
                }
                Accounts => {
                    accounts().iter().for_each(|item| menu.addItem(item));
                    continue;
                }
            };
            menu.addItem(&item);
        }
        match name {
            "Window" => app.setWindowsMenu(Some(&menu)),
            "Help" => app.setHelpMenu(Some(&menu)),
            _ => {}
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
    }
    // macOS would add dictation and emoji by itself, and did so more than once. They are ours, so each is there once. The full screen comes from
    // macOS alone, because it adds its own entry whatever we ask.
    let own = NSUserDefaults::standardUserDefaults();
    own.setBool_forKey(true, ns_string!("NSDisabledDictationMenuItem"));
    own.setBool_forKey(true, ns_string!("NSDisabledCharacterPaletteMenuItem"));
    app.setMainMenu(Some(&bar));
}

/// Who the app is for macOS. The same as in `Info.plist`.
pub const ID: &str = "com.mailwoot.app";
/// Who it was until 23 December 2026. What was kept under this name moves over once.
pub const OLD_ID: &str = "local.email";

/// Where the mail is.
fn home() -> PathBuf {
    let all = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Library/Application Support");
    let (own, old) = (all.join(ID), all.join(OLD_ID));
    if own.exists() || !old.exists() {
        return own;
    }
    // Two programs never work on the same mail. The old one can be stopped at any moment.
    for app in NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(OLD_ID)).to_vec() {
        // SAFETY: a program has a number, and `kill` takes numbers only.
        let gone = unsafe {
            let id: libc::pid_t = msg_send![&app, processIdentifier];
            libc::kill(id, libc::SIGTERM);
            (0..100).any(|_| {
                std::thread::sleep(Duration::from_millis(50));
                libc::kill(id, 0) != 0
            })
        };
        if !gone {
            return old;
        }
    }
    // The mail stays where it is when it cannot be moved.
    if std::fs::rename(&old, &own).is_ok() { own } else { old }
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
    let dir = option("--data").map_or_else(home, PathBuf::from);
    settings::open(&dir);
    measure::mark("program");
    let mtm = MainThreadMarker::new().expect("main runs on the main thread");
    let mails = Mails::open(dir, START).expect("the mail on this Mac can be opened");
    measure::mark("mail opened");
    MAILS.with(|m| m.set(mails).ok());

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    // SAFETY: the usual way to make an object.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(mtm), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    menu();
    dress();
    if quiet::on() {
        measure::log("runs without a window");
    } else {
        show(mtm);
    }
    // SAFETY: `covered:`, `keyed:` and `recoloured:` exist above and take a notification. The delegate lives as long as the program.
    unsafe {
        for change in [
            NSWindowDidChangeOcclusionStateNotification, NSWindowWillCloseNotification, NSWindowDidMiniaturizeNotification, NSWindowDidDeminiaturizeNotification,
            NSApplicationDidHideNotification, NSApplicationDidUnhideNotification,
        ] {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&delegate, sel!(covered:), Some(change), None);
        }
        for change in [NSWindowDidBecomeKeyNotification, NSWindowDidResignKeyNotification] {
            NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&delegate, sel!(keyed:), Some(change), None);
        }
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(&delegate, sel!(recoloured:), Some(NSSystemColorsDidChangeNotification), None);
    }
    app.run();
}
