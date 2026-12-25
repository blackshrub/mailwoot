//! The toolbar of the window with the list, drawn by ourselves in the title bar of macOS. The toolbar of macOS stays there without anything in it,
//! for the height and the red, yellow and green button. With its own buttons and search field it takes 8.5 MB and 0.06 s of each start.
use std::cell::{Cell, OnceCell, RefCell};

use objc2::rc::{Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAutoresizingMaskOptions as Fit, NSEvent, NSFocusRingType, NSFont, NSSplitView, NSSplitViewDidResizeSubviewsNotification, NSTextField, NSView,
    NSWindow, NSWindowButton, NSWindowDidBecomeMainNotification, NSWindowDidResignMainNotification, NSWindowTitleVisibility,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{CALayer, CATransaction};

use crate::button::{Button, Pick, Style};
use crate::draw::{Pen, rect, themed};
use crate::glass;
use crate::header::{Do, Header};
use crate::panes;
use crate::settings;
use crate::touch::fade;

/// A button and the capsule that it shares with its neighbours are so high, and a button is so wide.
const HIGH: f64 = 36.0;
const EACH: f64 = 38.0;
/// Around a capsule, for its shadow.
const EDGE: f64 = 4.0;
/// Behind the red, yellow and green button of macOS.
const FIRST: f64 = 96.0;
/// The search field, and the least that it is of use with. Where even that does not fit it is a button.
const FIELD: f64 = 300.0;
const LEAST: f64 = 140.0;
/// The room for the name of the place where the list goes on under the buttons of the mail.
const TITLE: f64 = 230.0;
pub const SEARCH: &str = "Search all mail";

#[derive(Default)]
pub struct WordsState(RefCell<(String, String)>);

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailTitle"]
    #[ivars = WordsState]
    struct Words;

    impl Words {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// The window moves with a drag here, and a double click does what the person has chosen for title bars.
        #[unsafe(method_id(hitTest:))]
        fn hit(&self, _at: NSPoint) -> Option<Retained<NSView>> {
            None
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Some(pen) = Pen::current() else { return };
            let (title, under) = &*self.ivars().0.borrow();
            let NSSize { width, height } = self.bounds().size;
            themed(|t| {
                if t.paper {
                    let (top, high) = if under.is_empty() { (0.0, height) } else { (-2.0, 23.0) };
                    pen.text(&t.title, &t.text, title, 0.0, top, high, width);
                    pen.text(&t.time, &t.grey, under, 0.0, 20.0, 16.0, width);
                } else if under.is_empty() {
                    pen.text(&t.heading, &t.text, title, 0.0, 0.0, height, width);
                } else {
                    pen.text(&t.heading, &t.text, title, 0.0, 1.0, 18.0, width);
                    pen.text(&t.time, &t.grey, under, 0.0, 18.0, 17.0, width);
                }
            });
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityRole))]
        fn role(&self) -> Retained<NSString> {
            NSString::from_str("AXStaticText")
        }

        #[unsafe(method_id(accessibilityValue))]
        fn value(&self) -> Retained<NSString> {
            let (title, under) = &*self.ivars().0.borrow();
            NSString::from_str(&if under.is_empty() { title.clone() } else { format!("{title}, {under}") })
        }
    }
);

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailPill"]
    #[ivars = ()]
    struct Pill;

    impl Pill {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            if let Some(pen) = Pen::current() {
                let NSSize { width, height } = self.bounds().size;
                themed(|t| glass::plain(&pen, t, width, height));
            }
        }
    }
);

#[derive(Default)]
pub struct SearchState {
    /// Made when somebody searches for the first time. Until then the field is a drawing.
    field: OnceCell<Retained<NSTextField>>,
    clear: OnceCell<Retained<Button>>,
    header: OnceCell<Weak<Header>>,
    /// The keys go into it.
    active: Cell<bool>,
    /// Something is typed, so the words that say what the field is for are gone.
    typed: Cell<bool>,
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailSearch"]
    #[ivars = SearchState]
    struct Search;

    impl Search {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(mouseDownCanMoveWindow))]
        fn moves_window(&self) -> bool {
            false
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            self.begin();
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let Some(pen) = Pen::current() else { return };
            let NSSize { width, height } = self.bounds().size;
            themed(|t| {
                glass::plain(&pen, t, width, height);
                if self.ivars().active.get() {
                    pen.border(rect(EDGE, EDGE, width - 2.0 * EDGE, height - 2.0 * EDGE), HIGH / 2.0, &t.accent);
                }
                let small = width < LEAST;
                let (at, size) = if small { ((width - 18.0) / 2.0, 18.0) } else { (EDGE + 12.0, 16.0) };
                pen.icon(&t.icons.search, at, (height - size) / 2.0, size, if small { &t.text } else { &t.grey });
                // Not the placeholder of the text field: macOS leaves that one standing under what is typed.
                if !small && !self.ivars().typed.get() {
                    pen.text(&t.note, &t.grey, SEARCH, EDGE + 36.0, 0.0, height, width - 2.0 * EDGE - 44.0);
                }
            });
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_element(&self) -> bool {
            self.ivars().field.get().is_none_or(|field| field.isHidden())
        }

        #[unsafe(method_id(accessibilityRole))]
        fn role(&self) -> Retained<NSString> {
            NSString::from_str("AXTextField")
        }

        #[unsafe(method_id(accessibilitySubrole))]
        fn subrole(&self) -> Retained<NSString> {
            NSString::from_str("AXSearchField")
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn label(&self) -> Retained<NSString> {
            NSString::from_str(SEARCH)
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            self.begin();
            true
        }
    }
);

impl Search {
    fn begin(&self) {
        if let Some(header) = self.ivars().header.get().and_then(Weak::load) {
            header.focus();
        }
    }

    fn field(&self) -> &Retained<NSTextField> {
        let state = self.ivars();
        state.field.get_or_init(|| {
            let mtm = self.mtm();
            let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), rect(0.0, 0.0, 100.0, 17.0));
            let words = NSString::from_str(SEARCH);
            field.setFont(Some(&NSFont::systemFontOfSize(13.0)));
            field.setAccessibilityLabel(Some(&words));
            // SAFETY: every view has this method, and it takes a name.
            let () = unsafe { msg_send![&field, setAccessibilitySubrole: &*NSString::from_str("AXSearchField")] };
            field.setBezeled(false);
            field.setDrawsBackground(false);
            field.setFocusRingType(NSFocusRingType::None);
            if let Some(cell) = field.cell() {
                cell.setScrollable(true);
            }
            let header = state.header.get().and_then(Weak::load);
            // SAFETY: the header lives as long as the window with this field.
            unsafe { field.setDelegate(header.as_deref().map(ProtocolObject::from_ref)) };
            self.addSubview(&field);
            let clear = Button::icon(mtm, (0.0, 0.0), |icons| &icons.close, 14.0, "Clear Search", move || {
                if let Some(header) = &header {
                    header.search("");
                    header.focus();
                }
            });
            self.addSubview(&clear);
            state.clear.set(clear).ok();
            field
        })
    }

    /// The text field and the x fill the capsule.
    fn arrange(&self) {
        let state = self.ivars();
        let (Some(field), Some(clear)) = (state.field.get(), state.clear.get()) else { return };
        let NSSize { width, height } = self.bounds().size;
        let small = width < LEAST;
        // Signs that are still being put together, as in Japanese, are only in the editor.
        let typed = field.currentEditor().map_or_else(|| field.stringValue(), |editor| editor.string()).length() > 0;
        if state.typed.replace(typed) != typed {
            self.setNeedsDisplay(true);
        }
        field.setHidden(small);
        clear.setHidden(small || !typed);
        field.setFrame(rect(EDGE + 34.0, (height - 17.0) / 2.0, (width - 2.0 * EDGE - 34.0 - 32.0).max(10.0), 17.0));
        clear.setFrameOrigin(NSPoint::new(width - EDGE - 33.0, (height - 30.0) / 2.0));
    }
}

pub struct StripState {
    split: Retained<NSSplitView>,
    words: Retained<Words>,
    /// The one for the sidebar, those of the list, and those of the mail.
    side: Retained<Pill>,
    /// Leads from a mail that lies over the list to the list.
    back: Retained<Pill>,
    list: Retained<Pill>,
    mail: Vec<Retained<Pill>>,
    search: Retained<Search>,
    /// Each with whether it needs an open mail.
    buttons: Vec<(bool, Retained<Button>)>,
    /// Goes on with the line between the list and the mail.
    line: Retained<CALayer>,
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailStrip"]
    #[ivars = StripState]
    pub struct Strip;

    impl Strip {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// Between the buttons it is the title bar of macOS.
        #[unsafe(method_id(hitTest:))]
        fn hit(&self, at: NSPoint) -> Option<Retained<NSView>> {
            // SAFETY: the method of the class above takes the same point.
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: at] };
            let empty = |view: &NSView| view.downcast_ref::<Strip>().is_some() || view.downcast_ref::<Pill>().is_some();
            hit.filter(|view| !empty(view))
        }

        #[unsafe(method(setFrameSize:))]
        fn set_size(&self, size: NSSize) {
            // SAFETY: as above.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            self.place();
        }

        #[unsafe(method(moved:))]
        fn moved(&self, _note: &NSNotification) {
            self.place();
        }

        /// Another window is in front, or this one again.
        #[unsafe(method(lit:))]
        fn lit(&self, note: &NSNotification) {
            // SAFETY: AppKit exports the name.
            let main = *note.name() == *unsafe { NSWindowDidBecomeMainNotification };
            self.setAlphaValue(if main { 1.0 } else { 0.5 });
        }
    }
);

fn pill(mtm: MainThreadMarker, header: &Weak<Header>, buttons: &[(&str, Do, Pick)], all: &mut Vec<(bool, Retained<Button>)>) -> Retained<Pill> {
    // A capsule with one button is round.
    let each = if buttons.len() == 1 { HIGH } else { EACH };
    // SAFETY: the usual way to make a view.
    let pill: Retained<Pill> = unsafe { msg_send![super(Pill::alloc(mtm).set_ivars(())), initWithFrame: rect(0.0, 0.0, each * buttons.len() as f64 + 2.0 * EDGE, HIGH + 2.0 * EDGE)] };
    pill.setWantsLayer(true);
    for (n, (name, does, icon)) in buttons.iter().enumerate() {
        let (header, does) = (header.clone(), *does);
        let button = Button::new(mtm, rect(EDGE + n as f64 * each, EDGE, each, HIGH), Some((*icon, 18.0)), "", name, Style::Bar, does == Do::More, move || {
            if let Some(header) = header.load() {
                header.run(does);
            }
        });
        let needs = !matches!(does, Do::Sidebar | Do::Compose | Do::Refresh | Do::Back);
        button.is_off(needs);
        pill.addSubview(&button);
        all.push((needs, button));
    }
    pill
}

impl Strip {
    /// Puts it into the title bar of a window that has its panes already.
    pub fn new(window: &NSWindow, split: Retained<NSSplitView>, header: &Retained<Header>) -> Option<Retained<Self>> {
        use crate::deed::Deed;
        let mtm = window.mtm();
        // SAFETY: the bar with the red button stays for as long as the window does.
        let bar = unsafe { window.standardWindowButton(NSWindowButton::CloseButton)?.superview() }?;
        let owner = Weak::from_retained(header);
        let mut buttons = vec![];
        let mut pill = |ours: &[(&str, Do, Pick)]| pill(mtm, &owner, ours, &mut buttons);
        let side = pill(&[("Show or Hide the Sidebar", Do::Sidebar, |i| &i.sidebar)]);
        let back = pill(&[("Back to the List", Do::Back, |i| &i.back)]);
        let list = pill(&[("Refresh", Do::Refresh, |i| &i.refresh), ("Compose", Do::Compose, |i| &i.compose)]);
        let mail = vec![
            pill(&[("Mark as Spam", Do::Deed(Deed::Spam), |i| &i.spam), ("Mark as Read or Unread", Do::Deed(Deed::Read), |i| &i.unread), ("Trash", Do::Deed(Deed::Trash), |i| &i.trash)]),
            pill(&[("Reply", Do::Deed(Deed::Reply), |i| &i.reply), ("Reply All", Do::Deed(Deed::ReplyAll), |i| &i.reply_all), ("Forward", Do::Deed(Deed::Forward), |i| &i.forward)]),
            pill(&[("More", Do::More, |i| &i.more), ("Open in New Window", Do::Deed(Deed::Popout), |i| &i.popout)]),
        ];
        // SAFETY: the usual way to make a view, three times.
        let (words, search): (Retained<Words>, Retained<Search>) = unsafe {
            (
                msg_send![super(Words::alloc(mtm).set_ivars(WordsState::default())), initWithFrame: rect(0.0, 0.0, 100.0, HIGH)],
                msg_send![super(Search::alloc(mtm).set_ivars(SearchState::default())), initWithFrame: rect(0.0, 0.0, FIELD, HIGH + 2.0 * EDGE)],
            )
        };
        search.ivars().header.set(owner.clone()).ok();
        let line = CALayer::new();
        let state = StripState { split: split.clone(), words, side, back, list, mail, search, buttons, line };
        // SAFETY: as above.
        let this: Retained<Self> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(state)), initWithFrame: bar.bounds()] };
        this.setWantsLayer(true);
        this.setAutoresizingMask(Fit::ViewWidthSizable | Fit::ViewHeightSizable);
        let state = this.ivars();
        this.layer().inspect(|layer| layer.addSublayer(&state.line));
        state.words.setWantsLayer(true);
        state.search.setWantsLayer(true);
        let views = [&*state.words as &NSView, &state.side, &state.back, &state.list].into_iter().chain(state.mail.iter().map(|pill| &***pill as &NSView)).chain([&*state.search as &NSView]);
        views.for_each(|view| this.addSubview(view));
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        bar.addSubview(&this);
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: the methods exist above and take a notification. The strip lives as long as its window.
        unsafe {
            center.addObserver_selector_name_object(&this, sel!(moved:), Some(NSSplitViewDidResizeSubviewsNotification), Some(&split));
            for name in [NSWindowDidBecomeMainNotification, NSWindowDidResignMainNotification] {
                center.addObserver_selector_name_object(&this, sel!(lit:), Some(name), Some(window));
            }
        }
        this.redress();
        this.place();
        Some(this)
    }

    /// Everything stands by the panes under it, so it goes along when the person moves a line between them.
    pub fn place(&self) {
        let (state, size) = (self.ivars(), self.bounds().size);
        let there = state.split.arrangedSubviews().to_vec();
        let Some(list) = there.get(1).map(|list| list.frame().origin.x) else { return };
        let (mut over, wide_list) = (false, state.list.frame().size.width - 2.0 * EDGE);
        crate::with_window(|w| over = panes::kind() == panes::Kind::Off && w.reader.opened().is_some());
        // Where the mail stands under the list or over it, its buttons follow those of the list.
        let mail = there.get(2).map_or(list.max(FIRST + HIGH) + if over { HIGH + 12.0 } else { 0.0 } + TITLE + wide_list, |mail| mail.frame().origin.x);
        let y = (size.height - HIGH) / 2.0;
        // `x` is where the capsule starts to be seen.
        let put = |view: &NSView, x: f64| view.setFrameOrigin(NSPoint::new((x - EDGE).round(), (y - EDGE).round()));
        let wide = |view: &NSView| view.frame().size.width - 2.0 * EDGE;
        put(&state.side, FIRST);
        let of_list = mail - 9.0 - wide(&state.list);
        put(&state.list, of_list);
        let first = list.max(FIRST + HIGH) + 12.0;
        state.back.setHidden(!over);
        put(&state.back, first);
        let words = if over { first + HIGH + 12.0 } else { first };
        state.words.setFrame(rect(words, y, (of_list - 8.0 - words).max(0.0), HIGH));
        let mut x = mail + 8.0;
        let mut ends = vec![];
        for pill in &state.mail {
            put(pill, x);
            x += wide(pill) + 7.0;
            ends.push(x);
        }
        let right = size.width - 8.0;
        let room = right - x;
        let field = if state.search.ivars().active.get() {
            room.clamp(FIELD * 0.8, FIELD).min(right - mail - 8.0)
        } else if room >= LEAST {
            room.min(FIELD)
        } else {
            HIGH
        };
        let new = rect((right - field - EDGE).round(), (y - EDGE).round(), field + 2.0 * EDGE, HIGH + 2.0 * EDGE);
        if state.search.frame() != new {
            state.search.setFrame(new);
            state.search.setNeedsDisplay(true);
        }
        state.search.arrange();
        // Whoever types in a narrow window sees the words, not the buttons.
        state.mail.iter().zip(ends).for_each(|(pill, end)| pill.setHidden(end > right - field + 1.0));
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        state.line.setFrame(rect(mail - 1.0, 0.0, 1.0, size.height));
        state.line.setHidden(there.len() < 3 || settings::is_paper());
        CATransaction::commit();
    }

    /// Everything looks different now.
    pub fn redress(&self) {
        let state = self.ivars();
        themed(|t| state.line.setBackgroundColor(Some(&t.line)));
        let pills = [&state.side, &state.back, &state.list].into_iter().chain(&state.mail).map(|pill| &***pill as &NSView);
        let buttons = state.buttons.iter().map(|(_, button)| &***button as &NSView);
        pills.chain(buttons).chain([&*state.words as &NSView, &state.search]).for_each(|view| view.setNeedsDisplay(true));
    }

    pub fn opened(&self, open: bool) {
        self.ivars().buttons.iter().filter(|(needs, _)| *needs).for_each(|(_, button)| button.is_off(!open));
    }

    pub fn name(&self, title: &str) {
        self.ivars().words.ivars().0.borrow_mut().0 = title.into();
        self.ivars().words.setNeedsDisplay(true);
    }

    pub fn tell(&self, under: &str) {
        let words = &self.ivars().words;
        if words.ivars().0.borrow().1 != under {
            words.ivars().0.borrow_mut().1 = under.into();
            words.setNeedsDisplay(true);
        }
    }

    /// Trial only: the small line under the name.
    pub fn told(&self) -> String {
        self.ivars().words.ivars().0.borrow().1.clone()
    }

    pub fn typed(&self) -> String {
        self.ivars().search.ivars().field.get().map(|field| field.stringValue().to_string()).unwrap_or_default()
    }

    pub fn write(&self, text: &str) {
        let search = &self.ivars().search;
        if text != self.typed() {
            search.field().setStringValue(&NSString::from_str(text));
            self.edited();
        }
    }

    /// The text is another one, so the x comes or goes.
    pub fn edited(&self) {
        self.ivars().search.arrange();
    }

    /// Where the keys go: into the field, or away from it.
    pub fn typing(&self, on: bool) {
        let search = &self.ivars().search;
        if search.ivars().active.replace(on) != on {
            self.place();
            fade(search);
        }
    }

    pub fn focus(&self) {
        let field = self.ivars().search.field().clone();
        self.typing(true);
        self.ivars().search.setNeedsDisplay(true);
        // In full screen the title bar is a window of its own.
        if let Some(window) = field.window() {
            if !window.isKeyWindow() {
                window.makeKeyWindow();
            }
            window.makeFirstResponder(Some(&field));
        }
    }

    pub fn button(&self, name: &str) -> Option<Retained<Button>> {
        self.ivars().buttons.iter().map(|(_, button)| button).find(|button| button.toolTip().is_some_and(|hint| hint.to_string() == name)).cloned()
    }
}
