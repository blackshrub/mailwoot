//! A row in the look of paper: no lines between the rows, and the chosen one is a card of the same paper as the mail beside it.
use engine::heights::LINE;
use engine::{line, when};
use objc2_core_foundation::CGRect;
use objc2_foundation::NSPoint;

use super::{EDGE, FILE, GAP, Look, MORE, NAMES, RING, drafted};
use crate::draw::{Pen, rect, rgb};
use crate::files::Stage;
use crate::icons::of_file;

/// Where everything stands side by side, the first line is so much lower.
pub const LOWER: f64 = 4.0;
/// As round as the sheet with the mail.
const ROUND: f64 = 12.0;

/// There is no room under the picture of the sender.
fn is_low(wide: bool, height: f64) -> bool {
    wide || height < 76.0
}

/// Where the ring that picks a row takes the pointer.
pub fn ring(wide: bool, pictures: bool, height: f64) -> CGRect {
    let (x, across) = if pictures { (22.0, 38.0) } else { (4.0, 22.0) };
    let (top, high) = if wide { (4.0, 38.0) } else if pictures && is_low(wide, height) { (11.0, 38.0) } else if pictures { (49.0, 29.0) } else { (30.0, 28.0) };
    rect(x, top, across, high)
}

impl Look {
    pub(super) fn draw_card(&self, pen: &mut Pen) {
        let (mail, selected, over, t) = (&*self.line, self.selected || self.picked, self.over, self.theme.wear());
        let (wide, height) = (self.size.width, self.size.height);
        let (text, down) = (self.start(), if self.wide { LOWER } else { 0.0 });
        pen.fill(rect(0.0, 0.0, wide, height), &t.canvas);
        let ground = rect(EDGE, 2.0, wide - 2.0 * EDGE, height - 4.0);
        if selected {
            // A card of the same paper as the mail beside it. It lies flat while another part of the window has the keyboard.
            if self.keys {
                pen.shadowed(1.0, 3.0, &t.shade, || pen.round(ground, ROUND, &t.card));
            } else {
                pen.round(ground, ROUND, &t.card);
            }
            pen.border(ground, ROUND, &t.line);
        } else if over.is_some() {
            pen.round(ground, ROUND, &t.over);
        }
        let ringed = over.is_some() || self.picked;
        // In a low row the ring takes the place of the picture.
        let low = is_low(self.wide, height);
        let middle = if self.wide { 23.0 } else { 30.0 };
        if self.pictures && !(low && ringed) {
            let size = if self.wide { 28.0 } else { 36.0 };
            let disc = rect(40.0 - size / 2.0, middle - size / 2.0, size, size);
            if let Some(face) = &self.face {
                pen.face(face, disc, &t.line);
            } else {
                pen.gradient(disc, mail.colors.0, (mail.colors.1, 1.0), true, false, 1.0);
                pen.text(&t.initial, &t.on_accent, &mail.letter, 40.0 - t.initial.width(&mail.letter) / 2.0, disc.origin.y, disc.size.height, size);
            }
        }
        if ringed {
            let top = if self.wide || self.pictures && low { middle - 9.0 } else if self.pictures { 52.0 } else { 34.0 };
            let ring = rect(if self.pictures { 31.0 } else { 10.0 }, top, 18.0, 18.0);
            if self.picked {
                pen.disc(ring, &t.accent);
                pen.icon(&t.icons.check, ring.origin.x + 3.0, ring.origin.y + 3.0, 12.0, &t.on_accent);
            } else {
                if over == Some(RING) {
                    pen.disc(ring, &t.down);
                }
                pen.border(ring, 9.0, &t.grey);
            }
        }
        // What nobody has read yet, and what has a flag, shows at the very edge.
        if (mail.unread || mail.flagged) && (self.pictures || !self.wide || !ringed) {
            let y = if self.pictures || self.wide { middle } else { 19.0 };
            pen.disc(rect(EDGE + 3.0, y - 3.5, 7.0, 7.0), if mail.flagged { &t.flagged } else { &t.accent });
        }

        let mut right = wide - 2.0 * EDGE - 2.0;
        if let Some(color) = self.bar {
            pen.disc(rect(right - 6.0, 16.0 + down, 6.0, 6.0), &crate::draw::account(color, t.dark));
            right -= 12.0;
        }
        if mail.pinned && over.is_none() {
            right -= 16.0;
            pen.icon(&t.icons.pin, right, 11.0 + down, 15.0, &t.accent);
            right -= 6.0;
        }
        if over.is_some() {
            // The time gives way to the buttons.
            for (n, (deed, x)) in self.quick.iter().enumerate() {
                if over == Some(n) {
                    pen.disc(rect(x - 15.0, 4.0 + down, 30.0, 30.0), if self.down || selected { &t.down } else { &t.over });
                }
                pen.icon(deed.icon(mail.flags)(&t.icons), x - 9.0, 10.0 + down, 18.0, &t.grey);
                right = right.min(x - 20.0);
            }
        } else {
            right -= pen.text_right(&t.time, &t.grey, &when::in_list(mail.date, when::now()), right, 12.0 + down, 14.0) + 12.0;
        }
        let (mut x, end) = (text, right);
        if self.wide {
            right = right.min(text + NAMES);
        }
        let draft = drafted(mail).unwrap_or_default();
        for (text, font) in [(mail.count.as_str(), &t.side), (&*draft, &t.preview)] {
            right -= if text.is_empty() { 0.0 } else { font.width(text) + 4.0 };
        }
        x += pen.text(if mail.unread { &t.chosen } else { &t.name }, &t.text, &mail.names, x, 10.0 + down, 18.0, right - x);
        if !mail.count.is_empty() {
            x += 4.0 + pen.text(&t.side, &t.grey, &mail.count, x + 4.0, 10.0 + down, 18.0, 60.0);
        }
        if mail.draft {
            pen.text(&t.preview, if mail.leaves.is_some() && !mail.stuck { &t.accent } else { &t.draft }, &draft, x + 4.0, 10.0 + down, 18.0, 200.0);
        }

        // The subject has a line of its own, or it stands beside the names with the mail after it.
        let edge = wide - 2.0 * EDGE - 2.0;
        let (clip, text, y, right) = (!mail.files.is_empty(), if self.wide { text + NAMES + GAP } else { text }, if self.wide { 14.0 } else { 28.5 }, if self.wide { end } else { edge });
        pen.1.clone_from(&self.marks);
        let ahead = if mail.important { 22.0 } else { 0.0 };
        if mail.important {
            pen.icon(&t.icons.important, text - 1.0, y + 0.5, 18.0, &t.important);
        }
        let used = pen.text(if mail.unread { &t.chosen } else { &t.side }, &t.text, &mail.subject, text + ahead, y, 18.0, right - text - ahead - if clip { 24.0 } else { 0.0 });
        if clip {
            pen.icon(&t.icons.clip, right - 15.0, y + 1.5, 15.0, &t.grey);
        }
        if self.wide {
            let (x, end) = (text + ahead + used + 10.0, right - if clip { 24.0 } else { 0.0 });
            if end - x > 40.0 {
                pen.text(&t.preview, &t.grey, &mail.preview, x, y, 18.0, end - x);
            }
        } else if self.lines > 0 {
            pen.paragraph(&t.preview, &t.grey, &mail.preview, text, 47.0, LINE, right - text, self.lines.into());
        }
        let marks = std::mem::take(&mut pen.1);
        let files = self.files(t);
        if let Some((last, _)) = files.last().filter(|_| mail.filed > files.len()) {
            pen.text(&t.time, &t.grey, &format!("+{}", mail.filed - files.len()), last.origin.x + last.size.width + 8.0, last.origin.y + 3.0, 18.0, MORE);
        }
        for (n, (((area, name), card), stage)) in files.into_iter().zip(&mail.files).zip(&self.stages).enumerate() {
            let NSPoint { x, y } = area.origin;
            pen.round(area, 7.0, &t.over);
            if over == Some(FILE + n) {
                pen.round(area, 7.0, if self.down { &t.down } else { &t.over });
            }
            let (icon, color, _) = of_file(&line::kind(&card.name));
            match stage {
                Stage::Coming(percent) => pen.going(t, rect(x + 8.0, y + 5.5, 13.0, 13.0), *percent, &t.accent),
                Stage::Failed => pen.icon(&t.icons.warning, x + 7.0, y + 4.5, 15.0, &t.draft),
                _ => pen.icon(icon(&t.icons), x + 7.0, y + 4.5, 15.0, &rgb(color)),
            }
            pen.1.clone_from(&marks);
            pen.text(&t.time, &t.grey, &name, x + 26.0, y + 3.0, 18.0, area.size.width - 34.0);
            pen.1.clear();
        }
    }
}
