//! The text that a person writes: lines with looks, from HTML and back. Only what the window for writing can show, so that a draft comes back as
//! it was left, and no browser is needed for it.
use std::fmt::Write;

use crate::compose::Origin;
use crate::page::html::{Dom, NONE, Tag, decode, decode_attr, parse};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub bold: bool,
    pub italic: bool,
    pub under: bool,
    pub strike: bool,
    pub code: bool,
    pub color: Option<u32>,
    /// In points. Nothing means the usual size.
    pub size: Option<u16>,
    /// Empty for the usual font.
    pub family: String,
    pub link: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Text(String, Look),
    /// A picture inside the text, by what stands after `cid:` or by its address, with its width if it has one.
    Picture(String, Option<u32>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum List {
    #[default]
    None,
    Bullets,
    Numbers,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Side {
    #[default]
    Left,
    Center,
    Right,
}

/// One line up to its end. `deep` counts the steps to the right; a line of a list is one step in at least.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub pieces: Vec<Piece>,
    pub list: List,
    pub deep: u8,
    pub quote: bool,
    pub side: Side,
}

const DEEPEST: u8 = 8;

pub fn safe(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn piece(out: &mut String, piece: &Piece) {
    let (text, look) = match piece {
        Piece::Picture(name, wide) => {
            let source = if name.contains(':') { safe(name) } else { format!("cid:{}", safe(name)) };
            let wide = wide.map_or(String::new(), |wide| format!(" width=\"{wide}\""));
            out.push_str(&format!("<img src=\"{source}\"{wide}>"));
            return;
        }
        Piece::Text(text, look) => (text, look),
    };
    let mut style = String::new();
    if let Some(color) = look.color {
        let _ = write!(style, "color:#{color:06x};");
    }
    if let Some(size) = look.size {
        let _ = write!(style, "font-size:{size}px;");
    }
    if !look.family.is_empty() {
        let _ = write!(style, "font-family:'{}';", safe(&look.family.replace(['\'', ';'], "")));
    }
    let mut ends = vec![];
    if !look.link.is_empty() {
        let _ = write!(out, "<a href=\"{}\">", safe(&look.link));
        ends.push("a");
    }
    if !style.is_empty() {
        let _ = write!(out, "<span style=\"{style}\">");
        ends.push("span");
    }
    for (on, tag) in [(look.bold, "b"), (look.italic, "i"), (look.under, "u"), (look.strike, "s"), (look.code, "code")] {
        if on {
            let _ = write!(out, "<{tag}>");
            ends.push(tag);
        }
    }
    // Two spaces and one at an end would shrink to one or none.
    let mut last = ' ';
    for c in safe(text).chars() {
        match c {
            '\t' => out.push_str("&nbsp;&nbsp;&nbsp;&nbsp;"),
            '\n' | '\u{2028}' => out.push_str("<br>"),
            ' ' if last == ' ' => out.push_str("&nbsp;"),
            c => out.push(c),
        }
        last = c;
    }
    ends.iter().rev().for_each(|tag| out.extend(["</", tag, ">"]));
}

pub fn to_html(lines: &[Line]) -> String {
    let mut out = String::new();
    let mut open: Vec<List> = vec![];
    let mut quoted = false;
    let end = |list: List| if list == List::Numbers { "</ol>" } else { "</ul>" };
    for line in lines {
        let want = if line.list == List::None { 0 } else { usize::from(line.deep.clamp(1, DEEPEST)) };
        let leaves = line.quote != quoted;
        while open.len() > if leaves { 0 } else { want } || (open.len() == want && want > 0 && open.last() != Some(&line.list)) {
            out.push_str(end(open.pop().expect("one is open")));
        }
        if leaves {
            out.push_str(if line.quote { "<blockquote style=\"margin:0 0 0 .8ex;border-left:1px solid #ccc;padding-left:1ex\">" } else { "</blockquote>" });
            quoted = line.quote;
        }
        while open.len() < want {
            out.push_str(if line.list == List::Numbers { "<ol>" } else { "<ul>" });
            open.push(line.list);
        }
        let mut style = String::new();
        match line.side {
            Side::Left => {}
            Side::Center => style.push_str("text-align:center;"),
            Side::Right => style.push_str("text-align:right;"),
        }
        if want == 0 && line.deep > 0 {
            let _ = write!(style, "margin-left:{}px;", 40 * u32::from(line.deep.min(DEEPEST)));
        }
        let style = if style.is_empty() { String::new() } else { format!(" style=\"{style}\"") };
        let tag = if want > 0 { "li" } else { "div" };
        let _ = write!(out, "<{tag}{style}>");
        line.pieces.iter().for_each(|one| piece(&mut out, one));
        if line.pieces.iter().all(|piece| matches!(piece, Piece::Text(text, _) if text.is_empty())) {
            out.push_str("<br>");
        }
        let _ = write!(out, "</{tag}>");
    }
    open.iter().rev().for_each(|list| out.push_str(end(*list)));
    if quoted {
        out.push_str("</blockquote>");
    }
    out
}

#[derive(Default)]
struct Reader {
    lines: Vec<Line>,
    /// The last line has begun, even if there is nothing on it.
    begun: bool,
    /// A paragraph ended or begins here, so there is room before the next line.
    apart: bool,
}

#[derive(Clone, Default)]
struct Around {
    look: Look,
    list: List,
    deep: u8,
    quote: bool,
    side: Side,
    exact: bool,
}

fn colour(value: &str) -> Option<u32> {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        let full: String = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.into() };
        return (full.len() == 6).then(|| u32::from_str_radix(&full, 16).ok()).flatten();
    }
    let parts: Vec<u32> = value.strip_prefix("rgb")?.trim_start_matches('a').trim_matches(['(', ')']).split(',').take(3).filter_map(|part| part.trim().parse().ok()).collect();
    (parts.len() == 3 && parts.iter().all(|part| *part < 256)).then(|| parts[0] << 16 | parts[1] << 8 | parts[2])
}

impl Reader {
    fn line(&mut self, around: &Around) -> &mut Line {
        if !self.begun {
            // Between a paragraph and its neighbours there is room, and here an empty line is that room.
            if std::mem::take(&mut self.apart) && let Some(quote) = self.lines.last().filter(|line| !line.pieces.is_empty()).map(|line| line.quote && around.quote) {
                self.lines.push(Line { quote, ..Line::default() });
            }
            self.lines.push(Line { pieces: vec![], list: around.list, deep: around.deep, quote: around.quote, side: around.side });
            self.begun = true;
        }
        self.lines.last_mut().expect("just added")
    }

    fn text(&mut self, text: &str, around: &Around) {
        if around.exact {
            for (n, part) in text.split('\n').enumerate() {
                if n > 0 {
                    self.line(around);
                    self.begun = false;
                }
                if !part.is_empty() {
                    self.put(part.trim_end_matches('\r'), around);
                }
            }
            return;
        }
        let starts = !self.begun || self.lines.last().is_some_and(|line| match line.pieces.last() {
            Some(Piece::Text(text, _)) => text.ends_with(' '),
            Some(Piece::Picture(..)) => false,
            None => true,
        });
        let mut out = String::new();
        let mut space = starts;
        for c in text.chars() {
            if matches!(c, ' ' | '\n' | '\r' | '\t') {
                if !space {
                    out.push(' ');
                }
                space = true;
            } else {
                out.push(if c == '\u{a0}' { ' ' } else { c });
                space = false;
            }
        }
        if !out.is_empty() {
            self.put(&out, around);
        }
    }

    fn put(&mut self, text: &str, around: &Around) {
        let look = around.look.clone();
        let line = self.line(around);
        match line.pieces.last_mut() {
            Some(Piece::Text(before, known)) if *known == look => before.push_str(text),
            _ => line.pieces.push(Piece::Text(text.into(), look)),
        }
    }

    fn walk(&mut self, dom: &Dom, node: u32, around: &Around) {
        let one = &dom.nodes[node as usize];
        if one.tag == Tag::Text {
            let mut text = String::new();
            decode(one.text, &mut text);
            return self.text(&text, around);
        }
        let mut inner = around.clone();
        let (mut block, mut apart) = (false, false);
        let attr = |name: &str| dom.attr(node, name).map(|value| {
            let mut out = String::new();
            decode_attr(value, &mut out);
            out
        });
        match one.tag {
            Tag::Style | Tag::Script | Tag::Head | Tag::Title => return,
            Tag::Br => {
                self.line(around);
                self.begun = false;
                return;
            }
            Tag::Img => {
                let side = |name| attr(name).and_then(|side| side.trim_end_matches("px").parse::<u32>().ok());
                // One that nobody can see only tells its sender who opens the mail.
                let hidden = side("width").is_some_and(|side| side <= 3) || side("height").is_some_and(|side| side <= 3);
                if let Some(source) = attr("src").filter(|source| !source.is_empty() && !hidden) {
                    let name = if source.starts_with("//") { format!("https:{source}") } else { source.strip_prefix("cid:").unwrap_or(&source).to_string() };
                    self.line(around).pieces.push(Piece::Picture(name, side("width")));
                }
                return;
            }
            Tag::B | Tag::Strong => inner.look.bold = true,
            Tag::I | Tag::Em => inner.look.italic = true,
            Tag::U => inner.look.under = true,
            Tag::S | Tag::Strike | Tag::Del => inner.look.strike = true,
            Tag::Code => inner.look.code = true,
            Tag::A => inner.look.link = attr("href").unwrap_or_default(),
            Tag::Pre => (inner.look.code, inner.exact, block) = (true, true, true),
            Tag::Ul | Tag::Ol => (inner.list, inner.deep, block) = (if one.tag == Tag::Ol { List::Numbers } else { List::Bullets }, (if around.list == List::None { 0 } else { around.deep }) + 1, true),
            Tag::Blockquote => (inner.quote, block) = (true, true),
            Tag::H1 | Tag::H2 | Tag::H3 => (inner.look.bold, block) = (true, true),
            Tag::P => (block, apart) = (true, true),
            Tag::Div | Tag::Li | Tag::Tr | Tag::Table | Tag::Section | Tag::H4 | Tag::H5 | Tag::H6 | Tag::Center | Tag::Body => block = true,
            _ => {}
        }
        for rule in attr("style").unwrap_or_default().split(';') {
            let Some((name, value)) = rule.split_once(':') else { continue };
            let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
            let small = value.to_ascii_lowercase();
            match name.as_str() {
                "font-weight" => inner.look.bold = small.starts_with("bold") || small.parse::<u32>().is_ok_and(|weight| weight >= 600),
                "font-style" => inner.look.italic = small.starts_with("italic"),
                "text-decoration" | "text-decoration-line" => {
                    inner.look.under |= small.contains("underline");
                    inner.look.strike |= small.contains("line-through");
                }
                "color" => inner.look.color = colour(&small).or(inner.look.color),
                "font-size" => inner.look.size = small.strip_suffix("px").and_then(|size| size.trim().parse::<f32>().ok()).map(|size| size.round() as u16).or(inner.look.size),
                "font-family" => inner.look.family = value.split(',').next().unwrap_or_default().trim().trim_matches(['"', '\'']).into(),
                "text-align" => inner.side = match small.as_str() { "center" => Side::Center, "right" => Side::Right, _ => Side::Left },
                "margin-left" if inner.list == List::None => inner.deep = small.strip_suffix("px").and_then(|wide| wide.trim().parse::<f32>().ok()).map_or(inner.deep, |wide| (wide / 40.0).round().clamp(0.0, f32::from(DEEPEST)) as u8),
                "white-space" => inner.exact = small.starts_with("pre"),
                // Mails of Outlook have paragraphs that stand as close as lines.
                "margin" | "margin-top" | "margin-bottom" if small.starts_with('0') => apart = false,
                _ => {}
            }
        }
        if one.tag == Tag::Font
            && let Some(color) = attr("color")
        {
            inner.look.color = colour(&color.to_ascii_lowercase()).or(inner.look.color);
        }
        inner.deep = inner.deep.min(DEEPEST);
        if block {
            self.begun = false;
            self.apart |= apart;
        }
        let had = self.lines.len();
        let mut child = one.first;
        while child != NONE {
            self.walk(dom, child, &inner);
            child = dom.nodes[child as usize].next;
        }
        if block {
            // An item without anything is a line all the same.
            if one.tag == Tag::Li && self.lines.len() == had {
                self.line(&inner);
            }
            self.begun = false;
            self.apart |= apart;
        }
    }
}

pub fn from_html(html: &str) -> Vec<Line> {
    let dom = parse(html);
    let mut reader = Reader::default();
    if !dom.nodes.is_empty() {
        reader.walk(&dom, 0, &Around::default());
    }
    for line in &mut reader.lines {
        // What closes a line shows nowhere.
        if let Some(Piece::Text(text, _)) = line.pieces.last_mut()
            && text.ends_with(' ')
            && !text.ends_with("  ")
        {
            text.pop();
        }
    }
    reader.lines
}

/// Stands between an answer and the mail that it answers.
pub const GAP: &str = "<br>";

/// What the person wrote, their signature, and the older mail under both. The last two stay as they are.
pub fn apart(html: &str) -> (&str, &str, &str) {
    let find = |name: &str| html.find(&format!("class=\"{name}")).and_then(|at| html[..at].rfind('<')).unwrap_or(html.len());
    let quote = find("gmail_quote");
    let above = html[..quote].strip_suffix(GAP).filter(|_| quote < html.len()).unwrap_or(&html[..quote]);
    let signature = find("mailwoot_quote").min(above.len());
    (&above[..signature], &above[signature..], &html[quote..])
}

/// A whole page as a part of another one: its own frame goes, its rules stay.
fn inside(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let name: String = rest[1..].chars().take(9).collect::<String>().to_ascii_lowercase();
        let frame = ["!doctype", "html", "/html", "head", "/head", "body", "/body"].iter()
            .any(|tag| name.strip_prefix(tag).is_some_and(|after| after.is_empty() || after.starts_with(|c: char| c == '>' || c == '/' || c.is_whitespace())));
        let end = if frame { rest.find('>').map_or(rest.len(), |end| end + 1) } else { 1 };
        out.push_str(if frame { "" } else { "<" });
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// The mail that is answered, as it stands under the answer. `date` in words.
pub fn quoted(origin: &Origin, date: &str, html: &str) -> String {
    format!(
        "<div class=\"gmail_quote\"><div dir=\"ltr\" class=\"gmail_attr\">On {}, {} wrote:<br></div><blockquote class=\"gmail_quote\" style=\"margin:0px 0px 0px 0.8ex;border-left:1px solid rgb(204,204,204);padding-left:1ex\">{}</blockquote></div>",
        safe(date), safe(&origin.from), inside(html),
    )
}

/// The mail that is handed on, with who wrote it to whom above it.
pub fn forwarded(origin: &Origin, date: &str, html: &str) -> String {
    let mut head = String::new();
    for (name, value) in [("From", &*origin.from), ("Date", date), ("Subject", &origin.subject), ("To", &origin.to), ("Cc", &origin.cc)] {
        if !value.is_empty() {
            let _ = write!(head, "{name}: {}<br>", safe(value));
        }
    }
    format!("<div class=\"gmail_quote\"><div dir=\"ltr\" class=\"gmail_attr\">---------- Forwarded message ---------<br>{head}</div><br>{}</div>", inside(html))
}

/// Whether this older mail is one that is handed on, and not one that is answered.
pub fn hands_on(quote: &str) -> bool {
    quote.get(..200).unwrap_or(quote).contains("Forwarded message")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_mail_becomes_text() {
        let origin = Origin { from: "Ann <ann@mail.example>".into(), subject: "Lunch".into(), ..Origin::default() };
        let html = "<html><head><style>p { color: red }</style></head><body><p>Shall we <b>eat</b>?</p><ul><li>Soup</li></ul></body></html>";
        let (answer, handed) = (quoted(&origin, "Monday", html), forwarded(&origin, "Monday", html));
        assert!(!hands_on(&answer) && hands_on(&handed));
        let words = |line: &Line| line.pieces.iter().map(|piece| if let Piece::Text(text, _) = piece { &**text } else { "" }).collect::<String>();
        let lines = from_html(&answer);
        let all: Vec<_> = lines.iter().map(|line| (words(line), line.quote, line.list)).collect();
        assert_eq!(all[0], ("On Monday, Ann <ann@mail.example> wrote:".into(), false, List::None));
        assert!(all.contains(&("Shall we eat?".into(), true, List::None)) && all.contains(&("Soup".into(), true, List::Bullets)));
        // Once it is text, nothing takes it for the older mail again.
        let written = to_html(&lines);
        assert_eq!(apart(&written), (&*written, "", ""));
        assert_eq!(from_html(&written), lines);
    }

    fn text(text: &str) -> Piece {
        Piece::Text(text.into(), Look::default())
    }

    #[test]
    fn what_was_written_comes_back() {
        let bold = Look { bold: true, color: Some(0xff485f), ..Look::default() };
        let rich = Look { italic: true, under: true, strike: true, code: true, size: Some(18), family: "Georgia".into(), link: "https://a.example/?a=1&b=\"2\"".into(), ..Look::default() };
        let line = |pieces: Vec<Piece>| Line { pieces, ..Line::default() };
        let lines = vec![
            line(vec![text("Dear "), Piece::Text("Ana <b> & co".into(), bold.clone()), text(",")]),
            line(vec![]),
            Line { side: Side::Center, deep: 2, ..line(vec![Piece::Text("a  b".into(), rich)]) },
            Line { list: List::Bullets, deep: 1, ..line(vec![text("one")]) },
            Line { list: List::Bullets, deep: 2, ..line(vec![text("one a")]) },
            Line { list: List::Numbers, deep: 1, ..line(vec![text("first")]) },
            Line { list: List::Numbers, deep: 1, ..line(vec![]) },
            Line { quote: true, ..line(vec![text("said")]) },
            Line { quote: true, list: List::Bullets, deep: 1, ..line(vec![text("in a quote")]) },
            line(vec![Piece::Picture("p1@mail".into(), Some(320)), text("after")]),
            line(vec![Piece::Text("end".into(), bold)]),
        ];
        let html = to_html(&lines);
        assert_eq!(from_html(&html), lines, "{html}");
        for tag in ["ul", "ol", "li", "div", "blockquote", "span", "a"] {
            assert_eq!(html.matches(&format!("<{tag}>")).count() + html.matches(&format!("<{tag} ")).count(), html.matches(&format!("</{tag}>")).count(), "{tag} in {html}");
        }
    }

    #[test]
    fn the_older_mail_stays_as_it_is() {
        let origin = Origin { from: "Ana <a@mail.example>".into(), to: "b@mail.example".into(), subject: "Price <1>".into(), ..Origin::default() };
        let old = "<!DOCTYPE html><html lang=\"en\"><head><style>p{color:red}</style></head><body class=\"x\"><p>Old</p><header>h</header></body></html>";
        for quote in [quoted(&origin, "22 Dec 2026, 10:50", old), forwarded(&origin, "22 Dec 2026, 10:50", old)] {
            assert!(quote.contains("Ana &lt;a@mail.example&gt;") && quote.contains("<style>p{color:red}</style><p>Old</p><header>h</header>") && !quote.contains("<body"), "{quote}");
            let whole = format!("<div>New</div>{quote}");
            assert_eq!(apart(&whole), ("<div>New</div>", "", &*quote));
            assert_eq!(apart(&format!("<div>New</div>{GAP}{quote}")), ("<div>New</div>", "", &*quote));
            let whole = format!("<div>New</div><div class=\"mailwoot_quote\">Me</div>{quote}");
            assert_eq!(apart(&whole), ("<div>New</div>", "<div class=\"mailwoot_quote\">Me</div>", &*quote));
        }
        assert_eq!(apart("<p>a</p>"), ("<p>a</p>", "", ""));
    }

    #[test]
    fn reads_what_others_wrote() {
        let words = |html: &str| from_html(html).iter().map(|line| line.pieces.iter().map(|piece| if let Piece::Text(text, _) = piece { text.clone() } else { "*".into() }).collect::<String>()).collect::<Vec<_>>();
        assert_eq!(words("<div dir=\"ltr\">Hi  there,<div><br></div>\n<div>How are\n you?</div></div>"), ["Hi there,", "", "How are you?"]);
        assert_eq!(words("<p>a</p><p>b<br>c</p>"), ["a", "", "b", "c"]);
        assert_eq!(words("<div>x</div><p>a</p><div>b</div><div>c</div>"), ["x", "", "a", "", "b", "c"]);
        assert_eq!(words("<p style=\"margin:0\">a</p><p style=\"margin:0\">b</p>"), ["a", "b"]);
        assert_eq!(words("<p>a</p><p><br></p><p>b</p>c"), ["a", "", "", "b", "", "c"]);
        assert_eq!(words("<div style=\"white-space:pre-wrap\">x\n\n y</div>"), ["x", "", " y"]);
        assert_eq!(words("<style>p{}</style><b>a</b> <img src=\"cid:1\">"), ["a *"]);
        assert_eq!(from_html("<img src=\"//a.example/1.png\" width=\"30\">")[0].pieces[0], Piece::Picture("https://a.example/1.png".into(), Some(30)));
        assert!(from_html("a<img src=\"https://a.example/open\" width=\"1\" height=\"1\">")[0].pieces.len() == 1);
        assert!(from_html("").is_empty());
        assert_eq!(from_html("<span style=\"color: rgb(255, 0, 16)\">x</span>")[0].pieces[0], Piece::Text("x".into(), Look { color: Some(0xff0010), ..Look::default() }));
    }
}
