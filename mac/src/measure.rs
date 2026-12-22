//! Measures the running window. Does nothing unless the program was started with `--uji <file>`.
use std::cell::{OnceCell, RefCell};
use std::process::Command;
use std::ptr::NonNull;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use objc2::rc::Retained;
use objc2::{AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWindow};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSDictionary, NSObject, NSRunLoop, NSRunLoopCommonModes};
use objc2_quartz_core::CADisplayLink;
use objc2_web_kit::WKWebView;
use serde_json::{Value, json};

use crate::sample::CONVERSATIONS;

/// Points per frame at 120 pictures a second: reading, a quick swipe, a hard fling, and dragging the scroller through the whole list.
const SPEEDS: [(&str, f64); 4] = [("pelan", 10.0), ("cepat", 50.0), ("lempar", 400.0), ("tarik_penggulung", 70_000.0)];
const CLICKS: usize = 60;
const FRAMES: usize = 360;

enum Step {
    Start(usize),
    Rest { until: Instant, next: Box<Step> },
    /// Opens mail `done` of a round, either the neighbour of the last one or one far away.
    Click { far: bool, done: usize },
    Wait { far: bool, done: usize, since: Instant },
    Scroll { speed: usize, frame: usize },
    Idle { since: Instant, before: f64 },
    /// Pictures of the window: the first mail open, and the far end of the list.
    First,
    End,
    Report,
    Done,
}

struct Run {
    step: Step,
    near: Vec<f64>,
    far: Vec<f64>,
    frames: Vec<Vec<f64>>,
    last: f64,
    period: f64,
    start: f64,
    memory: Value,
    idle: f64,
}

struct Meter {
    out: String,
    run: RefCell<Run>,
    link: OnceCell<Retained<CADisplayLink>>,
}

thread_local! {
    static METER: OnceCell<Retained<Ticker>> = const { OnceCell::new() };
}

define_class!(
    // SAFETY: NSObject has no conditions for subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "EmailTicker"]
    #[ivars = Meter]
    struct Ticker;

    impl Ticker {
        #[unsafe(method(tick:))]
        fn tick(&self, link: &CADisplayLink) {
            self.advance(link);
        }

        #[unsafe(method(resume))]
        fn resume(&self) {
            if let Some(link) = self.ivars().link.get() {
                link.setPaused(false);
            }
        }
    }
);

pub fn start(mtm: MainThreadMarker) {
    let mut args = std::env::args().skip_while(|a| a != "--uji").skip(1);
    let Some(out) = args.next() else { return };
    let run = Run {
        step: Step::Start(0), near: vec![], far: vec![], frames: vec![vec![]; SPEEDS.len()], last: 0.0, period: 0.0, start: 0.0, memory: Value::Null, idle: 0.0,
    };
    let this = Ticker::alloc(mtm).set_ivars(Meter { out, run: RefCell::new(run), link: OnceCell::new() });
    // SAFETY: the usual way to make an object.
    let this: Retained<Ticker> = unsafe { msg_send![super(this), init] };
    crate::with_window(|w| {
        // SAFETY: `tick:` exists above and takes the display link. The ticker lives as long as the program.
        let link = unsafe {
            let link = w.list.displayLinkWithTarget_selector(&this, sel!(tick:));
            link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes);
            link
        };
        this.ivars().link.set(link).ok();
    });
    METER.with(|m| m.set(this).ok());
}

/// The web view reports that mail `n` is on the screen.
pub fn painted(n: usize) {
    METER.with(|m| {
        let Some(meter) = m.get() else { return };
        let mut run = meter.ivars().run.borrow_mut();
        if let Step::Wait { far, done, since } = run.step
            && target(far, done) == n
        {
            let took = since.elapsed().as_secs_f64() * 1000.0;
            if far { run.far.push(took) } else { run.near.push(took) }
            let next = if !far && done == 0 {
                Step::First
            } else if done + 1 < CLICKS {
                Step::Click { far, done: done + 1 }
            } else if far {
                Step::Scroll { speed: 0, frame: 0 }
            } else {
                Step::Click { far: true, done: 0 }
            };
            run.step = rest(0.25, next);
        }
    });
}

fn target(far: bool, done: usize) -> usize {
    if far { (done + 1) * 7919 * 13 % CONVERSATIONS } else { done }
}

fn rest(seconds: f64, next: Step) -> Step {
    Step::Rest { until: Instant::now() + std::time::Duration::from_secs_f64(seconds), next: Box::new(next) }
}

impl Ticker {
    /// Decides under the borrow, acts after it: opening a mail comes back to `painted`.
    fn advance(&self, link: &CADisplayLink) {
        let mut click = None;
        let mut scroll = None;
        let (mut picture, mut end) = (None, false);
        {
            let mut run = self.ivars().run.borrow_mut();
            let run = &mut *run;
            let (now, before) = (link.timestamp(), run.last);
            run.last = now;
            run.step = match std::mem::replace(&mut run.step, Step::Done) {
                // The first tick comes before the first picture, the third one safely after it.
                Step::Start(2) => {
                    run.start = since_start_ms();
                    run.period = link.duration();
                    rest(1.5, Step::Click { far: false, done: 0 })
                }
                Step::Start(n) => Step::Start(n + 1),
                Step::Rest { until, next } if Instant::now() >= until => *next,
                Step::Click { far, done } => {
                    click = Some((far, target(far, done)));
                    Step::Wait { far, done, since: Instant::now() }
                }
                // A mail that never shows must not stop the whole run.
                Step::Wait { far, done, since } if since.elapsed().as_secs() >= 5 => {
                    if far { run.far.push(5000.0) } else { run.near.push(5000.0) }
                    if done + 1 < CLICKS { Step::Click { far, done: done + 1 } } else { Step::Scroll { speed: 0, frame: 0 } }
                }
                Step::Scroll { speed, frame } => {
                    if frame > 0 {
                        run.frames[speed].push((now - before) * 1000.0);
                    }
                    scroll = Some((speed, frame));
                    if frame < FRAMES {
                        Step::Scroll { speed, frame: frame + 1 }
                    } else if speed + 1 < SPEEDS.len() {
                        rest(0.5, Step::Scroll { speed: speed + 1, frame: 0 })
                    } else {
                        rest(3.0, Step::Idle { since: Instant::now(), before: -1.0 })
                    }
                }
                Step::Idle { before, .. } if before < 0.0 => {
                    let (memory, cpu) = processes();
                    run.memory = memory;
                    // The meter itself wakes the program 120 times a second, so it sleeps meanwhile.
                    link.setPaused(true);
                    // SAFETY: `resume` exists above and ignores the empty argument.
                    let () = unsafe { msg_send![self, performSelector: sel!(resume), withObject: std::ptr::null::<NSObject>(), afterDelay: 10.0] };
                    Step::Idle { since: Instant::now(), before: cpu }
                }
                Step::Idle { since, before } => {
                    let used = (processes().1 - before) / since.elapsed().as_secs_f64() * 100.0;
                    run.idle = used;
                    Step::End
                }
                Step::First => {
                    picture = Some(1);
                    rest(0.3, Step::Click { far: false, done: 1 })
                }
                Step::End => {
                    end = true;
                    rest(1.0, Step::Report)
                }
                Step::Report => {
                    link.invalidate();
                    self.report(run);
                    Step::Done
                }
                same => same,
            };
        }
        crate::with_window(|w| {
            if let Some((far, n)) = click {
                if far {
                    w.list.show_from(n);
                    w.list.choose(n);
                } else {
                    w.list.step(1);
                }
            }
            if let Some((speed, frame)) = scroll {
                let step = SPEEDS[speed].1;
                w.list.scroll_to(100_000.0 * speed as f64 + step * frame as f64);
            }
            if end {
                w.list.show_from(CONVERSATIONS - 1);
                w.list.choose(CONVERSATIONS - 3);
            }
            if let Some(n) = picture {
                shoot(&w.window, &format!("{}.{n}.png", self.ivars().out));
            }
        });
    }

    fn report(&self, run: &Run) {
        crate::with_window(|w| shoot(&w.window, &format!("{}.2.png", self.ivars().out)));
        let scrolling: Vec<Value> = SPEEDS.iter().zip(&run.frames).map(|((name, _), gaps)| {
            let missed: f64 = gaps.iter().map(|g| (g / (run.period * 1000.0)).round() - 1.0).sum();
            json!({ "jenis": name, "jeda_gambar_ms": spread(gaps), "gambar_terlewat": missed, "dari": gaps.len() })
        }).collect();
        let result = json!({
            "mulai_ms": run.start.round(), "layar_hz": (1.0 / run.period).round(),
            "klik_pertama_ms": spread(&run.near[..1]), "klik_tetangga_ms": spread(&run.near[1..]), "klik_jauh_ms": spread(&run.far),
            "gulir": scrolling, "baris_hidup": rows(), "memori": run.memory, "cpu_diam_persen": run.idle,
        });
        // The file appears complete or not at all, because the script waits for it.
        let part = format!("{}.part", self.ivars().out);
        std::fs::write(&part, format!("{result:#}\n")).and_then(|()| std::fs::rename(&part, &self.ivars().out)).expect("the result file can be written");
    }
}

/// Saves a picture of our own window, which needs no permission. Newer systems may have dropped the call, so it is looked up first.
fn shoot(window: &NSWindow, path: &str) {
    type Call = unsafe extern "C" fn(CGRect, u32, u32, u32) -> *mut CGImage;
    const ONLY_THIS_WINDOW: u32 = 1 << 3;
    const WITHOUT_SHADOW_AND_SHARP: u32 = 1 | 1 << 3;
    let all = CGRect::new(CGPoint::new(f64::INFINITY, f64::INFINITY), CGSize::new(0.0, 0.0));
    // SAFETY: the call has this signature in CGWindow.h, and it hands over an image that we own.
    unsafe {
        let call = libc::dlsym(libc::RTLD_DEFAULT, c"CGWindowListCreateImage".as_ptr());
        if call.is_null() {
            return eprintln!("sistem ini tidak punya CGWindowListCreateImage");
        }
        let call: Call = std::mem::transmute(call);
        let Some(image) = NonNull::new(call(all, ONLY_THIS_WINDOW, window.windowNumber() as u32, WITHOUT_SHADOW_AND_SHARP)) else {
            return eprintln!("gambar jendela kosong");
        };
        let image = CFRetained::from_raw(image);
        let bitmap = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
        if let Some(png) = bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) {
            std::fs::write(path, png.to_vec()).unwrap_or_else(|e| eprintln!("{path}: {e}"));
        }
    }
}

fn rows() -> usize {
    let mut count = 0;
    crate::with_window(|w| count = w.list.rows());
    count
}

fn spread(values: &[f64]) -> Value {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let at = |p: f64| v.get(((v.len() as f64 * p).ceil() as usize).max(1) - 1).map(|x| (x * 10.0).round() / 10.0);
    json!({ "tengah": at(0.5), "p95": at(0.95), "terburuk": at(1.0) })
}

/// Milliseconds since the system started this process.
fn since_start_ms() -> f64 {
    // SAFETY: the buffer has the size that is passed along, and all zeros is a valid value.
    let info = unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = size_of::<libc::proc_bsdinfo>() as i32;
        libc::proc_pidinfo(std::process::id() as i32, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size);
        info
    };
    let started = info.pbi_start_tvsec as f64 * 1000.0 + info.pbi_start_tvusec as f64 / 1000.0;
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |now| now.as_secs_f64() * 1000.0 - started)
}

/// Memory of this program and of the web view's helpers, counted like Edison's was: with `ps`. Also their processor seconds so far.
fn processes() -> (Value, f64) {
    let mut ids = vec![("app", std::process::id() as i32)];
    crate::with_window(|w| ids.extend(helpers(&w.reader.web)));
    let mut cpu = 0.0;
    let list: Vec<Value> = ids.iter().map(|(name, id)| {
        let shown = Command::new("/bin/ps").args(["-o", "rss=,cputime=", "-p", &id.to_string()]).output();
        let shown = shown.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let mut parts = shown.split_whitespace();
        let rss = parts.next().and_then(|r| r.parse::<f64>().ok()).unwrap_or(0.0) / 1024.0;
        cpu += parts.next().unwrap_or("0").split(':').fold(0.0, |sum, p| sum * 60.0 + p.parse::<f64>().unwrap_or(0.0));
        json!({ "proses": name, "ps_mb": rss.round(), "nyata_mb": footprint(*id).round() })
    }).collect();
    (json!(list), cpu)
}

/// The web view's helper processes. WebKit names them only through private calls, so this stays in the measuring code.
fn helpers(web: &WKWebView) -> Vec<(&'static str, i32)> {
    let mut found = vec![];
    // SAFETY: each call is made only when the object says it has the method, and all three return a pid_t.
    unsafe {
        if msg_send![web, respondsToSelector: sel!(_webProcessIdentifier)] {
            found.push(("isi email", msg_send![web, _webProcessIdentifier]));
        }
        if msg_send![web, respondsToSelector: sel!(_gpuProcessIdentifier)] {
            found.push(("gambar", msg_send![web, _gpuProcessIdentifier]));
        }
        let store = web.configuration().websiteDataStore();
        if msg_send![&store, respondsToSelector: sel!(_networkProcessIdentifier)] {
            found.push(("jaringan", msg_send![&store, _networkProcessIdentifier]));
        }
    }
    found.retain(|(_, id)| *id > 0);
    found
}

/// What the process really costs in megabytes: the figure of the Activity Monitor, without pages shared with others.
fn footprint(id: i32) -> f64 {
    // SAFETY: the buffer is the one that version 4 of this call fills.
    unsafe {
        let mut info: libc::rusage_info_v4 = std::mem::zeroed();
        libc::proc_pid_rusage(id, libc::RUSAGE_INFO_V4, (&raw mut info).cast());
        info.ri_phys_footprint as f64 / 1_048_576.0
    }
}
