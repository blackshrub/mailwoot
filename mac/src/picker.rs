//! Asks where conversations shall go, or which labels they shall have. A name that is not there yet can be made on the spot.
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use engine::changes::Action;
use engine::place::Folder;
use engine::worker::Event;
use objc2::rc::Retained;
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSControl, NSControlTextEditingDelegate, NSEvent, NSFont, NSScrollView, NSScrollerStyle, NSSearchField, NSSearchFieldDelegate, NSTextField, NSTextFieldDelegate, NSTextView, NSView,
    NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSNotification, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use crate::button::{Button, Pick, Style};
use crate::deed;
use crate::draw::{Pen, rect, themed};
use crate::marks::{self, About, Is};
use crate::touch::{Touch, fade};
use crate::{with_mails, with_window};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Move,
    Labels,
}

const WIDE: f64 = 380.0;
/// All that is not the list: the title, the field and the buttons.
const AROUND: f64 = 164.0;
const ROW: f64 = 36.0;

struct Entry {
    name: String,
    icon: Pick,
    /// The label, or what else is done with the conversations.
    label: Option<u32>,
    action: Option<Action>,
}

pub struct State {
    kind: Kind,
    mails: Vec<u32>,
    account: u16,
    /// The label whose place is open. Moving takes it off.
    from: Option<u32>,
    entries: Vec<Entry>,
    /// How high the list is. A long one scrolls.
    room: f64,
    /// The ones that fit what was typed.
    shown: RefCell<Vec<usize>>,
    typed: RefCell<String>,
    /// The labels that were on when this began, and the ones that shall be on.
    had: HashSet<u32>,
    on: RefCell<HashSet<u32>>,
    now: Cell<usize>,
    touch: Touch,
    sheet: OnceCell<Retained<NSWindow>>,
}

thread_local! {
    /// Conversations that wait for a new label: its account, its name, what to do, and with which mails.
    static WAITING: RefCell<Vec<(u16, String, Kind, Vec<u32>, Option<u32>)>> = const { RefCell::new(vec![]) };
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailChoices"]
    #[ivars = State]
    struct Choices;

    impl Choices {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            let (Some(pen), state) = (Pen::current(), self.ivars()) else { return };
            let shown = state.shown.borrow();
            themed(|t| {
                pen.fill(dirty, &t.white);
                for (row, entry) in shown.iter().map(|n| Some(&state.entries[*n])).chain(self.can_make().then_some(None)).enumerate() {
                    let y = row as f64 * ROW;
                    let area = rect(8.0, y + 2.0, WIDE - 16.0, ROW - 4.0);
                    if state.now.get() == row {
                        pen.round(area, 8.0, &t.selected);
                    }
                    state.touch.draw(&pen, t, row, area, 8.0);
                    let (name, icon): (String, Pick) = match entry {
                        Some(entry) => (entry.name.clone(), entry.icon),
                        None => (format!("Create \u{201c}{}\u{201d}", state.typed.borrow()), |i| &i.plus),
                    };
                    pen.icon(icon(&t.icons), 20.0, y + 9.0, 18.0, if entry.is_some() { &t.grey } else { &t.accent });
                    pen.text(&t.side, if entry.is_some() { &t.text } else { &t.accent }, &name, 48.0, y, ROW, WIDE - 100.0);
                    if entry.and_then(|entry| entry.label).is_some_and(|label| state.on.borrow().contains(&label)) {
                        pen.icon(&t.icons.check, WIDE - 40.0, y + 9.0, 18.0, &t.accent);
                    }
                }
                if shown.is_empty() && !self.can_make() {
                    pen.text(&t.side, &t.grey, "No labels yet. Type a name to make one.", 24.0, 6.0, ROW, WIDE - 40.0);
                }
            });
        }

        #[unsafe(method_id(accessibilityChildren))]
        fn children(&self) -> Option<Retained<NSArray>> {
            let (state, this) = (self.ivars(), self.retain());
            let on = |entry: &Entry| entry.label.is_some_and(|label| state.on.borrow().contains(&label));
            let mut rows: Vec<(String, bool)> = state.shown.borrow().iter().map(|n| (state.entries[*n].name.clone(), on(&state.entries[*n]))).collect();
            if self.can_make() {
                rows.push((format!("Create {}", state.typed.borrow()), false));
            }
            Some(marks::all(self, rows.into_iter().enumerate().map(|(row, (words, on))| {
                let this = this.clone();
                let act = Rc::new(move || this.choose(row));
                About { words, area: rect(0.0, row as f64 * ROW, WIDE, ROW), is: if state.kind == Kind::Labels { Is::Pick(on, act) } else { Is::Press(act) } }
            }).collect()))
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
            self.ivars().touch.down(self, self.at(event));
        }

        #[unsafe(method(mouseDragged:))]
        fn dragged(&self, event: &NSEvent) {
            self.ivars().touch.drag(self, self.at(event));
        }

        #[unsafe(method(mouseUp:))]
        fn up(&self, event: &NSEvent) {
            if let Some(row) = self.ivars().touch.up(self, self.at(event)) {
                self.choose(row);
            }
        }
    }

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSObjectProtocol for Choices {}

    // SAFETY: the methods have the signatures that AppKit calls.
    unsafe impl NSControlTextEditingDelegate for Choices {
        #[unsafe(method(controlTextDidChange:))]
        fn changed(&self, note: &NSNotification) {
            if let Some(field) = note.object().and_then(|field| field.downcast::<NSTextField>().ok()) {
                *self.ivars().typed.borrow_mut() = field.stringValue().to_string().trim().into();
                self.ivars().now.set(0);
                self.fit();
            }
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, _field: &NSControl, _editor: &NSTextView, command: Sel) -> bool {
            self.done(command)
        }
    }

    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSTextFieldDelegate for Choices {}
    // SAFETY: the protocol has no extra conditions.
    unsafe impl NSSearchFieldDelegate for Choices {}
);

impl Choices {
    fn done(&self, command: Sel) -> bool {
        let (state, count) = (self.ivars(), self.count());
        let by = if command == sel!(moveDown:) { 1 } else if command == sel!(moveUp:) { -1 } else { 0 };
        if by != 0 && count > 0 {
            state.now.set(state.now.get().saturating_add_signed(by).min(count - 1));
            self.scrollRectToVisible(rect(0.0, state.now.get() as f64 * ROW, WIDE, ROW));
            self.setNeedsDisplay(true);
        } else if command == sel!(insertNewline:) {
            self.choose(state.now.get());
        } else if command == sel!(cancelOperation:) {
            self.close();
        } else {
            return by != 0;
        }
        true
    }

    fn at(&self, event: &NSEvent) -> Option<usize> {
        let at = self.convertPoint_fromView(event.locationInWindow(), None);
        let row = (at.y / ROW).floor();
        (row >= 0.0 && (row as usize) < self.count()).then_some(row as usize)
    }

    fn can_make(&self) -> bool {
        let typed = self.ivars().typed.borrow().to_lowercase();
        !typed.is_empty() && !self.ivars().entries.iter().any(|entry| entry.name.to_lowercase() == typed)
    }

    fn count(&self) -> usize {
        self.ivars().shown.borrow().len() + usize::from(self.can_make())
    }

    fn fit(&self) {
        let state = self.ivars();
        let typed = state.typed.borrow().to_lowercase();
        state.shown.replace(state.entries.iter().enumerate().filter(|(_, entry)| entry.name.to_lowercase().contains(&typed)).map(|(n, _)| n).collect());
        self.setFrameSize(NSSize::new(WIDE, (self.count().max(1) as f64 * ROW).max(state.room)));
        self.setNeedsDisplay(true);
    }

    fn choose(&self, row: usize) {
        let state = self.ivars();
        let entry = state.shown.borrow().get(row).map(|n| &state.entries[*n]);
        match entry {
            Some(Entry { label: Some(label), .. }) if state.kind == Kind::Labels => {
                {
                    let mut on = state.on.borrow_mut();
                    if !on.remove(label) {
                        on.insert(*label);
                    }
                }
                state.now.set(row);
                fade(self);
            }
            Some(entry) => {
                self.close();
                deed::act(&state.mails, entry.label.map_or(entry.action.unwrap_or(Action::Inbox), |label| Action::Move(label, state.from)));
            }
            None if self.can_make() => {
                let name = state.typed.borrow().clone();
                self.finish();
                WAITING.with_borrow_mut(|all| all.push((state.account, name.clone(), state.kind, state.mails.clone(), state.from)));
                with_mails(|mails| mails.tell(Event::Label(state.account, None, Some(name))));
            }
            None => {}
        }
    }

    /// Puts the ticks into effect.
    fn finish(&self) {
        let state = self.ivars();
        self.close();
        if state.kind == Kind::Labels {
            let on = state.on.borrow();
            on.difference(&state.had).for_each(|label| deed::act(&state.mails, Action::Label(*label)));
            state.had.difference(&on).for_each(|label| deed::act(&state.mails, Action::Unlabel(*label)));
        }
    }

    fn close(&self) {
        if let Some(sheet) = self.ivars().sheet.get() && let Some(over) = sheet.sheetParent() {
            over.endSheet(sheet);
        }
    }
}

/// The labels are others now. What waited for a new one gets it.
pub fn arrived() {
    let mut ready = vec![];
    WAITING.with_borrow_mut(|all| with_mails(|mails| all.retain(|(account, name, kind, waiting, from)| {
        let label = mails.labels(*account).into_iter().find(|label| label.2.eq_ignore_ascii_case(name)).map(|label| label.0);
        ready.extend(label.map(|label| (waiting.clone(), if *kind == Kind::Move { Action::Move(label, *from) } else { Action::Label(label) })));
        label.is_none()
    })));
    ready.into_iter().for_each(|(mails, action)| deed::act(&mails, action));
}

pub fn open(kind: Kind, mails: &[u32], account: Option<u16>) {
    let (Some(mtm), Some(account)) = (MainThreadMarker::new(), account) else { return };
    let (mut entries, mut had, mut from) = (vec![], HashSet::new(), None);
    with_window(|w| if let Folder::Label(label) = w.place().folder { from = Some(label) });
    let entry = |name: &str, icon: Pick, action| Entry { name: name.into(), icon, label: None, action: Some(action) };
    if kind == Kind::Move {
        entries.extend([entry("Inbox", |i| &i.inbox, Action::Inbox), entry("Archive", |i| &i.archive, Action::Archive), entry("Spam", |i| &i.spam, Action::Spam), entry("Trash", |i| &i.trash, Action::Trash)]);
    }
    with_mails(|all| {
        entries.extend(all.labels(account).into_iter().map(|(label, _, name)| Entry { name, icon: |i| &i.label, label: Some(label), action: None }));
        had = all.labels_on(mails);
    });
    let own: HashSet<u32> = entries.iter().filter_map(|entry| entry.label).collect();
    had.retain(|label| own.contains(label) && kind == Kind::Labels);
    // One more line than there are, for the name of a new one.
    let room = (entries.len() + 1).clamp(4, 9) as f64 * ROW;
    let high = room + AROUND;
    let state = State {
        room, kind, mails: mails.to_vec(), account, from, entries, shown: RefCell::default(), typed: RefCell::default(), on: RefCell::new(had.clone()), had, now: Cell::new(0), touch: Touch::default(),
        sheet: OnceCell::new(),
    };
    // SAFETY: the usual way to make a view.
    let view: Retained<Choices> = unsafe { msg_send![super(Choices::alloc(mtm).set_ivars(state)), initWithFrame: rect(0.0, 0.0, WIDE, ROW)] };
    Touch::watch(&view, false);
    view.fit();
    // SAFETY: the usual way to make a window. It is let go of when the sheet ends, so AppKit may not release it as well.
    let sheet = unsafe {
        let sheet = NSWindow::initWithContentRect_styleMask_backing_defer(NSWindow::alloc(mtm), rect(0.0, 0.0, WIDE, high), NSWindowStyleMask::Titled, NSBackingStoreType::Buffered, false);
        sheet.setReleasedWhenClosed(false);
        sheet
    };
    let root = crate::root(mtm, WIDE, high);
    let title = if kind == Kind::Move { "Move to Folder" } else { "Apply Labels" };
    let label = |text: &str, frame: NSRect, size: f64| {
        let field = NSTextField::labelWithString(&NSString::from_str(text), mtm);
        field.setFrame(frame);
        field.setFont(Some(&NSFont::boldSystemFontOfSize(size)));
        root.addSubview(&field);
    };
    label(title, rect(20.0, 18.0, WIDE - 40.0, 22.0), 15.0);
    let field = NSSearchField::initWithFrame(NSSearchField::alloc(mtm), rect(20.0, 52.0, WIDE - 40.0, 30.0));
    field.setPlaceholderString(Some(&NSString::from_str("Search, or type a new name")));
    field.setAccessibilityLabel(Some(&NSString::from_str(title)));
    root.addSubview(&field);
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), rect(0.0, 94.0, WIDE, room));
    scroll.setHasVerticalScroller(true);
    scroll.setScrollerStyle(NSScrollerStyle::Overlay);
    scroll.setDrawsBackground(false);
    scroll.setDocumentView(Some(&view));
    root.addSubview(&scroll);
    let (first, second) = (view.clone(), view.clone());
    let half = (WIDE - 52.0) / 2.0;
    let wide = if kind == Kind::Labels { half } else { WIDE - 40.0 };
    root.addSubview(&Button::new(mtm, rect(20.0, high - 58.0, wide, 38.0), None, "Cancel", "", Style::Framed, false, move || first.close()));
    if kind == Kind::Labels {
        root.addSubview(&Button::new(mtm, rect(32.0 + half, high - 58.0, half, 38.0), None, "Apply", "", Style::Full, false, move || second.finish()));
    }
    // SAFETY: the view is in the same window as the field.
    unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*view))) };
    sheet.setContentView(Some(&root));
    view.ivars().sheet.set(sheet.clone()).ok();
    view.scrollPoint(NSPoint::new(0.0, 0.0));
    crate::with_front_window(|over| over.beginSheet_completionHandler(&sheet, None));
    sheet.makeFirstResponder(Some(&field));
}
