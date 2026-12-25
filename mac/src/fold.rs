//! What opens or closes in a mail works like a drawer: it comes out from under the line that was pressed and pushes along what stands below.
//! Nothing blends, so the eye can follow each line to its new place.
use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::{Message, class, msg_send};
use objc2_app_kit::NSView;
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_foundation::NSString;
use objc2_quartz_core::{CALayer, CATransaction};

use crate::draw::{Color, rect};
use crate::tiles;
use crate::touch::{drift, hold_blends};

/// Closing is shorter than opening.
pub const OPEN: f64 = 0.2;
const CLOSE: f64 = 0.15;

thread_local! {
    static HOLD: Cell<Option<f64>> = const { Cell::new(None) };
}

/// For trials: every drawer from now on stands still so many seconds after it began, so that a picture of the way can be taken.
pub fn hold(after: Option<f64>) {
    HOLD.set(after);
}

/// What a press opens and closes in a mail.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fold {
    /// Everybody in a mail with their address.
    Crowd(usize),
    /// The files after the first ones.
    Files(usize),
    /// A mail of the conversation.
    Mail(usize),
    /// The mails that stand behind a number.
    Others,
    /// The older mail under a mail.
    Older(u32),
}

/// Where that stands: its top, its height, and how much of the height is the empty room at its end.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Block {
    pub top: f64,
    pub high: f64,
    pub gap: f64,
}

/// The way from one state to the other.
#[derive(PartialEq, Debug)]
struct Way {
    /// What stands over this line is the same in both.
    seam: f64,
    /// So much is in sight under it, before and after.
    drawer: (f64, f64),
    /// Where begins what is pushed along.
    rest: (f64, f64),
}

/// `from` is the height that is on the screen now, also in the middle of another motion, and `end` the last line that anybody sees. A block
/// that is one thing, such as a card, comes out `whole`. Otherwise its first lines stay where they are.
fn way(was: Block, now: Block, from: f64, end: f64, whole: bool) -> Option<Way> {
    // Something above it changed too, so nothing would come from the place where it was.
    if (was.top - now.top).abs() > 0.5 {
        return None;
    }
    let inside = |high: f64| (high - now.gap).max(0.0);
    let same = if whole { 0.0 } else { inside(was.high.min(now.high)) };
    // A long way beyond the edge of the screen would only make the part in sight faster.
    let far = (end - now.top).max(0.0);
    let (from, to) = (from.min(far), now.high.min(far));
    let drawer = |high: f64| (inside(high) - same).max(0.0);
    ((from - to).abs() > 0.5).then(|| Way { seam: now.top + same, drawer: (drawer(from), drawer(to)), rest: (now.top + from, now.top + to) })
}

/// A drawer on its way. What the view itself shows is the end of it already, so nothing has to wait.
struct Motion {
    fold: Fold,
    block: Block,
    all: Retained<CALayer>,
    rest: Retained<CALayer>,
}

/// The drawer of a view, and the arrow that turns with it.
#[derive(Default)]
pub struct Drawer {
    motion: Rc<RefCell<Option<Motion>>>,
    arrow: Rc<RefCell<Option<Retained<CALayer>>>>,
    /// For trials: how many have moved.
    count: Cell<usize>,
}

/// What a view looked like before the change.
pub struct Before {
    fold: Fold,
    block: Block,
    high: f64,
    seen: CGRect,
    drawer: Retained<CALayer>,
    rest: Retained<CALayer>,
}

/// How a drawer looks: from the left to the right edge of it, how round it is, its colour and that of the ground, and its arrow.
pub struct Look<'a> {
    pub sides: (f64, f64),
    pub round: f64,
    pub color: &'a Color,
    pub ground: &'a Color,
    pub arrow: Option<CGRect>,
}

impl Drawer {
    /// Keeps the look of everything that is about to move.
    pub fn before(&self, view: &NSView, fold: Fold, block: Block, sides: (f64, f64)) -> Before {
        silently(|| self.keep(view, fold, block, sides))
    }

    fn keep(&self, view: &NSView, fold: Fold, block: Block, sides: (f64, f64)) -> Before {
        // On its way it goes on from where the eye sees it.
        let high = self.motion.take().map_or(block.high, |motion| {
            let high = if motion.fold == fold { motion.block.high + ahead(&motion.rest, "position").map_or(0.0, |now| now - motion.rest.position().y) } else { block.high };
            motion.all.removeFromSuperlayer();
            high
        });
        let (wide, end) = (view.bounds().size.width, view.bounds().size.height);
        let below = block.top + block.high;
        Before {
            fold,
            block,
            high,
            seen: view.visibleRect(),
            drawer: tiles::still(view, rect(sides.0, block.top, sides.1 - sides.0, block.high)),
            rest: tiles::still(view, rect(0.0, below, wide, (end - below).max(0.0))),
        }
    }

    /// Moves everything from there to its new place, where the view has drawn it already.
    pub fn go(&self, view: &NSView, was: Before, now: Block, look: &Look) {
        silently(|| self.start(view, was, now, look));
    }

    fn start(&self, view: &NSView, was: Before, now: Block, look: &Look) {
        let (Some(layer), seen) = (view.layer(), view.visibleRect()) else { return };
        let whole = matches!(was.fold, Fold::Crowd(_));
        let end = (seen.origin.y + seen.size.height).max(was.seen.origin.y + was.seen.size.height);
        let Some(way) = way(was.block, now, was.high, end, whole) else { return };
        let (wide, opens) = (view.bounds().size.width, now.high > was.high);
        let below = now.top + now.high;
        // The picture with more in it is the one that can come into sight or leave it.
        let rest = if now.high > was.block.high { was.rest } else { tiles::still(view, rect(0.0, below, wide, (view.bounds().size.height - below).max(0.0))) };
        let area = rect(look.sides.0, now.top, look.sides.1 - look.sides.0, now.high);
        let picture = if now.high > was.block.high || whole && now.high > 0.0 { tiles::still(view, area) } else { was.drawer };
        let seconds = if opens { OPEN } else { CLOSE };

        let (all, ground, drawer) = (tiles::plain(), tiles::plain(), tiles::plain());
        all.setFrame(rect(0.0, 0.0, wide, view.bounds().size.height));
        // Over the picture of the view, and under the views inside it.
        all.setZPosition(-0.5);
        ground.setFrame(rect(0.0, way.seam, wide, (way.rest.0.max(way.rest.1) - way.seam).max(0.0)));
        ground.setBackgroundColor(Some(look.ground));
        drawer.setAnchorPoint(CGPoint::new(0.0, 0.0));
        drawer.setFrame(rect(look.sides.0, way.seam, look.sides.1 - look.sides.0, way.drawer.1));
        drawer.setBackgroundColor(Some(look.color));
        drawer.setCornerRadius(look.round);
        drawer.setMasksToBounds(true);
        picture.setPosition(CGPoint::new(0.0, now.top - way.seam));
        drawer.addSublayer(&picture);
        rest.setPosition(CGPoint::new(0.0, way.rest.1));
        [&ground, &drawer, &rest].into_iter().for_each(|one| all.addSublayer(one));

        hold_blends(1);
        self.count.set(self.count.get() + 1);
        let by = way.rest.0 - way.rest.1;
        let (done, mine) = (self.motion.clone(), all.clone());
        moving(
            || {
                layer.addSublayer(&all);
                if HOLD.get().is_some() {
                    // SAFETY: the type is the one in Apple's documentation of the time of a layer.
                    let () = unsafe { msg_send![&all, setSpeed: 0.0_f32] };
                    crate::later(50, || crate::reader::all().iter().for_each(|reader| reader.paper.halt()));
                }
                drift(&rest, "position.y", by, seconds);
                drift(&drawer, "bounds.size.height", way.drawer.0 - way.drawer.1, seconds);
                // A web view and pictures that move are views of their own.
                let views = view.subviews().to_vec();
                views.iter().filter(|one| one.frame().origin.y >= below - 1.0).filter_map(|one| one.layer()).for_each(|one| drift(&one, "position.y", by, seconds));
                // The end of the paper came up to the edge of the window, and took the lines above along.
                let scrolled = seen.origin.y - was.seen.origin.y;
                if scrolled.abs() > 0.5 {
                    drift(&layer, "position.y", scrolled, seconds);
                }
            },
            move || {
                hold_blends(-1);
                mine.removeFromSuperlayer();
                done.borrow_mut().take_if(|motion| motion.all == mine);
            },
        );
        // The card can also get other lines while it is open.
        if let Some(area) = look.arrow.filter(|_| was.block.high == 0.0 || now.high == 0.0) {
            self.turn(view, &layer, area, opens, seconds);
        }
        self.motion.replace(Some(Motion { fold: was.fold, block: now, all, rest }));
    }

    /// The arrow points up now, or down, and gets there by turning.
    fn turn(&self, view: &NSView, layer: &CALayer, area: CGRect, up: bool, seconds: f64) {
        let turned = self.arrow.take().map_or(0.0, |old| {
            let turned = ahead(&old, "transform").unwrap_or(0.0);
            old.removeFromSuperlayer();
            turned
        });
        let arrow = tiles::still(view, area);
        arrow.setAnchorPoint(CGPoint::new(0.5, 0.5));
        arrow.setFrame(area);
        arrow.setZPosition(-0.4);
        let (done, mine) = (self.arrow.clone(), arrow.clone());
        moving(
            || {
                layer.addSublayer(&arrow);
                drift(&arrow, "transform.rotation.z", turned + if up { -PI } else { PI }, seconds);
            },
            move || {
                mine.removeFromSuperlayer();
                done.borrow_mut().take_if(|arrow| *arrow == mine);
            },
        );
        self.arrow.replace(Some(arrow));
    }

    /// For trials: a drawer without time of its own goes to the moment that was asked for, now that its motion has begun.
    pub fn halt(&self) {
        if let Some((after, motion)) = HOLD.get().zip(self.motion.borrow().as_ref()) {
            // SAFETY: as in `go`.
            let () = unsafe { msg_send![&motion.all, setTimeOffset: after] };
        }
    }

    /// What is on its way, and where it ends.
    pub fn going(&self) -> Option<(Fold, Block)> {
        self.motion.borrow().as_ref().map(|motion| (motion.fold, motion.block))
    }

    /// Everything is at its end at once.
    pub fn stop(&self) {
        let layers = [self.motion.take().map(|motion| motion.all), self.arrow.take()];
        layers.into_iter().flatten().for_each(|one| one.removeFromSuperlayer());
    }

    /// For the album: every motion that runs in the drawer, in its view and in what the view lies in.
    pub fn runs(&self, view: &NSView) -> String {
        let all = |layer: &CALayer| layer.animationKeys().map(|keys| keys.to_vec().iter().map(|key| key.to_string()).collect::<Vec<_>>().join("+")).unwrap_or_default();
        let mut said = vec![];
        if let Some(motion) = self.motion.borrow().as_ref() {
            said.push(format!("all [{}]", all(&motion.all)));
            // SAFETY: nobody changes the layers while they are counted.
            unsafe { motion.all.sublayers() }.iter().flat_map(|some| some.to_vec()).for_each(|one| said.push(format!("part {} [{}]", one.opacity(), all(&one))));
        }
        let mut layer = view.layer();
        while let Some(one) = layer {
            said.push(format!("over {} [{}]", one.opacity(), all(&one)));
            layer = one.superlayer();
        }
        said.join(", ")
    }

    pub fn count(&self) -> usize {
        self.count.get()
    }
}

/// A part of a list on its way: its top and its height before and after, and the picture of all of it.
pub struct Slip {
    pub top: (f64, f64),
    pub high: (f64, f64),
    pub picture: Retained<CALayer>,
}

/// Lines that come out from under another one and go back there, in a view whose ground lets through what lies behind the window. There the end cannot
/// lie under the motion, so what the view has drawn is out of sight until everything has arrived.
#[derive(Default)]
pub struct Lines(Rc<RefCell<Option<Retained<CALayer>>>>);

impl Lines {
    /// All parts together are the whole view.
    pub fn go(&self, view: &NSView, parts: Vec<Slip>) {
        self.stop(view);
        let Some(layer) = view.layer() else { return };
        let wide = view.bounds().size.width;
        let all = tiles::plain();
        let parts: Vec<_> = silently(|| {
            let put = |part: Slip| {
                let clip = tiles::plain();
                clip.setAnchorPoint(CGPoint::new(0.0, 0.0));
                clip.setFrame(rect(0.0, part.top.1, wide, part.high.1));
                clip.setMasksToBounds(true);
                part.picture.setPosition(CGPoint::new(0.0, 0.0));
                clip.addSublayer(&part.picture);
                all.addSublayer(&clip);
                (clip, part.top.0 - part.top.1, part.high.0 - part.high.1)
            };
            parts.into_iter().map(put).collect()
        });
        hold_blends(1);
        self.0.replace(Some(all.clone()));
        let (here, there, mine) = (self.0.clone(), view.retain(), all.clone());
        moving(
            || {
                tiles::veil(view, true);
                layer.addSublayer(&all);
                for (clip, by, taller) in &parts {
                    for (path, by) in [("position.y", *by), ("bounds.size.height", *taller)] {
                        if by.abs() > 0.5 {
                            drift(clip, path, by, OPEN);
                        }
                    }
                }
            },
            move || {
                let arrived = here.borrow_mut().take_if(|all| *all == mine);
                arrived.inspect(|all| end(&there, all));
            },
        );
    }

    /// Everything is at its end at once.
    pub fn stop(&self, view: &NSView) {
        self.0.take().inspect(|all| end(view, all));
    }

    /// The view has drawn itself again. What is on its way stays the only thing in sight.
    pub fn drawn(&self, view: &NSView) {
        if self.0.borrow().is_some() {
            tiles::veil(view, true);
        }
    }
}

fn end(view: &NSView, all: &CALayer) {
    silently(|| {
        tiles::veil(view, false);
        all.removeFromSuperlayer();
    });
    hold_blends(-1);
}

const COVER: &str = "cover";

/// What lies over the end of a view while something comes out there.
fn cover(layer: &CALayer) -> Option<Retained<CALayer>> {
    // SAFETY: nobody changes the layers while one of them is looked for.
    unsafe { layer.sublayers() }?.to_vec().into_iter().find(|one| one.name().is_some_and(|name| name.to_string() == COVER))
}

/// Lets the end of a view, `high` points from the line `top` on, come out from under that line, or go back there: a cover in the colour of the ground goes down over it, or
/// comes up. `end` is for what can be let go of then. Pressed again on the way, it goes on from where the eye sees it.
pub fn unroll(view: &NSView, (top, high): (f64, f64), opens: bool, end: impl Fn() + 'static) {
    let Some(layer) = view.layer() else { return end() };
    let seen = view.visibleRect();
    // A way beyond what is there, or beyond the window, would only make the part in sight faster.
    let far = (seen.origin.y + seen.size.height).min(top + high).max(top);
    let to = if opens { far } else { top };
    let old = cover(&layer);
    let from = old.as_ref().and_then(|old| ahead(old, "position")).unwrap_or(if opens { top } else { far });
    let cover = silently(|| {
        old.inspect(|old| old.removeFromSuperlayer());
        let cover = tiles::plain();
        cover.setName(Some(&NSString::from_str(COVER)));
        cover.setAnchorPoint(CGPoint::new(0.0, 0.0));
        cover.setFrame(rect(0.0, to, view.bounds().size.width, far - top));
        cover.setZPosition(1.0);
        crate::draw::themed(|t| cover.setBackgroundColor(Some(&t.white)));
        cover
    });
    let mine = cover.clone();
    moving(
        || {
            layer.addSublayer(&cover);
            if HOLD.get().is_some() {
                // SAFETY: the type is the one in Apple's documentation of the time of a layer.
                let () = unsafe { msg_send![&cover, setSpeed: 0.0_f32] };
                crate::later(50, crate::composer::halt);
            }
            drift(&cover, "position.y", from - to, if opens { OPEN } else { CLOSE });
        },
        move || {
            // Another one may have taken its place.
            if mine.superlayer().is_some() {
                end();
                silently(|| mine.removeFromSuperlayer());
            }
        },
    );
}

/// For trials: a cover without time of its own goes to the moment that was asked for.
pub fn halt(layer: &CALayer) {
    if let Some((after, cover)) = HOLD.get().zip(cover(layer)) {
        // SAFETY: the type is the one in Apple's documentation of the time of a layer.
        let () = unsafe { msg_send![&cover, setTimeOffset: after] };
    }
}

/// Everything that the layer has is in sight.
pub fn uncover(layer: &CALayer) {
    cover(layer).inspect(|cover| silently(|| cover.removeFromSuperlayer()));
}

/// Layers that are made in here have their colour and their picture at once. Otherwise macOS lets them fade in for a quarter of a second, and what lies
/// behind the drawer shines through.
fn silently<T>(make: impl FnOnce() -> T) -> T {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    let made = make();
    CATransaction::commit();
    made
}

/// Carries out `start` without the blending that layers do by themselves, and calls `end` when all that moves has arrived.
fn moving(start: impl FnOnce(), end: impl Fn() + 'static) {
    let end = RcBlock::new(end);
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    // SAFETY: the type is the one in Apple's documentation, and the block is copied.
    let () = unsafe { msg_send![class!(CATransaction), setCompletionBlock: &*end] };
    start();
    CATransaction::commit();
}

/// Where a layer on its way is on the screen: its height, or how far it is turned.
fn ahead(layer: &CALayer, what: &str) -> Option<f64> {
    // SAFETY: the picture of the layer is only read, and both paths give a number.
    unsafe {
        let now = layer.presentationLayer()?;
        if what == "position" {
            return Some(now.position().y);
        }
        let turned: Option<Retained<objc2_foundation::NSNumber>> = msg_send![&now, valueForKeyPath: &*NSString::from_str("transform.rotation.z")];
        turned.map(|turned| turned.as_f64())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHUT: Block = Block { top: 100.0, high: 0.0, gap: 16.0 };
    const OPENED: Block = Block { top: 100.0, high: 216.0, gap: 16.0 };

    #[test]
    fn a_card_comes_out_whole_and_pushes_the_text() {
        assert_eq!(way(SHUT, OPENED, 0.0, 900.0, true), Some(Way { seam: 100.0, drawer: (0.0, 200.0), rest: (100.0, 316.0) }));
        assert_eq!(way(OPENED, SHUT, 216.0, 900.0, true), Some(Way { seam: 100.0, drawer: (200.0, 0.0), rest: (316.0, 100.0) }));
    }

    #[test]
    fn a_second_press_goes_back_from_where_it_is() {
        assert_eq!(way(OPENED, SHUT, 116.0, 900.0, true), Some(Way { seam: 100.0, drawer: (100.0, 0.0), rest: (216.0, 100.0) }));
    }

    #[test]
    fn the_first_files_stay_where_they_are() {
        let (few, all) = (Block { top: 50.0, high: 84.0, gap: 24.0 }, Block { top: 50.0, high: 204.0, gap: 24.0 });
        assert_eq!(way(few, all, 84.0, 900.0, false), Some(Way { seam: 110.0, drawer: (0.0, 120.0), rest: (134.0, 254.0) }));
        assert_eq!(way(all, few, 204.0, 900.0, false), Some(Way { seam: 110.0, drawer: (120.0, 0.0), rest: (254.0, 134.0) }));
    }

    #[test]
    fn a_long_mail_only_moves_to_the_edge_of_the_window() {
        let long = Block { high: 9_000.0, ..OPENED };
        assert_eq!(way(SHUT, long, 0.0, 500.0, true).map(|way| way.rest), Some((100.0, 500.0)));
        assert_eq!(way(long, SHUT, 9_000.0, 500.0, true).map(|way| way.rest), Some((500.0, 100.0)));
    }

    #[test]
    fn nothing_moves_where_nothing_changes_or_all_of_it_does() {
        assert_eq!(way(OPENED, OPENED, 216.0, 900.0, true), None);
        assert_eq!(way(SHUT, Block { top: 160.0, ..OPENED }, 0.0, 900.0, true), None);
        // Under the edge of the window.
        assert_eq!(way(SHUT, OPENED, 0.0, 90.0, true), None);
    }
}
