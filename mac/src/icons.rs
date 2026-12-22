//! The interface icons as outlines, so that one drawing serves every size and colour.
use std::ptr::null;

use kurbo::{Affine, BezPath, PathEl};
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{CGMutablePath, CGPath};

pub struct Icon(pub CFRetained<CGPath>);

impl Icon {
    /// Every drawing lies in a square of this size.
    pub const BOX: f64 = 96.0;

    fn parse(svg: &str) -> Self {
        let path = CGMutablePath::new();
        let side: f64 = svg.split("viewBox=\"0 0 ").nth(1).and_then(|rest| rest.split(' ').next()?.parse().ok()).unwrap_or(Self::BOX);
        for shape in svg.split("<path").skip(1) {
            let tag = &shape[..shape.find('>').unwrap_or(shape.len())];
            let outline = tag.split(" d=\"").nth(1).and_then(|rest| rest.split('"').next());
            if let Some(outline) = outline.filter(|_| !tag.contains("fill=\"none\"")) {
                add(&path, &(Affine::scale(Self::BOX / side) * BezPath::from_svg(outline).expect("the icons in the program are valid")));
            }
        }
        Self(CFRetained::from(&*path as &CGPath))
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
    ($($name:ident $file:literal)*) => {
        pub struct Icons { $(pub $name: Icon),* }
        impl Icons {
            pub fn load() -> Self {
                Self { $($name: Icon::parse(include_str!(concat!("../icons/", $file, ".svg")))),* }
            }
        }
    };
}

icons! {
    pencil "pencil" refresh "refresh" clip "attachments" pdf "attachment-pdf" doc "attachment-doc" sheet "attachment-xls"
    picture "attachment-img" other "attachment-other" spam "junk" unread "unread" trash "trash" more "more"
    popout "popout" inbox "inbox" today "today" flag "flag" pin "pin" snoozed "snoozed" drafts "drafts"
    search "search" read "read" archive "archive" email "email" close "close" sent "sent" reply "reply" forward "forward"
    bold "bold" italic "italic" underline "underline" strike "strikethrough" clear "clear-formatting" deeper "increase-indent" higher "decrease-indent"
    left "format-align-left" center "format-align-center" right "format-align-right" quote "quote" code "code-block" numbers "num-list" bullets "bull-list"
    link "link" emoji "emoji" signature "signature" below "arrow-dropdown" inline "inline-image" reply_all "reply-all" folder "folder" label "label"
    print "print" download "download" block "block" check "check-alone" clock "clock" plus "add" square "square" up "arrow-dropup"
    important "important" general "preference-general" notifications "preference-notifications" labels "preference-labels" accounts "preference-accounts"
    appearance "preference-appearance" actions "preference-customizeactions" shortcuts "preference-shortcuts" signatures "preference-signatures" templates "preference-templates"
    snooze "preference-snoozeoptions" schedule "send-later" blocked "preference-blockedsenders"
}
