//! Our engine in the race of `race`: `cargo run --release -p race -- <mails> <width|heavy> <pictures> <fonts>`.
use anyrender::{AntiAliasing, Glyph, ImageRenderer, PaintScene};
use harfrust::{FontRef, ShaperData, UnicodeBuffer};
use engine::page::html::{NONE, Tag};
use engine::page::layout::{Rect, Sizes};
use engine::page::frame::{Round, SQUARE, Shade, Step, outline, pieces, stripe};
use engine::page::scene::{Scene, What};
use engine::page::style::Color as C;
use engine::page::{open, text};
use kurbo::{Affine, BezPath, Rect as R, Shape as _, Vec2};
use peniko::{Blob, Color, Fill, FontData, ImageAlphaType, ImageBrush, ImageData, ImageFormat};
use std::collections::HashMap;
use std::time::Instant;
use std::{cell::RefCell, rc::Rc};
/// The same letters for every engine, shaped as they do it.
struct Face {
    data: &'static [u8],
    shaper: ShaperData,
    line: text::Line,
    font: FontData,
}
struct Set {
    faces: Vec<Face>,
    /// Which of `faces` each number of the engine means.
    known: Vec<usize>,
    buffer: Option<UnicodeBuffer>,
}
#[derive(Clone)]
struct Letters(Rc<RefCell<Set>>);
impl Letters {
    fn load(dir: &str) -> Letters {
        use skrifa::MetadataProvider;
        let mut faces = vec![];
        for f in ["Sans", "Serif", "Mono"] {
            for s in ["Regular", "Bold", "Italic", "BoldItalic"] {
                // Read from the file where it is needed, as the other engines do.
                // SAFETY: nothing changes the letters during a race.
                let data: &'static [u8] = Box::leak(Box::new(unsafe { memmap2::Mmap::map(&std::fs::File::open(format!("{dir}/Liberation{f}-{s}.ttf")).unwrap()).unwrap() }));
                let font = FontRef::new(data).unwrap();
                let m = skrifa::FontRef::new(data).unwrap().metrics(skrifa::instance::Size::unscaled(), skrifa::instance::LocationRef::default());
                faces.push(Face {
                    data,
                    font: FontData::new(Blob::new(std::sync::Arc::new(data)), 0),
                    shaper: ShaperData::new(&font),
                    line: text::Line { upem: m.units_per_em as f32, up: m.ascent, down: -m.descent, gap: m.leading, x: m.x_height.unwrap_or(m.ascent / 2.0) },
                });
            }
        }
        Letters(Rc::new(RefCell::new(Set { faces, known: vec![], buffer: None })))
    }
    fn shape(&self, f: usize, t: &str, mut each: impl FnMut(u32, f32, f32)) -> f32 {
        let set = &mut *self.0.borrow_mut();
        let face = &set.faces[f];
        let font = FontRef::new(face.data).unwrap();
        let shaper = face.shaper.shaper(&font).build();
        let mut b = set.buffer.take().unwrap_or_default();
        b.push_str(t);
        b.guess_segment_properties();
        let g = shaper.shape(b, Default::default());
        let mut x = 0.0;
        for (i, p) in g.glyph_infos().iter().zip(g.glyph_positions()) {
            each(i.glyph_id, x + p.x_offset as f32, p.y_offset as f32);
            x += p.x_advance as f32;
        }
        set.buffer = Some(g.clear());
        x
    }
}
fn number(family: u8, bold: bool, italic: bool) -> usize {
    usize::from(text::FAMILIES[family as usize].1) * 4 + usize::from(bold) + usize::from(italic) * 2
}
impl text::Shape for Letters {
    fn face(&mut self, face: text::Face) -> text::Line {
        let set = &mut *self.0.borrow_mut();
        let at = number(face.family, face.bold, face.italic);
        set.known.push(at);
        set.faces[at].line
    }
    fn width(&mut self, face: usize, text: &str) -> f32 {
        let face = self.0.borrow().known[face];
        self.shape(face, text, |_, _, _| {})
    }
    fn clear(&mut self) {
        self.0.borrow_mut().known.clear();
    }
    fn outline(&mut self, face: usize, letter: char, put: &mut dyn FnMut([f32; 4])) {
        use skrifa::MetadataProvider;
        let set = self.0.borrow();
        let font = skrifa::FontRef::new(set.faces[set.known[face]].data).unwrap();
        let Some(glyph) = font.charmap().map(letter).and_then(|id| font.outline_glyphs().get(id)) else { return };
        let _ = glyph.draw(skrifa::instance::Size::unscaled(), &mut Pen(text::Trace::new(put)));
    }
}
struct Pen<'a>(text::Trace<'a>);
impl skrifa::outline::OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.go((x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line((x, y));
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.bend((a, b), (x, y));
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.curve((a, b), (c, d), (x, y));
    }
    fn close(&mut self) {
        self.0.close();
    }
}
struct Draw<'x, S: PaintScene> {
    s: &'x mut S,
    letters: &'x Letters,
    pictures: &'x HashMap<String, (f32, f32, C)>,
    to: Affine,
}
fn c(v: C) -> Color {
    Color::from_rgba8(v[0], v[1], v[2], v[3])
}
fn area(r: &Rect) -> R {
    R::new(r.x as f64, r.y as f64, (r.x + r.w) as f64, (r.y + r.h) as f64)
}
fn path(steps: &[Step]) -> BezPath {
    let mut out = BezPath::new();
    for step in steps {
        let p = |x: f32, y: f32| (f64::from(x), f64::from(y));
        match *step {
            Step::Move(x, y) => out.move_to(p(x, y)),
            Step::Line(x, y) => out.line_to(p(x, y)),
            Step::Curve([a, b, c, d, x, y]) => out.curve_to(p(a, b), p(c, d), p(x, y)),
            Step::Close => out.close_path(),
        }
    }
    out
}
fn rounded(on: &Rect, round: &Round) -> BezPath {
    if *round == SQUARE {
        return area(on).to_path(0.1);
    }
    let mut steps = vec![];
    outline(on, round, &mut steps);
    path(&steps)
}
fn tinted(shade: &Shade, color: C) -> ImageBrush {
    let dots: Vec<u8> = shade.dots.iter().flat_map(|dot| [color[0], color[1], color[2], (u32::from(*dot) * u32::from(color[3]) / 255) as u8]).collect();
    ImageBrush::new(ImageData { data: Blob::from(dots), format: ImageFormat::Rgba8, alpha_type: ImageAlphaType::Alpha, width: shade.wide as u32, height: shade.high as u32 })
}
impl<S: PaintScene> Draw<'_, S> {
    fn plain(&mut self, color: C, shape: &impl kurbo::Shape) {
        self.s.fill(Fill::NonZero, self.to, c(color), None, shape, AntiAliasing::default());
    }
    fn all(&mut self, scene: &Scene, show: f32) {
        for item in &scene.items {
            let near = item.area.y < show || matches!(item.what, What::Cut | What::Uncut);
            if !near {
                continue;
            }
            let shape = |inset: f32| rounded(&engine::page::frame::shrunk(&item.area, [inset; 4]), &engine::page::frame::within(&item.round, [inset; 4]));
            match &item.what {
                What::Fill(color) if item.round == SQUARE => self.plain(*color, &area(&item.area)),
                What::Fill(color) => self.plain(*color, &shape(0.0)),
                What::Edge(thick, color, gaps) => {
                    let mut how = kurbo::Stroke::new(*thick as f64);
                    if let Some(gaps) = gaps {
                        how = how.with_dashes(0.0, gaps.map(f64::from)).with_caps(kurbo::Cap::Butt);
                    }
                    self.s.stroke(&how, self.to, c(*color), None, &shape(thick / 2.0), AntiAliasing::default());
                }
                What::Shape(color, steps) => self.s.fill(Fill::EvenOdd, self.to, c(*color), None, &path(steps), AntiAliasing::default()),
                What::Dashes(color, step, phase) => {
                    let a = area(&item.area);
                    let level = a.width() >= a.height();
                    let line = if level { kurbo::Line::new((a.x0, a.center().y), (a.x1, a.center().y)) } else { kurbo::Line::new((a.center().x, a.y0), (a.center().x, a.y1)) };
                    let how = kurbo::Stroke::new(if level { a.height() } else { a.width() }).with_dashes(*phase as f64, [*step as f64; 2]).with_caps(kurbo::Cap::Butt);
                    self.s.stroke(&how, self.to, c(*color), None, &line, AntiAliasing::default());
                }
                What::Stripe(color, how, holes) => stripe(&item.area, *how, holes, 1.0, |one| self.plain(*color, &area(&one))),
                What::Shade(one) => {
                    let mut clip = rounded(&one.hole, &one.hole_round);
                    if !one.inside {
                        clip.extend(area(&item.area).inset(9.0).to_path(0.1));
                    }
                    self.s.push_clip_layer(Fill::EvenOdd, self.to, &clip);
                    match one.shade.map(|at| &scene.shades[at as usize]) {
                        Some(shade) => {
                            let brush = tinted(shade, one.color);
                            for (from, to) in pieces(shade, &one.on).iter().filter(|(_, to)| to.w > 0.0 && to.h > 0.0) {
                                let back = Affine::translate((to.x as f64, to.y as f64)) * Affine::scale_non_uniform((to.w / from.w) as f64, (to.h / from.h) as f64) * Affine::translate((-from.x as f64, -from.y as f64));
                                self.s.fill(Fill::NonZero, self.to, brush.as_ref(), Some(back), &area(to), AntiAliasing::default());
                            }
                            if one.inside {
                                let mut rest = area(&one.hole).inset(9.0).to_path(0.1);
                                rest.extend(area(&one.on).inset(shade.out as f64).to_path(0.1));
                                self.s.fill(Fill::EvenOdd, self.to, c(one.color), None, &rest, AntiAliasing::default());
                            }
                        }
                        None => {
                            let mut shape = if one.on.w > 0.0 && one.on.h > 0.0 { rounded(&one.on, &one.round) } else { BezPath::new() };
                            if one.inside {
                                shape.extend(area(&one.hole).inset(9.0).to_path(0.1));
                            }
                            self.s.fill(Fill::EvenOdd, self.to, c(one.color), None, &shape, AntiAliasing::default());
                        }
                    }
                    self.s.pop_layer();
                }
                What::Glow(at, color, [x, y, blur]) => {
                    // Vello has no blurred letters here, so they are drawn faintly many times, as the bell curve spreads them.
                    let count = if *blur > 0.0 { 64 } else { 1 };
                    let alpha = 1.0 - (1.0 - f32::from(color[3]) / 255.0 * 0.999).powf(1.0 / count as f32);
                    for n in 0..count {
                        let far = if count == 1 { 0.0 } else { blur / 2.0 * (-2.0 * (1.0 - (n as f32 + 0.5) / count as f32).ln()).sqrt() };
                        let (sin, cos) = (n as f32 * 2.399_963).sin_cos();
                        self.letters(scene, *at as usize, *color, alpha / (f32::from(color[3]) / 255.0), (x + far * cos, y + far * sin));
                    }
                }
                What::Cut => self.s.push_clip_layer(Fill::NonZero, self.to, &shape(0.0)),
                What::Uncut => self.s.pop_layer(),
                // The pictures of the race have one colour each.
                What::Picture(at) => {
                    if let Some((.., color)) = self.pictures.get(&scene.pictures[*at as usize]) {
                        self.s.fill(Fill::NonZero, self.to, c(*color), None, &shape(0.0), AntiAliasing::default());
                    }
                }
                What::Behind(at, first, repeat) => {
                    if let Some((.., color)) = self.pictures.get(&scene.pictures[*at as usize]) {
                        let (a, b) = (&item.area, first);
                        let (x0, x1) = if repeat.0 { (a.x, a.x + a.w) } else { ((a.x + b.x).max(a.x), (a.x + b.x + b.w).min(a.x + a.w)) };
                        let (y0, y1) = if repeat.1 { (a.y, a.y + a.h) } else { ((a.y + b.y).max(a.y), (a.y + b.y + b.h).min(a.y + a.h)) };
                        if x1 > x0 && y1 > y0 {
                            self.s.push_clip_layer(Fill::NonZero, self.to, &shape(0.0));
                            self.s.fill(Fill::NonZero, self.to, c(*color), None, &R::new(x0 as f64, y0 as f64, x1 as f64, y1 as f64), AntiAliasing::default());
                            self.s.pop_layer();
                        }
                    }
                }
                What::Colors(..) => {}
                What::Text(at) => self.letters(scene, *at as usize, scene.runs[*at as usize].color, 1.0, (0.0, 0.0)),
            }
        }
    }
    fn letters(&mut self, scene: &Scene, at: usize, color: C, alpha: f32, (left, down): (f32, f32)) {
        let run = &scene.runs[at];
        let i = number(run.family, run.bold, run.italic);
        let k = run.size / self.letters.0.borrow().faces[i].line.upem;
        let (mut glyphs, mut more) = (vec![], 0.0);
        self.letters.shape(i, scene.words(at), |id, dx, dy| {
            glyphs.push(Glyph { id, x: run.x + left + dx * k + more, y: run.base + down - dy * k });
            more += run.spacing;
        });
        let font = self.letters.0.borrow().faces[i].font.clone();
        self.s.draw_glyphs(&font, run.size, false, &[], Vec2::ZERO, Fill::NonZero, c(color), alpha, self.to, None, glyphs.into_iter(), AntiAliasing::default());
    }
}
fn whole(src: &str, w: f32, fonts: &mut text::Fonts) -> f32 {
    Scene::new(src, w, fonts, &Sizes::default()).height
}
fn hard(a: &[String]) {
    let t = Instant::now();
    let mut fonts = text::Fonts::new(Box::new(Letters::load(&a[4])));
    println!("fonts loaded {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let mut all: Vec<_> = std::fs::read_dir(&a[1]).unwrap().map(|e| String::from_utf8_lossy(&std::fs::read(e.unwrap().path()).unwrap()).into_owned()).collect();
    all.sort();
    let t = Instant::now();
    let mut worst = 0.0f64;
    for s in &all {
        let t = Instant::now();
        whole(s, 700.0, &mut fonts);
        worst = worst.max(t.elapsed().as_secs_f64() * 1e3);
    }
    println!("first read: mean {:.2} ms, worst {worst:.2} ms", t.elapsed().as_secs_f64() * 1e3 / all.len() as f64);
    let deep = |tag: &str, n: usize| format!("<{tag}>x").repeat(n);
    let thread: String = all.iter().cycle().take(40).map(|s| format!("<blockquote>{s}</blockquote>")).collect();
    let words = "<p>Good morning, this is a plain and rather long sentence to measure a giant mail.</p>".repeat(20_000);
    for (n, s) in [
        ("div 100,000 deep", deep("div", 100_000)),
        ("table 20,000 deep", deep("table><tr><td", 20_000)),
        ("b 100,000", deep("b", 100_000)),
        ("float 3,000", deep("div style='float:left;width:30px'", 300) + &"<div style='float:left;width:30px'>x</div>".repeat(3_000)),
        ("flex 5,000 deep", deep("div style='display:flex'", 5_000)),
        ("table 3,000 rows", format!("<table>{}</table>", "<tr><td>a<td>b c d<td colspan=2>e</tr>".repeat(3_000))),
        ("40 nested mails", thread),
        ("1.7 MB of text", words),
        ("hostile colspan", "<table><tr><td colspan=99999999 rowspan=99999999>x</table>".repeat(200)),
        ("one word of 1 MB", "a".repeat(1 << 20)),
        (
            "css 20,000 rules",
            format!("<style>{}</style>{}", (0..20_000).map(|i| format!(".k{i} div p{{color:red}}")).collect::<String>(), "<div class=k7><p>x</p></div>".repeat(500)),
        ),
    ] {
        let t = Instant::now();
        let h = whole(&s, 700.0, &mut fonts);
        println!("{n:22} {:8.1} ms, {} KB, height {h:.0}", t.elapsed().as_secs_f64() * 1e3, s.len() / 1024);
    }
    let threads: Vec<_> = (0..12u64)
        .map(|seed| {
            let all = all.clone();
            let dir = a[4].clone();
            std::thread::Builder::new()
                .stack_size(8 << 20)
                .spawn(move || {
                    let mut fonts = text::Fonts::new(Box::new(Letters::load(&dir)));
                    let mut r = seed.wrapping_mul(0x9E3779B97F4A7C15) | 1;
                    let mut next = move |n: usize| {
                        r ^= r << 13;
                        r ^= r >> 7;
                        r ^= r << 17;
                        (r % n.max(1) as u64) as usize
                    };
                    let (mut n, mut slow) = (0, (0.0f64, 0));
                    let t = Instant::now();
                    while t.elapsed().as_secs() < 20 {
                        let mut b = all[next(all.len())].clone().into_bytes();
                        for _ in 0..1 + next(12) {
                            if b.is_empty() {
                                break;
                            }
                            let (i, k) = (next(b.len()), next(400));
                            let e = (i + k).min(b.len());
                            match next(5) {
                                0 => {
                                    b.drain(i..e);
                                }
                                1 => {
                                    let c = b[i..e].to_vec();
                                    let at = next(b.len());
                                    b.splice(at..at, c);
                                }
                                2 => b.truncate(i.max(50)),
                                3 => {
                                    let at = next(b.len());
                                    b[at] = b"<>\"'/={};:&%-0"[next(14)];
                                }
                                _ => {
                                    let x = [
                                        "display:flex;",
                                        "float:left;",
                                        "width:-5px;",
                                        "display:table-cell;",
                                        "font-size:1e30px;",
                                        "width:9e37px;",
                                        "</table>",
                                        "<table>",
                                        "<td>",
                                        "height:100%;",
                                        "margin:-9999px;",
                                        "display:inline-block;",
                                        "white-space:pre;",
                                        "word-break:break-all;",
                                    ][next(14)];
                                    let at = next(b.len());
                                    b.splice(at..at, x.bytes());
                                }
                            }
                        }
                        let s = String::from_utf8_lossy(&b).into_owned();
                        let w = [700.0, 320.0, 1.0, 1400.0][next(4)];
                        let t = Instant::now();
                        let one = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| whole(&s, w, &mut fonts)));
                        if one.is_err() {
                            std::fs::write(format!("/scratch/work/mail_app-race/broken-{seed}.html"), &s).unwrap();
                            return (n, slow, 1);
                        }
                        let e = t.elapsed().as_secs_f64() * 1e3;
                        if e > slow.0 {
                            slow = (e, s.len());
                        }
                        n += 1;
                    }
                    (n, slow, 0)
                })
                .unwrap()
        })
        .collect();
    let r: Vec<_> = threads.into_iter().map(|t| t.join().unwrap_or((0, (0.0, 0), 99))).collect();
    println!(
        "broken mails: {} read, {} stuck, slowest {:.1} ms",
        r.iter().map(|r| r.0).sum::<i32>(),
        r.iter().map(|r| r.2).sum::<i32>(),
        r.iter().map(|r| r.1.0).fold(0.0, f64::max)
    );
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a[2] == "heavy" {
        return hard(&a);
    }
    let w: u32 = a[2].parse().unwrap();
    let letters = Letters::load(&a[4]);
    let mut fonts = text::Fonts::new(Box::new(letters.clone()));
    // `DOTS=2` draws as for a Retina display.
    let dots: f32 = std::env::var("DOTS").ok().and_then(|dots| dots.parse().ok()).unwrap_or(1.0);
    fonts.dots = dots;
    let mut all: Vec<_> = std::fs::read_dir(&a[1]).unwrap().map(|e| e.unwrap().path()).collect();
    all.sort();
    let mut scenes = 0.0;
    for path in &all {
        let src = String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned();
        let name = path.file_stem().unwrap().to_str().unwrap().to_string();
        if std::env::var("DUMP").is_ok_and(|v| v == name) {
            open(&src, w as f32, &mut fonts, &Sizes::default(), |p, _, _| {
                for i in 0..p.d.nodes.len() {
                    let deep = std::iter::successors(Some(p.d.nodes[i].parent), |q| (*q != NONE).then(|| p.d.nodes[*q as usize].parent)).count();
                    if p.d.nodes[i].tag != Tag::Text {
                        eprintln!("{:w$}{:?} {:?} {:?} {:?}", "", p.d.nodes[i].tag, p.s[i].display, p.r[i], p.d.attr(i as u32, "class").unwrap_or(""), w = deep);
                    }
                }
            });
        }
        let pictures = pictures(&src);
        let sizes: Sizes = pictures.iter().map(|(name, (w, h, _))| (name.clone(), (*w, *h))).collect();
        let mut run = |png: bool| {
            let t = Instant::now();
            let scene = Scene::new(&src, w as f32, &mut fonts, &sizes);
            let ready = t.elapsed().as_secs_f64() * 1e3;
            let show = if png { (scene.height.ceil() as u32).clamp(1, 8000) } else { 900 };
            let mut r = anyrender_vello_cpu::VelloCpuImageRenderer::new(w * dots as u32, show * dots as u32);
            let mut out = vec![0; (w * show * 4) as usize * (dots * dots) as usize];
            let t = Instant::now();
            r.render(
                |s| {
                    s.fill(Fill::NonZero, Affine::IDENTITY, c([255; 4]), None, &R::new(0.0, 0.0, f64::from(w as f32 * dots), f64::from(show as f32 * dots)), AntiAliasing::default());
                    Draw { s, letters: &letters, pictures: &pictures, to: Affine::scale(f64::from(dots)) }.all(&scene, show as f32);
                },
                &mut out,
            );
            let paint = t.elapsed().as_secs_f64() * 1e3;
            if png {
                let f = std::fs::File::create(format!("{}/{name}.png", a[3])).unwrap();
                let mut e = png::Encoder::new(f, w * dots as u32, show * dots as u32);
                e.set_color(png::ColorType::Rgba);
                e.write_header().unwrap().write_image_data(&out).unwrap();
            }
            (ready, paint, scene.height as u32, scene.unsure)
        };
        // `none` for the folder of the pictures: no drawing, so that the memory at the end is that of the layout alone.
        if a[3] == "none" {
            let mut took: Vec<f64> = (0..9)
                .map(|_| {
                    let t = Instant::now();
                    std::hint::black_box(Scene::new(&src, w as f32, &mut fonts, &sizes));
                    t.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            took.sort_by(f64::total_cmp);
            scenes += took[4];
            println!("{name} {:.3}", took[4]);
            continue;
        }
        let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(true)));
        if first.is_err() {
            println!("{name} FAILED");
            continue;
        }
        let mut r: Vec<_> = (0..9).map(|_| run(false)).collect();
        r.sort_by(|a, b| a.1.total_cmp(&b.1));
        let paint = r[4].1;
        r.sort_by(|a, b| a.0.total_cmp(&b.0));
        let m = &r[4];
        scenes += m.0;
        println!("{name} {:.3} {paint:.3} {}{}", m.0, m.2, if m.3 { " unsure" } else { "" });
    }
    eprintln!("mean until ready to draw: {:.3} ms", scenes / all.len() as f64);
    for l in std::fs::read_to_string("/proc/self/status").unwrap().lines().filter(|l| l.starts_with("VmHWM") || l.starts_with("RssAnon")) {
        eprintln!("{l}");
    }
}
/// The pictures inside the mail itself (`flatten.py picture` puts them there), with their size and their one colour.
fn pictures(src: &str) -> HashMap<String, (f32, f32, C)> {
    let mut out = HashMap::new();
    for part in src.split("data:image/png;base64,").skip(1) {
        let code = part.split(['"', '\'', ')', '&']).next().unwrap();
        if let Ok(mut picture) = png::Decoder::new(std::io::Cursor::new(engine::page::inside(&format!("data:image/png;base64,{code}")).unwrap_or_default())).read_info() {
            let mut all = vec![0; picture.output_buffer_size().unwrap()];
            let (w, h) = (picture.info().width as f32, picture.info().height as f32);
            picture.next_frame(&mut all).unwrap();
            out.insert(format!("data:image/png;base64,{code}"), (w, h, [all[0], all[1], all[2], 255]));
        }
    }
    out
}
