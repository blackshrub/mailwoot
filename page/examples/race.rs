//! Our engine in the race of `page/race`: `cargo run --release -p page --example race <mails> <width|berat> <pictures> <fonts>`.
use anyrender::{AntiAliasing, Glyph, ImageRenderer, PaintScene};
use harfrust::{FontRef, ShaperData, UnicodeBuffer};
use html::{NONE, Tag};
use kurbo::{Affine, Rect as R, RoundedRect, RoundedRectRadii, Vec2};
use layout::Page;
use page::{html, layout, style, text};
use peniko::{Blob, Color, Fill, FontData};
use std::time::Instant;
use std::{cell::RefCell, rc::Rc};
use style::{Color as C, Display};
/// The same letters for every engine, shaped as they do it.
struct Face {
    data: &'static [u8],
    shaper: ShaperData,
    line: text::Line,
}
struct Set {
    faces: Vec<Face>,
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
                    shaper: ShaperData::new(&font),
                    line: text::Line { upem: m.units_per_em as f32, up: m.ascent, down: -m.descent, gap: m.leading, x: m.x_height.unwrap_or(m.ascent / 2.0) },
                });
            }
        }
        Letters(Rc::new(RefCell::new(Set { faces, buffer: None })))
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
impl text::Shape for Letters {
    fn line(&self, f: usize) -> text::Line {
        self.0.borrow().faces[f].line
    }
    fn width(&mut self, f: usize, t: &str) -> f32 {
        self.shape(f, t, |_, _, _| {})
    }
}
struct Draw<'x, S: PaintScene> {
    s: &'x mut S,
    fonts: &'x [FontData],
    letters: &'x Letters,
    show: f32,
}
fn c(v: C) -> Color {
    Color::from_rgba8(v[0], v[1], v[2], v[3])
}
impl<S: PaintScene> Draw<'_, S> {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, v: C) {
        if v[3] > 0 && w > 0.0 && h > 0.0 {
            self.s.fill(Fill::NonZero, Affine::IDENTITY, c(v), None, &R::new(x as f64, y as f64, (x + w) as f64, (y + h) as f64), AntiAliasing::default());
        }
    }
    fn ground(&mut self, p: &Page, n: u32, x: f32, y: f32, w: f32, h: f32) {
        let s = &p.s[n as usize];
        if s.unseen {
            return;
        }
        let (x0, y0) = (x.round(), y.round());
        let (w, h) = ((x + w).round() - x0, (y + h).round() - y0);
        let b: [f32; 4] = std::array::from_fn(|i| s.b(i));
        let round = s.radius.iter().any(|r| *r > 0.0);
        let small = w.min(h);
        let rr = |inset: f32| {
            let k: [f64; 4] = std::array::from_fn(|i| {
                let r = s.radius[i];
                ((if r >= 1000.0 || r > small / 2.0 { small / 2.0 } else { r }) - inset).max(0.0) as f64
            });
            RoundedRect::new((x0 + inset) as f64, (y0 + inset) as f64, (x0 + w - inset) as f64, (y0 + h - inset) as f64, RoundedRectRadii::new(k[0], k[1], k[2], k[3]))
        };
        if s.bg[3] > 0 {
            if round {
                self.s.fill(Fill::NonZero, Affine::IDENTITY, c(s.bg), None, &rr(0.0), AntiAliasing::default());
            } else {
                self.rect(x0, y0, w, h, s.bg);
            }
        }
        if b.iter().sum::<f32>() > 0.0 {
            let k = |i: usize| s.border_c[i].unwrap_or(s.color);
            if round && b.iter().all(|v| *v == b[0]) {
                self.s.stroke(&kurbo::Stroke::new(b[0] as f64), Affine::IDENTITY, c(k(0)), None, &rr(b[0] / 2.0), AntiAliasing::default());
            } else {
                self.rect(x0, y0, w, b[0], k(0));
                self.rect(x0, y0 + h - b[2], w, b[2], k(2));
                self.rect(x0, y0 + b[0], b[3], h - b[0] - b[2], k(3));
                self.rect(x0 + w - b[1], y0 + b[0], b[1], h - b[0] - b[2], k(1));
            }
        }
    }
    fn node(&mut self, p: &mut Page, n: u32, x: f32, y: f32) {
        let s = p.s[n as usize];
        if s.display == Display::None || s.out || p.d.nodes[n as usize].tag == Tag::Text {
            return;
        }
        let r = p.r[n as usize];
        let boxed = !(s.display == Display::Inline && !p.head[n as usize].0 != NONE && r.w == 0.0);
        let (ax, ay) = if boxed { (x + r.x, y + r.y) } else { (x, y) };
        if boxed && s.display != Display::Column {
            self.ground(p, n, ax, ay, r.w, r.h);
        }
        let table = matches!(s.display, Display::Row | Display::Group);
        let (cx, cy) = if table {
            (x, y)
        } else if s.display == Display::Cell {
            (ax, ay + p.tail(n))
        } else {
            (ax, ay)
        };
        let clip = s.clip && boxed && !table;
        if clip {
            if r.h < 0.5 || r.w < 0.5 {
                return;
            }
            self.s.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &R::new(ax as f64, ay as f64, (ax + r.w) as f64, (ay + r.h) as f64));
        }
        let mut f = p.head[n as usize].0;
        while f != NONE {
            let q = p.frags[f as usize];
            f = q.next;
            let fs = p.s[q.node as usize];
            if q.text.0 == q.text.1 {
                self.ground(p, q.node, cx + q.x, cy + q.y, q.w, q.h);
                continue;
            }
            if fs.unseen || cy + q.y - 60.0 > self.show {
                continue;
            }
            let i = text::face(fs.family, fs.bold, fs.italic);
            let k = fs.size / p.fonts.faces[i].upem;
            let t = &p.buf[q.text.0 as usize..q.text.1 as usize];
            let mut g = vec![];
            let (bx, by) = (cx + q.x, (cy + q.y).round());
            let mut num = 0.0;
            self.letters.shape(i, t, |id, dx, dy| {
                g.push(Glyph { id, x: bx + dx * k + num, y: by - dy * k });
                num += fs.spacing;
            });
            self.s.draw_glyphs(
                &self.fonts[i],
                fs.size,
                false,
                &[],
                Vec2::ZERO,
                Fill::NonZero,
                c(fs.color),
                1.0,
                Affine::IDENTITY,
                None,
                g.into_iter(),
                AntiAliasing::default(),
            );
            let th = (fs.size / 14.0).max(1.0).round();
            if fs.under {
                self.rect(bx, by + (fs.size * 0.11).round().max(1.0), q.w, th, fs.color);
            }
            if fs.strike {
                self.rect(bx, by - (fs.size * 0.3).round(), q.w, th, fs.color);
            }
        }
        let mut k = p.d.nodes[n as usize].first;
        while k != NONE {
            self.node(p, k, cx, cy);
            k = p.d.nodes[k as usize].next;
        }
        if clip {
            self.s.pop_layer();
        }
    }
}
fn whole(src: &str, w: f32, fonts: &mut text::Fonts) -> f32 {
    let mut d = html::parse(src);
    let mut sheet = style::Sheet::read(&d.css, w);
    let mut s = style::styles(&d, &mut sheet, w);
    style::complete(&mut d, &mut s);
    let mut p = Page::new(&d, s, fonts);
    p.run(w)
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
    let data: Vec<FontData> = letters.0.borrow().faces.iter().map(|f| FontData::new(Blob::from(f.data.to_vec()), 0)).collect();
    let mut all: Vec<_> = std::fs::read_dir(&a[1]).unwrap().map(|e| e.unwrap().path()).collect();
    all.sort();
    let mut parts = [0.0f64; 3];
    for path in all {
        let src = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        let name = path.file_stem().unwrap().to_str().unwrap().to_string();
        let mut run = |png: bool| {
            let t = Instant::now();
            let mut d = html::parse(&src);
            let t1 = t.elapsed();
            let mut sheet = style::Sheet::read(&d.css, w as f32);
            let mut s = style::styles(&d, &mut sheet, w as f32);
            style::complete(&mut d, &mut s);
            let t2 = t.elapsed();
            let mut p = Page::new(&d, s, &mut fonts);
            let h = p.run(w as f32);
            let t3 = t.elapsed();
            if png && std::env::var("DUMP").is_ok_and(|v| v == name) {
                for i in 0..d.nodes.len() {
                    let mut k = 0;
                    let mut q = d.nodes[i].parent;
                    while q != NONE {
                        k += 1;
                        q = d.nodes[q as usize].parent;
                    }
                    if d.nodes[i].tag != Tag::Text {
                        eprintln!("{:w$}{:?} {:?} {:?} {:?}", "", d.nodes[i].tag, p.s[i].display, p.r[i], d.attr(i as u32, "class").unwrap_or(""), w = k);
                    }
                }
            }
            let show = if png { (h.ceil() as u32).clamp(1, 8000) } else { 900 };
            let mut r = anyrender_vello_cpu::VelloCpuImageRenderer::new(w, show);
            let mut out = vec![0; (w * show * 4) as usize];
            let t = Instant::now();
            r.render(
                |sc| {
                    let mut dr = Draw { s: sc, fonts: &data, letters: &letters, show: show as f32 };
                    let mut bg = p.s[1].bg;
                    if bg[3] == 0 {
                        bg = p.s[0].bg;
                    }
                    dr.rect(0.0, 0.0, w as f32, show as f32, [255; 4]);
                    dr.rect(0.0, 0.0, w as f32, show as f32, bg);
                    dr.node(&mut p, 1, 0.0, 0.0);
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
            (t3.as_secs_f64() * 1e3, paint, h as u32, [t1, t2 - t1, t3 - t2].map(|t| t.as_secs_f64() * 1e3), sheet.unsure)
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
        for i in 0..3 {
            parts[i] += m.3[i];
        }
        println!("{name} {:.3} {paint:.3} {}{}", m.0, m.2, if m.4 { " ragu" } else { "" });
    }
    eprintln!("rata-rata: baca {:.3} gaya {:.3} tata letak {:.3} ms", parts[0] / 71.0, parts[1] / 71.0, parts[2] / 71.0);
    for l in std::fs::read_to_string("/proc/self/status").unwrap().lines().filter(|l| l.starts_with("VmHWM") || l.starts_with("RssAnon")) {
        eprintln!("{l}");
    }
}
