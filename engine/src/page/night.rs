//! Mails in a dark window. A light ground turns dark and what is written on it turns light. Where a mail brings a strong or a dark colour of
//! its own, such as a button, that part stays as it was sent, together with the words on it.
use super::layout::Rect;
use super::scene::{Role, Scene, What};
use super::style::Color;

/// How light the window behind the mail is.
const NIGHT: f32 = 0.235;
/// The paper that every mail lies on.
pub const PAPER: Color = [255, 255, 255, 255];

/// Light, and the two numbers of OKLab that make the colour.
fn lab(color: Color) -> [f32; 3] {
    let part = |at: usize| {
        let c = f32::from(color[at]) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (part(0), part(1), part(2));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn color([light, a, b]: [f32; 3], alpha: u8) -> Color {
    let l = (light + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (light - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (light - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let part = |c: f32| {
        let c = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.max(0.0).powf(1.0 / 2.4) - 0.055 };
        (c.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    [
        part(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s), part(-1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s),
        part(-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s), alpha,
    ]
}

/// A ground is turned when it is light and has little colour.
fn turns([light, a, b]: [f32; 3]) -> bool {
    light > 0.7 && a.hypot(b) < 0.1
}

pub fn ground(old: Color) -> Color {
    let [light, a, b] = lab(old);
    if turns([light, a, b]) { color([NIGHT + (1.0 - light) * 0.9, a * 0.6, b * 0.6], old[3]) } else { old }
}

/// The colour of words and lines that stood on this ground. `None` is a picture, which stays as it is.
pub fn letters(old: Color, on: Option<Color>) -> Color {
    let [light, a, b] = lab(old);
    // What was hard to see on the ground because it is as light, such as a hidden line, stays hard to see.
    match on.map(lab) {
        Some(on) if turns(on) && light > on[0] - 0.08 => ground(old),
        Some(on) if turns(on) => color([(1.0 - light * 0.45).min(0.97), a, b], old[3]),
        _ => old,
    }
}

/// The colour of a line on this ground. One without much colour stands out as much as before, however dark it was.
pub fn line(old: Color, on: Option<Color>) -> Color {
    let [light, a, b] = lab(old);
    match on.map(lab) {
        Some(on) if turns(on) && a.hypot(b) < 0.1 => color([(NIGHT + (1.0 - light) * 0.9).min(0.9), a * 0.6, b * 0.6], old[3]),
        Some(on) if turns(on) => color([light.max(0.45), a, b], old[3]),
        _ => old,
    }
}

/// A colour of the mail as a dark window shows it. `on` is the ground that it lies on.
pub fn shown(role: Role, color: Color, on: Option<Color>) -> Color {
    match role {
        Role::Ground => ground(color),
        Role::Frame => line(color, on),
        Role::Letter => letters(color, on),
    }
}

impl Scene {
    /// What lies behind each item that needs to know it, before anything is turned.
    pub fn grounds(&self) -> Vec<Option<Color>> {
        let mut laid: Vec<(&Rect, Option<Color>)> = vec![];
        self.items
            .iter()
            .map(|item| {
                let mut behind = Some(PAPER);
                if item.role != Role::Ground {
                    let area = &item.area;
                    // The middle of the letters, which stand in the lower part of their box.
                    let (x, y) = match &item.what {
                        What::Text(at) => (self.runs[*at as usize].x + self.runs[*at as usize].w / 2.0, self.runs[*at as usize].base - self.runs[*at as usize].size * 0.3),
                        // The middle of a frame is not on it.
                        What::Edge(thick, ..) => (area.x + thick / 2.0, area.y + area.h / 2.0),
                        What::Shape(..) => (area.x + 0.5, area.y + area.h / 2.0),
                        _ => (area.x + area.w / 2.0, area.y + area.h / 2.0),
                    };
                    let over = |area: &Rect| (area.x..area.x + area.w).contains(&x) && (area.y..area.y + area.h).contains(&y);
                    if let Some((_, color)) = laid.iter().rev().find(|(area, _)| over(area)) {
                        behind = *color;
                    }
                }
                match &item.what {
                    What::Fill(color) if color[3] > 127 && item.role == Role::Ground => laid.push((&item.area, Some(*color))),
                    What::Colors(_, stops) => laid.push((&item.area, stops.first().map(|(_, color)| *color))),
                    What::Picture(_) | What::Behind(..) => laid.push((&item.area, None)),
                    _ => {}
                }
                behind
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_paper_and_ink_and_leaves_strong_colours() {
        let light = |color: Color| lab(color)[0];
        let night = ground(PAPER);
        assert!((light(night) - NIGHT).abs() < 0.01 && night[0].abs_diff(night[2]) < 3, "{night:?}");
        let ink = letters([0, 0, 0, 255], Some(PAPER));
        assert!(ink[0] > 235, "{ink:?}");
        // Grey words and links can still be read.
        for old in [[121, 125, 128, 255], [18, 147, 253, 255], [0, 0, 238, 255], [200, 0, 0, 255]] {
            assert!(light(letters(old, Some(PAPER))) > light(night) + 0.4, "{old:?}");
        }
        // A blue button with white words, a dark footer and a yellow band stay.
        for old in [[18, 147, 253, 255], [30, 30, 30, 255], [255, 212, 26, 255]] {
            assert_eq!(ground(old), old);
            assert_eq!(letters(PAPER, Some(old)), PAPER);
        }
        assert_eq!(letters([1, 2, 3, 255], None), [1, 2, 3, 255]);
        // White on white was hidden and stays so.
        assert_eq!(letters(PAPER, Some(PAPER)), night);
    }
}
