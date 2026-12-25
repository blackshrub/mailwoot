//! Where the mail stands: at the right of the list, under it, or over it.
use std::cell::{Cell, OnceCell};
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAutoresizingMaskOptions as Fit, NSClipView, NSColor, NSLayoutAttribute, NSLayoutConstraint, NSScrollView, NSScrollerStyle, NSSplitView, NSSplitViewController, NSSplitViewDividerStyle, NSSplitViewItem, NSTitlebarSeparatorStyle,
    NSView, NSViewController, NSViewFrameDidChangeNotification, NSWindowOrderingMode,
};
use objc2_core_graphics::{CGColor, CGPath};
use objc2_foundation::{NSArray, NSNotification, NSNotificationCenter, NSPoint, NSRect, NSSize, NSString, NSUserDefaults};

use crate::draw::themed;
use crate::{Root, list, settings, sidebar};

/// How round the sheet of the mail is, and the ground that shows beside and under it.
const ROUND: f64 = 14.0;
const AROUND: f64 = 10.0;

define_class!(
    // SAFETY: NSSplitView may be subclassed, and only a method meant for it is overridden.
    #[unsafe(super(NSSplitView))]
    #[name = "EmailSplit"]
    #[ivars = ()]
    struct Split;

    impl Split {
        /// The sheet has an edge of its own, so in the look of paper no line stands beside it.
        #[unsafe(method_id(dividerColor))]
        fn divider(&self) -> Retained<NSColor> {
            // SAFETY: the method of the class above takes nothing and gives a color.
            if settings::is_paper() { NSColor::clearColor() } else { unsafe { msg_send![super(self), dividerColor] } }
        }

        #[unsafe(method(dividerThickness))]
        fn thickness(&self) -> f64 {
            // SAFETY: the method of the class above takes nothing and gives a number.
            if settings::is_paper() { 0.0 } else { unsafe { msg_send![super(self), dividerThickness] } }
        }

        #[unsafe(method(drawDividerInRect:))]
        fn draw_divider(&self, area: NSRect) {
            if !settings::is_paper() {
                // SAFETY: the method of the class above, with what it takes.
                let () = unsafe { msg_send![super(self), drawDividerInRect: area] };
            }
        }
    }
);

define_class!(
    // SAFETY: NSView may be subclassed, and only a method meant for it is overridden.
    #[unsafe(super(NSView))]
    #[name = "EmailLeaf"]
    #[ivars = ()]
    /// The sheet under the mail, with its shadow. The mail itself is cut to the same corners.
    struct Leaf;

    impl Leaf {
        #[unsafe(method(layout))]
        fn lay(&self) {
            // SAFETY: the method of the class above takes nothing. A path is what the layer expects, and it keeps the path itself.
            unsafe {
                let () = msg_send![super(self), layout];
                if let Some(layer) = self.layer() {
                    let path = CGPath::with_rounded_rect(self.bounds(), ROUND, ROUND, std::ptr::null());
                    let () = msg_send![&layer, setShadowPath: &*path];
                }
            }
        }
    }
);

fn split(mtm: MainThreadMarker, upright: bool) -> Retained<NSSplitViewController> {
    let whole = NSSplitViewController::new(mtm);
    // SAFETY: the usual way to make a view.
    let split: Retained<Split> = unsafe { msg_send![super(Split::alloc(mtm).set_ivars(())), init] };
    split.setVertical(upright);
    split.setDividerStyle(NSSplitViewDividerStyle::Thin);
    whole.setSplitView(&split);
    whole
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    Right,
    Bottom,
    /// The list has all the room, and a mail lies over it while it is open.
    Off,
}

/// Each with its name in the settings, and what the person calls it.
pub const ALL: [(Kind, &str, &str); 3] = [(Kind::Right, "right", "Right"), (Kind::Bottom, "bottom", "Bottom"), (Kind::Off, "off", "Off")];

/// What the person has chosen.
pub fn kind() -> Kind {
    settings::with(|settings| ALL.iter().find(|one| one.1 == settings.reading_pane).map(|one| one.0)).unwrap_or_default()
}

/// The size of the interface that the person has chosen, where 1 is the usual one.
pub fn zoom() -> f64 {
    f64::from(settings::with(|settings| settings.zoom.clamp(80, 140))) / 100.0
}

/// The most that a pane may take. In a larger interface the same words need more room.
fn most(usual: f64) -> f64 {
    usual * zoom().max(1.0)
}

const SIDE: (f64, f64) = (200.0, 340.0);
const LIST: (f64, f64) = (320.0, 640.0);

/// The list has the whole width, so everything in a row stands side by side.
pub fn is_wide() -> bool {
    kind() != Kind::Right
}

pub struct Panes {
    outer: Retained<NSSplitViewController>,
    /// The list above the mail. Made when it is wanted for the first time.
    inner: OnceCell<Retained<NSSplitViewController>>,
    list: (Retained<NSViewController>, Retained<Root>),
    mail: (Retained<NSViewController>, Retained<Root>),
    now: Cell<Kind>,
    /// The sheet under the mail. Made when the look of paper is wanted for the first time.
    leaf: OnceCell<Retained<Leaf>>,
    /// Whether a line stood between the panes when they were dressed last.
    lined: Cell<bool>,
    /// A trial starts the same each time, or its figures say nothing.
    trial: bool,
}

/// Room for a pane: its view, the least it needs and the most it may take.
fn item(kind: fn(&NSViewController) -> Retained<NSSplitViewItem>, view: &NSViewController, least: f64, most: Option<f64>) -> Retained<NSSplitViewItem> {
    let item = kind(view);
    item.setMinimumThickness(least);
    if let Some(most) = most {
        item.setMaximumThickness(most);
    }
    item.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::Line);
    item
}

fn content(view: &NSViewController) -> Retained<NSSplitViewItem> {
    NSSplitViewItem::splitViewItemWithViewController(view)
}

fn listing(view: &NSViewController) -> Retained<NSSplitViewItem> {
    NSSplitViewItem::contentListWithViewController(view)
}

impl Panes {
    pub fn new(
        mtm: MainThreadMarker, side: &NSViewController, list: (Retained<NSViewController>, Retained<Root>), mail: (Retained<NSViewController>, Retained<Root>), trial: bool,
    ) -> Self {
        let outer = split(mtm, true);
        let first = item(|view| NSSplitViewItem::sidebarWithViewController(view), side, SIDE.0, Some(most(SIDE.1)));
        first.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
        outer.addSplitViewItem(&first);
        let this = Self { outer, inner: OnceCell::new(), list, mail, now: Cell::new(Kind::Right), leaf: OnceCell::new(), lined: Cell::new(!settings::is_paper()), trial };
        this.arrange(kind());
        this
    }

    pub fn whole(&self) -> &NSViewController {
        &self.outer
    }

    pub fn split(&self) -> Retained<NSSplitView> {
        self.outer.splitView()
    }

    /// Where the mail stands now, which is not yet what the person has just chosen.
    pub fn kind(&self) -> Kind {
        self.now.get()
    }

    /// Hangs the panes up in this way. What is in them stays as it is.
    fn arrange(&self, kind: Kind) {
        let outer = &self.outer;
        for old in outer.splitViewItems().to_vec().iter().skip(1) {
            outer.removeSplitViewItem(old);
        }
        if let Some(inner) = self.inner.get() {
            inner.splitViewItems().to_vec().iter().for_each(|old| inner.removeSplitViewItem(old));
        }
        let (list, mail) = (&self.list.0, &self.mail.0);
        match kind {
            Kind::Right => {
                outer.addSplitViewItem(&item(listing, list, LIST.0, Some(most(LIST.1))));
                outer.addSplitViewItem(&item(content, mail, 340.0, None));
            }
            Kind::Bottom => {
                let inner = self.inner.get_or_init(|| split(outer.mtm(), false));
                inner.addSplitViewItem(&item(content, list, 150.0, None));
                inner.addSplitViewItem(&item(content, mail, 200.0, None));
                outer.addSplitViewItem(&item(content, inner, 560.0, None));
            }
            Kind::Off => outer.addSplitViewItem(&item(content, list, 560.0, None)),
        }
        self.now.set(kind);
    }

    /// Lays the mail on a sheet of its own in the look of paper, or edge to edge. While nothing is open there is no sheet either.
    pub fn dress(&self) {
        let (whole, ground) = (self.mail.0.view(), &self.mail.1);
        let paper = settings::is_paper();
        let line = if paper { NSTitlebarSeparatorStyle::None } else { NSTitlebarSeparatorStyle::Line };
        let inner = self.inner.get().map(|inner| inner.splitViewItems().to_vec()).unwrap_or_default();
        self.outer.splitViewItems().to_vec().iter().skip(1).chain(&inner).for_each(|item| item.setTitlebarSeparatorStyle(line));
        if self.lined.replace(!paper) == paper {
            // The line between the panes takes room, or none.
            [Some(self.split()), self.inner.get().map(|inner| inner.splitView())].into_iter().flatten().for_each(|split| {
                split.adjustSubviews();
                split.setNeedsDisplay(true);
            });
        }
        if !paper && self.leaf.get().is_none() {
            return;
        }
        let mine: &AnyObject = ground;
        for edge in whole.constraints().to_vec() {
            // SAFETY: what a constraint holds lives as long as the views that it stands between.
            if unsafe { edge.firstItem() }.is_some_and(|item| std::ptr::eq(&*item, mine)) {
                edge.setConstant(match edge.firstAttribute() {
                    _ if !paper => 0.0,
                    NSLayoutAttribute::Bottom | NSLayoutAttribute::Trailing => -AROUND,
                    NSLayoutAttribute::Leading if self.now.get() == Kind::Bottom => AROUND,
                    _ => 0.0,
                });
            }
        }
        let leaf = self.leaf.get_or_init(|| {
            // SAFETY: the usual way to make a view.
            let leaf: Retained<Leaf> = unsafe { msg_send![super(Leaf::alloc(whole.mtm()).set_ivars(())), init] };
            leaf.setWantsLayer(true);
            leaf.setTranslatesAutoresizingMaskIntoConstraints(false);
            whole.addSubview_positioned_relativeTo(&leaf, NSWindowOrderingMode::Below, Some(ground));
            NSLayoutConstraint::activateConstraints(&NSArray::from_retained_slice(&[
                leaf.topAnchor().constraintEqualToAnchor(&ground.topAnchor()),
                leaf.bottomAnchor().constraintEqualToAnchor(&ground.bottomAnchor()),
                leaf.leadingAnchor().constraintEqualToAnchor(&ground.leadingAnchor()),
                leaf.trailingAnchor().constraintEqualToAnchor(&ground.trailingAnchor()),
            ]));
            leaf
        });
        let mut open = false;
        crate::with_window(|w| open = w.reader.opened().is_some() || crate::subs::shows());
        leaf.setHidden(!paper || !open);
        if let Some(layer) = ground.layer() {
            layer.setCornerRadius(if paper { ROUND } else { 0.0 });
            layer.setMasksToBounds(paper);
        }
        themed(|t| if let Some(layer) = leaf.layer() {
            layer.setCornerRadius(ROUND);
            layer.setBackgroundColor(Some(&t.white));
            layer.setBorderWidth(0.5);
            layer.setBorderColor(Some(&t.line));
            let black: Retained<NSColor> = NSColor::blackColor();
            let shade: &CGColor = &black.CGColor();
            layer.setShadowColor(Some(shade));
            layer.setShadowOpacity(if t.dark { 0.45 } else { 0.1 });
            layer.setShadowRadius(9.0);
            // Down is a smaller number in a view that begins at the bottom.
            layer.setShadowOffset(NSSize::new(0.0, -2.0));
        });
    }

    /// Gives every pane its room: as the person left it, or as we think best. The window has its size by now.
    pub fn measure(&self) {
        let kept = |name: &str| !self.trial && NSUserDefaults::standardUserDefaults().objectForKey(&NSString::from_str(&format!("NSSplitView Subview Frames {name}"))).is_some();
        let wide = self.split().arrangedSubviews().firstObject().map_or(sidebar::WIDTH, |side| side.frame().size.width);
        let wide = if (SIDE.0..=most(SIDE.1)).contains(&wide) { wide } else { sidebar::WIDTH };
        let names = match self.now.get() { Kind::Right => ["mail", ""], Kind::Bottom => ["mail wide", "mail under"], Kind::Off => ["mail wide", ""] };
        let inner = self.inner.get().filter(|_| self.now.get() == Kind::Bottom).map(|inner| inner.splitView());
        for (split, name) in [(Some(self.split()), names[0]), (inner, names[1])] {
            let Some(split) = split else { continue };
            // Else it would write the room of these panes down under the name of the ones before.
            split.setAutosaveName(None);
            if !kept(name) {
                split.window().inspect(|window| window.layoutIfNeeded());
                crate::measure::mark("laid out");
                if name == "mail under" {
                    split.setPosition_ofDividerAtIndex((split.bounds().size.height * 0.42).round(), 0);
                } else {
                    split.setPosition_ofDividerAtIndex(wide, 0);
                    if name == "mail" {
                        split.setPosition_ofDividerAtIndex(wide + (list::WIDTH * zoom()).max(LIST.0), 1);
                    }
                }
            }
            if !self.trial {
                split.setAutosaveName(Some(&NSString::from_str(name)));
            }
        }
    }

    /// The words in the sidebar and in the list grow with the interface, so their panes do too. Else an address that fitted is cut.
    pub fn stretch(&self, by: f64) {
        let (split, items) = (self.split(), self.outer.splitViewItems().to_vec());
        let panes = split.arrangedSubviews().to_vec();
        let mut end = 0.0;
        for (n, (least, usual)) in [SIDE, LIST].into_iter().enumerate().take(if self.now.get() == Kind::Right { 2 } else { 1 }) {
            let (Some(item), Some(pane)) = (items.get(n), panes.get(n)) else { return };
            item.setMaximumThickness(most(usual));
            if !item.isCollapsed() {
                end += (pane.frame().size.width * by).round().clamp(least, most(usual));
                split.setPosition_ofDividerAtIndex(end, n as isize);
                end += split.dividerThickness();
            }
        }
    }

    /// Hangs everything where the settings want it, if that is somewhere else than now. `of_mail` are the views that belong to the mail.
    /// Says whether anything moved.
    pub fn fit(&self, of_mail: &[&NSView]) -> bool {
        let kind = kind();
        if kind == self.now.get() {
            return false;
        }
        self.arrange(kind);
        self.split().layoutSubtreeIfNeeded();
        self.hang(of_mail);
        self.measure();
        self.dress();
        true
    }

    /// Puts the views that belong to the mail where the mail stands now.
    pub fn hang(&self, of_mail: &[&NSView]) {
        let to = if self.now.get() == Kind::Off { &self.list.1 } else { &self.mail.1 };
        for view in of_mail {
            to.addSubview(view);
            view.setFrame(to.bounds());
            view.setAutoresizingMask(Fit::ViewWidthSizable | Fit::ViewHeightSizable);
        }
    }
}

/// Shows what stands in a scroll view in the size that the person has chosen for the interface.
pub fn enlarge(scroll: &NSScrollView) {
    let to = zoom();
    if (scroll.magnification() - to).abs() < 0.001 {
        return;
    }
    scroll.setMinMagnification(0.8);
    scroll.setMaxMagnification(1.4);
    let clip = scroll.contentView();
    // macOS makes what is inside wider by as much as the pane shows more, and while the size changes that is wrong for a moment and stays wrong. So
    // from the first other size on only we say how wide it is.
    if let Some(inside) = clip.documentView().filter(|inside| inside.autoresizingMask().contains(Fit::ViewWidthSizable)) {
        inside.setAutoresizingMask(inside.autoresizingMask() & !Fit::ViewWidthSizable);
        clip.setPostsFrameChangedNotifications(true);
        // SAFETY: the name is of AppKit, the object is the view that posts it, the note lives for the call, and all of it is on the main thread.
        let kept: Retained<AnyObject> = unsafe {
            let block = RcBlock::new(|note: NonNull<NSNotification>| {
                if let Some(clip) = note.as_ref().object().and_then(|clip| clip.downcast::<NSClipView>().ok()) {
                    fill(&clip);
                }
            });
            let queue: Option<&AnyObject> = None;
            msg_send![&NSNotificationCenter::defaultCenter(), addObserverForName: NSViewFrameDidChangeNotification, object: &*clip, queue: queue, usingBlock: &*block]
        };
        // It is one for each scroll view, and does nothing any more once that is gone.
        std::mem::forget(kept);
    }
    scroll.setMagnification(to);
    fill(&clip);
}

/// What is inside is as wide as its pane shows. macOS alone leaves it as wide as it was.
fn fill(clip: &NSClipView) {
    let Some((inside, scroll)) = clip.documentView().zip(clip.enclosingScrollView()) else { return };
    let (wide, was) = (seen(&scroll).width, inside.frame());
    if (was.size.width - wide).abs() > 0.5 || was.origin.x != 0.0 {
        inside.setFrameOrigin(NSPoint::new(0.0, was.origin.y));
        inside.setFrameSize(NSSize::new(wide, was.size.height));
    }
}

/// What a scroll view shows at once, in the points of what stands in it. Its clip and its magnification say the same, but not while the size changes.
pub fn seen(scroll: &NSScrollView) -> NSSize {
    let (mut room, by) = (scroll.frame().size, zoom());
    // Beside a mouse the bar may stand next to what it moves, and not over it.
    if scroll.scrollerStyle() == NSScrollerStyle::Legacy {
        room.width -= scroll.verticalScroller().filter(|bar| !bar.isHidden()).map_or(0.0, |bar| bar.frame().size.width);
    }
    NSSize::new(room.width / by, room.height / by)
}
