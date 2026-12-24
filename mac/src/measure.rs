//! Measures the running window. Does nothing unless the program was started with `--measure <file>`.
use std::cell::{Cell, OnceCell, RefCell};
use std::ffi::c_void;
use std::io::Write;
use std::process::Command;
use std::ptr::NonNull;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use objc2::rc::Retained;
use objc2::{AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSBitmapImageFileType, NSBitmapImageRep, NSWindow};
use objc2_core_foundation::{CFArray, CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSDictionary, NSObject, NSRunLoop, NSRunLoopCommonModes};
use objc2_quartz_core::{CADisplayLink, CATransaction};
use objc2_web_kit::WKWebView;
use serde_json::{Value, json};

use engine::worker::Event;
use engine::place::Folder;

use crate::mails::{Place, START};

/// Points per frame at 120 pictures a second: reading, a quick swipe, a hard fling, and dragging the scroller through the whole list. The last
/// one goes up and down in the open mail.
const SPEEDS: [(&str, f64); 5] = [("slow", 10.0), ("fast", 50.0), ("fling", 400.0), ("scroller", 50_000.0), ("mail", 20.0)];
/// Half of them with `--short`, which also leaves out the look at the idle program.
const CLICKS: usize = 60;
/// Typed letter by letter, as a person would.
const TYPED: [&str; 7] = ["invoice december", "thursday meeting", "from:hannah bottles", "is:unread", "n", "stock report has:attachment", "hannah whit"];
const FRAMES: usize = 360;

enum Step {
    Start(usize),
    Rest { until: Instant, next: Box<Step> },
    /// Opens mail `done` of a round, either the neighbour of the last one or one far away.
    Click { far: bool, done: usize },
    Wait { far: bool, done: usize, mail: u32, since: Instant },
    /// Types or goes to a place, and waits until the list has been drawn.
    Act(usize),
    Listing { act: usize, since: Instant },
    Scroll { speed: usize, frame: usize },
    /// Three times in a row, with the processor seconds of each process before it.
    Idle { since: Instant, before: Vec<(&'static str, f64)> },
    /// Pictures of the window: the first mail open, and the far end of the list.
    First,
    End,
    Report,
    Done,
}

#[derive(Clone)]
enum Act {
    Type(String),
    Go(Place),
    Picture(u32),
}

struct Run {
    step: Step,
    acts: Vec<Act>,
    /// From the key or the click to the finished picture, and the part of it that the engine took.
    lists: Vec<(Act, f64, f64)>,
    /// What the window did for each of them.
    listed: Vec<Vec<(&'static str, f64)>>,
    near: Vec<f64>,
    far: Vec<f64>,
    /// What each of those clicks was made of.
    parts: [Vec<Vec<(&'static str, f64)>>; 2],
    /// The same for each way of scrolling, all pictures together.
    rolled: Vec<Vec<(&'static str, f64)>>,
    frames: Vec<Vec<f64>>,
    last: f64,
    period: f64,
    start: f64,
    memory: Value,
    idle: Vec<Vec<(&'static str, f64)>>,
}

struct Meter {
    out: String,
    run: RefCell<Run>,
    link: OnceCell<Retained<CADisplayLink>>,
}

thread_local! {
    static STEPS: RefCell<Vec<(&'static str, f64)>> = const { RefCell::new(vec![]) };
    /// The parts of the work since the last click.
    static PARTS: RefCell<Vec<(&'static str, f64)>> = const { RefCell::new(vec![]) };
    /// When the last part of a click ended whose time is known.
    static LAP: Cell<Option<Instant>> = const { Cell::new(None) };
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

pub fn on() -> bool {
    ["--measure", "--memory", "--shots", "--leave", "--quit"].iter().any(|name| crate::option(name).is_some())
}

/// When a step of the start was done, in milliseconds since the system started this process.
pub fn mark(step: &'static str) {
    if crate::option("--measure").is_some() {
        STEPS.with_borrow_mut(|steps| steps.push((step, since_start_ms().round())));
    }
}

/// How long a part of the work takes. While nothing is measured this only does the work.
pub fn part<R>(name: &'static str, work: impl FnOnce() -> R) -> R {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !ON.get_or_init(|| crate::option("--measure").is_some()) {
        return work();
    }
    let since = Instant::now();
    let done = work();
    note(name, since.elapsed().as_secs_f64() * 1000.0);
    done
}

fn note(name: &'static str, took: f64) {
    PARTS.with_borrow_mut(|parts| match parts.iter_mut().find(|part| part.0 == name) {
        Some(part) => part.1 += took,
        None => parts.push((name, took)),
    });
}

/// The time since the last lap of a click, as a part of the work. It finds what lies between the parts that are measured by themselves.
pub fn lap(name: &'static str) {
    if let Some(since) = LAP.get() {
        LAP.set(Some(Instant::now()));
        note(name, since.elapsed().as_secs_f64() * 1000.0);
    }
}

/// With `--log <file>` what happens to the window and to the program, each with its time.
pub fn log(what: &str) {
    if let Some(path) = crate::option("--log")
        && let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path)
    {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis());
        let _ = writeln!(file, "{now} {} {what}", std::process::id());
    }
}

/// With `--proof` a picture of what the screen has of the window at this moment.
pub fn proof(window: &NSWindow) {
    if let Some(path) = crate::option("--proof") {
        shoot(window, &path);
    }
}

/// With `--asleep` nothing is woken before there is something to draw, to see what the early call is worth.
pub fn asleep() -> bool {
    static ASLEEP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ASLEEP.get_or_init(|| std::env::args().any(|a| a == "--asleep"))
}

fn short() -> bool {
    std::env::args().any(|a| a == "--short")
}

fn clicks() -> usize {
    if short() { CLICKS / 2 } else { CLICKS }
}

fn live() -> bool {
    std::env::args().any(|a| a == "--idle")
}

fn steps() -> Value {
    STEPS.with_borrow(|steps| json!(steps))
}

/// Complete or not at all, because the script waits for it.
fn write(out: &str, result: &Value) {
    let part = format!("{out}.part");
    std::fs::write(&part, format!("{result:#}\n")).and_then(|()| std::fs::rename(&part, out)).expect("the result file can be written");
}

/// `--memory <file>`: what the program takes after the start, after reading, and out of sight. Ends by itself.
fn memory(out: String) {
    std::thread::spawn(move || {
        let taken = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let on = |wait: u64, what: &'static str, act: fn(&crate::Window)| {
            std::thread::sleep(std::time::Duration::from_millis(wait));
            dispatch2::DispatchQueue::main().exec_sync(move || crate::with_window(act));
            std::thread::sleep(std::time::Duration::from_millis(if what.is_empty() { 120 } else { 400 }));
            if !what.is_empty() {
                // Only the main thread knows this.
                let mut rests = false;
                dispatch2::DispatchQueue::main().exec_sync(|| rests = crate::rests());
                taken.lock().expect("no other thread").push(json!({ "when": what, "mb": footprint(std::process::id() as i32).round(), "rests": rests }));
            }
        };
        on(3000, "after the start", |_| ());
        (0..60).for_each(|_| on(0, "", |w| w.list.step(1)));
        on(0, "after 60 mails", |_| ());
        on(5000, "5 seconds later", |_| ());
        // Time for the script to look at it with the tools of macOS.
        let _ = std::fs::write(format!("{out}.ready"), "");
        // As the red button does it. With `--unseen 3` the pictures go three seconds later.
        on(7000, "", |w| w.window.performClose(None));
        on(6000, "out of sight", |_| ());
        let _ = std::fs::write(format!("{out}.hidden"), "");
        on(5000, "", |w| w.window.makeKeyAndOrderFront(None));
        on(1500, "seen again", |w| if let Some(path) = crate::option("--again") { shoot(&w.window, &path) });
        write(&out, &json!(*taken.lock().expect("no other thread")));
        std::process::exit(0);
    });
}

/// `--shots <folder>`: the pictures of the window for the README. A mail that is open, a newsletter, and a search. At the end an account is opened for
/// the first time in this program, and `account.txt` says whether all of its folders were on the screen at once. Ends by itself.
fn shots(folder: String) {
    fn look_for(w: &crate::Window, text: &str) {
        w.header.write(text);
        w.search(text);
    }
    std::thread::spawn(move || {
        let steps: [(&str, fn(&crate::Window)); 8] = [
            ("", |w| w.list.step(1)), ("mail", |_| ()),
            ("", |w| look_for(w, "subject:newsletter")), ("newsletter", |w| w.list.step(1)),
            ("", |w| look_for(w, "invoice december")), ("search", |w| w.list.step(1)),
            ("", |w| {
                w.places.choose(crate::sidebar::first());
                w.window.displayIfNeeded();
                CATransaction::flush();
                let all = w.places.unfolded().is_some_and(|folders| folders >= engine::place::Folder::LISTED.len());
                let _ = std::fs::write(format!("{}/account.txt", crate::option("--shots").unwrap_or_default()), if all { "whole" } else { "not whole" });
            }), ("account", |_| ()),
        ];
        std::thread::sleep(std::time::Duration::from_secs(2));
        for (name, act) in steps {
            dispatch2::DispatchQueue::main().exec_sync(move || crate::with_window(act));
            std::thread::sleep(std::time::Duration::from_millis(1000));
            if !name.is_empty() {
                let path = format!("{folder}/{name}.png");
                dispatch2::DispatchQueue::main().exec_sync(move || crate::with_window(|w| shoot(&w.window, &path)));
            }
        }
        std::process::exit(0);
    });
}

pub fn start(mtm: MainThreadMarker) {
    if let Some(folder) = crate::option("--shots") {
        shots(folder);
    }
    if let Some(folder) = crate::option("--tour") {
        crate::tour::start(folder);
    }
    if let Some(folder) = crate::option("--demo") {
        crate::demo::start(folder);
    }
    if let Some(out) = crate::option("--memory") {
        memory(out);
    }
    // `--leave <seconds>`: closes the window, so that the program starts again without one as soon as another app is in front.
    if crate::option("--leave").is_some() && !crate::quiet::on() {
        let soon = dispatch2::DispatchTime::try_from(std::time::Duration::from_secs(2)).unwrap_or(dispatch2::DispatchTime::NOW);
        let _ = dispatch2::DispatchQueue::main().after(soon, || crate::with_window(|w| w.window.performClose(None)));
    }
    // `--quit <seconds>`: ends the way Quit in the menu does it.
    if let Some(seconds) = crate::option("--quit").and_then(|seconds| seconds.parse().ok()) {
        let then = dispatch2::DispatchTime::try_from(std::time::Duration::from_secs(seconds)).unwrap_or(dispatch2::DispatchTime::NOW);
        let _ = dispatch2::DispatchQueue::main().after(then, || {
            if let Some(mtm) = MainThreadMarker::new() {
                NSApplication::sharedApplication(mtm).terminate(None);
            }
        });
    }
    let mut args = std::env::args().skip_while(|a| a != "--measure").skip(1);
    let Some(out) = args.next() else { return };
    let mut acts = vec![];
    for (n, text) in TYPED.into_iter().enumerate() {
        acts.extend((1..=text.len()).map(|end| Act::Type(text[..end].into())));
        if n == 0 {
            acts.push(Act::Picture(3));
        }
    }
    acts.push(Act::Type(String::new()));
    for account in (0..18).map(Some).chain([None]) {
        acts.push(Act::Go(Place { account, ..START }));
    }
    acts.extend([Folder::Spam, Folder::Drafts, Folder::Unread].map(|folder| Act::Go(Place { account: Some(17), folder })));
    acts.extend(Folder::GATHERED.map(|folder| Act::Go(Place { account: None, folder })));
    acts.push(Act::Picture(4));
    acts.push(Act::Go(START));
    let run = Run {
        acts, lists: vec![], listed: vec![], step: Step::Start(0), near: vec![], far: vec![], parts: [vec![], vec![]], rolled: vec![], frames: vec![vec![]; SPEEDS.len()], last: 0.0, period: 0.0, start: 0.0, memory: Value::Null, idle: vec![],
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

/// The web view reports that a mail is on the screen.
pub fn painted(shown: u32) {
    METER.with(|m| {
        let Some(meter) = m.get() else { return };
        let mut run = meter.ivars().run.borrow_mut();
        if let Step::Wait { far, done, mail, since } = run.step
            && mail == shown
        {
            lap("after drawing");
            LAP.set(None);
            let took = since.elapsed().as_secs_f64() * 1000.0;
            if far { run.far.push(took) } else { run.near.push(took) }
            run.parts[usize::from(far)].push(PARTS.take());
            let next = if !far && done == 0 {
                Step::First
            } else if done + 1 < clicks() {
                Step::Click { far, done: done + 1 }
            } else if far {
                Step::Act(0)
            } else {
                Step::Click { far: true, done: 0 }
            };
            run.step = rest(0.25, next);
        }
    });
}

/// The window has another list, which took the engine so long.
pub fn listed(engine: f64) {
    METER.with(|m| {
        let Some(meter) = m.get() else { return };
        let Step::Listing { act, since } = meter.ivars().run.borrow().step else { return };
        // Drawing now instead of at the end of this turn makes it part of the figure. The rows are layers, which only the second call draws.
        crate::with_window(|w| part("window drawn", || {
            w.window.displayIfNeeded();
            CATransaction::flush();
        }));
        LAP.set(None);
        let mut run = meter.ivars().run.borrow_mut();
        let done = run.acts[act].clone();
        run.lists.push((done, since.elapsed().as_secs_f64() * 1000.0, engine));
        run.listed.push(PARTS.take());
        run.step = rest(0.06, Step::Act(act + 1));
    });
}

fn target(far: bool, done: usize, rows: usize) -> usize {
    if far { (done + 1) * 7919 * 13 % rows } else { done }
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
        let mut act = None;
        let (mut rows, mut mails) = (0, None);
        crate::with_window(|w| {
            rows = w.list.len();
            mails = Some(w.list.clone());
        });
        let Some(list) = mails else { return };
        {
            let mut run = self.ivars().run.borrow_mut();
            let run = &mut *run;
            let (now, before) = (link.timestamp(), run.last);
            run.last = now;
            run.step = match std::mem::replace(&mut run.step, Step::Done) {
                // The first tick comes before the first picture, the third one safely after it.
                Step::Start(2) => {
                    run.start = since_start_ms();
                    mark("first picture");
                    // Only the start is measured, many times in a row.
                    if std::env::args().any(|a| a == "--start-only") {
                        // What the start took of the memory shows a moment later.
                        let out = self.ivars().out.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(700));
                            let mb = footprint(std::process::id() as i32).round();
                            dispatch2::DispatchQueue::main().exec_async(move || {
                                write(&out, &json!({ "steps": steps(), "mb": mb }));
                                std::process::exit(0);
                            });
                        });
                    }
                    run.period = link.duration();
                    // Accounts that are asked all the time, and otherwise nothing: twice as if looked at and twice as if not.
                    if live() { rest(20.0, Step::Idle { since: Instant::now(), before: vec![] }) } else { rest(1.5, Step::Click { far: false, done: 0 }) }
                }
                Step::Start(n) => Step::Start(n + 1),
                Step::Rest { until, next } if Instant::now() >= until => *next,
                Step::Click { far, done } => {
                    let n = target(far, done, rows);
                    click = Some((far, n));
                    Step::Wait { far, done, mail: list.mail(n).unwrap_or_default(), since: Instant::now() }
                }
                // A mail that never shows must not stop the whole run.
                Step::Act(n) => match run.acts.get(n) {
                    None => rest(0.5, Step::Scroll { speed: 0, frame: 0 }),
                    Some(Act::Picture(n_picture)) => {
                        picture = Some(*n_picture);
                        rest(0.1, Step::Act(n + 1))
                    }
                    Some(next) => {
                        act = Some(next.clone());
                        PARTS.take();
                        Step::Listing { act: n, since: Instant::now() }
                    }
                },
                Step::Wait { far, done, since, .. } if since.elapsed().as_secs() >= 5 => {
                    if far { run.far.push(5000.0) } else { run.near.push(5000.0) }
                    if done + 1 < clicks() { Step::Click { far, done: done + 1 } } else { Step::Act(0) }
                }
                Step::Scroll { speed, frame } => {
                    if frame > 0 {
                        run.frames[speed].push((now - before) * 1000.0);
                    } else {
                        PARTS.take();
                    }
                    if frame == FRAMES {
                        run.rolled.push(PARTS.take());
                    }
                    scroll = Some((speed, frame));
                    if frame < FRAMES {
                        Step::Scroll { speed, frame: frame + 1 }
                    } else if speed + 1 < SPEEDS.len() {
                        rest(0.5, Step::Scroll { speed: speed + 1, frame: 0 })
                    } else if short() {
                        run.memory = processes().0;
                        Step::End
                    } else {
                        rest(3.0, Step::Idle { since: Instant::now(), before: vec![] })
                    }
                }
                Step::Idle { since, before } => {
                    let (memory, cpu) = processes();
                    let seconds = since.elapsed().as_secs_f64();
                    if before.is_empty() {
                        run.memory = memory;
                    } else {
                        run.idle.push(cpu.iter().zip(&before).map(|((name, now), (_, then))| (*name, ((now - then) / seconds * 1000.0).round() / 10.0)).collect());
                    }
                    if live() && run.idle.len() == 2 {
                        crate::with_mails(|mails| mails.tell(Event::Front(false)));
                    }
                    if run.idle.len() == if live() { 4 } else { 3 } {
                        Step::End
                    } else {
                        // The meter itself wakes the program 120 times a second, so it sleeps meanwhile.
                        link.setPaused(true);
                        // SAFETY: `resume` exists above and ignores the empty argument.
                        let () = unsafe { msg_send![self, performSelector: sel!(resume), withObject: std::ptr::null::<NSObject>(), afterDelay: if live() { 15.0 } else { 8.0 }] };
                        Step::Idle { since: Instant::now(), before: cpu }
                    }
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
                PARTS.take();
                if far {
                    w.list.show_from(n);
                    w.list.choose(n);
                } else {
                    w.list.step(1);
                }
                // What the click itself does is in the other parts.
                LAP.set(Some(Instant::now()));
            }
            if let Some((speed, frame)) = scroll {
                let step = SPEEDS[speed].1;
                match SPEEDS[speed].0 {
                    "mail" => w.reader.scroll_to(step * frame as f64),
                    _ => w.list.scroll_to(100_000.0 * speed as f64 + step * frame as f64),
                }
            }
            if end {
                w.places.choose(Place { account: Some(17), ..START });
            }
            let is_list = matches!(act, Some(Act::Type(_) | Act::Go(_)));
            match act {
                Some(Act::Type(text)) => part("key pressed", || w.header.search(&text)),
                Some(Act::Go(place)) => part("folder pressed", || w.places.choose(place)),
                _ => {}
            }
            if is_list {
                LAP.set(Some(Instant::now()));
            }
            if let Some(n) = picture {
                shoot(&w.window, &format!("{}.{n}.png", self.ivars().out));
            }
        });
    }

    fn report(&self, run: &Run) {
        crate::with_window(|w| shoot(&w.window, &format!("{}.2.png", self.ivars().out)));
        let scrolling: Vec<Value> = SPEEDS.iter().zip(&run.frames).zip(&run.rolled).map(|(((name, _), gaps), parts)| {
            let missed: f64 = gaps.iter().map(|g| (g / (run.period * 1000.0)).round() - 1.0).sum();
            json!({ "kind": name, "frame_gap_ms": spread(gaps), "frames_missed": missed, "of": gaps.len(), "work_ms": parts.iter().map(|(name, ms)| (name.to_string(), json!((ms / FRAMES as f64 * 100.0).round() / 100.0))).collect::<serde_json::Map<_, _>>() })
        }).collect();
        let lists = |typed: bool, part: fn(&(Act, f64, f64)) -> f64| {
            spread(&run.lists.iter().filter(|(act, ..)| matches!(act, Act::Type(_)) == typed).map(part).collect::<Vec<_>>())
        };
        let parts = |clicks: &[Vec<(&'static str, f64)>]| {
            let names: std::collections::BTreeSet<_> = clicks.iter().flatten().map(|part| part.0).collect();
            names.into_iter().map(|name| (name.to_string(), spread(&clicks.iter().map(|click| click.iter().find(|part| part.0 == name).map_or(0.0, |part| part.1)).collect::<Vec<_>>()))).collect::<serde_json::Map<_, _>>()
        };
        let listed = |typed: bool| parts(&run.lists.iter().zip(&run.listed).filter(|((act, ..), _)| matches!(act, Act::Type(_)) == typed).map(|(_, parts)| parts.clone()).collect::<Vec<_>>());
        let slowest = run.lists.iter().filter_map(|(act, all, _)| if let Act::Type(text) = act { Some((text, all)) } else { None }).max_by(|a, b| a.1.total_cmp(b.1));
        let result = json!({
            "search_ms": lists(true, |l| l.1), "search_engine_part_ms": lists(true, |l| l.2), "search_slowest": slowest.map(|s| s.0),
            "change_place_ms": lists(false, |l| l.1), "change_place_engine_part_ms": lists(false, |l| l.2), "change_place_parts": listed(false), "search_parts": listed(true),
            "start_ms": run.start.round(), "start_steps": steps(), "screen_hz": (1.0 / run.period).round(), "window": size(),
            "click_first_ms": spread(run.near.get(..1).unwrap_or_default()), "click_next_ms": spread(run.near.get(1..).unwrap_or_default()), "click_far_ms": spread(&run.far),
            "click_next_parts": parts(run.parts[0].get(1..).unwrap_or_default()), "click_far_parts": parts(&run.parts[1]),
            "scrolling": scrolling, "live_rows": rows(), "memory": run.memory, "cpu_idle_percent": spread(&run.idle.iter().map(|part| part.iter().map(|(_, used)| used).sum()).collect::<Vec<_>>()), "cpu_idle_per_process": run.idle,
        });
        write(&self.ivars().out, &result);
    }
}

/// Saves a picture of our own window with the word over its lower edge, which needs no permission. Newer systems may have dropped the call, so it is
/// looked up first.
pub fn shoot(window: &NSWindow, path: &str) {
    type Call = unsafe extern "C" fn(CGRect, *const CFArray, u32) -> *mut CGImage;
    const WITHOUT_SHADOW_AND_SHARP: u32 = 1 | 1 << 3;
    let all = CGRect::new(CGPoint::new(f64::INFINITY, f64::INFINITY), CGSize::new(0.0, 0.0));
    let over = crate::toast::window().filter(|over| over.parentWindow().is_some_and(|under| *under == *window));
    // The numbers themselves stand in the list where a list usually has pointers, the one on top first.
    let mut numbers: Vec<*const c_void> = over.iter().map(|over| over.windowNumber()).chain([window.windowNumber()]).map(|n| n as usize as *const c_void).collect();
    // SAFETY: the calls have these signatures in CFArray.h and CGWindow.h. A list without callbacks never follows what it holds, and the image is ours.
    unsafe {
        let call = libc::dlsym(libc::RTLD_DEFAULT, c"CGWindowListCreateImageFromArray".as_ptr());
        let list = CFArray::new(None, numbers.as_mut_ptr(), numbers.len() as isize, std::ptr::null());
        let (false, Some(list)) = (call.is_null(), list) else { return eprintln!("this system has no CGWindowListCreateImageFromArray") };
        let call: Call = std::mem::transmute(call);
        let image = NonNull::new(call(all, &*list, WITHOUT_SHADOW_AND_SHARP)).map(|image| NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &CFRetained::from_raw(image)));
        let Some(image) = image.filter(|image| !is_black(image)) else {
            // macOS keeps some of its sheets to itself. They can still draw themselves.
            let view = window.contentView();
            let bitmap = view.as_ref().and_then(|view| view.bitmapImageRepForCachingDisplayInRect(view.bounds()));
            let (Some(view), Some(bitmap)) = (view, bitmap) else { return eprintln!("the picture of the window is empty") };
            // Dark words would not show on nothing.
            let (data, long) = (bitmap.bitmapData(), (bitmap.bytesPerRow() * bitmap.pixelsHigh()).max(0) as usize);
            if !data.is_null() {
                data.write_bytes(255, long);
            }
            view.cacheDisplayInRect_toBitmapImageRep(view.bounds(), &bitmap);
            return save(&bitmap, path);
        };
        save(&image, path);
    }
}

/// Whether macOS gave the shape of a window without what is in it. Three of the four bytes of a black point are 0.
fn is_black(image: &NSBitmapImageRep) -> bool {
    let (data, long) = (image.bitmapData(), (image.bytesPerRow() * image.pixelsHigh()).max(0) as usize);
    if data.is_null() || image.bitsPerPixel() != 32 {
        return false;
    }
    // SAFETY: AppKit says that so many bytes are there, and nobody writes to the picture.
    let bytes = unsafe { std::slice::from_raw_parts(data, long) };
    bytes.chunks_exact(4).step_by(97).all(|point| point.iter().filter(|part| **part == 0).count() > 2)
}

fn save(bitmap: &NSBitmapImageRep, path: &str) {
    // SAFETY: no properties are given that could be of a wrong type.
    unsafe {
        if let Some(png) = bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) {
            std::fs::write(path, png.to_vec()).unwrap_or_else(|e| eprintln!("{path}: {e}"));
        }
    }
}

/// How large the window is. Memory and drawing grow with it, so two runs compare only when it is the same.
fn size() -> [f64; 2] {
    let mut size = [0.0; 2];
    crate::with_window(|w| size = [w.window.frame().size.width, w.window.frame().size.height]);
    size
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
    json!({ "median": at(0.5), "p95": at(0.95), "worst": at(1.0) })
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
fn processes() -> (Value, Vec<(&'static str, f64)>) {
    let mut ids = vec![("app", std::process::id() as i32)];
    crate::with_window(|w| ids.extend(w.reader.paper.web().map_or(vec![], |web| helpers(web))));
    let mut cpu = vec![];
    let list: Vec<Value> = ids.iter().map(|(name, id)| {
        let shown = Command::new("/bin/ps").args(["-o", "rss=,cputime=", "-p", &id.to_string()]).output();
        let shown = shown.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        let mut parts = shown.split_whitespace();
        let rss = parts.next().and_then(|r| r.parse::<f64>().ok()).unwrap_or(0.0) / 1024.0;
        cpu.push((*name, parts.next().unwrap_or("0").split(':').fold(0.0, |sum, p| sum * 60.0 + p.parse::<f64>().unwrap_or(0.0))));
        json!({ "process": name, "ps_mb": rss.round(), "footprint_mb": footprint(*id).round() })
    }).collect();
    (json!(list), cpu)
}

/// The web view's helper processes. WebKit names them only through private calls, so this stays in the measuring code.
fn helpers(web: &WKWebView) -> Vec<(&'static str, i32)> {
    let mut found = vec![];
    // SAFETY: each call is made only when the object says it has the method, and all three return a pid_t.
    unsafe {
        if msg_send![web, respondsToSelector: sel!(_webProcessIdentifier)] {
            found.push(("mail body", msg_send![web, _webProcessIdentifier]));
        }
        if msg_send![web, respondsToSelector: sel!(_gpuProcessIdentifier)] {
            found.push(("graphics", msg_send![web, _gpuProcessIdentifier]));
        }
        let store = web.configuration().websiteDataStore();
        if msg_send![&store, respondsToSelector: sel!(_networkProcessIdentifier)] {
            found.push(("network", msg_send![&store, _networkProcessIdentifier]));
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
