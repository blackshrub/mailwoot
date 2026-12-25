//! A page of Settings: AppKit's own controls under each other, and between them what we draw ourselves.
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSControl, NSControlSize, NSControlStateValueOff, NSControlStateValueOn, NSControlTextEditingDelegate, NSEvent, NSFont, NSMenuItem, NSPopUpButton, NSSecureTextField, NSSwitch, NSTextField, NSTextFieldDelegate, NSView,
};
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSArray, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSPointInRect, NSRect, NSSize, NSString};

use crate::draw::{Pen, Theme, rect, themed};
use crate::marks::{self, About, Is};
use crate::touch::Touch;

type Paint = Box<dyn Fn(&Pen, &Theme, CGRect)>;
type Then<T> = Rc<dyn Fn(T)>;

/// Left edge of a page, the step between two controls, and how far the ground of a section goes around what stands on it.
pub const LEFT: f64 = 40.0;
pub const STEP: f64 = 36.0;
/// How wide a small switch looks in a picture of macOS 27.
const DRAWN: f64 = 36.0;
const AROUND: f64 = 16.0;

define_class!(
    /// Hears what a control of AppKit has to say.
    // SAFETY: NSObject has no conditions for subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "EmailEar"]
    #[ivars = Then<Retained<NSControl>>]
    struct Ear;

    impl Ear {
        #[unsafe(method(hear:))]
        fn hear(&self, from: &NSControl) {
            let then = self.ivars().clone();
            then(from.retain());
        }
    }

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for Ear {}

    // SAFETY: the method has the signature that AppKit calls.
    unsafe impl NSControlTextEditingDelegate for Ear {
        #[unsafe(method(controlTextDidChange:))]
        fn typed(&self, note: &NSNotification) {
            if let Some(field) = note.object().and_then(|field| field.downcast::<NSControl>().ok()) {
                let then = self.ivars().clone();
                then(field);
            }
        }
    }

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSTextFieldDelegate for Ear {}
);

#[derive(Default)]
pub struct State {
    paints: RefCell<Vec<(CGRect, Paint)>>,
    /// What a click does here, with the corners of its ground.
    hits: RefCell<Vec<(CGRect, f64, Rc<dyn Fn()>)>>,
    ears: RefCell<Vec<Retained<Ear>>>,
    /// The words on the page, for the search.
    words: RefCell<Vec<(String, CGRect)>>,
    sought: RefCell<String>,
    touch: Touch,
    /// Gets the next key while a new one is asked for, or nothing when the person clicks somewhere instead.
    keys: RefCell<Option<Then<Option<Retained<NSEvent>>>>>,
    /// What Return does where the main button is one that we draw ourselves.
    main: RefCell<Option<Rc<dyn Fn()>>>,
    /// The page ends here, whatever stands on it.
    ends: Cell<f64>,
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailPage"]
    #[ivars = State]
    pub struct Page;

    impl Page {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn takes_keys(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            let (Some(pen), state) = (Pen::current(), self.ivars()) else { return };
            themed(|t| {
                pen.fill(dirty, &t.white);
                let sought = state.sought.borrow();
                if !sought.is_empty() {
                    for (_, area) in state.words.borrow().iter().filter(|(words, _)| words.to_lowercase().contains(&*sought)) {
                        pen.round(rect(area.origin.x - 6.0, area.origin.y - 2.0, area.size.width + 12.0, area.size.height + 4.0), 5.0, &t.mark);
                    }
                }
                for (n, (area, radius, _)) in state.hits.borrow().iter().enumerate() {
                    state.touch.draw(&pen, t, n, *area, *radius);
                }
                for (area, paint) in state.paints.borrow().iter() {
                    if area.origin.y < dirty.origin.y + dirty.size.height && area.origin.y + area.size.height > dirty.origin.y {
                        paint(&pen, t, *area);
                    }
                }
            });
        }

        /// Escape closes the window, as in the system's own settings.
        #[unsafe(method(cancelOperation:))]
        fn cancel(&self, _sender: Option<&objc2::runtime::AnyObject>) {
            self.window().inspect(|window| window.performClose(None));
        }

        #[unsafe(method(mouseMoved:))]
        fn moved(&self, event: &NSEvent) {
            self.ivars().touch.over(self, self.at(event));
        }

        #[unsafe(method(mouseExited:))]
        fn exited(&self, _event: &NSEvent) {
            self.ivars().touch.over(self, None);
        }

        #[unsafe(method(mouseDown:))]
        fn down(&self, event: &NSEvent) {
            // Ends typing in a field, as a click beside it does everywhere.
            self.window().inspect(|window| _ = window.makeFirstResponder(Some(self)));
            if let Some(then) = self.ivars().keys.take() {
                then(None);
            }
            self.ivars().touch.down(self, self.at(event));
        }

        #[unsafe(method(mouseDragged:))]
        fn dragged(&self, event: &NSEvent) {
            self.ivars().touch.drag(self, self.at(event));
        }

        #[unsafe(method(mouseUp:))]
        fn up(&self, event: &NSEvent) {
            let hit = self.ivars().touch.up(self, self.at(event)).and_then(|n| self.ivars().hits.borrow().get(n).map(|(_, _, then)| then.clone()));
            if let Some(then) = hit {
                then();
            }
        }

        /// The controls of AppKit, the rows that can be pressed, and the words that belong to neither.
        #[unsafe(method_id(accessibilityChildren))]
        fn children(&self) -> Option<Retained<NSArray>> {
            let (state, words) = (self.ivars(), self.ivars().words.borrow());
            let within = |area: &CGRect, one: &CGRect| NSPointInRect(NSPoint::new(one.origin.x + 4.0, one.origin.y + one.size.height / 2.0), *area);
            let hits = state.hits.borrow();
            let mut all: Vec<About> = hits.iter().map(|(area, _, then)| {
                let inside: Vec<&str> = words.iter().filter(|(_, one)| within(area, one)).map(|(words, _)| words.as_str()).collect();
                About { words: if inside.is_empty() { "Color".into() } else { inside.join(", ") }, area: *area, is: Is::Press(then.clone()) }
            }).collect();
            let named: Vec<String> = self.subviews().to_vec().iter().filter_map(|one| one.accessibilityLabel()).map(|label| label.to_string()).collect();
            let alone = |words: &str, one: &CGRect| !hits.iter().any(|(area, ..)| within(area, one)) && !named.iter().any(|name| name == words.trim_end_matches(':'));
            all.extend(words.iter().filter(|(words, one)| alone(words, one)).map(|(words, area)| About { words: words.clone(), area: *area, is: Is::Text }));
            Some(marks::all(self, all))
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let main = self.ivars().main.borrow().clone();
            if let Some(main) = main.filter(|_| matches!(event.keyCode(), 36 | 76) && !event.isARepeat()) {
                return main();
            }
            if !self.key(event) {
                // SAFETY: hands a key we do not use to the class above.
                let () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }

        /// Keys with a command key come here first, and would else do what they do now.
        #[unsafe(method(performKeyEquivalent:))]
        fn command(&self, event: &NSEvent) -> bool {
            self.key(event)
        }
    }
);

impl Page {
    pub fn new(mtm: MainThreadMarker, wide: f64) -> Retained<Self> {
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(State::default())), initWithFrame: rect(0.0, 0.0, wide, 100.0)] };
        Touch::watch(&this, false);
        this
    }

    fn at(&self, event: &NSEvent) -> Option<usize> {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        let inside = |area: &CGRect| (area.origin.x..area.origin.x + area.size.width).contains(&at.x) && (area.origin.y..area.origin.y + area.size.height).contains(&at.y);
        self.ivars().hits.borrow().iter().position(|(area, ..)| inside(area))
    }

    fn key(&self, event: &NSEvent) -> bool {
        let then = self.ivars().keys.borrow().clone();
        if let Some(then) = &then {
            then(Some(event.retain()));
        }
        then.is_some()
    }

    /// Gives the keys to `then` until the page is built again.
    pub fn listen(&self, then: Then<Option<Retained<NSEvent>>>) {
        self.ivars().keys.replace(Some(then));
        self.window().inspect(|window| _ = window.makeFirstResponder(Some(self)));
    }

    /// Return does this until the page is built again.
    pub fn on_return(&self, then: impl Fn() + 'static) {
        self.ivars().main.replace(Some(Rc::new(then)));
    }

    /// Takes everything away.
    pub fn clear(&self) {
        let state = self.ivars();
        self.subviews().to_vec().iter().for_each(|view| view.removeFromSuperview());
        state.touch.over(self, None);
        state.paints.borrow_mut().clear();
        state.hits.borrow_mut().clear();
        state.ears.borrow_mut().clear();
        state.words.borrow_mut().clear();
        state.keys.replace(None);
        state.main.replace(None);
        state.ends.set(0.0);
    }

    /// Marks these words. Says how far down the first of them stand.
    pub fn seek(&self, words: &str) -> Option<f64> {
        *self.ivars().sought.borrow_mut() = words.to_lowercase();
        self.setNeedsDisplay(true);
        let sought = self.ivars().sought.borrow();
        self.ivars().words.borrow().iter().find(|(words, _)| !sought.is_empty() && words.to_lowercase().contains(&*sought)).map(|(_, area)| area.origin.y)
    }

    pub fn words(&self) -> String {
        self.ivars().words.borrow().iter().map(|(words, _)| words.to_lowercase() + "\n").collect()
    }

    /// The page is as long as what stands on it, and at least fills the window.
    pub fn end(&self, y: f64) {
        self.ivars().ends.set(y.max(self.ivars().ends.get()));
        let seen = self.enclosingScrollView().map_or(0.0, |scroll| scroll.contentSize().height);
        self.setFrameSize(NSSize::new(self.frame().size.width, self.ivars().ends.get().max(seen)));
        self.setNeedsDisplay(true);
    }
}

/// Puts one thing after the other on a page.
pub struct Form<'a> {
    pub page: &'a Page,
    pub x: f64,
    pub y: f64,
    /// Where the ground of the section starts that is being filled, and whether something stands on it.
    card: Option<f64>,
    filled: bool,
    /// How far from the left the controls of a line start at least.
    pub column: f64,
}

impl<'a> Form<'a> {
    pub fn new(page: &'a Page) -> Self {
        Self { page, x: LEFT, y: 14.0, card: None, filled: false, column: 0.0 }
    }

    fn mtm(&self) -> MainThreadMarker {
        self.page.mtm()
    }

    pub fn paint(&self, area: CGRect, paint: impl Fn(&Pen, &Theme, CGRect) + 'static) {
        self.page.ivars().paints.borrow_mut().push((area, Box::new(paint)));
    }

    /// A click here does this. The first one that has the point counts.
    pub fn hit(&self, area: CGRect, radius: f64, then: impl Fn() + 'static) {
        self.page.ivars().hits.borrow_mut().push((area, radius, Rc::new(then)));
    }

    pub fn known(&self, words: &str, area: CGRect) {
        self.page.ivars().words.borrow_mut().push((words.into(), area));
    }

    pub fn add(&self, view: &NSView) {
        self.page.addSubview(view);
    }

    fn hear(&self, control: &NSControl, then: impl Fn(Retained<NSControl>) + 'static) {
        // SAFETY: the usual way to make an object, and `hear:` takes the sender. The page keeps it for as long as the control.
        let ear: Retained<Ear> = unsafe {
            let ear: Retained<Ear> = msg_send![super(Ear::alloc(self.mtm()).set_ivars(Rc::new(then))), init];
            control.setTarget(Some(&ear));
            control.setAction(Some(sel!(hear:)));
            ear
        };
        self.page.ivars().ears.borrow_mut().push(ear);
    }

    /// Tells `then` when the person changes a control that this page did not make.
    pub fn listen_to(&self, control: &NSControl, then: impl Fn(Retained<NSControl>) + 'static) {
        self.hear(control, then);
    }

    /// Ends the ground of a section. It lies under everything that was put on it.
    fn close(&mut self) {
        if let Some(top) = self.card.take() {
            let area = rect(LEFT - AROUND, top, self.wide() + 2.0 * AROUND, self.y - top);
            self.page.ivars().paints.borrow_mut().insert(0, (area, Box::new(|pen, t, area| pen.round(area, 12.0, &t.field))));
            self.y += 22.0;
        }
    }

    /// The width of what stands on a section.
    pub fn wide(&self) -> f64 {
        self.page.frame().size.width - 2.0 * LEFT
    }

    /// One more line on a section, with a thin line above all but the first.
    pub fn row(&mut self) {
        if self.card.is_some() && std::mem::replace(&mut self.filled, true) {
            self.paint(rect(self.x, self.y - 6.5, LEFT + self.wide() - self.x, 1.0), |pen, t, area| pen.fill(area, &t.line));
        }
    }

    /// Puts a control of a section at its right edge, as the settings of macOS do.
    fn at_right(&self, control: &NSView) {
        if self.card.is_some() {
            // What the eye sees of a control is less than its frame, and by how much differs from one kind to the other.
            let (frame, seen) = (control.frame(), control.alignmentRectForFrame(control.frame()));
            control.setFrameOrigin(NSPoint::new(LEFT + self.wide() - seen.size.width - (seen.origin.x - frame.origin.x), frame.origin.y));
        }
    }

    /// A section: its heading, and what follows on a ground of its own.
    pub fn head(&mut self, title: &str) {
        self.close();
        self.small(title);
        self.part();
    }

    /// A section without a heading.
    pub fn part(&mut self) {
        self.close();
        self.card = Some(self.y - 6.0);
        self.filled = false;
        self.y += 7.0;
    }

    /// Only the heading.
    pub fn small(&mut self, title: &str) {
        let (area, title) = (rect(self.x, self.y, 500.0, 18.0), title.to_string());
        self.paint(area, move |pen, t, area| _ = pen.text(&t.heading, &t.text, &title, area.origin.x, area.origin.y, 18.0, area.size.width));
        self.y += 30.0;
    }

    /// Words in grey, over as many lines as they need.
    pub fn say(&mut self, words: &str, wide: f64) {
        let (wide, lines) = themed(|t| (Pen::even(&t.note, words, wide), Pen::lines(&t.note, words, wide)));
        let area = rect(self.x, self.y, wide, 18.0 * lines as f64);
        self.known(words, rect(area.origin.x, area.origin.y, area.size.width.min(themed(|t| t.note.width(words))), area.size.height));
        let words = words.to_string();
        self.paint(area, move |pen, t, area| pen.paragraph(&t.note, &t.grey, &words, area.origin.x, area.origin.y, 18.0, area.size.width, lines));
        self.y += area.size.height + 14.0;
    }

    /// Words before a control in the same line. Gives where they end.
    pub fn before(&self, words: &str) -> f64 {
        let wide = themed(|t| t.plain_small.width(words));
        let area = rect(self.x, self.y, wide, 24.0);
        self.known(words, area);
        let words = words.to_string();
        self.paint(area, move |pen, t, area| _ = pen.text(&t.plain_small, &t.text, &words, area.origin.x, area.origin.y, 24.0, 600.0));
        self.x + (wide + 8.0).max(self.column)
    }

    /// A switch at the end of its line.
    pub fn check(&mut self, words: &str, on: bool, then: impl Fn(bool) + 'static) {
        self.row();
        self.before(words);
        self.switch(words, on, then);
        self.y += STEP;
    }

    /// The switch of a line, at its end.
    pub fn switch(&self, words: &str, on: bool, then: impl Fn(bool) + 'static) -> Retained<NSSwitch> {
        let button = NSSwitch::new(self.mtm());
        button.setControlSize(NSControlSize::Mini);
        // The frame that `sizeToFit` gives is wider than the switch, which then stands in the middle of it.
        button.sizeToFit();
        let size = Some(button.intrinsicContentSize()).filter(|size| size.width > 1.0 && size.height > 1.0).unwrap_or(button.frame().size);
        button.setFrame(button.frameForAlignmentRect(rect(self.x + self.wide() - size.width, self.y + (24.0 - size.height) / 2.0, size.width, size.height)));
        self.at_right(&button);
        // And the part that macOS calls the switch is wider than the one that it draws.
        let spare = (button.alignmentRectForFrame(button.frame()).size.width - DRAWN).max(0.0) / 2.0;
        button.setFrameOrigin(NSPoint::new(button.frame().origin.x + spare, button.frame().origin.y));
        button.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
        button.setAccessibilityLabel(Some(&NSString::from_str(words)));
        self.hear(&button, move |from| then(from.downcast::<NSSwitch>().is_ok_and(|button| button.state() == NSControlStateValueOn)));
        self.add(&button);
        button
    }

    /// One of several, of which only one is on. They belong together because they stand on the same page and tell the same ear.
    pub fn radio(&mut self, words: &str, on: bool, then: impl Fn(bool) + 'static) -> Retained<NSButton> {
        // SAFETY: without a target nothing is called.
        let button = unsafe { NSButton::radioButtonWithTitle_target_action(&NSString::from_str(words), None, None, self.mtm()) };
        self.tick(&button, words, on, then);
        button
    }

    fn tick(&mut self, button: &NSButton, words: &str, on: bool, then: impl Fn(bool) + 'static) {
        button.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        button.sizeToFit();
        let size = button.frame().size;
        let area = rect(self.x, self.y, size.width, size.height.max(20.0));
        button.setFrame(area);
        button.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
        self.hear(button, move |from| then(from.downcast::<NSButton>().is_ok_and(|button| button.state() == NSControlStateValueOn)));
        self.known(words, area);
        self.add(button);
        self.y += STEP;
    }

    /// Words with a menu of names behind them. `then` gets the number of the chosen one.
    pub fn choice(&mut self, words: &str, names: &[String], now: usize, then: impl Fn(usize) + 'static) -> Retained<NSPopUpButton> {
        self.row();
        let x = self.before(words.trim_end_matches(':'));
        let button = self.menu(rect(x, self.y - 1.0, 100.0, 26.0), words, names, now, then);
        self.at_right(&button);
        self.y += STEP;
        button
    }

    pub fn menu(&self, area: CGRect, words: &str, names: &[String], now: usize, then: impl Fn(usize) + 'static) -> Retained<NSPopUpButton> {
        let button = NSPopUpButton::initWithFrame_pullsDown(NSPopUpButton::alloc(self.mtm()), area, false);
        button.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        for (n, name) in names.iter().enumerate() {
            let item = NSMenuItem::new(self.mtm());
            item.setTitle(&NSString::from_str(name));
            item.setTag(n as isize);
            button.menu().inspect(|menu| menu.addItem(&item));
        }
        button.selectItemWithTag(now as isize);
        button.setAccessibilityLabel(Some(&NSString::from_str(words.trim_end_matches(':'))));
        button.sizeToFit();
        button.setFrameSize(NSSize::new(button.frame().size.width.min(420.0), area.size.height));
        self.hear(&button, move |from| if let Ok(button) = from.downcast::<NSPopUpButton>() { then(button.selectedTag().max(0) as usize) });
        self.add(&button);
        button
    }

    /// A line to type in, behind its name.
    pub fn field(&mut self, words: &str, value: &str, hint: &str, till: f64, then: impl Fn(String) + 'static) -> Retained<NSTextField> {
        let x = if words.is_empty() { self.x } else { self.before(words) };
        let field = NSTextField::initWithFrame(NSTextField::alloc(self.mtm()), rect(x, self.y, till - x, 24.0));
        self.type_in(&field, words, value, hint, then);
        self.y += STEP;
        field
    }

    /// The same for a password, which nobody beside the person can read.
    pub fn secret(&mut self, words: &str, value: &str, hint: &str, till: f64, then: impl Fn(String) + 'static) -> Retained<NSTextField> {
        let x = self.before(words);
        let field = Retained::into_super(NSSecureTextField::initWithFrame(NSSecureTextField::alloc(self.mtm()), rect(x, self.y, till - x, 24.0)));
        self.type_in(&field, words, value, hint, then);
        self.y += STEP;
        field
    }

    fn type_in(&self, field: &NSTextField, words: &str, value: &str, hint: &str, then: impl Fn(String) + 'static) {
        field.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        field.setStringValue(&NSString::from_str(value));
        field.setPlaceholderString(Some(&NSString::from_str(hint)));
        field.setAccessibilityLabel(Some(&NSString::from_str(if words.is_empty() { hint } else { words.trim_end_matches(':') })));
        if let Some(cell) = field.cell() {
            cell.setScrollable(true);
        }
        // SAFETY: the usual way to make an object. The page keeps the ear for as long as the field.
        let ear: Retained<Ear> = unsafe { msg_send![super(Ear::alloc(self.mtm()).set_ivars(Rc::new(move |from: Retained<NSControl>| then(from.stringValue().to_string())))), init] };
        // SAFETY: see above.
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*ear))) };
        self.page.ivars().ears.borrow_mut().push(ear);
        self.add(field);
    }

    pub fn done(&mut self) {
        self.close();
        self.page.end(self.y + 30.0);
    }
}

/// Where a control ends to the right.
pub fn right(view: &NSView) -> f64 {
    let frame = view.frame();
    frame.origin.x + frame.size.width
}

/// Moves a view without changing its size.
pub fn put(view: &NSView, x: f64, y: f64) {
    view.setFrameOrigin(NSPoint::new(x, y));
}
