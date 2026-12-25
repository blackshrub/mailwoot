//! What stands over the senders of Subscriptions and stays there while they scroll: which of them are shown, how many are picked, what can be
//! done with all of these at once, and how far that is.
use std::cell::{Cell, RefCell};

use engine::leave::Round;
use engine::place::Folder;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions as Fit, NSProgressIndicator, NSProgressIndicatorStyle, NSScrollView, NSView};
use objc2_foundation::{NSRect, NSSize, NSString};

use crate::blank::wrap;
use crate::button::{Button, Style};
use crate::draw::{Pen, rect, themed};
use crate::subs::{self, SIDE, Subs, Tab};
use crate::touch::{at_once, fade};
use crate::{grouped, leaving};

const TOP: f64 = 21.0;
const HIGH: f64 = 28.0;
const GAP: f64 = 8.0;
/// With less room than this the buttons stand in a line of their own.
pub const NARROW: f64 = 700.0;
/// From here on the buttons for the chosen ones stand beside "Select All", and below that they always have a line of their own.
const ONE_LINE: f64 = 520.0;

const ABOUT: &str = "Everybody you can unsubscribe from. Auto-Read keeps their mail in the Inbox and marks it as read.";

/// What there is to show.
#[derive(Clone, Default, PartialEq)]
pub struct Now {
    pub tab: Tab,
    /// The tabs that are there, and how many senders each has.
    pub tabs: Vec<(Tab, usize)>,
    pub shown: usize,
    pub picked: usize,
    /// Of the picked ones: whose mail does not come in as read yet, whose does, their mails in the Inbox, and who can be blocked or left.
    pub loud: usize,
    pub quiet: usize,
    pub inbox: usize,
    pub open: usize,
    pub blocked: usize,
    pub leave: usize,
    /// How far leaving several is, whether it is over, whether this Mac is offline, and what the ones that took it still have in the Inbox.
    pub news: Option<(Round, bool, bool, usize)>,
}

pub struct State {
    scroll: Retained<NSScrollView>,
    tabs: Vec<(Tab, Retained<Button>)>,
    all: Retained<Button>,
    /// From the right to the left, the main one first.
    deeds: [Retained<Button>; 5],
    bar: Retained<NSProgressIndicator>,
    stop: Retained<Button>,
    clear: Retained<Button>,
    done: Retained<Button>,
    now: RefCell<Now>,
    /// Where the part ends that does not scroll.
    end: Cell<f64>,
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailSubscriptionsPage"]
    #[ivars = State]
    pub struct Bulk;

    impl Bulk {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            if let Some(pen) = Pen::current() {
                self.paint(&pen);
            }
        }

        #[unsafe(method(setFrameSize:))]
        fn set_size(&self, size: NSSize) {
            // SAFETY: the method of the class above takes the same size.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            self.arrange();
            self.setNeedsDisplay(true);
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn label(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str(Folder::Subscriptions.name()))
        }
    }
);

/// What a button does with the page.
fn on(act: fn(&Subs)) -> impl Fn() + 'static {
    move || subs::with_page(act)
}

impl Bulk {
    pub fn new(mtm: MainThreadMarker, frame: NSRect, scroll: Retained<NSScrollView>) -> Retained<Self> {
        let make = |text: &str, hint: &str, style: Style, act: Box<dyn Fn()>| {
            let button = Button::new(mtm, rect(0.0, 0.0, 10.0, HIGH), None, text, hint, style, false, act);
            button.setHidden(true);
            button
        };
        let tabs = Tab::ALL.map(|tab| (tab, make("", tab.hint(), Style::Quiet, Box::new(move || subs::with_page(|page| page.turn(tab))))));
        let all = Button::new(mtm, rect(0.0, 0.0, 10.0, HIGH), Some((|i| &i.ring, 18.0)), "Select All", "\u{2318}A", Style::Quiet, false, on(Subs::pick_all));
        let deeds = [
            make("Unsubscribe", "Ask each of them to stop", Style::Full, Box::new(on(Subs::leave_picked))),
            make("Block\u{2026}", "Their new mail goes to Trash", Style::Framed, Box::new(on(Subs::block_picked))),
            make("Unblock", "", Style::Framed, Box::new(on(Subs::unblock_picked))),
            make("Archive", "Take what is here out of the Inbox", Style::Framed, Box::new(on(Subs::clean_picked))),
            make("Auto-Read", "Their mail stays in the Inbox and is marked as read", Style::Framed, Box::new(on(Subs::quiet_picked))),
        ];
        let bar = NSProgressIndicator::new(mtm);
        bar.setStyle(NSProgressIndicatorStyle::Bar);
        bar.setIndeterminate(false);
        bar.setMinValue(0.0);
        bar.setHidden(true);
        let state = State {
            scroll,
            tabs: tabs.into(),
            all,
            deeds,
            bar,
            stop: make("Stop", "Nobody else is asked", Style::Framed, Box::new(leaving::stop)),
            clear: make("", "Take their mail out of the Inbox", Style::Framed, Box::new(on(Subs::clean_left))),
            done: make("Done", "", Style::Quiet, Box::new(|| {
                leaving::seen();
                subs::moved();
            })),
            now: RefCell::default(),
            end: Cell::default(),
        };
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(state)), initWithFrame: frame] };
        this.setWantsLayer(true);
        this.setAutoresizingMask(Fit::ViewWidthSizable | Fit::ViewHeightSizable);
        let state = this.ivars();
        this.addSubview(&state.scroll);
        this.addSubview(&state.bar);
        this.buttons().for_each(|button| this.addSubview(button));
        this.arrange();
        this
    }

    fn buttons(&self) -> impl Iterator<Item = &Button> {
        let state = self.ivars();
        let rest = [&state.all, &state.stop, &state.clear, &state.done].into_iter();
        state.tabs.iter().map(|(_, button)| button).chain(rest).chain(&state.deeds).map(|button| &**button)
    }

    /// The button with these words, whatever number stands behind them, while it can be pressed.
    pub fn find(&self, words: &str) -> Option<&Button> {
        self.buttons().find(|button| !button.isHidden() && button.words().strip_prefix(words).is_some_and(|rest| rest.is_empty() || rest.starts_with(' ')))
    }

    /// Brings everything up to date. The answer to a press stands there in the next frame.
    pub fn tell(&self, now: Now) {
        let state = self.ivars();
        let before = state.now.replace(now.clone());
        if before == now {
            return;
        }
        for (tab, button) in &state.tabs {
            let count = now.tabs.iter().find(|(one, _)| one == tab).map(|(_, count)| *count);
            if let Some(count) = count {
                button.says(&format!("{} {}", tab.name(), grouped(count as u64)));
            }
            button.is_on(*tab == now.tab);
            button.is_there(count.is_some());
        }
        let whole = now.picked > 0 && now.picked == now.shown;
        state.all.shows(if whole { |i| &i.ring_full } else if now.picked > 0 { |i| &i.ring_some } else { |i| &i.ring });
        state.all.says(if whole { "Deselect All" } else { "Select All" });
        state.all.is_there(now.shown > 0);
        let [leave, block, unblock, clean, quiet] = &state.deeds;
        leave.says(if now.tab == Tab::Gone { "Unsubscribe Again" } else { "Unsubscribe" });
        clean.says(&format!("Archive {}", grouped(now.inbox as u64)));
        quiet.says(if now.loud > 0 { "Auto-Read" } else { "Stop Auto-Read" });
        for (button, count) in [(leave, now.leave), (block, now.open), (unblock, now.blocked), (clean, now.inbox), (quiet, now.loud + now.quiet)] {
            button.is_there(count > 0);
        }
        let runs = now.news.filter(|(_, over, ..)| !over);
        let over = now.news.filter(|(_, over, ..)| *over);
        state.stop.is_there(runs.is_some_and(|(round, ..)| round.waits > 0));
        state.done.is_there(over.is_some());
        let inbox = over.map_or(0, |(.., inbox)| inbox);
        if inbox > 0 {
            state.clear.says(&format!("Archive {}", messages(inbox)));
        }
        state.clear.is_there(inbox > 0);
        state.bar.setHidden(runs.is_none_or(|(_, _, offline, _)| offline));
        if let Some((round, ..)) = runs {
            state.bar.setMaxValue(round.all as f64);
            state.bar.setDoubleValue(round.over as f64);
        }
        self.arrange();
        if before.picked == now.picked { fade(self) } else { at_once(self) }
    }

    /// Puts everything in its place for the room there is. The buttons for the chosen ones have their room all the time, so that a choice moves nothing. The
    /// buttons under the news take theirs only when there is news, which the person has asked for.
    fn arrange(&self) {
        let (state, size) = (self.ivars(), self.bounds().size);
        let (wide, narrow) = (size.width, size.width < NARROW);
        let put = |button: &Button, x: f64, y: f64| {
            let room = button.room();
            button.setFrame(rect(x, y, room, HIGH));
            room + GAP
        };
        let from_right = |buttons: &[&Button], y: f64| {
            let mut x = wide - SIDE;
            for button in buttons.iter().filter(|button| !button.isHidden()) {
                x -= button.room();
                put(button, x, y);
                x -= GAP;
            }
        };
        let from_left = |buttons: &[&Button], y: f64| {
            buttons.iter().filter(|button| !button.isHidden()).fold(SIDE, |x, button| x + put(button, x, y));
        };
        // The words about the page, and in their place how far it is.
        let mut y = TOP + 34.0;
        let news: [&Button; 3] = [&state.done, &state.clear, &state.stop];
        let mut room = wide - 2.0 * SIDE;
        if narrow {
            from_left(&[&state.stop, &state.clear, &state.done], y + 48.0);
            y += if news.iter().any(|button| !button.isHidden()) { 38.0 } else { 0.0 };
        } else {
            from_right(&news, y + 8.0);
            room -= news.iter().filter(|button| !button.isHidden()).map(|button| button.room() + GAP).sum::<f64>() + 12.0;
        }
        state.bar.setFrame(rect(SIDE, TOP + 34.0 + 23.0, room.clamp(80.0, 420.0), 12.0));
        y += 44.0 + 8.0;
        // The words of the first tab stand under the other words, not its ground. Those without room go on in a second line.
        let mut x = SIDE - 14.0;
        for (_, button) in state.tabs.iter().filter(|(_, button)| !button.isHidden()) {
            if x + button.room() > wide - SIDE + 14.0 && x > SIDE {
                (x, y) = (SIDE - 14.0, y + HIGH + 2.0);
            }
            x += put(button, x, y) - GAP / 2.0;
        }
        y += HIGH + 10.0;
        let after = SIDE - 14.0 + put(&state.all, SIDE - 14.0, y);
        let [leave, block, unblock, clean, quiet] = &state.deeds;
        let needs: f64 = [leave, block, unblock, clean, quiet].iter().filter(|button| !button.isHidden()).map(|button| button.room() + GAP).sum();
        if wide < ONE_LINE || after + needs > wide - SIDE + GAP {
            y += HIGH + 6.0;
            from_left(&[leave, block, unblock, clean, quiet], y);
        } else {
            from_right(&[leave, block, unblock, clean, quiet], y);
        }
        let end = y + HIGH + 10.0;
        state.end.set(end);
        let frame = rect(0.0, end + 1.0, wide, (size.height - end - 1.0).max(0.0));
        if state.scroll.frame() != frame {
            state.scroll.setFrame(frame);
        }
    }

    fn paint(&self, pen: &Pen) {
        let (state, wide) = (self.ivars(), self.bounds().size.width);
        let now = state.now.borrow();
        let room = wide - 2.0 * SIDE;
        themed(|t| {
            pen.fill(self.bounds(), &t.white);
            pen.text(if t.paper { &t.title } else { &t.subject }, &t.text, Folder::Subscriptions.name(), SIDE, TOP, 26.0, room);
            let y = TOP + 34.0;
            let beside = [&state.stop, &state.clear, &state.done].iter().filter(|button| !button.isHidden() && wide >= NARROW).map(|button| button.frame().origin.x - 12.0).fold(wide - SIDE, f64::min) - SIDE;
            match now.news {
                None => {
                    for (n, line) in wrap(&t.side, ABOUT, room).iter().take(if wide < NARROW { 4 } else { 2 }).enumerate() {
                        pen.text(&t.side, &t.grey, line, SIDE, y + n as f64 * 20.0, 20.0, room);
                    }
                }
                Some((round, true, ..)) => {
                    let (first, rest) = leaving::summary(round);
                    pen.text(&t.strong, &t.text, &first, SIDE, y + 2.0, 20.0, beside);
                    pen.text(&t.note, &t.grey, &rest, SIDE, y + 22.0, 20.0, beside);
                }
                Some((round, _, true, _)) => {
                    pen.text(&t.strong, &t.text, "Waiting for the internet", SIDE, y + 2.0, 20.0, beside);
                    pen.text(&t.note, &t.grey, &format!("{} asked as soon as this Mac is online again.", if round.waits == 1 { "1 sender is".into() } else { format!("{} are", leaving::many(round.waits)) }), SIDE, y + 22.0, 20.0, beside);
                }
                Some((round, ..)) => _ = pen.text(&t.strong, &t.text, &format!("Unsubscribing\u{2026} {} of {}", round.over, round.all), SIDE, y + 2.0, 20.0, beside),
            }
            if now.picked > 0 {
                let (all, words) = (state.all.frame(), format!("{} selected", grouped(now.picked as u64)));
                let (x, y) = (all.origin.x + all.size.width + 10.0, all.origin.y);
                // The buttons beside it come first. The blue lines below say it too.
                let end = state.deeds.iter().filter(|button| !button.isHidden() && button.frame().origin.y == y).map(|button| button.frame().origin.x).fold(wide - SIDE, f64::min);
                if x + t.side.width(&words) + 8.0 <= end {
                    pen.text(&t.side, &t.grey, &words, x, y, HIGH, 120.0);
                }
            }
            pen.fill(rect(0.0, state.end.get(), wide, 1.0), &t.line);
        });
    }
}

pub fn messages(count: usize) -> String {
    if count == 1 { "1 Message".into() } else { format!("{} Messages", grouped(count as u64)) }
}
