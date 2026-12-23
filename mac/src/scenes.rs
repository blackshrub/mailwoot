//! Draws a page of the engine with Core Graphics, and finds text in it.
use std::f64::consts::PI;
use std::ptr::null_mut;

use engine::page::layout::Rect;
use engine::page::night;
use engine::page::scene::What;
use engine::page::style::Color;
use objc2_core_foundation::{CFRetained, CGPoint, CGRect};
use objc2_core_graphics::{CGColorSpace, CGContext, CGGradient, CGGradientDrawingOptions, CGImage};

use crate::draw::{Pen, rect, rgb, themed};
use crate::pages::Page;
use crate::pictures::Pictures;

/// A place in the text: a run, and a byte in it.
pub type Spot = (usize, usize);

fn moved(area: &Rect, x: f64, y: f64) -> CGRect {
    rect(x + f64::from(area.x), y + f64::from(area.y), f64::from(area.w), f64::from(area.h))
}

fn paint(to: &CGContext, color: Color) {
    let part = |at: usize| f64::from(color[at]) / 255.0;
    CGContext::set_rgb_fill_color(Some(to), part(0), part(1), part(2), part(3));
}

/// A rectangle whose corners are round, each as much as it wants. `inset` moves its sides inwards.
fn corners(to: &CGContext, area: CGRect, round: [f32; 4], inset: f64) {
    let (x, y) = (area.origin.x + inset, area.origin.y + inset);
    let (r, b) = (area.origin.x + area.size.width - inset, area.origin.y + area.size.height - inset);
    let [tl, tr, br, bl] = round.map(|one| (f64::from(one) - inset).max(0.0));
    CGContext::move_to_point(Some(to), x + tl, y);
    for (x1, y1, x2, y2, radius) in [(r, y, r, b, tr), (r, b, x, b, br), (x, b, x, y, bl), (x, y, r, y, tl)] {
        CGContext::add_arc_to_point(Some(to), x1, y1, x2, y2, radius);
    }
    CGContext::close_path(Some(to));
}

/// Core Graphics counts upwards, so a picture is turned over around its own middle.
fn image(to: &CGContext, picture: &CGImage, area: CGRect) {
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
    pictures: Vec<Option<CFRetained<CGImage>>>,
    dark: bool,
    night: bool,
}

impl Look {
    pub fn new(page: &Page, pictures: &Pictures, mail: u32) -> Self {
        let (dark, night) = themed(|t| (t.dark, t.dark && t.adapts));
        Self { pictures: page.pictures(mail).iter().map(|name| pictures.with(name, |picture| picture.image.clone())).collect(), dark, night }
    }
}

/// Draws what lies in `dirty`, with the page's corner at `x`, `y`. `found` are the places that a search has found, with the one that it stands at.
#[expect(clippy::too_many_arguments)]
pub fn draw(pen: &Pen, page: &Page, pictures: &Pictures, mail: u32, at: (f64, f64), dirty: CGRect, chosen: Option<(Spot, Spot)>, found: &[(Spot, Spot, bool)]) {
    draw_with(pen, page, &Look::new(page, pictures, mail), at, dirty, chosen, found);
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
    let ground = |color: Color| if night { night::ground(color) } else { color };
    for item in &scene.items {
        let area = moved(&item.area, x, y);
        if !meets(&area, &dirty) && !matches!(item.what, What::Cut | What::Uncut) {
            continue;
        }
        let square = item.round == [0.0; 4];
        match &item.what {
            What::Fill(color) => {
                paint(to, ground(*color));
                if square {
                    CGContext::fill_rect(Some(to), area);
                } else {
                    corners(to, area, item.round, 0.0);
                    CGContext::fill_path(Some(to));
                }
            }
            What::Edge(thick, color) => {
                let color = ground(*color);
                let part = |at: usize| f64::from(color[at]) / 255.0;
                CGContext::set_rgb_stroke_color(Some(to), part(0), part(1), part(2), part(3));
                CGContext::set_line_width(Some(to), f64::from(*thick));
                corners(to, area, item.round, f64::from(*thick) / 2.0);
                CGContext::stroke_path(Some(to));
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
                paint(to, if night { night::letters(run.color, page.grounds()[*at as usize]) } else { run.color });
                let (left, base) = (x + f64::from(run.x), y + f64::from(run.base));
                page.with_line(*at as usize, |line| {
                    CGContext::set_text_position(Some(to), left, base);
                    // SAFETY: only this thread draws in the context.
                    unsafe { line.draw(to) };
                });
                let thick = f64::from((run.size / 14.0).max(1.0).round());
                if run.under {
                    CGContext::fill_rect(Some(to), rect(left, base + f64::from((run.size * 0.11).round().max(1.0)), f64::from(run.w), thick));
                }
                if run.strike {
                    CGContext::fill_rect(Some(to), rect(left, base - f64::from((run.size * 0.3).round()), f64::from(run.w), thick));
                }
            }
            What::Picture(at) => {
                let Some(picture) = &look.pictures[*at as usize] else { continue };
                if square {
                    image(to, picture, area);
                    continue;
                }
                CGContext::save_g_state(Some(to));
                corners(to, area, item.round, 0.0);
                CGContext::clip(Some(to));
                image(to, picture, area);
                CGContext::restore_g_state(Some(to));
            }
            What::Behind(at, first, repeat) => {
                let Some(picture) = &look.pictures[*at as usize] else { continue };
                CGContext::save_g_state(Some(to));
                corners(to, area, item.round, 0.0);
                CGContext::clip(Some(to));
                behind(to, picture, area, first, *repeat, dirty);
                CGContext::restore_g_state(Some(to));
            }
            What::Colors(way, stops) => {
                CGContext::save_g_state(Some(to));
                corners(to, area, item.round, 0.0);
                CGContext::clip(Some(to));
                // One that has any strong colour stays as it is.
                let turned: Vec<_> = stops.iter().map(|(at, color)| (*at, ground(*color))).collect();
                colors(to, area, *way, if turned.iter().zip(stops).all(|(new, old)| new != old) { &turned } else { stops });
                CGContext::restore_g_state(Some(to));
            }
            What::Cut => {
                CGContext::save_g_state(Some(to));
                CGContext::clip_to_rect(Some(to), area);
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

/// The words of the link at this place, as far as they stand in one line.
pub fn said(page: &Page, x: f64, y: f64) -> Option<String> {
    let (x, y) = (x as f32, y as f32);
    let (area, _) = page.scene.links.iter().rev().find(|(area, _)| (area.x..area.x + area.w).contains(&x) && (area.y..area.y + area.h).contains(&y))?;
    let inside = |run: &&engine::page::scene::Run| run.base >= area.y && run.base <= area.y + area.h && run.x >= area.x - 1.0 && run.x + run.w <= area.x + area.w + 1.0;
    Some(page.scene.runs.iter().filter(inside).map(|run| &page.scene.text[run.text.0 as usize..run.text.1 as usize]).collect())
}
