//! Where the text of a mail is written: the Mac's own text view, with the looks that `engine::rich` knows.
use std::cell::{Cell, RefCell};

use engine::rich::{Line, List, Look, Piece, Side};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSSelectionAffinity, NSAttachmentAttributeName, NSAttributedStringAttachmentConveniences, NSColor, NSColorSpace, NSDragOperation, NSDraggingInfo, NSFont, NSFontAttributeName, NSFontManager, NSFontTraitMask, NSForegroundColorAttributeName,
    NSImage, NSLinkAttributeName, NSMutableParagraphStyle, NSParagraphStyle, NSParagraphStyleAttributeName, NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeTIFF,
    NSStrikethroughStyleAttributeName, NSTextAlignment, NSTextAttachment, NSTextBlock, NSTextBlockLayer, NSTextBlockValueType, NSTextList, NSTextTab, NSTextView,
    NSUnderlineStyleAttributeName, NSBitmapImageRep, NSBitmapImageFileType,
};
use objc2_foundation::{
    NSValue, NSArray, NSAttributedString, NSDictionary, NSMutableAttributedString, NSMutableDictionary, NSNumber, NSPoint, NSRange, NSRect, NSRectEdge, NSSize, NSString, NSURL,
};

use crate::draw::themed;
use crate::settings;

/// The size of text that has none of its own, as in Edison.
const USUAL: u16 = 14;
const CODE: &str = "Menlo";
/// What a picture is called after `cid:`, kept with its place in the text.
const NAME: &str = "MailwootPicture";
const STEP: f64 = 36.0;

/// What a person drops or pastes.
pub enum Given {
    Files(Vec<std::path::PathBuf>),
    /// A picture as PNG, for the text.
    Picture(Vec<u8>),
}

#[derive(Default)]
pub struct State {
    pub changed: RefCell<Option<Box<dyn Fn()>>>,
    pub sized: RefCell<Option<Box<dyn Fn()>>>,
    pub given: RefCell<Option<Box<dyn Fn(Given)>>>,
    /// The cursor stands somewhere else.
    pub moved: RefCell<Option<Box<dyn Fn()>>>,
    high: Cell<f64>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Format { Bold, Italic, Under, Strike, Clear, Deeper, Higher, Side(Side), Quote, Code, Numbers, Bullets }

define_class!(
    // SAFETY: NSTextView may be subclassed, and the methods below call the class above for everything that is not ours.
    #[unsafe(super(NSTextView))]
    #[name = "EmailEditor"]
    #[ivars = State]
    pub struct Editor;

    impl Editor {
        #[unsafe(method(setFrameSize:))]
        fn set_size(&self, size: NSSize) {
            // SAFETY: the method of the class above takes the same size.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            if self.ivars().high.replace(size.height) != size.height && let Some(sized) = &*self.ivars().sized.borrow() {
                sized();
            }
        }

        #[unsafe(method(didChangeText))]
        fn did_change(&self) {
            // SAFETY: the method of the class above takes nothing.
            let () = unsafe { msg_send![super(self), didChangeText] };
            if let Some(changed) = &*self.ivars().changed.borrow() {
                changed();
            }
        }

        #[unsafe(method(setSelectedRanges:affinity:stillSelecting:))]
        fn select(&self, ranges: &NSArray<NSValue>, affinity: NSSelectionAffinity, still: bool) {
            // SAFETY: the method of the class above takes the same.
            let () = unsafe { msg_send![super(self), setSelectedRanges: ranges, affinity: affinity, stillSelecting: still] };
            if !still && let Some(moved) = &*self.ivars().moved.borrow() {
                moved();
            }
        }

        /// Files and pictures go to the mail. Text comes in with the looks it can have here, never with fonts of a web page.
        #[unsafe(method(paste:))]
        fn paste(&self, sender: Option<&AnyObject>) {
            if !self.take(&NSPasteboard::generalPasteboard()) {
                // SAFETY: the method of the class above takes the sender.
                let () = unsafe { msg_send![super(self), pasteAsPlainText: sender] };
            }
        }

        #[unsafe(method(performDragOperation:))]
        fn drop(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            // SAFETY: the method of the class above takes the same information.
            self.take(&info.draggingPasteboard()) || unsafe { msg_send![super(self), performDragOperation: info] }
        }

        #[unsafe(method(draggingEntered:))]
        fn entered(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            // SAFETY: the method of the class above takes the same information, and the name is one that AppKit exports.
            unsafe {
                let above: NSDragOperation = msg_send![super(self), draggingEntered: info];
                let files = info.draggingPasteboard().types().is_some_and(|types| types.containsObject(NSPasteboardTypeFileURL));
                if files { NSDragOperation::Copy } else { above }
            }
        }
    }
);

type Looks = Retained<NSMutableDictionary<NSString, AnyObject>>;

fn ns(hex: u32) -> Retained<NSColor> {
    let part = |shift: u32| f64::from(hex >> shift & 255) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), 1.0)
}

pub fn hex(color: &NSColor) -> Option<u32> {
    let color = color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    let part = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
    Some(part(color.redComponent()) << 16 | part(color.greenComponent()) << 8 | part(color.blueComponent()))
}

/// The colour of text that has none of its own.
fn plain_color() -> u32 {
    themed(|t| t.text_hex)
}

fn font(look: &Look) -> Retained<NSFont> {
    let size = f64::from(look.size.unwrap_or(USUAL));
    let manager = NSFontManager::sharedFontManager(MainThreadMarker::new().expect("text is written on the main thread"));
    let family = if look.code { CODE } else { &look.family };
    let mut font = NSFont::systemFontOfSize(size);
    if !family.is_empty() {
        font = NSFont::fontWithName_size(&NSString::from_str(family), size).unwrap_or(font);
        font = manager.convertFont_toFamily(&font, &NSString::from_str(family));
    }
    for (on, trait_) in [(look.bold, NSFontTraitMask::BoldFontMask), (look.italic, NSFontTraitMask::ItalicFontMask)] {
        if on {
            font = manager.convertFont_toHaveTrait(&font, trait_);
        }
    }
    font
}

/// The bar at the left of a quote, and the room between it and the words.
const BAR: (f64, f64) = (1.0, 10.0);

define_class!(
    // SAFETY: NSTextBlock is made to be subclassed for its place on the page, and has nothing that we would have to keep.
    #[unsafe(super(NSTextBlock))]
    #[name = "EmailQuote"]
    struct Quoted;

    impl Quoted {
        /// A block that says nothing about its width gets the width of one letter. A quote takes all that is left beside its bar, in every size of the window.
        #[unsafe(method(rectForLayoutAtPoint:inRect:textContainer:characterRange:))]
        fn room(&self, at: NSPoint, within: NSRect, container: &AnyObject, range: NSRange) -> NSRect {
            // SAFETY: the method of the class above takes the same.
            let mut room: NSRect = unsafe { msg_send![super(self), rectForLayoutAtPoint: at, inRect: within, textContainer: container, characterRange: range] };
            room.origin.x = within.origin.x + BAR.0 + BAR.1;
            room.size.width = (within.size.width - BAR.0 - BAR.1).max(1.0);
            room
        }
    }
);

impl Quoted {
    fn new() -> Retained<Self> {
        // SAFETY: the usual way to make an object.
        let this: Retained<Self> = unsafe { msg_send![super(Self::alloc().set_ivars(())), init] };
        this.setContentWidth_type(100.0, NSTextBlockValueType::PercentageValueType);
        this.setWidth_type_forLayer_edge(BAR.0, NSTextBlockValueType::AbsoluteValueType, NSTextBlockLayer::Border, NSRectEdge::MinX);
        this.setWidth_type_forLayer_edge(BAR.1, NSTextBlockValueType::AbsoluteValueType, NSTextBlockLayer::Padding, NSRectEdge::MinX);
        this.setBorderColor(Some(&ns(0xcccccc)));
        this
    }
}

thread_local! {
    /// One for all, because lines that follow each other in the same block have one bar without gaps.
    static QUOTED: Retained<Quoted> = Quoted::new();
}

fn paragraph(line: &Line) -> Retained<NSParagraphStyle> {
    let style = NSMutableParagraphStyle::new();
    style.setAlignment(match line.side { Side::Left => NSTextAlignment::Left, Side::Center => NSTextAlignment::Center, Side::Right => NSTextAlignment::Right });
    let deep = f64::from(line.deep);
    if line.list == List::None {
        style.setHeadIndent(40.0 * deep);
        style.setFirstLineHeadIndent(40.0 * deep);
    } else {
        let form = if line.list == List::Numbers { "{decimal}." } else { "{disc}" };
        let lists: Vec<_> = (0..line.deep.max(1)).map(|_| NSTextList::initWithMarkerFormat_options(NSTextList::alloc(), &NSString::from_str(form), 0)).collect();
        style.setTextLists(&NSArray::from_retained_slice(&lists));
        style.setHeadIndent(STEP * deep);
        // SAFETY: no options are given.
        let tabs = [STEP * deep - 18.0, STEP * deep].map(|at| unsafe { NSTextTab::initWithTextAlignment_location_options(NSTextTab::alloc(), NSTextAlignment::Left, at, &NSDictionary::new()) });
        style.setTabStops(Some(&NSArray::from_retained_slice(&tabs)));
    }
    if line.quote {
        QUOTED.with(|block| style.setTextBlocks(&NSArray::from_slice(&[&***block])));
    }
    Retained::into_super(style)
}

fn looks(look: &Look, line: &Line) -> Looks {
    let all: Looks = NSMutableDictionary::new();
    let set = |key: &NSString, value: &AnyObject| {
        // SAFETY: a string is copied as a key, and each value has the type that AppKit expects for it.
        unsafe { all.setObject_forKey(value, ProtocolObject::from_ref(key)) };
    };
    // SAFETY: the keys are constants of AppKit.
    unsafe {
        set(NSFontAttributeName, &font(look));
        // Text without a colour of its own is dark on light and light on dark, also when the theme changes later.
        set(NSForegroundColorAttributeName, &look.color.map_or_else(NSColor::textColor, ns));
        set(NSParagraphStyleAttributeName, &paragraph(line));
        if look.under {
            set(NSUnderlineStyleAttributeName, &NSNumber::new_isize(1));
        }
        if look.strike {
            set(NSStrikethroughStyleAttributeName, &NSNumber::new_isize(1));
        }
        if !look.link.is_empty() {
            set(NSLinkAttributeName, &NSString::from_str(&look.link));
        }
    }
    all
}

fn value<T: objc2::DowncastTarget>(looks: &NSDictionary<NSString, AnyObject>, key: &NSString) -> Option<Retained<T>> {
    looks.objectForKey(key)?.downcast::<T>().ok()
}

fn look_of(looks: &NSDictionary<NSString, AnyObject>) -> Look {
    let mut look = Look::default();
    let manager = NSFontManager::sharedFontManager(MainThreadMarker::new().expect("text is written on the main thread"));
    // SAFETY: the keys are constants of AppKit.
    let (font_key, color_key, under, strike, link) = unsafe {
        (NSFontAttributeName, NSForegroundColorAttributeName, NSUnderlineStyleAttributeName, NSStrikethroughStyleAttributeName, NSLinkAttributeName)
    };
    if let Some(font) = value::<NSFont>(looks, font_key) {
        let traits = manager.traitsOfFont(&font);
        look.bold = traits.contains(NSFontTraitMask::BoldFontMask);
        look.italic = traits.contains(NSFontTraitMask::ItalicFontMask);
        look.size = Some(font.pointSize().round() as u16).filter(|size| *size != USUAL);
        let family = font.familyName().map(|name| name.to_string()).unwrap_or_default();
        look.code = family == CODE;
        // The system's own fonts have hidden names.
        look.family = if look.code || family.starts_with('.') { String::new() } else { family };
    }
    look.under = value::<NSNumber>(looks, under).is_some_and(|line| line.integerValue() != 0);
    look.strike = value::<NSNumber>(looks, strike).is_some_and(|line| line.integerValue() != 0);
    if let Some(to) = looks.objectForKey(link) {
        look.link = to.downcast_ref::<NSString>().map(ToString::to_string).or_else(|| to.downcast_ref::<NSURL>()?.absoluteString().map(|to| to.to_string())).unwrap_or_default();
    }
    look.color = value::<NSColor>(looks, color_key).and_then(|color| hex(&color)).filter(|color| *color != plain_color() && *color != 0);
    look
}

fn line_of(looks: &NSDictionary<NSString, AnyObject>) -> Line {
    let mut line = Line::default();
    // SAFETY: the key is a constant of AppKit.
    let Some(style) = value::<NSParagraphStyle>(looks, unsafe { NSParagraphStyleAttributeName }) else { return line };
    line.side = match style.alignment() { NSTextAlignment::Center => Side::Center, NSTextAlignment::Right => Side::Right, _ => Side::Left };
    line.quote = !style.textBlocks().is_empty();
    let lists = style.textLists();
    if let Some(last) = lists.lastObject() {
        line.list = if last.markerFormat().to_string().contains("decimal") { List::Numbers } else { List::Bullets };
        line.deep = lists.len().min(8) as u8;
    } else {
        line.deep = (style.headIndent() / 40.0).round().clamp(0.0, 8.0) as u8;
    }
    line
}

/// Where a picture for the text comes from: its content by name, and its width in the text.
pub type Source<'a> = &'a dyn Fn(&str) -> Option<Retained<NSImage>>;

fn picture(name: &str, wide: Option<u32>, source: Source, line: &Line) -> Option<Retained<NSAttributedString>> {
    let image = source(name)?;
    let size = image.size();
    let shown = f64::from(wide.unwrap_or(size.width as u32)).clamp(1.0, 640.0);
    let holder = NSTextAttachment::new();
    holder.setImage(Some(&image));
    holder.setBounds(crate::draw::rect(0.0, 0.0, shown, size.height * shown / size.width.max(1.0)));
    let text = NSMutableAttributedString::from_attributed_nsstring(&NSAttributedString::attributedStringWithAttachment(&holder));
    let looks = looks(&Look::default(), line);
    let all = NSRange::new(0, text.length());
    // SAFETY: the values have the types that AppKit expects, and the range is the whole text.
    unsafe {
        text.addAttributes_range(&looks, all);
        text.addAttribute_value_range(&NSString::from_str(NAME), &NSString::from_str(&format!("{shown:.0}|{name}")), all);
    }
    Some(Retained::into_super(text))
}

fn make(lines: &[Line], source: Source) -> Retained<NSMutableAttributedString> {
    let text = NSMutableAttributedString::new();
    let add = |part: &str, looks: &Looks| {
        // SAFETY: the values have the types that AppKit expects.
        let part = unsafe { NSAttributedString::new_with_attributes(&NSString::from_str(part), looks) };
        text.appendAttributedString(&part);
    };
    let mut numbers = [0_isize; 9];
    for (n, line) in lines.iter().enumerate() {
        let deep = usize::from(line.deep.min(8));
        if line.list == List::Numbers {
            numbers[deep] += 1;
            numbers[deep + 1..].fill(0);
        } else if line.list == List::None {
            numbers.fill(0);
        }
        let usual = looks(&Look::default(), line);
        match line.list {
            List::None => {}
            List::Bullets => add("\t\u{2022}\t", &usual),
            List::Numbers => add(&format!("\t{}.\t", numbers[deep]), &usual),
        }
        for piece in &line.pieces {
            match piece {
                Piece::Text(words, look) => add(words, &looks(look, line)),
                Piece::Picture(name, wide) => if let Some(one) = picture(name, *wide, source, line) { text.appendAttributedString(&one) },
            }
        }
        if n + 1 < lines.len() {
            add("\n", &usual);
        }
    }
    text
}

impl Editor {
    pub fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<Self> {
        // SAFETY: the usual way to make a view.
        let this: Retained<Self> = unsafe { msg_send![super(Self::alloc(mtm).set_ivars(State::default())), initWithFrame: frame] };
        // Lists and quotes are drawn by the older of the two ways to lay text out. Asking for it switches to it.
        // SAFETY: the view is new, so there is nothing that could be lost.
        let _ = unsafe { this.layoutManager() };
        this.setRichText(true);
        this.setAllowsUndo(true);
        this.setImportsGraphics(false);
        this.setDrawsBackground(false);
        this.setUsesFontPanel(false);
        this.setTextContainerInset(NSSize::new(0.0, 0.0));
        this.setVerticallyResizable(true);
        this.setHorizontallyResizable(false);
        this.setMinSize(NSSize::new(0.0, 40.0));
        this.setMaxSize(NSSize::new(f64::MAX, f64::MAX));
        let (replaces, spells) = settings::with(|settings| (settings.autocorrect, settings.spellcheck));
        this.setAutomaticQuoteSubstitutionEnabled(replaces);
        this.setAutomaticDashSubstitutionEnabled(replaces);
        this.setAutomaticTextReplacementEnabled(replaces);
        this.setAutomaticSpellingCorrectionEnabled(replaces);
        this.setContinuousSpellCheckingEnabled(spells);
        // SAFETY: the name is one that AppKit exports.
        this.registerForDraggedTypes(&NSArray::from_slice(&[unsafe { NSPasteboardTypeFileURL }]));
        this.usual();
        this
    }

    /// What is typed next has no looks of its own.
    pub fn usual(&self) {
        // SAFETY: the values have the types that AppKit expects.
        unsafe { self.setTypingAttributes(&looks(&Look::default(), &Line::default())) };
        self.setInsertionPointColor(Some(&ns(themed(|t| t.accent_hex))));
    }

    fn take(&self, board: &NSPasteboard) -> bool {
        // SAFETY: the names are ones that AppKit exports.
        let (file, png, tiff) = unsafe { (NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeTIFF) };
        let items = board.pasteboardItems().map(|items| items.to_vec()).unwrap_or_default();
        let files: Vec<_> = items.iter().filter_map(|item| NSURL::URLWithString(&*item.stringForType(file)?)?.path()).map(|path| path.to_string().into()).collect();
        let given = if !files.is_empty() {
            Given::Files(files)
        } else if board.types().is_some_and(|types| types.containsObject(objc2_app_kit_string())) {
            return false;
        } else if let Some(data) = board.dataForType(png) {
            Given::Picture(data.to_vec())
        } else if let Some(data) = board.dataForType(tiff).and_then(|data| to_png(&data)) {
            Given::Picture(data)
        } else {
            return false;
        };
        if let Some(take) = &*self.ivars().given.borrow() {
            take(given);
        }
        true
    }

    pub fn write(&self, lines: &[Line], source: Source) {
        // SAFETY: the storage belongs to this view.
        if let Some(storage) = unsafe { self.textStorage() } {
            storage.setAttributedString(&make(lines, source));
        }
        self.usual();
    }

    pub fn read(&self) -> Vec<Line> {
        // SAFETY: the storage belongs to this view.
        let Some(storage) = (unsafe { self.textStorage() }) else { return vec![] };
        self.lines(NSRange::new(0, storage.length()))
    }

    /// The lines in a range that starts and ends with a line.
    fn lines(&self, range: NSRange) -> Vec<Line> {
        // SAFETY: the storage belongs to this view.
        let Some(storage) = (unsafe { self.textStorage() }) else { return vec![] };
        let text: Vec<u16> = storage.string().to_string().encode_utf16().collect();
        let (mut lines, mut at) = (vec![], range.location);
        let end = (range.location + range.length).min(text.len());
        loop {
            let stop = text[at..end].iter().position(|c| matches!(c, 10 | 13 | 0x2029)).map_or(end, |next| at + next);
            let looks_at = |at: usize| {
                let mut run = NSRange::new(0, 0);
                // SAFETY: the place lies inside the text, and the range is ours to write to.
                (unsafe { storage.attributesAtIndex_effectiveRange(at, &mut run) }, run)
            };
            let mut line = if at < text.len() { line_of(&looks_at(at).0) } else { line_of(&self.typingAttributes()) };
            let mut from = at;
            if line.list != List::None && text.get(at) == Some(&9) {
                from = text[at + 1..stop].iter().position(|c| *c == 9).map_or(at, |tab| at + tab + 2);
            }
            while from < stop {
                let (looks, run) = looks_at(from);
                let till = (run.location + run.length).min(stop);
                if let Some(name) = value::<NSString>(&looks, &NSString::from_str(NAME)) {
                    let name = name.to_string();
                    let (wide, name) = name.split_once('|').unwrap_or(("", &name));
                    line.pieces.push(Piece::Picture(name.into(), wide.parse().ok()));
                } else {
                    let words: String = String::from_utf16_lossy(&text[from..till]).replace('\u{fffc}', "");
                    let look = look_of(&looks);
                    match line.pieces.last_mut() {
                        Some(Piece::Text(before, known)) if *known == look => before.push_str(&words),
                        _ => line.pieces.push(Piece::Text(words, look)),
                    }
                }
                from = till;
            }
            lines.push(line);
            if stop >= end {
                return lines;
            }
            at = stop + 1;
        }
    }

    pub fn is_empty(&self) -> bool {
        // SAFETY: the storage belongs to this view.
        unsafe { self.textStorage() }.is_none_or(|storage| storage.string().to_string().trim().is_empty())
    }

    /// The look at the cursor or at the start of what is chosen, and the line it stands in.
    pub fn here(&self) -> (Look, Line) {
        let range = self.selectedRange();
        // SAFETY: the storage belongs to this view.
        let storage = unsafe { self.textStorage() };
        let looks = match storage.filter(|text| range.length > 0 && range.location < text.length()) {
            // SAFETY: the place lies inside the text, and a null pointer means that the range is not wanted.
            Some(storage) => unsafe { storage.attributesAtIndex_effectiveRange(range.location, std::ptr::null_mut()) },
            None => self.typingAttributes(),
        };
        (look_of(&looks), line_of(&looks))
    }

    /// Gives the chosen text another look, or what is typed next.
    pub fn dress(&self, change: &dyn Fn(&mut Look)) {
        let range = self.selectedRange();
        if range.length == 0 {
            let (mut look, line) = self.here();
            change(&mut look);
            // SAFETY: the values have the types that AppKit expects.
            return unsafe { self.setTypingAttributes(&looks(&look, &line)) };
        }
        // SAFETY: the storage belongs to this view.
        let Some(storage) = (unsafe { self.textStorage() }) else { return };
        if !self.shouldChangeTextInRange_replacementString(range, None) {
            return;
        }
        storage.beginEditing();
        let (mut at, end) = (range.location, range.location + range.length);
        while at < end {
            let mut run = NSRange::new(0, 0);
            // SAFETY: the place lies inside the text, and the range is ours to write to.
            let was = unsafe { storage.attributesAtIndex_effectiveRange(at, &mut run) };
            let till = (run.location + run.length).min(end);
            // SAFETY: the key is a constant of AppKit.
            if was.objectForKey(unsafe { NSAttachmentAttributeName }).is_none() {
                let mut look = look_of(&was);
                change(&mut look);
                // SAFETY: the values have the types that AppKit expects, and the range lies inside the text.
                unsafe { storage.setAttributes_range(Some(&looks(&look, &line_of(&was))), NSRange::new(at, till - at)) };
            }
            at = till;
        }
        storage.endEditing();
        self.didChangeText();
    }

    /// Changes the lines that are touched by the cursor or by what is chosen.
    pub fn line_up(&self, source: Source, change: &dyn Fn(&mut Line)) {
        // SAFETY: the storage belongs to this view.
        let Some(storage) = (unsafe { self.textStorage() }) else { return };
        let text = storage.string();
        let chosen = self.selectedRange();
        let mut range = text.paragraphRangeForRange(chosen);
        if range.length > 0 && matches!(text.characterAtIndex(range.location + range.length - 1), 10 | 13 | 0x2029) {
            range.length -= 1;
        }
        let mut lines = self.lines(range);
        lines.iter_mut().for_each(change);
        let new = make(&lines, source);
        if !self.shouldChangeTextInRange_replacementString(range, Some(&new.string())) {
            return;
        }
        storage.replaceCharactersInRange_withAttributedString(range, &new);
        self.didChangeText();
        let after = range.location + new.length();
        self.setSelectedRange(if chosen.length > 0 { NSRange::new(range.location, new.length()) } else { NSRange::new(after, 0) });
        if let Some(line) = lines.last() {
            // SAFETY: the values have the types that AppKit expects.
            unsafe { self.setTypingAttributes(&looks(&self.here().0, line)) };
        }
    }

    /// Makes a link of the chosen text, or puts the address itself into the text. An empty one takes the link away.
    pub fn link(&self, to: &str) {
        self.window().inspect(|window| _ = window.makeFirstResponder(Some(self)));
        if self.selectedRange().length > 0 || to.is_empty() {
            self.dress(&|look| look.link = to.into());
        } else {
            let look = Look { link: to.into(), ..Look::default() };
            self.insert(&[Line { pieces: vec![Piece::Text(to.into(), look)], ..Line::default() }], &|_| None);
        }
    }

    /// Changes how the chosen text looks, or what is typed next.
    pub fn format(&self, how: Format, source: Source) {
        self.window().inspect(|window| _ = window.makeFirstResponder(Some(self)));
        let (look, line) = self.here();
        match how {
            Format::Bold => self.dress(&|one| one.bold = !look.bold),
            Format::Italic => self.dress(&|one| one.italic = !look.italic),
            Format::Under => self.dress(&|one| one.under = !look.under),
            Format::Strike => self.dress(&|one| one.strike = !look.strike),
            Format::Code => self.dress(&|one| one.code = !look.code),
            Format::Clear => {
                self.dress(&|one| *one = Look { link: std::mem::take(&mut one.link), ..Default::default() });
                self.line_up(source, &|one| *one = Line { pieces: std::mem::take(&mut one.pieces), ..Line::default() });
            }
            Format::Deeper => self.line_up(source, &|one| one.deep = (one.deep + 1).min(8)),
            Format::Higher => self.line_up(source, &|one| {
                one.deep = one.deep.saturating_sub(1);
                if one.deep == 0 {
                    one.list = List::None;
                }
            }),
            Format::Side(side) => self.line_up(source, &|one| one.side = side),
            Format::Quote => self.line_up(source, &|one| one.quote = !line.quote),
            Format::Numbers | Format::Bullets => {
                let want = if how == Format::Numbers { List::Numbers } else { List::Bullets };
                self.line_up(source, &|one| {
                    let off = line.list == want;
                    (one.list, one.deep) = if off { (List::None, 0) } else { (want, one.deep.max(1)) };
                });
            }
        }
    }

    /// Puts lines where the cursor is, in the place of what is chosen.
    pub fn insert(&self, lines: &[Line], source: Source) {
        // SAFETY: the storage belongs to this view.
        let Some(storage) = (unsafe { self.textStorage() }) else { return };
        let (range, new) = (self.selectedRange(), make(lines, source));
        if self.shouldChangeTextInRange_replacementString(range, Some(&new.string())) {
            storage.replaceCharactersInRange_withAttributedString(range, &new);
            self.didChangeText();
            self.setSelectedRange(NSRange::new(range.location + new.length(), 0));
            self.usual();
        }
    }
}

fn objc2_app_kit_string() -> &'static NSString {
    // SAFETY: the name is one that AppKit exports.
    unsafe { objc2_app_kit::NSPasteboardTypeString }
}

fn to_png(tiff: &objc2_foundation::NSData) -> Option<Vec<u8>> {
    let picture = NSBitmapImageRep::imageRepWithData(tiff)?;
    // SAFETY: no properties are given.
    unsafe { picture.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }.map(|png| png.to_vec())
}
