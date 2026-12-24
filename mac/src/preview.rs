//! Shows HTML the way the composer and the mail show it, for somebody who writes it by hand.
use std::cell::RefCell;
use std::sync::Arc;

use engine::page::layout::Sizes;
use engine::page::scene::Scene;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAccessibility, NSColor, NSFont, NSTextView, NSView};
use objc2_foundation::{NSRect, NSSize, NSString};

use crate::draw::{Pen, themed};
use crate::pages::Page;
use crate::{scenes, settings, with_window};

/// Stands for the mail that the pictures belong to. No real one has this number.
const NO_MAIL: u32 = u32::MAX;

#[derive(Default)]
pub struct State(RefCell<Option<(String, Arc<Page>)>>);

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailPreview"]
    #[ivars = State]
    pub struct Preview;

    impl Preview {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            let Some(pen) = Pen::current() else { return };
            themed(|t| pen.fill(self.bounds(), &t.white));
            if let Some((_, page)) = &*self.ivars().0.borrow() {
                with_window(|w| {
                    w.reader.pictures.keep(page.pictures(NO_MAIL));
                    scenes::draw(&pen, page, &w.reader.pictures, NO_MAIL, (0.0, 0.0), dirty, None, &[]);
                });
            }
        }

        #[unsafe(method(isAccessibilityElement))]
        fn is_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityRole))]
        fn role(&self) -> Retained<NSString> {
            NSString::from_str("AXStaticText")
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn label(&self) -> Option<Retained<NSString>> {
            Some(NSString::from_str("Preview"))
        }
    }
);

impl Preview {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        // SAFETY: the usual way to make a view.
        unsafe { msg_send![super(Self::alloc(mtm).set_ivars(State::default())), initWithFrame: frame] }
    }

    /// Lays the text out and shows it. Pictures from the internet come a moment later.
    pub fn show(&self, html: &str) {
        let wide = self.frame().size.width;
        let whole = format!("<!doctype html>{}{html}", crate::paper::BASE);
        let mut fonts = crate::letters::fonts();
        let mut scene = Scene::new(&whole, wide as f32, &mut fonts, &Sizes::default());
        if !scene.pictures.is_empty() {
            let outside = settings::with(|settings| settings.autoload_images);
            with_window(|w| {
                w.reader.pictures.fetch(NO_MAIL, &scene.pictures, outside);
                scene = Scene::new(&whole, wide as f32, &mut fonts, &w.reader.pictures.sizes(NO_MAIL, &scene.pictures));
            });
        }
        self.setFrameSize(NSSize::new(wide, f64::from(scene.height).max(40.0)));
        self.ivars().0.replace(Some((html.into(), Arc::new(Page::new(scene)))));
        self.setNeedsDisplay(true);
    }

    /// A picture has come, so the sizes may be others.
    pub fn renew(&self) {
        let html = self.ivars().0.borrow().as_ref().filter(|(_, page)| !page.scene.pictures.is_empty()).map(|(html, _)| html.clone());
        html.inspect(|html| self.show(html));
    }

    /// The addresses of the pictures in it, so that they are kept while it is seen.
    pub fn pictures(&self) -> Vec<String> {
        self.ivars().0.borrow().as_ref().map(|(_, page)| page.pictures(NO_MAIL).to_vec()).unwrap_or_default()
    }
}

#[derive(Default)]
pub struct Changed(RefCell<Option<Box<dyn Fn(String)>>>);

define_class!(
    // SAFETY: NSTextView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSTextView))]
    #[name = "EmailCode"]
    #[ivars = Changed]
    pub struct Code;

    impl Code {
        #[unsafe(method(didChangeText))]
        fn did_change(&self) {
            // SAFETY: the method of the class above takes nothing.
            let () = unsafe { msg_send![super(self), didChangeText] };
            if let Some(then) = &*self.ivars().0.borrow() {
                then(self.string().to_string());
            }
        }
    }
);

impl Code {
    /// A field for HTML as it is, without the help that macOS gives to people who write sentences.
    pub fn new(mtm: MainThreadMarker, frame: NSRect, text: &str, then: impl Fn(String) + 'static) -> Retained<Self> {
        // SAFETY: the usual way to make a view.
        let code: Retained<Self> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(Changed::default())), initWithFrame: frame] };
        code.setRichText(false);
        code.setAllowsUndo(true);
        code.setDrawsBackground(false);
        code.setAutomaticQuoteSubstitutionEnabled(false);
        code.setAutomaticDashSubstitutionEnabled(false);
        code.setAutomaticTextReplacementEnabled(false);
        code.setAutomaticSpellingCorrectionEnabled(false);
        code.setContinuousSpellCheckingEnabled(false);
        code.setAutomaticLinkDetectionEnabled(false);
        // SAFETY: a plain call. The weight is a number of AppKit.
        code.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(12.0, 0.0)));
        code.setTextColor(Some(&NSColor::labelColor()));
        code.setString(&NSString::from_str(text));
        code.setAccessibilityLabel(Some(&NSString::from_str("HTML")));
        code.ivars().0.replace(Some(Box::new(then)));
        code
    }
}
