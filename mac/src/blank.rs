//! What the list shows while it has no mail: why that is so and what helps, or the shape of rows while the first mail is on its way.
use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, class, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions as Fit, NSView, NSWindowOrderingMode, NSWorkspace};
use objc2_foundation::{NSNumber, NSRect, NSString};

use crate::button::Pick;
use crate::draw::{Font, Pen, rect, themed};
use crate::list::List;
use crate::touch::{fade, leave};

pub enum What {
    /// The first mail is on its way.
    Coming,
    /// A picture, what is so, and what that means.
    Nothing(Pick, String, String),
}

impl What {
    fn words(&self) -> String {
        match self {
            Self::Coming => "Getting mail".into(),
            Self::Nothing(_, title, text) => format!("{title}. {text}"),
        }
    }
}

#[derive(Default)]
pub struct State(RefCell<Option<What>>);

thread_local! {
    static NOW: RefCell<Option<Retained<Blank>>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailBlank"]
    #[ivars = State]
    pub struct Blank;

    impl Blank {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            let (Some(pen), Some(what)) = (Pen::current(), &*self.ivars().0.borrow()) else { return };
            self.draw(&pen, what);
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
        fn value(&self) -> Option<Retained<AnyObject>> {
            self.ivars().0.borrow().as_ref().map(|what| NSString::from_str(&what.words()).into())
        }
    }
);

impl Blank {
    fn draw(&self, pen: &Pen, what: &What) {
        let (wide, high) = (self.bounds().size.width, self.bounds().size.height);
        themed(|t| {
            pen.fill(self.bounds(), &t.canvas);
            match what {
                // As the rows will be: the disc of the sender, their name with the time, the subject and a line of the mail.
                What::Coming if t.paper => for n in 0..(high / 78.0).ceil() as usize {
                    let (y, room) = (n as f64 * 78.0, wide - 88.0);
                    let bar = |x: f64, y: f64, wide: f64| pen.round(rect(x, y, wide, 9.0), 4.5, &t.pill);
                    pen.disc(rect(22.0, y + 12.0, 36.0, 36.0), &t.pill);
                    bar(70.0, y + 14.0, room * [0.38, 0.3, 0.45][n % 3]);
                    bar(wide - 18.0 - 34.0, y + 14.0, 34.0);
                    bar(70.0, y + 33.0, room * [0.72, 0.85, 0.6][n % 3]);
                    bar(70.0, y + 52.0, room * [0.95, 0.7, 0.88][n % 3]);
                },
                What::Coming => for n in 0..(high / 96.0).ceil() as usize {
                    let y = n as f64 * 96.0;
                    let room = wide - 86.0;
                    let bar = |x: f64, y: f64, wide: f64| pen.round(rect(x, y, wide, 10.0), 5.0, &t.pill);
                    pen.disc(rect(20.0, y + 18.0, 38.0, 38.0), &t.pill);
                    bar(70.0, y + 18.0, room * [0.38, 0.3, 0.45][n % 3]);
                    bar(wide - 16.0 - 38.0, y + 18.0, 38.0);
                    bar(70.0, y + 40.0, room * [0.72, 0.85, 0.6][n % 3]);
                    bar(70.0, y + 62.0, room * [0.95, 0.7, 0.88][n % 3]);
                },
                What::Nothing(icon, title, text) => {
                    let inner = (wide - 56.0).clamp(120.0, 300.0);
                    let head = if t.paper { &t.title } else { &t.subject };
                    let (title, text) = (wrap(head, title, inner), wrap(&t.note, text, inner));
                    let mut y = ((high - 62.0 - 24.0 * title.len() as f64 - 8.0 - 18.0 * text.len() as f64) / 2.0 - 24.0).max(16.0);
                    pen.icon(icon(&t.icons), wide / 2.0 - 22.0, y, 44.0, &t.faint);
                    y += 62.0;
                    for (font, color, lines, step) in [(head, &t.text, title, 24.0), (&t.note, &t.grey, text, 18.0)] {
                        for line in lines {
                            pen.text(font, color, &line, (wide - font.width(&line)) / 2.0, y, step, inner + 20.0);
                            y += step;
                        }
                        y += 8.0;
                    }
                }
            }
        });
    }
}

/// The text in lines that are no wider than this, for words that stand in the middle.
pub fn wrap(font: &Font, text: &str, wide: f64) -> Vec<String> {
    let mut lines = vec![];
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if font.width(&format!("{line} {word}")) <= wide => {
                let line: &mut String = line;
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

/// Whether the list says why it is empty.
pub fn is_shown() -> bool {
    NOW.with_borrow(Option::is_some)
}

/// Puts this in the place of the rows, or takes it away once there are some.
pub fn show(list: &List, what: Option<What>) {
    let Some(what) = what else {
        if let Some(blank) = NOW.take() {
            leave(blank.into_super());
            // There is something to choose from now, and the pane beside the list says so.
            crate::reader::all().iter().for_each(|reader| reader.paper.setNeedsDisplay(true));
        }
        return;
    };
    let same = |blank: &Blank| blank.ivars().0.borrow().as_ref().is_some_and(|old| old.words() == what.words());
    if NOW.with_borrow(|now| now.as_deref().is_some_and(same)) {
        return;
    }
    let Some(root) = crate::ground(list) else { return };
    let blank = NOW.with_borrow_mut(|now| now.get_or_insert_with(|| {
        // SAFETY: the usual way to make a view.
        let blank: Retained<Blank> = unsafe { msg_send![super(Blank::alloc(list.mtm()).set_ivars(State::default())), initWithFrame: root.bounds()] };
        blank.setWantsLayer(true);
        blank.setAutoresizingMask(Fit::ViewWidthSizable | Fit::ViewHeightSizable);
        // Right over the list, and under a page or a mail that lies over it.
        root.addSubview_positioned_relativeTo(&blank, NSWindowOrderingMode::Above, list.enclosingScrollView().as_deref().map(|scroll| &**scroll));
        blank
    }).clone());
    breathe(&blank, matches!(what, What::Coming));
    blank.ivars().0.replace(Some(what));
    fade(&blank);
}

/// A slow change of light says that something is still coming.
fn breathe(blank: &Blank, on: bool) {
    // SAFETY: the types are the ones in Apple's documentation, and a view without a layer gives null, which takes any message.
    unsafe {
        let layer: *mut AnyObject = msg_send![blank, layer];
        let () = msg_send![layer, removeAllAnimations];
        let still: bool = msg_send![&NSWorkspace::sharedWorkspace(), accessibilityDisplayShouldReduceMotion];
        if on && !still {
            let breath: Retained<AnyObject> = msg_send![class!(CABasicAnimation), animationWithKeyPath: &*NSString::from_str("opacity")];
            let () = msg_send![&breath, setFromValue: &*NSNumber::new_f64(1.0)];
            let () = msg_send![&breath, setToValue: &*NSNumber::new_f64(0.55)];
            let () = msg_send![&breath, setDuration: 0.9_f64];
            let () = msg_send![&breath, setAutoreverses: true];
            let () = msg_send![&breath, setRepeatCount: f32::INFINITY];
            let () = msg_send![layer, addAnimation: &*breath, forKey: &*NSString::from_str("breath")];
        }
    }
}
