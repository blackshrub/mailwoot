//! Pictures that move, as in newsletters. The first one of the row is drawn with the mail, and a view of the system that plays them stands above it
//! for as long as it is on the screen.
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAccessibility, NSImage, NSImageScaling, NSImageView, NSView};
use objc2_foundation::{NSData, NSPoint};

define_class!(
    // SAFETY: NSImageView may be subclassed, and only a method meant for it is overridden.
    #[unsafe(super(NSImageView))]
    #[thread_kind = MainThreadOnly]
    #[name = "MailMoving"]
    struct Moving;

    impl Moving {
        /// A click belongs to the mail under it.
        #[unsafe(method_id(hitTest:))]
        fn hit(&self, _at: NSPoint) -> Option<Retained<NSView>> {
            None
        }
    }
);

pub fn view(mtm: MainThreadMarker, bytes: &[u8]) -> Option<Retained<NSImageView>> {
    let image = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes))?;
    // SAFETY: the usual way to make a view.
    let view: Retained<Moving> = unsafe { msg_send![Moving::alloc(mtm), init] };
    view.setImageScaling(NSImageScaling::ScaleAxesIndependently);
    view.setImage(Some(&image));
    view.setAnimates(true);
    // The mail under it says what it shows.
    view.setAccessibilityElement(false);
    Some(Retained::into_super(view))
}
