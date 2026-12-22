//! Our engine in the race of `race`: `cargo run --release -p race -- <mails> <width|berat> <pictures> <fonts>`.
use anyrender::{AntiAliasing, Glyph, ImageRenderer, PaintScene};
use harfrust::{FontRef, ShaperData, UnicodeBuffer};
use engine::page::html::{NONE, Tag};
use engine::page::layout::{Rect, Sizes};
use engine::page::scene::{Scene, What};
use engine::page::style::Color as C;
use engine::page::{open, text};
use kurbo::{Affine, Rect as R, RoundedRect, RoundedRectRadii, Vec2};
use peniko::{Blob, Color, Fill, FontData};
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
                let data: &'static [u8] = Box::leak(std::fs::read(format!("{dir}/Liberation{f}-{s}.ttf")).unwrap().into_boxed_slice());
                let font = FontRef::new(data).unwrap();
                let m = skrifa::FontRef::new(data).unwrap().metrics(skrifa::instance::Size::unscaled(), skrifa::instance::LocationRef::default());
                faces.push(Face {
                    data,
                    font: FontData::new(Blob::from(data.to_vec()), 0),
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
}
struct Draw<'x, S: PaintScene> {
    s: &'x mut S,
    letters: &'x Letters,
    pictures: &'x HashMap<String, (f32, f32, C)>,
}
fn c(v: C) -> Color {
    Color::from_rgba8(v[0], v[1], v[2], v[3])
}
fn area(r: &Rect) -> R {
    R::new(r.x as f64, r.y as f64, (r.x + r.w) as f64, (r.y + r.h) as f64)
}
impl<S: PaintScene> Draw<'_, S> {
    fn all(&mut self, scene: &Scene, show: f32) {
        for item in &scene.items {
            let near = item.area.y < show || matches!(item.what, What::Cut | What::Uncut);
            if !near {
                continue;
            }
            let shape = |inset: f32| {
                let k = item.round.map(|r| (r - inset).max(0.0) as f64);
                RoundedRect::from_rect(area(&item.area).inset(-inset as f64), RoundedRectRadii::new(k[0], k[1], k[2], k[3]))
            };
            match &item.what {
                What::Fill(color) if item.round == [0.0; 4] => self.s.fill(Fill::NonZero, Affine::IDENTITY, c(*color), None, &area(&item.area), AntiAliasing::default()),
                What::Fill(color) => self.s.fill(Fill::NonZero, Affine::IDENTITY, c(*color), None, &shape(0.0), AntiAliasing::default()),
                What::Edge(thick, color) => self.s.stroke(&kurbo::Stroke::new(*thick as f64), Affine::IDENTITY, c(*color), None, &shape(thick / 2.0), AntiAliasing::default()),
                What::Cut => self.s.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &area(&item.area)),
                What::Uncut => self.s.pop_layer(),
                // The pictures of the race have one colour each.
                What::Picture(at) => {
                    if let Some((.., color)) = self.pictures.get(&scene.pictures[*at as usize]) {
                        self.s.fill(Fill::NonZero, Affine::IDENTITY, c(*color), None, &shape(0.0), AntiAliasing::default());
                    }
                }
                What::Behind(at, first, repeat) => {
                    if let Some((.., color)) = self.pictures.get(&scene.pictures[*at as usize]) {
                        let (a, b) = (&item.area, first);
                        let (x0, x1) = if repeat.0 { (a.x, a.x + a.w) } else { ((a.x + b.x).max(a.x), (a.x + b.x + b.w).min(a.x + a.w)) };
                        let (y0, y1) = if repeat.1 { (a.y, a.y + a.h) } else { ((a.y + b.y).max(a.y), (a.y + b.y + b.h).min(a.y + a.h)) };
                        if x1 > x0 && y1 > y0 {
                            self.s.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &shape(0.0));
                            self.s.fill(Fill::NonZero, Affine::IDENTITY, c(*color), None, &R::new(x0 as f64, y0 as f64, x1 as f64, y1 as f64), AntiAliasing::default());
                            self.s.pop_layer();
                        }
                    }
                }
                What::Colors(..) => {}
                What::Text(at) => self.text(scene, *at as usize),
            }
        }
    }
    fn text(&mut self, scene: &Scene, at: usize) {
        let run = &scene.runs[at];
        let i = number(run.family, run.bold, run.italic);
        let k = run.size / self.letters.0.borrow().faces[i].line.upem;
        let (mut glyphs, mut more) = (vec![], 0.0);
        self.letters.shape(i, scene.words(at), |id, dx, dy| {
            glyphs.push(Glyph { id, x: run.x + dx * k + more, y: run.base - dy * k });
            more += run.spacing;
        });
        let font = self.letters.0.borrow().faces[i].font.clone();
        self.s.draw_glyphs(&font, run.size, false, &[], Vec2::ZERO, Fill::NonZero, c(run.color), 1.0, Affine::IDENTITY, None, glyphs.into_iter(), AntiAliasing::default());
        let thick = (run.size / 14.0).max(1.0).round();
        for (on, y) in [(run.under, run.base + (run.size * 0.11).round().max(1.0)), (run.strike, run.base - (run.size * 0.3).round())] {
            if on {
                self.s.fill(Fill::NonZero, Affine::IDENTITY, c(run.color), None, &area(&Rect { x: run.x, y, w: run.w, h: thick }), AntiAliasing::default());
            }
        }
    }
}
fn whole(src: &str, w: f32, fonts: &mut text::Fonts) -> f32 {
    Scene::new(src, w, fonts, &Sizes::default()).height
}
fn hard(a: &[String]) {
    let t = Instant::now();
    let mut fonts = text::Fonts::new(Box::new(Letters::load(&a[4])));
    println!("huruf dimuat {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let mut all: Vec<_> = std::fs::read_dir(&a[1]).unwrap().map(|e| String::from_utf8_lossy(&std::fs::read(e.unwrap().path()).unwrap()).into_owned()).collect();
    all.sort();
    let t = Instant::now();
    let mut worst = 0.0f64;
    for s in &all {
        let t = Instant::now();
        whole(s, 700.0, &mut fonts);
        worst = worst.max(t.elapsed().as_secs_f64() * 1e3);
    }
    println!("bacaan pertama: rata-rata {:.2} ms, terburuk {worst:.2} ms", t.elapsed().as_secs_f64() * 1e3 / all.len() as f64);
    let deep = |tag: &str, n: usize| format!("<{tag}>x").repeat(n);
    let thread: String = all.iter().cycle().take(40).map(|s| format!("<blockquote>{s}</blockquote>")).collect();
    let words = "<p>Selamat pagi, ini kalimat biasa yang agak panjang untuk mengukur surat raksasa.</p>".repeat(20_000);
    for (n, s) in [
        ("div 100.000 dalam", deep("div", 100_000)),
        ("table 20.000 dalam", deep("table><tr><td", 20_000)),
        ("b 100.000", deep("b", 100_000)),
        ("float 3.000", deep("div style='float:left;width:30px'", 300) + &"<div style='float:left;width:30px'>x</div>".repeat(3_000)),
        ("flex 5.000 dalam", deep("div style='display:flex'", 5_000)),
        ("tabel 3.000 baris", format!("<table>{}</table>", "<tr><td>a<td>b c d<td colspan=2>e</tr>".repeat(3_000))),
        ("40 surat bersarang", thread),
        ("1,7 MB teks", words),
        ("colspan jahat", "<table><tr><td colspan=99999999 rowspan=99999999>x</table>".repeat(200)),
        ("satu kata 1 MB", "a".repeat(1 << 20)),
        (
            "css 20.000 aturan",
            format!("<style>{}</style>{}", (0..20_000).map(|i| format!(".k{i} div p{{color:red}}")).collect::<String>(), "<div class=k7><p>x</p></div>".repeat(500)),
        ),
    ] {
        let t = Instant::now();
        let h = whole(&s, 700.0, &mut fonts);
        println!("{n:22} {:8.1} ms, {} KB, tinggi {h:.0}", t.elapsed().as_secs_f64() * 1e3, s.len() / 1024);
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
                            std::fs::write(format!("/scratch/work/adu-isi/rusak-{seed}.html"), &s).unwrap();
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
        "surat dirusak: {} dibaca, {} macet, terlama {:.1} ms",
        r.iter().map(|r| r.0).sum::<i32>(),
        r.iter().map(|r| r.2).sum::<i32>(),
        r.iter().map(|r| r.1.0).fold(0.0, f64::max)
    );
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a[2] == "berat" {
        return hard(&a);
    }
    let w: u32 = a[2].parse().unwrap();
    let letters = Letters::load(&a[4]);
    let mut fonts = text::Fonts::new(Box::new(letters.clone()));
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
            let mut r = anyrender_vello_cpu::VelloCpuImageRenderer::new(w, show);
            let mut out = vec![0; (w * show * 4) as usize];
            let t = Instant::now();
            r.render(
                |s| {
                    s.fill(Fill::NonZero, Affine::IDENTITY, c([255; 4]), None, &R::new(0.0, 0.0, w as f64, show as f64), AntiAliasing::default());
                    Draw { s, letters: &letters, pictures: &pictures }.all(&scene, show as f32);
                },
                &mut out,
            );
            let paint = t.elapsed().as_secs_f64() * 1e3;
            if png {
                let f = std::fs::File::create(format!("{}/{name}.png", a[3])).unwrap();
                let mut e = png::Encoder::new(f, w, show);
                e.set_color(png::ColorType::Rgba);
                e.write_header().unwrap().write_image_data(&out).unwrap();
            }
            (ready, paint, scene.height as u32, scene.unsure)
        };
        let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(true)));
        if first.is_err() {
            println!("{name} GAGAL");
            continue;
        }
        let mut r: Vec<_> = (0..9).map(|_| run(false)).collect();
        r.sort_by(|a, b| a.1.total_cmp(&b.1));
        let paint = r[4].1;
        r.sort_by(|a, b| a.0.total_cmp(&b.0));
        let m = &r[4];
        scenes += m.0;
        println!("{name} {:.3} {paint:.3} {}{}", m.0, m.2, if m.3 { " ragu" } else { "" });
    }
    eprintln!("rata-rata sampai siap digambar: {:.3} ms", scenes / all.len() as f64);
    for l in std::fs::read_to_string("/proc/self/status").unwrap().lines().filter(|l| l.starts_with("VmHWM") || l.starts_with("RssAnon")) {
        eprintln!("{l}");
    }
}
/// The pictures inside the mail itself (`rata.py gambar` puts them there), with their size and their one colour.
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
