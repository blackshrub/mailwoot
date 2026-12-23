//! The icons of the interface: the symbols that come with macOS, and for a macOS without one of them its outline from Edison.
use std::ptr::null;

use kurbo::{Affine, BezPath, PathEl};
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{CGMutablePath, CGPath};

pub struct Icon {
    pub path: CFRetained<CGPath>,
    /// Its name among the symbols of macOS. Empty: there is none that says the same.
    pub symbol: &'static str,
}

impl Icon {
    /// Every drawing lies in a square of this size.
    pub const BOX: f64 = 96.0;

    fn parse(svg: &str, symbol: &'static str) -> Self {
        let path = CGMutablePath::new();
        let side: f64 = svg.split("viewBox=\"0 0 ").nth(1).and_then(|rest| rest.split(' ').next()?.parse().ok()).unwrap_or(Self::BOX);
        for shape in svg.split("<path").skip(1) {
            let tag = &shape[..shape.find('>').unwrap_or(shape.len())];
            let outline = tag.split(" d=\"").nth(1).and_then(|rest| rest.split('"').next());
            if let Some(outline) = outline.filter(|_| !tag.contains("fill=\"none\"")) {
                add(&path, &(Affine::scale(Self::BOX / side) * BezPath::from_svg(outline).expect("the icons in the program are valid")));
            }
        }
        Self { path: CFRetained::from(&*path as &CGPath), symbol }
    }
}

fn add(path: &CGMutablePath, outline: &BezPath) {
    let to = Some(path);
    for part in outline.elements() {
        // SAFETY: a null transform means none.
        unsafe {
            match *part {
                PathEl::MoveTo(p) => CGMutablePath::move_to_point(to, null(), p.x, p.y),
                PathEl::LineTo(p) => CGMutablePath::add_line_to_point(to, null(), p.x, p.y),
                PathEl::QuadTo(a, p) => CGMutablePath::add_quad_curve_to_point(to, null(), a.x, a.y, p.x, p.y),
                PathEl::CurveTo(a, b, p) => CGMutablePath::add_curve_to_point(to, null(), a.x, a.y, b.x, b.y, p.x, p.y),
                PathEl::ClosePath => CGMutablePath::close_subpath(to),
            }
        }
    }
}

impl Icons {
    /// For a file, by the end of its name.
    pub fn of_file(&self, kind: &str) -> &Icon {
        match kind {
            "pdf" => &self.pdf,
            "doc" | "docx" => &self.doc,
            "xls" | "xlsx" => &self.sheet,
            "jpg" | "jpeg" | "png" | "gif" | "heic" | "webp" => &self.picture,
            _ => &self.other,
        }
    }
}

macro_rules! icons {
    ($($name:ident $file:literal $symbol:literal)*) => {
        pub struct Icons { $(pub $name: Icon),* }
        impl Icons {
            pub fn load() -> Self {
                Self { $($name: Icon::parse(include_str!(concat!("../icons/", $file, ".svg")), $symbol)),* }
            }
        }
    };
}

icons! {
    pencil "pencil" "pencil"  clip "attachments" "paperclip"
    pdf "attachment-pdf" "doc.richtext"  doc "attachment-doc" "doc.text"  sheet "attachment-xls" "tablecells"
    picture "attachment-img" "photo"  other "attachment-other" "doc"  spam "junk" "exclamationmark.octagon"  warning "junk" "exclamationmark.triangle.fill"
    unread "unread" "envelope.badge"  trash "trash" "trash"  more "more" "ellipsis"
    popout "popout" "arrow.up.forward.square"  inbox "inbox" "tray"  today "today" "calendar"
    flag "flag" "flag"  pin "pin" "pin"  snoozed "snoozed" "clock"  remind "preference-notifications" "bell"
    drafts "drafts" "doc"  search "search" "magnifyingglass"  read "read" "envelope.open"
    archive "archive" "archivebox"  email "email" "envelope.fill"  close "close" "xmark"
    sent "sent" "paperplane"  reply "reply" "arrowshape.turn.up.left"  forward "forward" "arrowshape.turn.up.right"
    bold "bold" "bold"  italic "italic" "italic"  underline "underline" "underline"
    strike "strikethrough" "strikethrough"  clear "clear-formatting" "eraser"  deeper "increase-indent" "increase.indent"
    higher "decrease-indent" "decrease.indent"  left "format-align-left" "text.alignleft"  center "format-align-center" "text.aligncenter"
    right "format-align-right" "text.alignright"  quote "quote" "text.quote"  code "code-block" "curlybraces"
    numbers "num-list" "list.number"  bullets "bull-list" "list.bullet"  link "link" "link"
    emoji "emoji" "face.smiling"  signature "signature" "signature"  below "arrow-dropdown" "chevron.down"
    inline "inline-image" "photo"  reply_all "reply-all" "arrowshape.turn.up.left.2"  folder "folder" "folder"
    label "label" "tag"  print "print" "printer"  download "download" "square.and.arrow.down"
    block "block" "hand.raised"  check "check-alone" "checkmark"  leave "block" "bell.slash"
    plus "add" "plus"  square "square" "square"  up "arrow-dropup" "chevron.up"
    important "important" ""  general "preference-general" "gearshape"  notifications "preference-notifications" "bell.badge"
    labels "preference-labels" "tag"  accounts "preference-accounts" "at"  appearance "preference-appearance" "paintbrush"
    actions "preference-customizeactions" "slider.horizontal.3"  shortcuts "preference-shortcuts" "keyboard"  signatures "preference-signatures" "signature"
    templates "preference-templates" "doc.on.doc"  snooze "preference-snoozeoptions" "moon.zzz"  schedule "send-later" "calendar.badge.clock"
    refresh "refresh" "arrow.clockwise"  compose "pencil" "square.and.pencil"  sidebar "square" "sidebar.left"
    blocked "preference-blockedsenders" "hand.raised"  rules "preference-customizeactions" "line.3.horizontal.decrease.circle"  inboxes "inbox" "tray.2"  lists "email" "newspaper"  person "preference-accounts" "person.crop.circle"
    ring "ring" "circle"  ring_full "ring-full" "checkmark.circle.fill"  ring_some "ring-some" "minus.circle.fill"
}
