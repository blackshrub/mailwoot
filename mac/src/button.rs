//! One kind of button for every window: an icon, words or both, that answers the pointer, the keyboard's press and VoiceOver.
use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSBezierPath, NSEvent, NSEventType, NSView};
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSPoint, NSRect, NSString};

use crate::draw::{Font, Pen, Theme, rect, rgb, themed};
use crate::icons::{Icon, Icons};
use crate::touch::{Touch, come, fade};

#[derive(Clone, Copy, PartialEq)]
pub enum Style {
    /// Grey, and lit up while it is on.
    Quiet,
    /// The main thing to do here, in the accent colour.
    Main,
    /// White words on the accent colour.
    Full,
    /// On a grey ground.
    Framed,
    /// Red on a red ground: something went wrong and waits for the person.
    Alarm,
    /// In the toolbar.
    Bar,
    /// Opens and closes what stands under it. Its words begin with what a press does, for whoever listens. The eye gets the rest of them, and an arrow says that.
    Fold,
    /// A file: its picture, its name, and in a second line how large it is.
    Card,
    /// One of the person's own accounts: its picture, the name and the address. Where it opens a menu, it is a capsule with a small arrow right behind the words.
    Person,
    /// Signs in at another service, in the colours that Google and Microsoft both ask for, and with their mark. What stands under each other begins at the
    /// same place, so each knows how wide the longest words are.
    SignIn(Service, f64),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Service {
    Google,
    Microsoft,
}

/// The mark of a service is so large, and so far from the words.
const MARK: f64 = 20.0;
const AFTER: f64 = 10.0;

pub type Pick = fn(&Icons) -> &Icon;

/// The words of what opens and closes something start so far from its ends, and its arrow takes so much behind them.
pub const BESIDE: f64 = 10.0;
pub const ARROW: f64 = 17.0;

/// The part of "Show Original Message" that is the same when it is open.
pub fn shown(words: &str) -> &str {
    words.split_once(' ').map_or(words, |(_, rest)| rest)
}

pub struct State {
    icon: Cell<Option<(Pick, f64)>>,
    text: RefCell<String>,
    style: Style,
    act: Box<dyn Fn()>,
    touch: Touch,
    on: Cell<bool>,
    off: Cell<bool>,
    /// A small arrow after it: it opens a menu.
    menu: bool,
    photo: RefCell<Option<CFRetained<CGImage>>>,
}

thread_local! {
    /// For the tour: buttons that were drawn with too little air beside their words.
    static TIGHT: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
}

pub fn tight() -> Vec<String> {
    TIGHT.with_borrow(Clone::clone)
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailButton"]
    #[ivars = State]
    pub struct Button;

    impl Button {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            if let Some(pen) = Pen::current() {
                self.paint(&pen);
            }
        }

        #[unsafe(method(mouseEntered:))]
        fn entered(&self, _event: &NSEvent) {
            if !self.ivars().off.get() {
                self.ivars().touch.over(self, Some(0));
            }
        }

        #[unsafe(method(mouseExited:))]
        fn exited(&self, _event: &NSEvent) {
            self.ivars().touch.over(self, None);
        }

        /// It may have come to life under the pointer.
        #[unsafe(method(mouseMoved:))]
        fn moved(&self, _event: &NSEvent) {
            if !self.ivars().off.get() {
                self.ivars().touch.over(self, Some(0));
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn dragged(&self, event: &NSEvent) {
            self.ivars().touch.drag(self, self.is_on_it(event).then_some(0));
        }

        /// With keyboard navigation turned on in macOS, Tab goes to each button. A click leaves the keyboard where it is.
        #[unsafe(method(acceptsFirstResponder))]
        fn takes_keys(&self) -> bool {
            self.by_keys()
        }

        #[unsafe(method(canBecomeKeyView))]
        fn in_line(&self) -> bool {
            self.by_keys() && !self.isHiddenOrHasHiddenAncestor()
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if matches!(event.keyCode(), 36 | 49 | 76) && !self.ivars().off.get() {
                return (self.ivars().act)();
            }
            // SAFETY: hands a key we do not use to the class above.
            unsafe { msg_send![super(self), keyDown: event] }
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn ring_area(&self) -> NSRect {
            self.bounds()
        }

        #[unsafe(method(drawFocusRingMask))]
        fn draw_ring(&self) {
            let area = self.bounds();
            let round = if self.ivars().style == Style::Card { 8.0 } else { area.size.height / 2.0 };
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(area, round, round).fill();
        }

        /// In a title bar the window would take the press for a drag.
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn moves_window(&self) -> bool {
            false
        }

        /// A menu opens as the button goes down, so that one press can go on to an entry.
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            let state = self.ivars();
            if !state.off.get() {
                state.touch.down(self, Some(0));
                if state.menu {
                    (state.act)();
                    state.touch.down(self, None);
                }
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            if self.ivars().touch.up(self, self.is_on_it(event).then_some(0)).is_some() && !self.ivars().menu {
                (self.ivars().act)();
            }
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityRole))]
        fn role(&self) -> Retained<NSString> {
            NSString::from_str(if self.ivars().menu { "AXPopUpButton" } else { "AXButton" })
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn label(&self) -> Option<Retained<NSString>> {
            let text = self.ivars().text.borrow();
            if self.ivars().style == Style::Person {
                Some(NSString::from_str(&format!("From {}", text.replace('\n', " "))))
            } else if text.is_empty() {
                self.toolTip()
            } else {
                Some(NSString::from_str(&text))
            }
        }

        #[unsafe(method(isAccessibilityEnabled))]
        fn is_enabled(&self) -> bool {
            !self.ivars().off.get()
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            if !self.ivars().off.get() {
                (self.ivars().act)();
            }
            !self.ivars().off.get()
        }
    }
);

impl Button {
    #[expect(clippy::too_many_arguments)]
    pub fn new(mtm: MainThreadMarker, frame: NSRect, icon: Option<(Pick, f64)>, text: &str, hint: &str, style: Style, menu: bool, act: impl Fn() + 'static) -> Retained<Self> {
        let state = State { icon: Cell::new(icon), text: RefCell::new(text.into()), style, act: Box::new(act), touch: Touch::default(), on: Cell::new(false), off: Cell::new(false), menu, photo: RefCell::default() };
        if let Style::SignIn(Service::Google, _) = style {
            *state.photo.borrow_mut() = crate::pictures::own(include_bytes!("../icons/google.png"));
        }
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(state)), initWithFrame: frame] };
        this.setWantsLayer(true);
        Touch::watch(&this, style == Style::Bar);
        if !hint.is_empty() {
            this.setToolTip(Some(&NSString::from_str(hint)));
        }
        this
    }

    /// An icon in the middle of a square.
    pub fn icon(mtm: MainThreadMarker, (x, y): (f64, f64), icon: Pick, size: f64, hint: &str, act: impl Fn() + 'static) -> Retained<Self> {
        Self::new(mtm, rect(x - 15.0, y - 15.0, 30.0, 30.0), Some((icon, size)), "", hint, Style::Quiet, false, act)
    }

    fn is_on_it(&self, event: &NSEvent) -> bool {
        let (at, size) = (self.convertPoint_fromView(event.locationInWindow(), None), self.bounds().size);
        (0.0..size.width).contains(&at.x) && (0.0..size.height).contains(&at.y)
    }

    fn by_keys(&self) -> bool {
        let app = NSApplication::sharedApplication(self.mtm());
        !self.ivars().off.get() && app.isFullKeyboardAccessEnabled() && app.currentEvent().is_none_or(|event| event.r#type() != NSEventType::LeftMouseDown)
    }

    pub fn is_on(&self, on: bool) {
        if self.ivars().on.replace(on) != on {
            fade(self);
        }
    }

    pub fn is_off(&self, off: bool) {
        if self.ivars().off.replace(off) != off {
            if off {
                self.ivars().touch.rest();
            }
            fade(self);
        }
    }

    pub fn says(&self, text: &str) {
        if *self.ivars().text.borrow() != text {
            *self.ivars().text.borrow_mut() = text.into();
            fade(self);
        }
    }

    /// Shows another icon of the same size.
    pub fn shows(&self, icon: Pick) {
        let state = self.ivars();
        if let Some((old, size)) = state.icon.get() && !std::ptr::fn_addr_eq(old, icon) {
            state.icon.set(Some((icon, size)));
            fade(self);
        }
    }

    /// The photo that a card stands for.
    pub fn photo(&self) -> Option<CFRetained<CGImage>> {
        self.ivars().photo.borrow().clone()
    }

    pub fn show_photo(&self, photo: CFRetained<CGImage>) {
        *self.ivars().photo.borrow_mut() = Some(photo);
        fade(self);
    }

    pub fn is_alarm(&self) -> bool {
        self.ivars().style == Style::Alarm
    }

    pub fn words(&self) -> String {
        self.ivars().text.borrow().clone()
    }

    fn font<'a>(&self, t: &'a Theme) -> &'a Font {
        if matches!(self.ivars().style, Style::Main | Style::Full | Style::Alarm) { &t.answer } else { &t.side }
    }

    /// So much room its icon and words take, with the usual air beside them.
    pub fn room(&self) -> f64 {
        if self.ivars().style == Style::Person {
            let text = self.words();
            let (name, address) = text.split_once('\n').unwrap_or((&text, ""));
            let words = themed(|t| t.side.width(name) + if address.is_empty() { 0.0 } else { t.side.width(address) + 6.0 });
            return (30.0 + words + if self.ivars().menu { 26.0 } else { 0.0 }).ceil();
        }
        if self.ivars().style == Style::Fold {
            return (themed(|t| t.side.width(shown(&self.words()))) + 2.0 * BESIDE + ARROW).ceil();
        }
        let words = themed(|t| self.font(t).width(&self.words()));
        (words + 28.0 + self.ivars().icon.get().map_or(0.0, |(_, size)| size + 8.0)).ceil()
    }

    /// Comes or goes. What stands there already stays as it is.
    pub fn is_there(&self, there: bool) {
        if self.isHidden() == there {
            self.setHidden(!there);
            if there {
                come(self);
            } else {
                self.ivars().touch.rest();
            }
        }
    }

    fn paint(&self, pen: &Pen) {
        let (state, area) = (self.ivars(), self.bounds());
        if matches!(state.style, Style::Framed | Style::Main | Style::Full | Style::Alarm) && !state.text.borrow().is_empty() && area.size.width + 1.0 < self.room() && crate::option("--tour").is_some() {
            TIGHT.with_borrow_mut(|all| all.push(format!("{} has {} of {}", state.text.borrow(), area.size.width, self.room())));
        }
        let (wide, high) = (area.size.width, area.size.height);
        themed(|t| {
            if state.style == Style::Card {
                return self.card(pen, t, area);
            }
            if state.style == Style::Person {
                return self.person(pen, t, area);
            }
            if let Style::SignIn(service, widest) = state.style {
                return self.sign_in(pen, t, area, service, widest);
            }
            if state.style == Style::Fold {
                state.touch.draw(pen, t, 0, area, high / 2.0);
                let text = state.text.borrow();
                let long = pen.text(&t.side, &t.grey, shown(&text), BESIDE, 0.0, high, wide - 2.0 * BESIDE - ARROW);
                return pen.icon(if text.starts_with("Hide") { &t.icons.up } else { &t.icons.below }, BESIDE + long + 5.0, (high - 12.0) / 2.0, 12.0, &t.grey);
            }
            let full = state.style == Style::Full;
            if full {
                pen.round(area, high / 2.0, if state.off.get() { &t.pill } else { &t.accent });
                state.touch.draw(pen, t, 0, area, high / 2.0);
            } else {
                if state.on.get() {
                    pen.round(area, high / 2.0, &t.selected);
                }
                if matches!(state.style, Style::Framed | Style::Alarm) {
                    pen.round(area, high / 2.0, if state.style == Style::Alarm { &t.alarm } else { &t.pill });
                }
                let inset = if state.style == Style::Bar { 3.0 } else { 0.0 };
                state.touch.draw(pen, t, 0, rect(inset, inset, wide - 2.0 * inset, high - 2.0 * inset), high / 2.0 - inset);
            }
            let color = match state.style {
                _ if state.off.get() => &t.faint,
                Style::Full => &t.on_accent,
                Style::Main => &t.accent,
                Style::Alarm => &t.draft,
                _ if state.on.get() => &t.accent,
                Style::Framed | Style::Bar => &t.text,
                Style::Quiet | Style::Card | Style::Person | Style::Fold | Style::SignIn(..) => &t.grey,
            };
            let text = state.text.borrow();
            let font = self.font(t);
            let words = if text.is_empty() { 0.0 } else { font.width(&text) };
            let shows = state.menu && state.style != Style::Bar;
            let arrow = if shows { 16.0 } else { 0.0 };
            let size = state.icon.get().map_or(0.0, |(_, size)| size);
            let gap = if size > 0.0 && words > 0.0 { 8.0 } else { 0.0 };
            let mut x = ((wide - size - gap - words - arrow) / 2.0).max(4.0);
            if let Some((icon, size)) = state.icon.get() {
                pen.icon(icon(&t.icons), x, (high - size) / 2.0, size, color);
                x += size + gap;
            }
            if words > 0.0 {
                pen.text(font, color, &text, x, 0.0, high, wide - x - arrow);
                x += words;
            }
            if shows {
                pen.icon(&t.icons.below, (x + 3.0).min(wide - 14.0), (high - 14.0) / 2.0, 14.0, color);
            }
        });
    }

    /// The colours, the line around it and the size of the mark are those of Google's rules for its button, and Microsoft's allow the same.
    fn sign_in(&self, pen: &Pen, t: &Theme, area: NSRect, service: Service, widest: f64) {
        let (state, high) = (self.ivars(), area.size.height);
        let (ground, line, ink) = if t.dark { (0x13_1314, 0x8e_918f, 0xe3_e3e3) } else { (0xff_ffff, 0x74_7775, 0x1f_1f1f) };
        pen.round(area, high / 2.0, &rgb(ground));
        state.touch.draw(pen, t, 0, area, high / 2.0);
        pen.border(area, high / 2.0, &rgb(line));
        let (x, y) = (((area.size.width - MARK - AFTER - widest) / 2.0).round(), (high - MARK) / 2.0);
        match (service, &*state.photo.borrow()) {
            (Service::Google, Some(mark)) => crate::scenes::image(&pen.0, mark, rect(x, y, MARK, MARK)),
            (Service::Google, None) => {}
            // Four squares of nine points with one between them, sharp on every screen.
            (Service::Microsoft, _) => pen.sharp(|| {
                for (right, down, color) in [(0.0, 0.0, 0xf2_5022), (10.0, 0.0, 0x7f_ba00), (0.0, 10.0, 0x00_a4ef), (10.0, 10.0, 0xff_b900)] {
                    pen.fill(rect(x + 0.5 + right, y + 0.5 + down, 9.0, 9.0), &rgb(color));
                }
            }),
        }
        pen.text(&Font::sign_in(), &rgb(ink), &state.text.borrow(), x + MARK + AFTER, 0.0, high, widest + 2.0);
    }

    fn card(&self, pen: &Pen, t: &Theme, area: NSRect) {
        let state = self.ivars();
        pen.round(area, 8.0, &t.white);
        state.touch.draw(pen, t, 0, area, 8.0);
        pen.border(area, 8.0, &t.line);
        let text = state.text.borrow();
        let (name, size) = text.split_once('\n').unwrap_or((&text, ""));
        let picture = rect(6.0, 6.0, 44.0, area.size.height - 12.0);
        if let Some(photo) = &*state.photo.borrow() {
            pen.photo(photo, picture, 5.0);
        } else {
            let (icon, color, _) = crate::icons::of_file(&engine::line::kind(name));
            pen.round(rect(12.0, area.size.height / 2.0 - 16.0, 32.0, 32.0), 7.0, &crate::draw::rgb(color));
            pen.icon(icon(&t.icons), 18.0, area.size.height / 2.0 - 10.0, 20.0, &t.on_accent);
        }
        // The cross that takes the file away stands at the right.
        let room = area.size.width - 58.0 - 32.0;
        pen.middle(&t.preview, &t.text, name, 58.0, area.size.height / 2.0 - 18.0, 18.0, room);
        pen.text(&t.time, &t.grey, size, 58.0, area.size.height / 2.0 + 1.0, 16.0, room);
    }

    fn person(&self, pen: &Pen, t: &Theme, area: NSRect) {
        let state = self.ivars();
        let (wide, high) = (area.size.width, area.size.height);
        let text = state.text.borrow();
        let (name, address) = text.split_once('\n').unwrap_or((&text, ""));
        if state.menu {
            pen.round(area, high / 2.0, &t.pill);
            state.touch.draw(pen, t, 0, area, high / 2.0);
        }
        // The picture is as far from the end of the capsule as from its edges.
        let (size, left) = (high - 8.0, if state.menu { 4.0 } else { 0.0 });
        match crate::faces::face(if address.is_empty() { name } else { address }, true) {
            Some(face) => pen.face(&face, rect(left, 4.0, size, size), &t.line),
            None => pen.icon(&t.icons.person, left + 1.0, 5.0, size - 2.0, &t.accent),
        }
        let (mut x, end) = (left + size + 6.0, wide - if state.menu { 26.0 } else { 0.0 });
        pen.text(&t.side, &t.text, name, x, 0.0, high, end - x);
        x += t.side.width(name);
        if !address.is_empty() && end - x > 30.0 {
            pen.text(&t.side, &t.grey, address, x + 6.0, 0.0, high, end - x - 6.0);
            x += 6.0 + t.side.width(address);
        }
        if state.menu {
            pen.icon(&t.icons.below, x.min(end) + 6.0, (high - 10.0) / 2.0 + 0.5, 10.0, &t.grey);
        }
    }

    /// Where a menu under it starts.
    pub fn foot(&self) -> NSPoint {
        NSPoint::new(0.0, self.bounds().size.height + 4.0)
    }
}
