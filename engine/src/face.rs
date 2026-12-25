//! The round pictures of senders. A company has a logo that it publishes for mail (BIMI) or the icon of its website, and both come from the company
//! itself, so nobody else learns who writes to the person. This part knows where to look, how a logo fits into a disc, and keeps what was found.
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::net::IpAddr;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::time::Duration;

use crate::doubt::FREE;
use crate::guard::owned;

/// The disc is so many dots wide, which is sharp for 40 points.
pub const WIDE: usize = 80;
const BYTES: usize = WIDE * WIDE * 4;
/// Drawings are painted so large before they are fitted.
const DRAWN: u32 = 256;
/// The largest logo for mail that the standard allows is 32 KB.
const MOST_SVG: usize = 512 << 10;

/// The place whose logo stands for an address. `None` where everybody can have one. Only the part that somebody owns counts, so that a name made
/// for one reader is never asked for.
pub fn place(address: &str) -> Option<String> {
    let whole = address.rsplit_once('@')?.1.trim_end_matches('.').to_lowercase();
    let place = owned(&whole);
    let (name, end) = place.rsplit_once('.')?;
    let fits = place.len() < 200 && place.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.')) && end.len() > 1 && !end.bytes().all(|c| c.is_ascii_digit());
    (fits && !name.is_empty() && !FREE.contains(&place)).then(|| place.into())
}

/// Whether the internet knows this place, and not only a network at home or a book of examples.
pub fn is_public(place: &str) -> bool {
    !matches!(place.rsplit('.').next().unwrap_or_default(), "local" | "lan" | "home" | "internal" | "localhost" | "test" | "example" | "invalid" | "arpa" | "onion")
}

/// Whether a server is out on the internet. A mail that names one at home or on this Mac gets nothing from it: a router obeys such a call, and
/// macOS would ask the person whether Mailwoot may look around in their network.
pub fn is_outside(host: &str) -> bool {
    let host = host.trim_matches(['[', ']']).trim_end_matches('.').to_ascii_lowercase();
    // A name in a network of version 6 can carry the way out behind it.
    match host.split('%').next().unwrap_or_default().parse::<IpAddr>().map(|at| at.to_canonical()) {
        Ok(IpAddr::V4(at)) => !(at.is_private() || at.is_loopback() || at.is_link_local() || at.is_multicast() || at.is_broadcast() || at.octets()[0] == 0 || at.octets()[0] == 100 && at.octets()[1] & 0xc0 == 64),
        Ok(IpAddr::V6(at)) => !(at.is_loopback() || at.is_unspecified() || at.is_multicast() || at.is_unique_local() || at.is_unicast_link_local()),
        // The other ways to write a number, such as 0x7f.1, all end in one.
        Err(_) => host.rsplit_once('.').is_some_and(|(_, end)| !matches!(end, "local" | "lan" | "home" | "internal" | "localhost" | "arpa") && !end.starts_with(|c: char| c.is_ascii_digit())),
    }
}

/// The server in an address of the web.
pub fn host(url: &str) -> &str {
    let rest = url.split_once("//").map_or(url, |(_, rest)| rest);
    let whole = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    let whole = whole.rsplit_once('@').map_or(whole, |(_, host)| host);
    if whole.starts_with('[') { whole.split_inclusive(']').next().unwrap_or_default() } else { whole.split(':').next().unwrap_or_default() }
}

/// Where the logo is that a place publishes for its mail, from the text in its DNS.
pub fn published(text: &str) -> Option<String> {
    let mut parts = text.split(';').map(str::trim);
    parts.next().filter(|first| first.eq_ignore_ascii_case("v=BIMI1"))?;
    let at = parts.find_map(|part| part.split_once('=').filter(|(name, _)| name.trim().eq_ignore_ascii_case("l")))?.1.trim();
    at.get(..8).is_some_and(|start| start.eq_ignore_ascii_case("https://")).then(|| at.into())
}

/// The icons that a web page names, the best one first. `base` is where the page came from.
pub fn icons(page: &str, base: &str) -> Vec<String> {
    let low = page.to_ascii_lowercase();
    let mut found: Vec<(u32, String)> = vec![];
    for (at, _) in low.match_indices("<link") {
        let about = attributes(&page[at + 5..]);
        let of = |name: &str| about.iter().find(|(one, _)| one == name).map_or("", |(_, value)| value.trim());
        let (rel, href, kind) = (of("rel").to_ascii_lowercase(), of("href").replace("&amp;", "&"), of("type").to_ascii_lowercase());
        let size = of("sizes").split(['x', 'X', ' ']).next().and_then(|size| size.parse::<u32>().ok());
        let is_drawing = kind.contains("svg") || href.split(['?', '#']).next().is_some_and(|path| path.ends_with(".svg"));
        let worth = match &*rel {
            // One colour, and it is meant for a bar of tabs.
            _ if rel.contains("mask-icon") || href.is_empty() => continue,
            _ if rel.contains("apple-touch-icon") => 1000 + size.unwrap_or(180).min(512),
            _ if !rel.split_whitespace().any(|word| word == "icon") => continue,
            _ if is_drawing => 900,
            _ => size.unwrap_or(16).min(512),
        };
        if let Some(address) = join(base, &href) {
            found.push((worth, address));
        }
    }
    found.sort_by_key(|(worth, _)| std::cmp::Reverse(*worth));
    let mut all: Vec<String> = vec![];
    for (_, address) in found {
        if !all.contains(&address) {
            all.push(address);
        }
    }
    all
}

/// The names and values up to the end of the tag.
fn attributes(tag: &str) -> Vec<(String, String)> {
    let (mut all, mut rest) = (vec![], tag);
    while all.len() < 30 {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        let Some(end) = rest.find(|c: char| c.is_whitespace() || matches!(c, '=' | '>')).filter(|_| !rest.starts_with('>')) else { break };
        let name = rest[..end].to_ascii_lowercase();
        rest = rest[end..].trim_start();
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''));
            let inner = &after[quote.map_or(0, char::len_utf8)..];
            let end = inner.find(|c: char| quote.map_or(c.is_whitespace() || c == '>', |quote| c == quote)).unwrap_or(inner.len());
            value = &inner[..end];
            rest = &inner[(end + usize::from(quote.is_some())).min(inner.len())..];
        } else if name.is_empty() {
            break;
        }
        all.push((name, value.into()));
    }
    all
}

/// A link on a page as a whole address. Only private connections count.
fn join(base: &str, link: &str) -> Option<String> {
    let rest = base.strip_prefix("https://")?;
    let host = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let path = rest[host.len()..].split(['?', '#']).next().unwrap_or_default();
    let low = link.get(..8).unwrap_or(link).to_ascii_lowercase();
    if low.starts_with("https://") {
        Some(link.into())
    } else if let Some(whole) = link.strip_prefix("//") {
        Some(format!("https://{whole}"))
    } else if low.starts_with("http://") {
        Some(format!("https://{}", &link[7..]))
    } else if low.split(['/', '?', '#']).next().is_some_and(|start| start.contains(':')) {
        None
    } else if link.starts_with('/') {
        Some(format!("https://{host}{link}"))
    } else {
        Some(format!("https://{host}{}/{link}", path.rsplit_once('/').map_or("", |(folder, _)| folder)))
    }
}

/// Paints a drawing. Gives its dots, with the colours already dimmed by how clear they are, and its size.
pub fn paint(svg: &[u8]) -> Option<(Vec<u8>, usize, usize)> {
    if svg.len() > MOST_SVG || memchr::memmem::find(svg, b"<svg").is_none() {
        return None;
    }
    let tree = resvg::usvg::Tree::from_data(svg, &resvg::usvg::Options::default(), &resvg::usvg::Resolvers::default()).ok()?;
    let size = tree.size();
    let scale = DRAWN as f32 / size.width().max(size.height());
    let (wide, high) = ((size.width() * scale).round().max(1.0) as u32, (size.height() * scale).round().max(1.0) as u32);
    let mut dots = resvg::tiny_skia::Pixmap::new(wide, high)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut dots.as_mut());
    Some((dots.take(), wide as usize, high as usize))
}

/// With this word the program is only a painter: it reads one drawing, writes the dots of its disc and ends.
pub const PAINTER: &str = "--paint";

/// The painter itself. A drawing that brings it down brings down nothing else.
pub fn be_painter() {
    crate::apart::answer(MOST_SVG, |svg| paint(svg).and_then(|(dots, wide, high)| dress(&dots, wide, high)));
}

pub fn is_drawing(bytes: &[u8]) -> bool {
    bytes.len() <= MOST_SVG && memchr::memmem::find(&bytes[..bytes.len().min(4096)], b"<svg").is_some()
}

/// Paints a drawing in a process of its own and fits it into the disc. The library that paints can be stopped by a drawing that somebody broke on
/// purpose, and nobody may stop this program by sending a mail.
pub fn paint_apart(program: &Path, svg: &[u8]) -> Option<Vec<u8>> {
    crate::apart::ask(program, &[PAINTER], svg.to_vec(), BYTES, Duration::from_secs(3)).filter(|dots| dots.len() == BYTES)
}

type Dot = [f32; 4];

/// Fits a picture into the disc: a photo fills it, and a logo stands whole in the middle on the ground that it brings, or on one that shows it.
/// `None` when it is too small to be sharp, or when there is nothing on it.
pub fn dress(dots: &[u8], wide: usize, high: usize) -> Option<Vec<u8>> {
    const SMALL: usize = 32;
    if wide.max(high) < SMALL || wide.min(high) < 8 || dots.len() < wide * high * 4 {
        return None;
    }
    let dot = |x: usize, y: usize| -> [u8; 4] { let at = (y * wide + x) * 4; [dots[at], dots[at + 1], dots[at + 2], dots[at + 3]] };
    let edge = || (0..wide).flat_map(|x| [(x, 0), (x, high - 1)]).chain((0..high).flat_map(|y| [(0, y), (wide - 1, y)])).map(|(x, y)| dot(x, y));
    let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 24);
    let first = dot(0, 0);
    let (d, is_square) = (WIDE as f32, wide.max(high) * 10 <= wide.min(high) * 11);
    let center = ((wide - 1) as f32 / 2.0, (high - 1) as f32 / 2.0);
    let radius = wide.min(high) as f32 / 2.0 - 1.0;
    let fills = || (0..720).all(|n| {
        let (sin, cos) = (n as f32 / 2.0).to_radians().sin_cos();
        dot((center.0 + cos * radius) as usize, (center.1 + sin * radius) as usize)[3] > 250
    });
    let plain = edge().all(|one| near(one, first)) && (first[3] > 250 || first[3] < 5);
    let (ground, scale, middle): (Dot, f32, (f32, f32)) = if plain || !is_square || !fills() {
        // Where the logo itself is, without the empty room around it.
        let empty = if first[3] > 250 && plain { first } else { [0; 4] };
        let (mut left, mut top, mut right, mut bottom) = (wide, high, 0, 0);
        let (mut light, mut much) = (0.0_f32, 0.0_f32);
        for y in 0..high {
            for x in 0..wide {
                let one = dot(x, y);
                if !near(one, empty) {
                    (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x), bottom.max(y));
                    light += 0.299 * f32::from(one[0]) + 0.587 * f32::from(one[1]) + 0.114 * f32::from(one[2]);
                    much += f32::from(one[3]);
                }
            }
        }
        if right < left {
            return None;
        }
        let (w, h) = ((right - left + 1) as f32, (bottom - top + 1) as f32);
        let ground = if empty[3] > 0 {
            empty.map(f32::from)
        } else if light / much.max(1.0) > 0.85 {
            [44.0, 44.0, 46.0, 255.0]
        } else {
            [255.0; 4]
        };
        (ground, (d * 0.86 / w.hypot(h)).min(d * 0.7 / w.max(h)), ((left + right) as f32 / 2.0, (top + bottom) as f32 / 2.0))
    } else {
        ([255.0; 4], d / wide.min(high) as f32, center)
    };
    // More than twice as large as it is would be a blur.
    let scale = scale.min(2.0);
    let sample = |x: f32, y: f32| -> Dot {
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        // Beyond its edge a picture without clear parts goes on as it ends, and any other one is clear.
        let of = |x: f32, y: f32| {
            let (inside, on) = (x.clamp(0.0, (wide - 1) as f32), y.clamp(0.0, (high - 1) as f32));
            if first[3] > 250 || (inside, on) == (x, y) { dot(inside as usize, on as usize).map(f32::from) } else { [0.0; 4] }
        };
        let (a, b, c, e) = (of(x0, y0), of(x0 + 1.0, y0), of(x0, y0 + 1.0), of(x0 + 1.0, y0 + 1.0));
        std::array::from_fn(|n| (a[n] * (1.0 - fx) + b[n] * fx) * (1.0 - fy) + (c[n] * (1.0 - fx) + e[n] * fx) * fy)
    };
    // So many looks into the picture for one dot that none of its own is passed over.
    let looks = (1.0 / scale).ceil().clamp(1.0, 8.0) as usize;
    let mut out = Vec::with_capacity(BYTES);
    for y in 0..WIDE {
        for x in 0..WIDE {
            let mut sum = [0.0_f32; 4];
            for n in 0..looks * looks {
                let at = |n: usize, from: usize, middle: f32| (from as f32 + (n as f32 + 0.5) / looks as f32 - d / 2.0) / scale + middle;
                let one = sample(at(n % looks, x, middle.0), at(n / looks, y, middle.1));
                (0..4).for_each(|n| sum[n] += one[n]);
            }
            let one = sum.map(|part| part / (looks * looks) as f32);
            (0..3).for_each(|n| out.push((one[n] + ground[n] * (1.0 - one[3] / 255.0)).round().clamp(0.0, 255.0) as u8));
            out.push(255);
        }
    }
    Some(out)
}

/// A picture that was found is asked for again after so many seconds, and one that was not there a little sooner.
const FRESH: u32 = 90 * 24 * 3600;
const AGAIN: u32 = 14 * 24 * 3600;
/// 100 MB of pictures. No person has so many senders.
const MOST: usize = 4000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Known {
    /// Nobody has looked yet.
    New,
    Nothing,
    /// Where it lies.
    Here(u32),
}

/// What was found, in two files: the dots of all pictures one after the other, so that one read brings a picture that needs no decoding, and a list
/// that only grows, so that a crash loses the last line at most.
pub struct Faces {
    dots: File,
    list: File,
    known: HashMap<String, (Known, u32)>,
    count: u32,
}

impl Faces {
    pub fn open(folder: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(folder)?;
        let (dots, list) = (folder.join("faces.dots"), folder.join("faces.list"));
        let text = std::fs::read(&list).unwrap_or_default();
        let has = std::fs::metadata(&dots).map_or(0, |about| about.len() / BYTES as u64) as u32;
        let mut known = HashMap::new();
        for line in String::from_utf8_lossy(&text).split_inclusive('\n').filter_map(|line| line.strip_suffix('\n')) {
            let mut parts = line.split('\t');
            if let (Some(name), Some(n), Some(at)) = (parts.next(), parts.next().and_then(|n| n.parse::<i64>().ok()), parts.next().and_then(|at| at.parse().ok())) {
                known.insert(name.into(), (u32::try_from(n).ok().filter(|n| *n < has).map_or(Known::Nothing, Known::Here), at));
            }
        }
        let much = known.len() > MOST;
        if much {
            known.clear();
        }
        let list = OpenOptions::new().create(true).append(true).open(list)?;
        if much {
            list.set_len(0)?;
        } else if !text.is_empty() && !text.ends_with(b"\n") {
            (&list).write_all(b"\n")?;
        }
        let dots = OpenOptions::new().create(true).truncate(much).read(true).write(true).open(dots)?;
        Ok(Self { dots, list, known, count: if much { 0 } else { has } })
    }

    /// What is known of an address or a place, and whether it is time to look again.
    pub fn find(&self, name: &str, now: u32) -> (Known, bool) {
        let Some((known, at)) = self.known.get(name) else { return (Known::New, true) };
        (*known, now.saturating_sub(*at) > if *known == Known::Nothing { AGAIN } else { FRESH })
    }

    /// How long ago somebody looked for it, in seconds.
    pub fn age(&self, name: &str, now: u32) -> u32 {
        self.known.get(name).map_or(u32::MAX, |(_, at)| now.saturating_sub(*at))
    }

    /// Takes a picture away for good.
    pub fn forget(&mut self, name: &str) -> io::Result<()> {
        if let Some((Known::Here(n), _)) = self.known.get(name) {
            self.dots.write_all_at(&[0; BYTES], u64::from(*n) * BYTES as u64)?;
        }
        if self.known.remove(name).is_some() {
            self.list.write_all(format!("{name}\t-1\t0\n").as_bytes())?;
        }
        Ok(())
    }

    pub fn dots(&self, n: u32) -> Option<Vec<u8>> {
        let mut out = vec![0; BYTES];
        self.dots.read_exact_at(&mut out, u64::from(n) * BYTES as u64).ok()?;
        Some(out)
    }

    /// Keeps what was found, or that there is nothing. A picture that was there stays when the new look finds none.
    pub fn keep(&mut self, name: &str, dots: Option<&[u8]>, now: u32) -> io::Result<()> {
        let old = match self.known.get(name) {
            Some((Known::Here(n), _)) => Some(*n),
            _ => None,
        };
        let known = match dots.filter(|dots| dots.len() == BYTES) {
            Some(dots) => {
                let n = old.unwrap_or(self.count);
                self.dots.write_all_at(dots, u64::from(n) * BYTES as u64)?;
                self.count = self.count.max(n + 1);
                Known::Here(n)
            }
            None => old.map_or(Known::Nothing, Known::Here),
        };
        let n = if let Known::Here(n) = known { i64::from(n) } else { -1 };
        self.list.write_all(format!("{name}\t{n}\t{now}\n").as_bytes())?;
        self.known.insert(name.into(), (known, now));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_whose_logo_an_address_has() {
        for (address, its) in [
            ("news@mail.shop.co.uk", Some("shop.co.uk")), ("a@Example.COM.", Some("example.com")), ("x7f3@u81.t.harbor.com", Some("harbor.com")), ("ana@gmail.com", None), ("me@printer.local", Some("printer.local")),
            ("me@localhost", None), ("a@192.168.0.1", None), ("a@b/c.com", None), ("nobody", None), ("a@.com", None),
        ] {
            assert_eq!(place(address).as_deref(), its, "{address}");
        }
        assert!(is_public("shop.co.uk") && !is_public("printer.local") && !is_public("harbor.example"));
        for url in ["https://shop.co.uk/a.png?at=10.0.0.1", "http://93.184.215.14/a", "https://a@cdn.shop.com:8443/b", "http://[2606:4700::1111]/x", "https://10.shop.com"] {
            assert!(is_outside(host(url)), "{url}");
        }
        for url in [
            "http://192.168.1.1/reboot", "https://10.0.0.5:8080/logo.png", "http://127.0.0.1/", "http://localhost:631/", "http://router/", "http://nas.local/a", "http://[::1]/", "http://[fe80::1%25en0]/",
            "http://[::ffff:192.168.0.1]/", "http://2130706433/", "http://0x7f.1/", "http://169.254.169.254/latest", "http://100.100.1.1/", "https://shop.com@192.168.1.1/", "http://shop.com.@10.0.0.1", "http://[fd00::1]:80/",
        ] {
            assert!(!is_outside(host(url)), "{url}");
        }
    }

    #[test]
    fn reads_where_a_logo_is() {
        assert_eq!(published("v=BIMI1;l=https://a.com/x.svg;a=https://a.com/x.pem").as_deref(), Some("https://a.com/x.svg"));
        assert_eq!(published("v=BIMI1; L = https://a.com/x.svg").as_deref(), Some("https://a.com/x.svg"));
        for none in ["v=BIMI1; l=; a=;", "v=BIMI1; l=http://a.com/x.svg", "v=spf1 l=https://a.com/x.svg", ""] {
            assert_eq!(published(none), None, "{none}");
        }
        let page = r#"<LINK rel="shortcut icon" href=/f.ico><link rel='icon' sizes="192x192" href='img/192.png?a=1&amp;b=2'><link rel=icon type="image/svg+xml" href="//cdn.a.com/i.svg">
            <link rel="mask-icon" href="/mask.svg"><link rel="stylesheet" href="/a.css"><link href="http://a.com/touch.png" rel="apple-touch-icon"><link rel="icon" href="data:,"><link rel=icon"#;
        assert_eq!(icons(page, "https://www.a.com/id/home?x=/y"), ["https://a.com/touch.png", "https://cdn.a.com/i.svg", "https://www.a.com/id/img/192.png?a=1&b=2", "https://www.a.com/f.ico"]);
        assert_eq!(icons(page, "http://www.a.com/"), [""; 0]);
    }

    fn at(dots: &[u8], x: usize, y: usize) -> [u8; 3] {
        let at = (y * WIDE + x) * 4;
        [dots[at], dots[at + 1], dots[at + 2]]
    }

    #[test]
    fn fits_logos_into_a_disc() {
        let make = |wide: usize, high: usize, f: &dyn Fn(usize, usize) -> [u8; 4]| (0..high).flat_map(|y| (0..wide).map(move |x| (x, y))).flat_map(|(x, y)| f(x, y)).collect::<Vec<u8>>();
        // A wide word on clear ground stands whole on white.
        let clear = dress(&make(200, 100, &|x, y| if (20..180).contains(&x) && (30..70).contains(&y) { [200, 0, 0, 255] } else { [0; 4] }), 200, 100).unwrap();
        assert_eq!((at(&clear, 40, 40), at(&clear, 40, 10), at(&clear, 5, 40)), ([200, 0, 0], [255; 3], [255; 3]));
        // A white one gets a dark ground.
        let white = dress(&make(100, 100, &|x, _| if (30..70).contains(&x) { [255; 4] } else { [0; 4] }), 100, 100).unwrap();
        assert_eq!((at(&white, 40, 40), at(&white, 2, 40)), ([255; 3], [44, 44, 46]));
        // One that brings its ground keeps it, and nothing of it is cut off.
        let own = dress(&make(100, 100, &|x, y| if (5..95).contains(&x) && (5..95).contains(&y) { [255, 255, 0, 255] } else { [0, 0, 90, 255] }), 100, 100).unwrap();
        assert_eq!((at(&own, 40, 40), at(&own, 2, 2), at(&own, 40, 1)), ([255, 255, 0], [0, 0, 90], [0, 0, 90]));
        // A photo fills the disc.
        let photo = dress(&make(120, 120, &|x, y| [x as u8, y as u8, 9, 255]), 120, 120).unwrap();
        assert!(at(&photo, 0, 40)[0] < 3 && at(&photo, 79, 40)[0] > 115);
        assert!(dress(&make(16, 16, &|_, _| [9, 9, 9, 255]), 16, 16).is_none(), "too small");
        assert!(dress(&make(64, 64, &|_, _| [9, 9, 9, 255]), 64, 64).is_none(), "nothing on it");
    }

    #[test]
    fn paints_drawings() {
        let (dots, wide, high) = paint(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 5"><rect width="10" height="5" fill="#0a0"/></svg>"##).unwrap();
        assert_eq!((wide, high, &dots[..4]), (256, 128, &[0, 170, 0, 255][..]));
        for bad in ["", "<svg", "<svg><g>", "<html></html>", r#"<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0"/>"#] {
            assert!(paint(bad.as_bytes()).is_none(), "{bad}");
        }
    }

    #[test]
    fn takes_nothing_from_a_painter_that_fails() {
        for program in ["/bin/cat", "/bin/false", "/usr/bin/yes", "/no/such/program"] {
            assert!(paint_apart(Path::new(program), b"<svg/>").is_none(), "{program}");
        }
    }

    #[test]
    fn keeps_what_was_found() {
        let folder = std::env::temp_dir().join(format!("faces-{}", std::process::id()));
        let (red, blue) = (vec![1; BYTES], vec![2; BYTES]);
        let mut faces = Faces::open(&folder).unwrap();
        assert_eq!(faces.find("a.com", 100), (Known::New, true));
        faces.keep("a.com", Some(&red), 100).unwrap();
        faces.keep("b.com", None, 100).unwrap();
        faces.keep("c.com", Some(&blue), 100).unwrap();
        faces.keep("c.com", None, 200).unwrap();
        (&faces.list).write_all(b"d.com\t7").unwrap();
        drop(faces);
        let mut faces = Faces::open(&folder).unwrap();
        assert_eq!((faces.find("a.com", 100), faces.find("b.com", 101)), ((Known::Here(0), false), (Known::Nothing, false)));
        assert_eq!((faces.find("a.com", 101 + FRESH).1, faces.find("b.com", 101 + AGAIN).1), (true, true));
        assert_eq!((faces.find("c.com", 200), faces.find("d.com", 1).0, faces.dots(1)), ((Known::Here(1), false), Known::New, Some(blue.clone())));
        faces.keep("a.com", Some(&blue), 300).unwrap();
        faces.keep("e.com", Some(&red), 300).unwrap();
        assert_eq!((faces.dots(0), faces.find("e.com", 300).0), (Some(blue), Known::Here(2)));
        faces.forget("a.com").unwrap();
        let faces = Faces::open(&folder).unwrap();
        assert_eq!((faces.find("a.com", AGAIN + 1), faces.dots(0)), ((Known::Nothing, true), Some(vec![0; BYTES])));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
