//! Lays out the HTML of a mail without a browser: reads it, gives every element its style and place, and leaves the drawing to the app.
//! What it does not know (grid, animations, right to left text and the like) it reports, so that a browser can show that mail instead.
#![forbid(unsafe_code)]
pub mod html;
pub mod layout;
pub mod style;
pub mod text;

use layout::Page;
use text::Fonts;

/// Reads a mail and lays it out `width` wide. `then` gets the page, its height, and whether a browser would show it better.
pub fn open<T>(html: &str, width: f32, fonts: &mut Fonts, then: impl FnOnce(&mut Page, f32, bool) -> T) -> T {
    let mut dom = html::parse(html);
    let mut sheet = style::Sheet::read(&dom.css, width);
    let mut styles = style::styles(&dom, &mut sheet, width);
    style::complete(&mut dom, &mut styles);
    let mut page = Page::new(&dom, styles, fonts);
    let height = page.run(width);
    then(&mut page, height, sheet.unsure)
}

#[cfg(test)]
mod tests {
    use super::*;
    use html::Tag;
    use layout::Rect;

    /// Letters that are all half as wide as they are high.
    struct Plain;
    impl text::Shape for Plain {
        fn line(&self, _: usize) -> text::Line {
            text::Line { upem: 1000.0, up: 800.0, down: 200.0, gap: 0.0, x: 500.0 }
        }
        fn width(&mut self, _: usize, text: &str) -> f32 {
            text.chars().count() as f32 * 500.0
        }
    }

    const NEW: &str = "<!doctype html><body style='margin:0;font-size:20px'>";
    const OLD: &str =
        "<!doctype html public '-//w3c//dtd xhtml 1.0 transitional//en' 'http://www.w3.org/tr/xhtml1/dtd/xhtml1-transitional.dtd'><body style='margin:0;font-size:20px'>";

    /// The height of the mail, whether it is unsure, and the boxes of all elements of a kind.
    fn boxes(html: &str, width: f32, tag: Tag) -> (f32, bool, Vec<Rect>) {
        let mut fonts = Fonts::new(Box::new(Plain));
        open(html, width, &mut fonts, |page, height, unsure| {
            let all = (0..page.d.nodes.len()).filter(|n| page.d.nodes[*n].tag == tag && page.d.nodes[*n].attrs != (0, 0));
            (height, unsure, all.map(|n| page.r[n]).collect())
        })
    }

    #[test]
    fn text_breaks_between_words_and_margins_join() {
        // Ten letters fit in 100 px.
        assert_eq!(boxes(&format!("{NEW}<div class=a>empat enam satu</div>"), 100.0, Tag::Div).2[0].h, 40.0);
        let (height, ..) = boxes(&format!("{NEW}<div style='margin:10px 0'>a</div><div style='margin:30px 0'>b</div>"), 100.0, Tag::Div);
        assert_eq!(height, 10.0 + 20.0 + 30.0 + 20.0 + 30.0);
    }

    #[test]
    fn columns_share_a_table_as_in_browsers() {
        let (_, _, cells) =
            boxes(&format!("{NEW}<table width=300 cellspacing=0 cellpadding=0><tr><td width=100>a<td width='50%'>b<td class=x>c</table>"), 700.0, Tag::Td);
        assert_eq!(cells.iter().map(|c| c.w.round()).collect::<Vec<_>>(), [100.0, 150.0, 50.0]);
        // A cell that is shown as a block, as many mails do for phones, still has a place in its row.
        let (_, _, cells) = boxes(
            &format!("{NEW}<table width=300 cellspacing=0 cellpadding=0><tr><td class=x style='display:block;max-width:100px;margin:0 auto'>a</table>"),
            700.0,
            Tag::Td,
        );
        assert_eq!((cells[0].x, cells[0].w), (100.0, 100.0));
    }

    #[test]
    fn a_line_with_only_a_picture_is_as_high_as_the_picture_in_old_mails() {
        let picture = "<img width=50 height=60>";
        let height = |start: &str, inside: &str| boxes(&format!("{start}<table cellspacing=0 cellpadding=0><tr><td class=x>{inside}</table>"), 700.0, Tag::Td).2[0].h;
        assert_eq!((height(OLD, picture), height(NEW, picture)), (60.0, 64.0));
        assert_eq!(height(OLD, &format!("{picture} {picture}")), 64.0);
    }

    #[test]
    fn what_only_a_browser_can_do_is_reported() {
        assert!(!boxes(&format!("{NEW}<div style='color:red'>a</div>"), 100.0, Tag::Div).1);
        assert!(boxes(&format!("{NEW}<div style='display:grid'>a</div>"), 100.0, Tag::Div).1);
    }

    #[test]
    fn nesting_without_end_does_no_harm() {
        for one in ["<div>x", "<table><tr><td>x", "<b>x", "<div style='float:left'>x", "<div style='display:flex'>x"] {
            assert!(boxes(&one.repeat(3_000), 300.0, Tag::P).0 > 0.0);
        }
    }
}
