//! A conversation on paper or in a PDF. Our page engine lays the mails out again for the width of the sheet.
use std::sync::Arc;

use block2::RcBlock;
use engine::page::layout::Sizes;
use engine::page::scene::Scene;
use engine::page::text::Fonts;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSPrintInfo, NSPrintJobSavingURL, NSPrintOperation, NSPrintSaveJob, NSSavePanel, NSView};
use objc2_foundation::{NSRange, NSRect, NSString};

use crate::draw::{Pen, Theme, on_paper, rect, themed};
use crate::letters::Letters;
use crate::mails::{Letter, Talk};
use crate::pages::Page;
use crate::paper::BASE;
use crate::{scenes, settings, with_mails, with_window};

/// From the top of a mail to its text, without the lines of the people whom it went to.
const HEAD: f64 = 38.0;

pub struct State {
    talk: Talk,
    pages: Vec<Arc<Page>>,
    /// Where each mail begins, and what stands between that and its text.
    tops: Vec<f64>,
    heads: Vec<f64>,
    subject: f64,
}

define_class!(
    // SAFETY: NSView may be subclassed, and only methods meant for it are overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailSheetOfPaper"]
    #[ivars = State]
    struct Sheet;

    impl Sheet {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            let Some(pen) = Pen::current() else { return };
            // Paper is white, whatever the window looks like.
            on_paper(|| self.paint(&pen, dirty));
        }

        /// No line of text is cut in two at the end of a sheet.
        #[unsafe(method(adjustPageHeightNew:top:bottom:limit:))]
        fn adjust(&self, new: *mut f64, top: f64, bottom: f64, _limit: f64) {
            let state = self.ivars();
            let mut end = bottom;
            for (page, start) in state.pages.iter().zip(state.tops.iter().zip(&state.heads).map(|(top, head)| top + head)) {
                for run in &page.scene.runs {
                    let base = start + f64::from(run.base);
                    let (above, below) = (base - f64::from(run.size) * 1.1, base + f64::from(run.size) * 0.4);
                    if above < end && below > end {
                        end = end.min(above);
                    }
                }
            }
            // SAFETY: AppKit gives a place for the number. A line that is higher than half a sheet is cut after all.
            unsafe { *new = if end > top + (bottom - top) / 2.0 { end } else { bottom } };
        }

        #[unsafe(method(knowsPageRange:))]
        fn knows(&self, _range: *mut NSRange) -> bool {
            false
        }
    }
);

impl Sheet {
    fn paint(&self, pen: &Pen, dirty: NSRect) {
        let (state, wide) = (self.ivars(), self.bounds().size.width);
        themed(|t| {
            pen.paragraph(&t.subject, &t.text, &state.talk.subject, 0.0, 0.0, 22.0, wide, 6);
            pen.fill(rect(0.0, state.subject - 12.0, wide, 1.0), &t.line);
            for (((letter, page), top), head) in state.talk.mails.iter().zip(&state.pages).zip(&state.tops).zip(&state.heads) {
                let time = pen.text_right(&t.note, &t.grey, &letter.time, wide, *top, 20.0);
                let name = pen.text(&t.strong, &t.text, &letter.from, 0.0, *top, 20.0, wide - time - 16.0);
                pen.text(&t.note, &t.grey, &letter.address, name + 8.0, *top, 20.0, (wide - time - name - 24.0).max(0.0));
                let mut line = top + 20.0;
                for (row, count) in people(t, letter, wide) {
                    pen.paragraph(&t.note, &t.grey, &row, 0.0, line, 20.0, wide, count);
                    line += 20.0 * count as f64;
                }
                with_window(|w| {
                    w.reader.pictures.keep(page.pictures(letter.id));
                    scenes::draw(pen, page, &w.reader.pictures, letter.id, (0.0, top + head), dirty, None, &[]);
                });
            }
        });
    }
}

/// To, Cc and the others with their addresses, and how many lines each takes. Whoever wrote to hundreds does not want sheets full of them.
fn people(t: &Theme, letter: &Letter, wide: f64) -> Vec<(String, usize)> {
    letter.crowd.lines().into_iter().map(|row| {
        let count = Pen::lines(&t.note, &row, wide).clamp(1, 6);
        (row, count)
    }).collect()
}

/// Everything laid out for sheets of this width.
fn sheet(mtm: MainThreadMarker, mail: u32, wide: f64) -> Option<Retained<Sheet>> {
    let (mut talk, mut bodies) = (Talk::default(), vec![]);
    with_mails(|mails| {
        talk = mails.talk(mail, false);
        bodies = talk.mails.iter().map(|letter| mails.body(letter.id)).collect();
    });
    if talk.mails.is_empty() {
        return None;
    }
    let mut fonts = Fonts::new(Box::new(Letters::default()));
    let subject = 22.0 * themed(|t| Pen::lines(&t.subject, &talk.subject, wide)) as f64 + 24.0;
    let (mut top, mut tops, mut heads, mut pages) = (subject, vec![], vec![], vec![]);
    for (letter, body) in talk.mails.iter().zip(bodies) {
        let html = format!("<!doctype html>{BASE}{body}");
        let mut scene = Scene::new(&html, wide as f32, &mut fonts, &Sizes::default());
        if !scene.pictures.is_empty() {
            let outside = letter.outside && settings::with(|settings| settings.autoload_images);
            // What was on the screen is here already. The rest is not waited for.
            with_window(|w| {
                w.reader.pictures.fetch(letter.id, &scene.pictures, outside);
                scene = Scene::new(&html, wide as f32, &mut fonts, &w.reader.pictures.sizes(letter.id, &scene.pictures));
            });
        }
        tops.push(top);
        let head = HEAD + 20.0 * themed(|t| people(t, letter, wide)).iter().map(|row| row.1).sum::<usize>() as f64;
        heads.push(head);
        top += head + f64::from(scene.height) + 36.0;
        pages.push(Arc::new(Page::new(scene)));
    }
    // SAFETY: the usual way to make a view.
    Some(unsafe { msg_send![super(Sheet::alloc(mtm).set_ivars(State { talk, pages, tops, heads, subject })), initWithFrame: rect(0.0, 0.0, wide, top)] })
}

fn job(mtm: MainThreadMarker, mail: u32, info: &NSPrintInfo) -> Option<Retained<NSPrintOperation>> {
    info.setTopMargin(42.0);
    info.setBottomMargin(42.0);
    info.setLeftMargin(42.0);
    info.setRightMargin(42.0);
    info.setVerticallyCentered(false);
    info.setHorizontallyCentered(false);
    let sheet = sheet(mtm, mail, info.paperSize().width - 84.0)?;
    let job = NSPrintOperation::printOperationWithView_printInfo(&sheet, info);
    job.setJobTitle(Some(&NSString::from_str(&sheet.ivars().talk.subject)));
    Some(job)
}

pub fn paper(mail: u32) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(job) = job(mtm, mail, &NSPrintInfo::sharedPrintInfo()) else { return };
    let Some(window) = objc2_app_kit::NSApplication::sharedApplication(mtm).keyWindow() else { return };
    // SAFETY: nobody is told about the end, so the selector and the object are none.
    unsafe { job.runOperationModalForWindow_delegate_didRunSelector_contextInfo(&window, None, None, std::ptr::null_mut()) };
}

pub fn pdf(mail: u32) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let mut name = String::new();
    with_mails(|mails| name = mails.brief(mail).map(|(_, subject, _)| subject).unwrap_or_default());
    let name: String = name.chars().map(|c| if "/:\\".contains(c) || c.is_control() { '-' } else { c }).take(120).collect();
    let panel = NSSavePanel::savePanel(mtm);
    panel.setNameFieldStringValue(&NSString::from_str(&format!("{}.pdf", if name.trim().is_empty() { "Mail" } else { name.trim() })));
    let chosen = panel.clone();
    let done = RcBlock::new(move |button: NSModalResponse| {
        let Some(url) = chosen.URL().filter(|_| button == NSModalResponseOK) else { return };
        let info = NSPrintInfo::new();
        // SAFETY: the keys are the ones that AppKit exports, with the types that they ask for.
        unsafe {
            info.setJobDisposition(NSPrintSaveJob);
            let about = info.dictionary();
            let () = msg_send![&about, setObject: &*url, forKey: NSPrintJobSavingURL];
        }
        let Some(job) = job(mtm, mail, &info) else { return };
        job.setShowsPrintPanel(false);
        job.setShowsProgressPanel(false);
        if job.runOperation() {
            crate::toast::show("Saved the PDF", Some(("Show", Box::new(move || {
                let all = objc2_foundation::NSArray::from_retained_slice(std::slice::from_ref(&url));
                objc2_app_kit::NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&all);
            }))), 6.0);
        } else {
            crate::say("The PDF could not be saved", "macOS could not write the file there. Choose another folder.", None);
        }
    });
    with_window(|w| panel.beginSheetModalForWindow_completionHandler(&w.window, &done));
}

