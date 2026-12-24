//! Draws a page of the engine with Core Graphics, and finds text in it.
use std::f64::consts::PI;
use std::ptr::{null, null_mut};
use std::sync::Arc;

use engine::page::frame::{Round, SQUARE, Step, outline, pieces, shrunk, stripe, within};
use engine::page::layout::Rect;
use engine::page::night;
use engine::page::scene::{Shading, What};
use engine::page::style::Color;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGColor, CGColorSpace, CGContext, CGGradient, CGGradientDrawingOptions, CGImage};

use crate::draw::{Pen, rect, rgb, themed};
use crate::pages::Page;
use crate::pictures::Pictures;
use crate::spare::{Needed, Spare};

/// A place in the text: a run, and a byte in it.
pub type Spot = (usize, usize);

fn moved(area: &Rect, x: f64, y: f64) -> CGRect {
    rect(x + f64::from(area.x), y + f64::from(area.y), f64::from(area.w), f64::from(area.h))
}

fn paint(to: &CGContext, color: Color) {
    let part = |at: usize| f64::from(color[at]) / 255.0;
    CGContext::set_rgb_fill_color(Some(to), part(0), part(1), part(2), part(3));
}

fn ink(to: &CGContext, color: Color) {
    let part = |at: usize| f64::from(color[at]) / 255.0;
    CGContext::set_rgb_stroke_color(Some(to), part(0), part(1), part(2), part(3));
}

/// Adds an outline of the page to the path.
fn path(to: &CGContext, steps: &[Step], (x, y): (f64, f64)) {
    let to = Some(to);
    for step in steps {
        let at = |a: f32, b: f32| (x + f64::from(a), y + f64::from(b));
        match *step {
            Step::Move(a, b) => CGContext::move_to_point(to, at(a, b).0, at(a, b).1),
            Step::Line(a, b) => CGContext::add_line_to_point(to, at(a, b).0, at(a, b).1),
            Step::Curve([a, b, c, d, e, f]) => {
                let (one, two, end) = (at(a, b), at(c, d), at(e, f));
                CGContext::add_curve_to_point(to, one.0, one.1, two.0, two.1, end.0, end.1);
            }
            Step::Close => CGContext::close_path(to),
        }
    }
}

/// Adds a rectangle whose corners are round, each as much as it wants.
fn corners(to: &CGContext, area: &Rect, round: &Round, at: (f64, f64)) {
    let mut steps = Vec::with_capacity(10);
    outline(area, round, &mut steps);
    path(to, &steps, at);
}

/// How many dots of the screen a point has.
fn dots(to: &CGContext) -> f64 {
    let how = CGContext::ctm(Some(to));
    how.a.hypot(how.b)
}

/// The shadow of a box.
fn shade(to: &CGContext, page: &Page, one: &Shading, color: Color, area: &Rect, at: (f64, f64)) {
    CGContext::save_g_state(Some(to));
    corners(to, &one.hole, &one.hole_round, at);
    if !one.inside {
        path(to, &wider(area), at);
    }
    CGContext::eo_clip(Some(to));
    paint(to, color);
    let shade = one.shade.and_then(|at| Some((&page.scene.shades[at as usize], page.shades()[at as usize].as_ref()?)));
    if let Some((shade, mask)) = shade {
        let (wide, high) = (shade.wide as f64, shade.high as f64);
        for (from, part) in pieces(shade, &one.on).iter().filter(|(_, part)| part.w > 0.0 && part.h > 0.0) {
            let place = moved(part, at.0, at.1);
            let (across, down) = (f64::from(part.w / from.w), f64::from(part.h / from.h));
            CGContext::save_g_state(Some(to));
            CGContext::clip_to_rect(Some(to), place);
            // The whole mask lies so that this part of it falls on its place, and is turned over as a picture is.
            let (left, top) = (place.origin.x - f64::from(from.x) * across, place.origin.y - f64::from(from.y) * down);
            CGContext::translate_ctm(Some(to), left, top + high * down);
            CGContext::scale_ctm(Some(to), 1.0, -1.0);
            let whole = rect(0.0, 0.0, wide * across, high * down);
            CGContext::clip_to_mask(Some(to), whole, Some(&mask.0));
            CGContext::fill_rect(Some(to), whole);
            CGContext::restore_g_state(Some(to));
        }
        if one.inside {
            path(to, &wider(&one.hole), at);
            corners(to, &shrunk(&one.on, [-shade.out; 4]), &SQUARE, at);
            CGContext::eo_fill_path(Some(to));
        }
    } else {
        if one.on.w > 0.0 && one.on.h > 0.0 {
            corners(to, &one.on, &one.round, at);
        }
        if one.inside {
            path(to, &wider(&one.hole), at);
        }
        CGContext::eo_fill_path(Some(to));
    }
    CGContext::restore_g_state(Some(to));
}

/// A rectangle a little larger than this one.
fn wider(area: &Rect) -> Vec<Step> {
    let mut steps = vec![];
    outline(&shrunk(area, [-9.0; 4]), &SQUARE, &mut steps);
    steps
}

/// Core Graphics counts upwards, so a picture is turned over around its own middle.
pub fn image(to: &CGContext, picture: &CGImage, area: CGRect) {
    CGContext::save_g_state(Some(to));
    CGContext::translate_ctm(Some(to), area.origin.x, area.origin.y + area.size.height);
    CGContext::scale_ctm(Some(to), 1.0, -1.0);
    CGContext::draw_image(Some(to), rect(0.0, 0.0, area.size.width, area.size.height), Some(picture));
    CGContext::restore_g_state(Some(to));
}

fn colors(to: &CGContext, area: CGRect, way: f32, stops: &[(f32, Color)]) {
    let parts: Vec<f64> = stops.iter().flat_map(|(_, color)| color.map(|part| f64::from(part) / 255.0)).collect();
    let places: Vec<f64> = stops.iter().map(|(at, _)| f64::from(*at)).collect();
    // SAFETY: four parts and one place for each colour.
    let gradient = CGColorSpace::new_device_rgb().and_then(|space| unsafe { CGGradient::with_color_components(Some(&space), parts.as_ptr(), places.as_ptr(), places.len()) });
    // The line runs through the middle and is just long enough for both corners, as CSS wants it.
    let (sin, cos) = (f64::from(way) * PI / 180.0).sin_cos();
    let half = ((area.size.width * sin).abs() + (area.size.height * cos).abs()) / 2.0;
    let (x, y) = (area.origin.x + area.size.width / 2.0, area.origin.y + area.size.height / 2.0);
    let both = CGGradientDrawingOptions::DrawsBeforeStartLocation | CGGradientDrawingOptions::DrawsAfterEndLocation;
    CGContext::draw_linear_gradient(
        Some(to), gradient.as_deref(), CGPoint::new(x - sin * half, y + cos * half), CGPoint::new(x + sin * half, y - cos * half), both,
    );
}

fn meets(a: &CGRect, b: &CGRect) -> bool {
    a.origin.y < b.origin.y + b.size.height && a.origin.y + a.size.height > b.origin.y
}

/// What a page needs of the window to be drawn. With it any thread can do that.
pub struct Look {
    pictures: Vec<Option<Spare>>,
    dark: bool,
    night: bool,
}

impl Look {
    pub fn new(page: &Page, pictures: &Pictures, mail: u32) -> Self {
        let (dark, night) = themed(|t| (t.dark, t.dark && t.adapts));
        Self { pictures: page.pictures(mail).iter().map(|name| pictures.with(name, |picture| picture.image.clone())).collect(), dark, night }
    }

    /// One that macOS has taken in the meantime is missing for a moment, until it is fetched again.
    fn picture(&self, at: u32) -> Option<Needed<'_>> {
        let picture = self.pictures[at as usize].as_ref()?;
        picture.need().or_else(|| {
            crate::reader::lost();
            None
        })
    }
}

/// Draws what lies in `dirty`, with the page's corner at `x`, `y`. `found` are the places that a search has found, with the one that it stands at.
#[expect(clippy::too_many_arguments)]
pub fn draw(pen: &Pen, page: &Arc<Page>, pictures: &Pictures, mail: u32, at: (f64, f64), dirty: CGRect, chosen: Option<(Spot, Spot)>, found: &[(Spot, Spot, bool)]) {
    let look = Look::new(page, pictures, mail);
    if pen.notes() {
        // The ground of a mail that keeps its colours reaches a little over its text.
        let area = rect(at.0 - 12.0, at.1 - 12.0, f64::from(page.scene.width) + 24.0, f64::from(page.scene.height) + 24.0);
        let page = page.clone();
        pen.later(area, || Box::new(move |pen, dirty| draw_with(pen, &page, &look, at, dirty, None, &[])));
        return;
    }
    draw_with(pen, page, &look, at, dirty, chosen, found);
}

/// The same with a look from before. Only the thread of the window may have something chosen or found.
pub fn draw_with(pen: &Pen, page: &Page, look: &Look, (x, y): (f64, f64), dirty: CGRect, chosen: Option<(Spot, Spot)>, found: &[(Spot, Spot, bool)]) {
    let to = &*pen.0;
    let scene = &page.scene;
    let (dark, night) = (look.dark, look.night);
    if dark && !night {
        // A mail that keeps its colours needs the white paper that they were chosen for.
        pen.round(rect(x - 12.0, y - 12.0, f64::from(scene.width) + 24.0, f64::from(scene.height) + 24.0), 8.0, &rgb(0xffffff));
    }
    for (n, item) in scene.items.iter().enumerate() {
        let area = moved(&item.area, x, y);
        if !meets(&area, &dirty) && !matches!(item.what, What::Cut | What::Uncut) {
            continue;
        }
        let square = item.round == SQUARE;
        let shown = |color: Color| if night { night::shown(item.role, color, page.grounds()[n]) } else { color };
        match &item.what {
            What::Fill(color) => {
                paint(to, shown(*color));
                if square {
                    CGContext::fill_rect(Some(to), area);
                } else {
                    corners(to, &item.area, &item.round, (x, y));
                    CGContext::fill_path(Some(to));
                }
            }
            What::Edge(thick, color, gaps) => {
                ink(to, shown(*color));
                CGContext::set_line_width(Some(to), f64::from(*thick));
                if let Some(gaps) = gaps {
                    // SAFETY: two numbers, which are copied.
                    unsafe { CGContext::set_line_dash(Some(to), 0.0, gaps.map(f64::from).as_ptr(), 2) };
                }
                let half = [*thick / 2.0; 4];
                corners(to, &shrunk(&item.area, half), &within(&item.round, half), (x, y));
                CGContext::stroke_path(Some(to));
                if gaps.is_some() {
                    // SAFETY: none at all makes the line whole again.
                    unsafe { CGContext::set_line_dash(Some(to), 0.0, null(), 0) };
                }
            }
            What::Shape(color, steps) => {
                paint(to, shown(*color));
                path(to, steps, (x, y));
                CGContext::eo_fill_path(Some(to));
            }
            What::Dashes(color, step, phase) => {
                paint(to, shown(*color));
                let (level, step) = (area.size.width >= area.size.height, f64::from(*step));
                let long = if level { area.size.width } else { area.size.height };
                let mut from = -f64::from(*phase);
                while from < long {
                    let (a, b) = (from.max(0.0), (from + step).min(long));
                    if b > a {
                        CGContext::fill_rect(Some(to), if level { rect(area.origin.x + a, area.origin.y, b - a, area.size.height) } else { rect(area.origin.x, area.origin.y + a, area.size.width, b - a) });
                    }
                    from += 2.0 * step;
                }
            }
            What::Stripe(color, how, holes) => {
                paint(to, shown(*color));
                stripe(&item.area, *how, holes, dots(to) as f32, |one| CGContext::fill_rect(Some(to), moved(&one, x, y)));
            }
            What::Shade(one) => shade(to, page, one, shown(one.color), &item.area, (x, y)),
            What::Glow(at, color, [right, down, blur]) => {
                let run = &scene.runs[*at as usize];
                let color = shown(*color).map(|part| f64::from(part) / 255.0);
                let scale = dots(to);
                // The letters themselves stand far outside, and only what they throw falls on the page. Core Graphics counts that in dots and upwards.
                let far = f64::from(scene.width) + area.size.width + 100.0;
                CGContext::save_g_state(Some(to));
                CGContext::clip_to_rect(Some(to), area);
                CGContext::set_shadow_with_color(
                    Some(to), CGSize::new((far + f64::from(*right)) * scale, -f64::from(*down) * scale), f64::from(*blur) * scale,
                    Some(&CGColor::new_srgb(color[0], color[1], color[2], color[3])),
                );
                paint(to, [0, 0, 0, 255]);
                page.with_line(*at as usize, |line| {
                    CGContext::set_text_position(Some(to), x + f64::from(run.x) - far, y + f64::from(run.base));
                    // SAFETY: only this thread draws in the context.
                    unsafe { line.draw(to) };
                });
                CGContext::restore_g_state(Some(to));
            }
            What::Text(at) => {
                let run = &scene.runs[*at as usize];
                if let Some(area) = chosen.and_then(|(from, till)| marked(page, *at as usize, from, till)) {
                    themed(|t| pen.fill(rect(x + area.origin.x, y + area.origin.y, area.size.width, area.size.height), &t.chosen_text));
                }
                for (from, till, here) in found {
                    if let Some(area) = marked(page, *at as usize, *from, *till) {
                        themed(|t| pen.round(rect(x + area.origin.x - 1.0, y + area.origin.y, area.size.width + 2.0, area.size.height), 2.0, if *here { &t.flagged } else { &t.mark }));
                    }
                }
                paint(to, shown(run.color));
                let (left, base) = (x + f64::from(run.x), y + f64::from(run.base));
                page.with_line(*at as usize, |line| {
                    CGContext::set_text_position(Some(to), left, base);
                    // SAFETY: only this thread draws in the context.
                    unsafe { line.draw(to) };
                });
            }
            What::Picture(at) => {
                let Some(picture) = look.picture(*at) else { continue };
                if square {
                    image(to, &picture, area);
                    continue;
                }
                CGContext::save_g_state(Some(to));
                corners(to, &item.area, &item.round, (x, y));
                CGContext::clip(Some(to));
                image(to, &picture, area);
                CGContext::restore_g_state(Some(to));
            }
            What::Behind(at, first, repeat) => {
                let Some(picture) = look.picture(*at) else { continue };
                CGContext::save_g_state(Some(to));
                corners(to, &item.area, &item.round, (x, y));
                CGContext::clip(Some(to));
                behind(to, &picture, area, first, *repeat, dirty);
                CGContext::restore_g_state(Some(to));
            }
            What::Colors(way, stops) => {
                CGContext::save_g_state(Some(to));
                corners(to, &item.area, &item.round, (x, y));
                CGContext::clip(Some(to));
                // One that has any strong colour stays as it is.
                let turned: Vec<_> = stops.iter().map(|(at, color)| (*at, shown(*color))).collect();
                colors(to, area, *way, if turned.iter().zip(stops).all(|(new, old)| new != old) { &turned } else { stops });
                CGContext::restore_g_state(Some(to));
            }
            What::Cut => {
                CGContext::save_g_state(Some(to));
                if square {
                    CGContext::clip_to_rect(Some(to), area);
                } else {
                    corners(to, &item.area, &item.round, (x, y));
                    CGContext::clip(Some(to));
                }
            }
            What::Uncut => CGContext::restore_g_state(Some(to)),
        }
    }
}

fn behind(to: &CGContext, picture: &CGImage, area: CGRect, first: &Rect, repeat: (bool, bool), dirty: CGRect) {
    let (w, h) = (f64::from(first.w), f64::from(first.h));
    let (x, y) = (area.origin.x + f64::from(first.x), area.origin.y + f64::from(first.y));
    // From the first one that is still seen to the last one.
    let line = |on: bool, at: f64, size: f64, from: f64, till: f64| {
        if !on {
            return (at, 1);
        }
        let start = at + ((from - at) / size).floor() * size;
        (start, (((till - start) / size).ceil().max(0.0) as usize).min(4000))
    };
    let (left, across) = line(repeat.0, x, w, area.origin.x, area.origin.x + area.size.width);
    let top = dirty.origin.y.max(area.origin.y);
    let (top, down) = line(repeat.1, y, h, top, (dirty.origin.y + dirty.size.height).min(area.origin.y + area.size.height));
    if across * down > 1 && w <= 4.0 && h <= 4.0 {
        // So many tiny ones are drawn by Core Graphics itself.
        CGContext::translate_ctm(Some(to), 0.0, y + h);
        CGContext::scale_ctm(Some(to), 1.0, -1.0);
        return CGContext::draw_tiled_image(Some(to), rect(x, 0.0, w, h), Some(picture));
    }
    for row in 0..down {
        for column in 0..across {
            image(to, picture, rect(left + column as f64 * w, top + row as f64 * h, w, h));
        }
    }
}

/// Where in its run a byte stands, in points from the left of the page.
fn left(page: &Page, run: usize, byte: usize) -> f64 {
    let (one, words) = (&page.scene.runs[run], page.scene.words(run));
    let unit = words.get(..byte).unwrap_or(words).encode_utf16().count() as isize;
    // SAFETY: the line is valid, and null means that the second offset is not wanted.
    f64::from(one.x) + page.with_line(run, |line| unsafe { line.offset_for_string_index(unit, null_mut()) }).unwrap_or(0.0)
}

/// The box behind the chosen part of a run.
fn marked(page: &Page, run: usize, from: Spot, till: Spot) -> Option<CGRect> {
    if !(from.0..=till.0).contains(&run) {
        return None;
    }
    let one = &page.scene.runs[run];
    let start = if run == from.0 { left(page, run, from.1) } else { f64::from(one.x) };
    let end = if run == till.0 { left(page, run, till.1) } else { f64::from(one.x + one.w) };
    (end > start).then(|| rect(start, f64::from(one.base - one.size), end - start, f64::from(one.size) * 1.3))
}

/// The place in the text that is nearest to a point of the page, and whether the point is on text.
pub fn nearest(page: &Page, x: f64, y: f64) -> Option<(Spot, bool)> {
    let far = |at: usize| {
        let run = &page.scene.runs[at];
        let (top, bottom) = (f64::from(run.base - run.size), f64::from(run.base + run.size * 0.3));
        let (l, r) = (f64::from(run.x), f64::from(run.x + run.w));
        ((top - y).max(y - bottom).max(0.0), (l - x).max(x - r).max(0.0))
    };
    let (run, (down, aside)) = (0..page.scene.runs.len()).map(|at| (at, far(at))).min_by(|(_, a), (_, b)| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))?;
    let words = page.scene.words(run);
    // SAFETY: the line is valid.
    let unit = page.with_line(run, |line| unsafe { line.string_index_for_position(CGPoint::new(x - f64::from(page.scene.runs[run].x), 0.0)) }).unwrap_or(0).max(0) as usize;
    let mut units = 0;
    let byte = words.char_indices().find(|(_, c)| {
        let here = units >= unit;
        units += c.len_utf16();
        here
    }).map_or(words.len(), |(at, _)| at);
    Some(((run, byte), down == 0.0 && aside == 0.0))
}

/// The word around a place, or the whole paragraph.
pub fn around(page: &Page, (run, byte): Spot, paragraph: bool) -> (Spot, Spot) {
    let scene = &page.scene;
    if paragraph {
        let block = scene.runs[run].block;
        let first = (0..run).rev().take_while(|at| scene.runs[*at].block == block).last().unwrap_or(run);
        let last = (run..scene.runs.len()).take_while(|at| scene.runs[*at].block == block).last().unwrap_or(run);
        return ((first, 0), (last, scene.words(last).len()));
    }
    let words = scene.words(run);
    let whole = |c: char| c.is_alphanumeric() || matches!(c, '_' | '\'' | '’');
    let byte = byte.min(words.len());
    let from = words[..byte].char_indices().rev().take_while(|(_, c)| whole(*c)).last().map_or(byte, |(at, _)| at);
    let till = words[byte..].char_indices().take_while(|(_, c)| whole(*c)).last().map_or(byte, |(at, c)| byte + at + c.len_utf8());
    ((run, from), (run, till))
}

/// The address behind a point of the page.
pub fn link(page: &Page, x: f64, y: f64) -> Option<&str> {
    let (x, y) = (x as f32, y as f32);
    let (_, at) = page.scene.links.iter().rev().find(|(area, _)| (area.x..area.x + area.w).contains(&x) && (area.y..area.y + area.h).contains(&y))?;
    Some(&page.scene.addresses[*at as usize])
}

/// The pictures that nothing cuts off or rounds: their number among all items, which picture it is, and where.
pub fn free(page: &Page) -> Vec<(usize, usize, CGRect)> {
    let (mut cuts, mut free) = (0, vec![]);
    for (n, item) in page.scene.items.iter().enumerate() {
        match item.what {
            What::Cut => cuts += 1,
            What::Uncut => cuts -= 1,
            What::Picture(at) if cuts == 0 && item.round == SQUARE => {
                free.push((n, at as usize, rect(item.area.x.into(), item.area.y.into(), item.area.w.into(), item.area.h.into())));
            }
            _ => {}
        }
    }
    free
}

/// Which picture of the mail is at this place.
pub fn picture(page: &Page, x: f64, y: f64) -> Option<usize> {
    let (x, y) = (x as f32, y as f32);
    page.scene.items.iter().rev().find_map(|item| match item.what {
        What::Picture(at) if (item.area.x..item.area.x + item.area.w).contains(&x) && (item.area.y..item.area.y + item.area.h).contains(&y) => Some(at as usize),
        _ => None,
    })
}

/// The words of the link at this place, as far as they stand in one line.
pub fn said(page: &Page, x: f64, y: f64) -> Option<String> {
    let (x, y) = (x as f32, y as f32);
    let (area, _) = page.scene.links.iter().rev().find(|(area, _)| (area.x..area.x + area.w).contains(&x) && (area.y..area.y + area.h).contains(&y))?;
    let inside = |run: &&engine::page::scene::Run| run.base >= area.y && run.base <= area.y + area.h && run.x >= area.x - 1.0 && run.x + run.w <= area.x + area.w + 1.0;
    Some(page.scene.runs.iter().filter(inside).map(|run| &page.scene.text[run.text.0 as usize..run.text.1 as usize]).collect())
}
