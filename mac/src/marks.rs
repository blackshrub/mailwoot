//! What is drawn has no view of its own, so nobody but the eye would find it. Here each such thing tells VoiceOver what it is, where it is, and does its work.
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadOnly, Message, define_class, msg_send};
use objc2_app_kit::NSView;
use objc2_core_foundation::CGRect;
use objc2_foundation::{NSArray, NSNumber, NSRect, NSString};

/// One thing that is drawn, in the points of its view.
pub struct About {
    pub words: String,
    pub area: CGRect,
    pub is: Is,
}

pub enum Is {
    /// Only words.
    Text,
    Press(Rc<dyn Fn()>),
    /// One of several, and whether it is the chosen one.
    Pick(bool, Rc<dyn Fn()>),
}

pub struct State {
    view: Retained<NSView>,
    about: About,
}

define_class!(
    // SAFETY: NSAccessibilityElement may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(objc2_app_kit::NSAccessibilityElement))]
    #[thread_kind = MainThreadOnly]
    #[name = "EmailMark"]
    #[ivars = State]
    struct Mark;

    impl Mark {
        #[unsafe(method_id(accessibilityRole))]
        fn role(&self) -> Retained<NSString> {
            NSString::from_str(match self.ivars().about.is {
                Is::Text => "AXStaticText",
                Is::Press(_) => "AXButton",
                Is::Pick(..) => "AXRadioButton",
            })
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn label(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str(&self.ivars().about.words))
        }

        #[unsafe(method_id(accessibilityValue))]
        fn value(&self) -> Option<Retained<AnyObject>> {
            match self.ivars().about.is {
                Is::Text => Some(NSString::from_str(&self.ivars().about.words).into()),
                Is::Press(_) => None,
                Is::Pick(on, _) => Some(NSNumber::new_bool(on).into()),
            }
        }

        #[unsafe(method(accessibilityFrame))]
        fn frame(&self) -> NSRect {
            let area = self.ivars().view.convertRect_toView(self.ivars().about.area, None);
            self.ivars().view.window().map_or(area, |window| window.convertRectToScreen(area))
        }

        #[unsafe(method_id(accessibilityParent))]
        fn parent(&self) -> Option<Retained<AnyObject>> {
            Some(self.ivars().view.clone().into())
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            match &self.ivars().about.is {
                Is::Text => false,
                Is::Press(act) | Is::Pick(_, act) => {
                    act();
                    true
                }
            }
        }
    }
);

/// What stands in a view: the controls of the system that lie on it, and what is drawn there, from the top to the bottom.
pub fn all(view: &NSView, drawn: Vec<About>) -> Retained<NSArray> {
    let mut found: Vec<(f64, f64, Retained<AnyObject>)> = view.subviews().to_vec().into_iter().filter(|one| !one.isHidden()).map(|one| (one.frame().origin.y, one.frame().origin.x, one.into())).collect();
    for about in drawn {
        let (y, x) = (about.area.origin.y, about.area.origin.x);
        let this = Mark::alloc(view.mtm()).set_ivars(State { view: view.retain(), about });
        // SAFETY: the usual way to make an object.
        let mark: Retained<Mark> = unsafe { msg_send![super(this), init] };
        found.push((y, x, mark.into()));
    }
    // What stands in one line is read from the left to the right, also when one of it is a little higher.
    found.sort_by(|one, other| ((one.0 / 12.0).round(), one.1).partial_cmp(&((other.0 / 12.0).round(), other.1)).unwrap_or(std::cmp::Ordering::Equal));
    NSArray::from_retained_slice(&found.into_iter().map(|one| one.2).collect::<Vec<_>>())
}
