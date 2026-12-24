//! Lays out the HTML of a mail without a browser: reads it, gives every element its style and place, and leaves the drawing to the app.
//! What it does not know (grid, animations, right to left text and the like) it reports, so that a browser can show that mail instead.
mod beyond;
pub mod frame;
pub mod ground;
pub mod html;
pub mod layout;
mod names;
pub mod night;
pub mod older;
pub mod scene;
pub mod style;
pub mod text;
mod values;

use layout::{Page, Sizes};
use text::Fonts;

/// Reads a mail and lays it out `width` wide. `then` gets the page, its height, what is behind the boxes, and whether a browser would show it better.
pub fn open<T>(html: &str, width: f32, fonts: &mut Fonts, sizes: &Sizes, then: impl FnOnce(&mut Page, f32, &style::Sheet) -> T) -> T {
    fonts.tidy();
    let mut dom = html::parse(html);
    let bare: Vec<_> = dom.css.iter().map(|(_, css)| style::bare(css)).collect();
    let css: Vec<_> = dom.css.iter().zip(&bare).map(|((screens, css), bare)| (*screens, bare.as_deref().unwrap_or(css))).collect();
    let mut sheet = style::Sheet::read(&css, width);
    let mut styles = style::styles(&dom, &mut sheet, width);
    style::complete(&mut dom, &mut styles);
    let mut page = Page::new(&dom, styles, fonts, sizes);
    let height = page.run(width);
    then(&mut page, height, &sheet)
}

/// A mail for a browser, without the elements that fetch something other than a picture or that change what an address means. The rules that
/// go in front of it (Content-Security-Policy) forbid the same, but a browser may still look up or greet a server that a `<link>` names.
pub fn tame(html: &str) -> String {
    const NEVER: [&str; 16] = ["link", "base", "meta", "script", "iframe", "frame", "frameset", "object", "embed", "applet", "audio", "video", "source", "track", "portal", "model"];
    let (mut tame, mut rest) = (String::with_capacity(html.len()), html);
    while let Some(at) = rest.find('<') {
        let (before, tag) = rest.split_at(at);
        tame.push_str(before);
        let name = tag[1..].trim_start_matches('/');
        let name = &name[..name.bytes().position(|c| !c.is_ascii_alphanumeric()).unwrap_or(name.len())];
        if !NEVER.iter().any(|never| name.eq_ignore_ascii_case(never)) {
            tame.push('<');
            rest = &tag[1..];
            continue;
        }
        let mut quote = 0;
        let end = tag.bytes().position(|c| {
            match c {
                b'"' | b'\'' if quote == 0 => quote = c,
                _ if c == quote => quote = 0,
                _ => (),
            }
            c == b'>' && quote == 0
        });
        rest = end.or_else(|| tag.find('>')).map_or("", |end| &tag[end + 1..]);
    }
    tame.push_str(rest);
    tame
}

/// The bytes of a picture that a mail holds in its own address, as `data:image/png;base64,…`.
pub fn inside(address: &str) -> Option<Vec<u8>> {
    let (about, code) = address.strip_prefix("data:")?.split_once(',')?;
    let engine = base64::engine::GeneralPurpose::new(&base64::alphabet::STANDARD, base64::engine::GeneralPurposeConfig::new().with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent));
    let code: String = code.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    about.ends_with("base64").then(|| base64::Engine::decode(&engine, code.replace("%2B", "+").replace("%2F", "/").replace("%3D", "=")).ok())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use html::Tag;
    use layout::Rect;

    /// Letters that are all half as wide as they are high.
    struct Plain;
    impl text::Shape for Plain {
        fn face(&mut self, _: text::Face) -> text::Line {
            text::Line { upem: 1000.0, up: 800.0, down: 200.0, gap: 0.0, x: 500.0 }
        }
        fn clear(&mut self) {}
        fn cut(&mut self, _: &str, most: usize, lang: &str) -> Option<usize> {
            (lang == "en").then_some(most / 4 * 4)
        }
        fn outline(&mut self, _: usize, letter: char, put: &mut dyn FnMut([f32; 4])) {
            if letter == 'g' {
                put([100.0, 0.0, 100.0, -200.0]);
                put([400.0, 0.0, 400.0, -200.0]);
            }
        }
        fn width(&mut self, _: usize, text: &str) -> f32 {
            text.chars().count() as f32 * 500.0
        }
    }

    const NEW: &str = "<!doctype html><body style='margin:0;font-size:20px'>";
    const OLD: &str =
        "<!doctype html public '-//w3c//dtd xhtml 1.0 transitional//en' 'http://www.w3.org/tr/xhtml1/dtd/xhtml1-transitional.dtd'><body style='margin:0;font-size:20px'>";

    /// The height of the mail, whether it is unsure, and the boxes of all elements of a kind.
    fn boxes(html: &str, width: f32, tag: Tag) -> (f32, bool, Vec<Rect>) {
        let mut fonts = Fonts::new(Box::new(Plain));
        open(html, width, &mut fonts, &Sizes::default(), |page, height, sheet| {
            let all = (0..page.d.nodes.len()).filter(|n| page.d.nodes[*n].tag == tag && page.d.nodes[*n].attrs != (0, 0));
            (height, sheet.unsure, all.map(|n| page.r[n]).collect())
        })
    }

    /// The button for the older mail stands in the room between both, where it stood while that was left out.
    #[test]
    fn the_room_before_older_mail_is_where_the_mail_ends() {
        use super::older::{GAP, older, parted};
        let old = "<blockquote class=\"gmail_quote\"><p>Old</p><p>Older</p></blockquote>";
        for html in [format!("<div>New</div><br>{old}"), format!("<p>New</p><p>More</p><div>{old}</div>"), format!("<div style=\"padding:9px\"><b>New<br>{old}</b></div>")] {
            let at = older(&html).unwrap();
            let lay = |html: &str| scene::Scene::new(html, 600.0, &mut Fonts::new(Box::new(Plain)), &Sizes::default());
            let (alone, both, plain) = (lay(&html[..at]), lay(&parted(&html, at)), lay(&html));
            let seam = both.seam.unwrap();
            assert!((alone.height - seam).abs() <= 20.0, "{html}: {} and {seam}", alone.height);
            assert!(both.height >= plain.height + GAP * 0.5 && both.runs.len() == plain.runs.len());
            assert_eq!(plain.seam, None);
        }
    }

    #[test]
    fn only_the_first_doctype_counts() {
        let picture = "<img width=10 height=10 src=x>";
        let high = |html: String| boxes(&html, 300.0, Tag::Img).0;
        assert_eq!(high(format!("{NEW}{OLD}<table cellpadding=0 cellspacing=0><tr><td>{picture}</table>")), high(format!("{NEW}<table cellpadding=0 cellspacing=0><tr><td>{picture}</table>")));
        assert_ne!(high(format!("{OLD}<table cellpadding=0 cellspacing=0><tr><td>{picture}</table>")), high(format!("{NEW}<table cellpadding=0 cellspacing=0><tr><td>{picture}</table>")));
    }

    #[test]
    fn a_browser_gets_nothing_that_fetches() {
        let mail = "<p>a &lt;b</p><LINK rel=preconnect href='//x.example/>'><base href=//x.example><b>c</b></script><img src=a.png><link <i>d</i>";
        assert_eq!(tame(mail), "<p>a &lt;b</p><b>c</b><img src=a.png>d</i>");
        assert_eq!(tame("1 < 2 <"), "1 < 2 <");
    }

    #[test]
    fn rules_reach_the_elements_that_a_browser_would_take() {
        // Six pictures in a row of boxes, and how many of them a selector makes 50 high.
        let hit = |rule: &str| {
            let html = format!("{NEW}<style>img{{width:10px;height:10px;display:block}}{rule}{{height:50px}}</style><div class='a sm:b' id=one lang=en-US><img class=x src=a><img src=b title='Two Words'><p>c</p><img class='x y' src=c><img src=d><img src=e><img src=f></div>");
            let (_, unsure, all) = boxes(&html, 300.0, Tag::Img);
            (all.iter().map(|one| if one.h == 50.0 { '1' } else { '0' }).collect::<String>(), unsure)
        };
        for (rule, all) in [
            ("img:first-child", "100000"), ("img:last-child", "000001"), ("img:nth-child(2n+1)", "100101"), ("img:nth-child(-n+2)", "110000"), ("img:nth-last-child(2)", "000010"), ("img:nth-of-type(3)", "001000"),
            ("img:not(.x)", "010111"), ("img:not(.x, [title])", "000111"), ("img:is(.y, [src=f])", "001001"), ("img:where(.x)", "101000"), ("img[title='two words' i]", "010000"), ("img[title*='']", "000000"),
            (".sm\\:b img:first-child", "100000"), ("img:hover, img.y", "001000"), ("img:unheard, img.y", "000000"), ("img::-moz-focus-inner, img", "000000"), ("p:empty ~ img", "000000"), ("/* it's; one { */ p + /* two, */ img", "001000"), ("/* a */ i /* , { */, .y /* b */", "001000"),
            ("img:first-of-type, img:last-of-type", "100001"), ("div[lang|=en] > img", "111111"), ("@media (width < 500px) { img.y", "001000"), ("@supports (display: grid) { img.y", "001000"), ("@supports (-ms-ime-align: auto) { img.y", "000000"),
        ] {
            assert_eq!(hit(rule), (all.to_string(), false), "{rule}");
        }
        assert!(hit("div:has(p) img").1 && !hit("table:has(p) img").1);
    }

    #[test]
    fn a_browser_takes_what_is_not_drawn_here() {
        let unsure = |inside: &str| boxes(&format!("{NEW}{inside}"), 300.0, Tag::Img).1;
        for odd in [
            "<p style='transform:rotate(3deg)'>a", "<p style='display:grid'>a", "<p style='position:absolute;top:0'>a", "<p style='width:var(--w)'>a", "<p style='height:20px;overflow:auto'>a",
            "<button>a</button>", "<input>", "<svg></svg>", "<style>p::before{content:'x'}</style><p>a", "<style>p{color:red; b{color:blue}}</style><p>a", "<p style='-webkit-filter:blur(2px)'>a", "<p style='text-decoration:underline wavy'>a",
        ] {
            assert!(unsure(odd), "{odd}");
        }
        for plain in [
            "<p style='transform:rotate(3deg);transform:none'>a", "<p style='display:grid;display:block'>a", "<p style='position:relative;top:3px'>a", "<div style='display:none'><button>a</button></div>", "<input type=hidden>", "<p style='overflow:auto'>a",
            "<style>p::before{content:''}</style><p>a", "<style>b{display:grid}</style><p>a", "<p hidden style='filter:blur(2px)'>a", "<p style='color:inherit;margin:unset;width:calc(100% - 2 * 10px)'>a", "<p style='box-sizing:border-box;cursor:pointer;-webkit-text-size-adjust:100%'>a",
        ] {
            assert!(!unsure(plain), "{plain}");
        }
        // The empty box at the end keeps the floats inside.
        let high = |class: &str| boxes(&format!("{NEW}<style>.c::after{{content:'';display:table;clear:both}}</style><div class={class}><img width=10 height=70 style='float:left' src=a></div>"), 300.0, Tag::Div).2[0].h;
        assert_eq!([high("c"), high("d")], [70.0, 0.0]);
    }

    #[test]
    fn no_mail_is_endless() {
        for style in ["height:1e39px", "height:99999999999999999999999px", "line-height:inf", "font-size:1e30em", "width:calc(9e30% + 1px)", "margin:-1e38px", "padding:nan 9e37in"] {
            let nested = format!("<div style='{style}'>a").repeat(40);
            let mut fonts = Fonts::new(Box::new(Plain));
            let scene = scene::Scene::new(&format!("{NEW}{nested}"), 300.0, &mut fonts, &Sizes::default());
            assert!((0.0..=style::MOST).contains(&scene.height), "{style}: {}", scene.height);
        }
    }

    #[test]
    fn text_breaks_between_words_and_margins_join() {
        // Ten letters fit in 100 px.
        assert_eq!(boxes(&format!("{NEW}<div class=a>green gray blue</div>"), 100.0, Tag::Div).2[0].h, 40.0);
        let (height, ..) = boxes(&format!("{NEW}<div style='margin:10px 0'>a</div><div style='margin:30px 0'>b</div>"), 100.0, Tag::Div);
        assert_eq!(height, 10.0 + 20.0 + 30.0 + 20.0 + 30.0);
    }

    #[test]
    fn columns_share_a_table_as_in_browsers() {
        let (_, _, cells) =
            boxes(&format!("{NEW}<table width=300 cellspacing=0 cellpadding=0><tr><td width=100>a<td width='50%'>b<td class=x>c</table>"), 700.0, Tag::Td);
        assert_eq!(cells.iter().map(|c| c.w.round()).collect::<Vec<_>>(), [100.0, 150.0, 50.0]);
        // A cell that is shown as a block, as many mails do for phones, still has a place in its row.
        let (_, _, cells) = boxes(
            &format!("{NEW}<table width=300 cellspacing=0 cellpadding=0><tr><td class=x style='display:block;max-width:100px;margin:0 auto'>a</table>"),
            700.0,
            Tag::Td,
        );
        assert_eq!((cells[0].x, cells[0].w), (100.0, 100.0));
    }

    #[test]
    fn marks_inside_a_list_and_a_space_before_a_break_are_as_in_browsers() {
        let picture = "<img width=50 height=60>";
        let cell = |inside: &str| boxes(&format!("{OLD}<table cellspacing=0 cellpadding=0><tr><td class=x>{inside}</table>"), 700.0, Tag::Td).2[0].h;
        assert_eq!(cell(&format!("<a>{picture}</a> <br><a>a</a>")), cell(&format!("<a>{picture}</a><br><a>a</a>")));
        // Nine letters fill the width, and a mark inside takes room from them.
        let item = |more: &str| boxes(&format!("{NEW}<ul class=a style='padding:0;margin:0;{more}'><li>green gray</ul>"), 105.0, Tag::Li).2[0].h;
        assert_eq!((item(""), item("list-style-position:inside")), (20.0, 40.0));
    }

    #[test]
    fn a_line_with_only_a_picture_is_as_high_as_the_picture_in_old_mails() {
        let picture = "<img width=50 height=60>";
        let height = |start: &str, inside: &str| boxes(&format!("{start}<table cellspacing=0 cellpadding=0><tr><td class=x>{inside}</table>"), 700.0, Tag::Td).2[0].h;
        assert_eq!((height(OLD, picture), height(NEW, picture)), (60.0, 64.0));
        assert_eq!(height(OLD, &format!("{picture} {picture}")), 64.0);
    }

    #[test]
    fn words_in_a_float_are_there_and_a_float_moves_the_words_before_it() {
        let page = scene("<div style='float:left'>one</div>", &[]);
        assert!(page.items.iter().any(|item| matches!(item.what, scene::What::Text { .. })));
        let float = |html: &str| boxes(&format!("{NEW}{html}"), 300.0, Tag::Div).2;
        assert_eq!((float("<div style='float:left'>one</div>")[0].w, float("<div style='float:left'>one</div>")[0].h), (30.0, 20.0));
        // Ten letters and the float have room in one line, and thirty have not.
        let high = |words: &str| boxes(&format!("{NEW}{words}<div style='float:left;width:50px;height:20px'></div>"), 300.0, Tag::Div).2[0].y;
        assert_eq!((high("ten&nbsp;letters"), high("thirty&nbsp;letters&nbsp;without&nbsp;a&nbsp;space")), (0.0, 20.0));
    }

    #[test]
    fn an_element_makes_its_line_high_without_words_of_its_own() {
        let height = |start: &str, inside: &str| boxes(&format!("{start}<table cellspacing=0 cellpadding=0><tr><td class=x>{inside}</table>"), 700.0, Tag::Td).2[0].h;
        let small = "<span style='font-size:40px'><span style='font-size:10px'>a</span></span>";
        assert_eq!((height(NEW, small), height(OLD, small)), (40.0, 10.0));
        // In a page of old the margins of the browser do not count at the edges of a cell, and those of the mail do.
        let page = "<body style='margin:0'>";
        assert_eq!((height(page, "<p>a</p>"), height(page, "<p style='margin:5px 0'>a</p>"), height(NEW, "<p>a</p>")), (16.0, 26.0, 60.0));
    }

    #[test]
    fn columns_share_a_table_as_browsers_do_it() {
        let wide = |table: &str| boxes(&format!("{NEW}{table}"), 700.0, Tag::Td).2.iter().map(|cell| cell.w).collect::<Vec<_>>();
        let cell = |of: &str, px: u32| format!("<td {of}><div style='width:{px}px;height:5px'></div></td>");
        let table = |rows: String| format!("<table width=600 cellspacing=0 cellpadding=0>{rows}</table>");
        // By what they hold, by what they ask for, and an empty one gets nothing.
        assert_eq!(wide(&table(format!("<tr>{}{}<td class=x></td>", cell("class=x", 100), cell("class=x", 200)))), [200.0, 400.0, 0.0]);
        assert_eq!(wide(&table(format!("<tr>{}{}", cell("width='70%'", 10), cell("class=x", 10)))), [420.0, 180.0]);
        // What a cell over both asks for is theirs in equal parts, when neither asks for a part itself.
        assert_eq!(wide(&table(format!("<tr><td colspan=2 width='10%'></td><tr>{}{}", cell("class=x", 180), cell("class=x", 60)))), [600.0, 360.0, 240.0]);
    }

    #[test]
    fn a_column_that_wants_no_width_leaves_all_of_it_to_the_others() {
        let wide = |table: &str| boxes(&format!("{NEW}{table}"), 700.0, Tag::Th).2.iter().map(|cell| cell.w.round()).collect::<Vec<_>>();
        // The Foundation templates have an empty column of this kind in every table.
        let none = "<th class=x style='width:0;padding:0'></th>";
        assert_eq!(wide(&format!("<table style='width:300px;border-spacing:0'><tr><th class=x style='padding:0'>two words</th>{none}</table>")), [300.0, 0.0]);
    }

    #[test]
    fn a_part_of_the_width_is_counted_before_the_margins() {
        let wide = |html: &str, tag: Tag| boxes(&format!("{NEW}{html}"), 400.0, tag).2[0].w;
        assert_eq!(wide("<div style='width:90%;margin:0 20px'>a</div>", Tag::Div), 360.0);
        assert_eq!(wide("<div style='max-width:80%;margin:0 20px'>a</div>", Tag::Div), 320.0);
        assert_eq!(wide("<div style='float:left;width:50%;margin:10px'>a</div>", Tag::Div), 200.0);
        assert_eq!(wide("<table width='90%' style='margin:0 20px'><tr><td>a</table>", Tag::Table), 360.0);
        assert_eq!(wide("<div style='margin:0 20px'>a</div>", Tag::Div), 360.0);
    }

    #[test]
    fn a_format_goes_on_until_it_is_closed() {
        let bold = |html: &str| {
            let scene = scene(html, &[]);
            scene.runs.iter().enumerate().filter(|(_, run)| run.bold).map(|(at, _)| scene.words(at).trim().to_string()).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(bold("<p><b>one<p>two</b> three"), "one two");
        assert_eq!(bold("<b><p>one</b>two</p>three"), "one");
        assert_eq!(bold("<table><tr><td><b>one<td>two</table>three"), "one");
        assert_eq!(bold("<i>a<b>one</i>two</b>three"), "one two");
    }

    #[test]
    fn what_stands_between_cells_goes_in_front_of_the_table() {
        let scene = scene("<table><tr>first<td>cell</td><form><p>second</p></form></tr></table>", &[]);
        let base = |word: &str| (0..scene.runs.len()).find(|at| scene.words(*at) == word).map(|at| scene.runs[at].base).unwrap();
        assert!(base("first") < base("second") && base("second") < base("cell"));
    }

    #[test]
    fn lines_break_and_end_as_in_browsers() {
        let high = |html: &str| boxes(&format!("{NEW}<div class=x>{html}</div>"), 300.0, Tag::Div).2[0].h;
        // The end of an element after a <br> is no line of its own.
        assert_eq!(high("<a style='padding:10px'>a<br></a>"), high("a"));
        // An item with an empty block in it has no height, and one with nothing in it has a line.
        assert_eq!(high("<ul style='margin:0'><li><div></div><li>a</ul>"), high("a"));
        assert_eq!(high("<ul style='margin:0'><li><li>a</ul>"), high("a<br>a"));
        // An element that holds a block still makes the words before it as high as its own would be.
        assert!(high("a<span style='line-height:50px'><div style='line-height:20px'>b</div></span>") > high("a<div style='line-height:20px'>b</div>"));
    }

    #[test]
    fn a_table_that_shares_its_lines_draws_each_of_them_once() {
        let scene = scene("<table style='border-collapse:collapse;color:#123'><tr><td>a<td style='border-top:5px solid red'>b<td>c</table>", &[]);
        let lines: Vec<_> = scene.items.iter().filter(|item| item.role == scene::Role::Frame).map(|item| &item.what).collect();
        assert!(matches!(lines[..], [scene::What::Fill([255, 0, 0, 255])]), "{lines:?}");
    }

    #[test]
    fn a_button_ends_with_its_last_word() {
        let wide = |html: &str| scene(html, &[]).items.iter().find(|item| matches!(item.what, scene::What::Fill(_))).map(|item| item.area.w);
        let button = |words: &str| format!("<a style='background:#06c;padding:5px'>{words}</a>");
        assert_eq!(wide(&button("Go ")), wide(&button("Go")));
        assert_eq!(wide(&(button("Go ") + "<br>b")), wide(&button("Go")));
    }

    #[test]
    fn a_ground_can_end_inside_the_frame() {
        let fill = |clip: &str| {
            let scene = scene(&format!("<div style='border:5px solid red;background:#fd0;background-clip:{clip}'>a</div>"), &[]);
            (scene.items.iter().find(|item| matches!(item.what, scene::What::Fill(_))).map(|item| (item.area.x, item.area.w)), scene.unsure)
        };
        assert_eq!(fill("padding-box"), (Some((5.0, 190.0)), false));
        assert_eq!(fill("border-box"), (Some((0.0, 200.0)), false));
        assert!(fill("text").1);
    }

    #[test]
    fn what_only_a_browser_can_do_is_reported() {
        assert!(!boxes(&format!("{NEW}<div style='color:red'>a</div>"), 100.0, Tag::Div).1);
        assert!(boxes(&format!("{NEW}<div style='display:grid'>a</div>"), 100.0, Tag::Div).1);
    }

    fn scene(html: &str, sizes: &[(&str, f32, f32)]) -> scene::Scene {
        let sizes = sizes.iter().map(|(name, w, h)| (name.to_string(), (*w, *h))).collect();
        scene::Scene::new(&format!("{NEW}{html}"), 200.0, &mut Fonts::new(Box::new(Plain)), &sizes)
    }

    #[test]
    fn a_picture_takes_its_own_size_once_it_is_there() {
        let area = |html: &str, sizes: &[_]| scene(html, sizes).items.iter().find(|item| matches!(item.what, scene::What::Picture(_))).map(|item| (item.area.w, item.area.h));
        assert_eq!(area("<img src=a>", &[]), Some((0.0, 0.0)));
        assert_eq!(area("<img src=a>", &[("a", 120.0, 60.0)]), Some((120.0, 60.0)));
        assert_eq!(area("<img src=a style='max-width:100%;height:auto'>", &[("a", 400.0, 100.0)]), Some((200.0, 50.0)));
        assert_eq!(area("<img src='a?b=1&amp;c=2' width=50>", &[("a?b=1&c=2", 400.0, 100.0)]), Some((50.0, 12.5)));
        // One that only counts who opens the mail is not even asked for.
        let hidden = scene("<img src=x width=1 height=1><img src=y style='display:none'><img src=z>", &[]);
        assert_eq!(hidden.pictures, ["z"]);
        // The person hears about one that would come from the internet, and a line between two parts of a mail is none.
        let counts = |html: &str| !scene(html, &[]).counted.is_empty();
        assert!(counts("<img src='https://a.example/o?1' width=1 height=1>") && counts("<p>a</p><img src=https://a.example/o width=1>"));
        assert!(!counts("<img src='https://a.example/line.png' width=600 height=1>") && !counts("<img src=cid:1 width=1 height=1><img src=https://a.example/b width=20>"));
    }

    #[test]
    fn what_is_behind_a_box_is_drawn_with_it() {
        let colors = scene("<div style='background:linear-gradient(to right, #000, #fff 50%)'>a</div>", &[]);
        assert!(matches!(&colors.items[0].what, scene::What::Colors(way, stops) if *way == 90.0 && stops[1].0 == 0.5) && !colors.unsure);
        let cover = scene("<div style='height:100px;background:#eee url(&quot;p&quot;) no-repeat center/cover'>a</div>", &[("p", 100.0, 100.0)]);
        assert!(matches!(&cover.items[1].what, scene::What::Behind(0, area, (false, false)) if (area.y, area.w) == (-50.0, 200.0)));
        assert!(scene("<div style='background:radial-gradient(red, blue)'>a</div>", &[]).unsure);
    }

    #[test]
    fn colours_reach_a_corner_by_the_shape_of_the_box() {
        for (to, want) in [("top right", 14.04), ("bottom right", 165.96), ("left bottom", 194.04), ("top left", 345.96)] {
            let page = scene(&format!("<div style='height:50px;background:linear-gradient(to {to}, #000, #fff)'>a</div>"), &[]);
            assert!(matches!(&page.items[0].what, scene::What::Colors(way, _) if (way - want).abs() < 0.01), "{to}: {:?}", page.items[0].what);
        }
    }

    #[test]
    fn a_part_of_the_box_around_it_moves_an_element() {
        let at = |html: &str| { let run = &scene(html, &[]).runs[0]; (run.x, run.base) };
        let (x, base) = at("<div>a</div>");
        assert_eq!(at("<div style='position:relative;left:10%'>a</div>"), (x + 20.0, base));
        assert_eq!(at("<div style='position:relative;right:10%'>a</div>"), (x - 20.0, base));
        // Half of a height counts only where the box around it has one of its own.
        assert_eq!(at("<div style='height:100px'><div style='position:relative;top:50%'>a</div></div>"), (x, base + 50.0));
        assert_eq!(at("<div><div style='position:relative;top:50%'>a</div></div>"), (x, base));
    }

    #[test]
    fn an_element_adds_its_line_to_the_one_around_it() {
        let lines = |html: &str| scene(html, &[]).items.iter().filter(|item| !matches!(item.what, scene::What::Text(_))).count();
        assert_eq!(lines("<p><u>a</u></p>"), 1);
        assert_eq!(lines("<p><u>a <s>b</s></u></p>"), 2);
        assert_eq!(lines("<p><u style='text-decoration-color:red'>a <u style='text-decoration-color:blue'>b</u></u></p>"), 2);
    }

    #[test]
    fn a_caption_stands_over_or_under_its_table() {
        for (html, under) in [("<caption>c</caption>", false), ("<caption align=bottom>c</caption>", true), ("<caption style='caption-side:bottom'>c</caption>", true)] {
            let page = scene(&format!("<table>{html}<tr><td>a</table>"), &[]);
            let base = |word: &str| page.runs.iter().find(|run| &page.text[run.text.0 as usize..run.text.1 as usize] == word).unwrap().base;
            assert_eq!(base("c") > base("a"), under, "{html}");
        }
    }

    #[test]
    fn a_tab_goes_to_the_next_stop() {
        let x = |style: &str, text: &str| scene(&format!("<pre style='{style}'>{text}</pre>"), &[]).runs.last().unwrap().x;
        let four = x("tab-size:4", "\ta");
        assert!(four > 0.0);
        assert_eq!((x("tab-size:2", "\ta") * 2.0, x("", "\ta"), x("tab-size:4", "&#9;a")), (four, four * 2.0, four));
        assert_eq!((x("tab-size:30px", "\ta"), x("tab-size:4", "b\ta")), (30.0, four));
    }

    /// Programs write the end of a line as `&#13;`, and no letter has a form for that.
    #[test]
    fn white_space_written_as_a_sign_is_white_space() {
        let page = scene("<p>a&#13;&#10;b&#9;&Tab;c</p>", &[]);
        assert_eq!(page.copy((0, 0), (page.runs.len() - 1, usize::MAX)), "a b c");
        assert!(!page.text.contains(['\t', '\r', '\n']));
    }

    #[test]
    fn a_quote_written_for_html_does_not_end_a_rule() {
        let run = &scene("<p style='font-family:&quot;Open Sans&quot;,Georgia,serif;color:#ff0000'>a</p>", &[]).runs[0];
        assert_eq!((run.family, run.color), (7, [255, 0, 0, 255]));
    }

    #[test]
    fn copied_text_reads_as_it_stands() {
        let page = scene("<p>blue <b>red</b> gold green pink</p><p>gray <a href='http://a.example/?x=1&amp;y=2'>white</a></p><table><tr><td>a<td>b</table>", &[]);
        let last = page.runs.len() - 1;
        assert_eq!(page.copy((0, 0), (last, 1)), "blue red gold green pink\ngray white\na\tb");
        assert_eq!(page.addresses, ["http://a.example/?x=1&y=2"]);
        assert!(scene("<p>\u{5e9}\u{5dc}\u{5d5}\u{5dd}</p>", &[]).unsure);
        assert!(scene("<p dir=rtl>a b</p>", &[]).unsure);
    }

    #[test]
    fn words_are_found_over_the_end_of_a_line() {
        let page = scene("<p>blue Red gold green pink gray white</p><p>a RED<b>dish</b></p>", &[]);
        let found = |words: &str| page.find(words).into_iter().map(|(from, to)| page.copy(from, to)).collect::<Vec<_>>();
        assert_eq!(found("red"), ["Red", "RED"]);
        assert_eq!(found("reddish"), ["REDdish"]);
        assert_eq!(found("blue  red gold green pink gray").len(), 1);
        // The end of one paragraph and the start of the next are no phrase inside a word.
        assert_eq!((found("whitea").len(), found(" ").len(), found("black").len()), (0, 0, 0));
        assert!(page.runs.len() > 3);
    }

    #[test]
    fn shadows_frames_and_lines_are_drawn() {
        let kinds = |inside: &str| {
            let page = scene(inside, &[]);
            assert!(!page.unsure, "{inside}");
            page.items.iter().map(|item| match &item.what {
                scene::What::Fill(_) => 'f', scene::What::Edge(..) => 'e', scene::What::Shape(..) => 's', scene::What::Dashes(..) => 'd', scene::What::Shade(_) => 'b', scene::What::Glow(..) => 'g',
                scene::What::Stripe(..) => 'l', scene::What::Text(_) => 't', scene::What::Cut => '(', scene::What::Uncut => ')', _ => '?',
            }).collect::<String>()
        };
        assert_eq!(kinds("<p style='background:red;box-shadow:0 1px 3px #000, inset 0 0 2px red'>a"), "bfbt");
        assert_eq!(kinds("<p style='border:1px solid red;border-radius:4px'>a"), "et");
        assert_eq!(kinds("<p style='border-left:4px solid red;border-radius:4px'>a"), "st");
        assert_eq!(kinds("<p style='border-top:2px dashed red'>a"), "ffdt");
        assert_eq!(kinds("<p style='text-shadow:1px 1px 2px red, 0 0 1px blue'>a"), "ggt");
        assert_eq!(kinds("<p style='text-decoration:underline line-through dotted'>a b"), "ltltt");
        assert_eq!(kinds("<p style='overflow:hidden;border-radius:9px'>a"), "(t)");
    }

    #[test]
    fn a_line_under_words_is_one_line_with_room_for_the_letters() {
        let page = scene("<p style='white-space:nowrap'><u>ag b</u>", &[]);
        let lines: Vec<_> = page.items.iter().filter_map(|item| if let scene::What::Stripe(_, _, holes) = &item.what { Some((item.area.w, holes.len())) } else { None }).collect();
        assert_eq!((lines.len(), lines[0].1), (1, 1), "{lines:?}");
    }

    #[test]
    fn a_ground_goes_on_over_the_end_of_a_line() {
        let page = scene("<p><b style='background:#ff0;border:1px solid red'>aaaa bbbb cccc dddd eeee ffff gggg hhhh</b>", &[]);
        let grounds = page.items.iter().filter(|item| matches!(item.what, scene::What::Fill([255, 255, 0, 255]))).count();
        let lines: std::collections::BTreeSet<_> = page.runs.iter().map(|run| run.base as i32).collect();
        assert!(lines.len() > 1 && grounds == lines.len(), "{grounds} {lines:?}");
        // Only its two ends have a side: one more line than those above and below it on each of them, and one on the last.
        let red = page.items.iter().filter(|item| matches!(item.what, scene::What::Fill([255, 0, 0, 255]))).count();
        assert_eq!(red, 2 * grounds + 2);
    }

    #[test]
    fn words_are_cut_as_their_language_does_it() {
        let lines = |inside: &str| {
            let page = scene(inside, &[]);
            assert!(!page.unsure);
            let mut lines: std::collections::BTreeMap<i32, String> = Default::default();
            (0..page.runs.len()).for_each(|run| lines.entry(page.runs[run].base as i32).or_default().push_str(page.words(run)));
            lines.into_values().collect::<Vec<_>>().join("|")
        };
        // A line has room for 20 letters. The spaces between words are not in the text of a run.
        assert_eq!(lines("<p lang=en style='hyphens:auto'>aaaa bbbbbbbbbbbbbbbbbbbbbbbb"), "aaaabbbbbbbbbbbb-|bbbbbbbbbbbb");
        assert_eq!(lines("<p lang=en style='-webkit-hyphens:auto'>aaaa <b>bbbbbbbbbbbbbbbbbb"), "aaaabbbbbbbbbbbb-|bbbbbb");
        assert_eq!(lines("<p lang=en style='hyphens:auto'>aaaaaaaaaaaaaaaaa bbbbbbbb"), "aaaaaaaaaaaaaaaaa|bbbbbbbb");
        assert_eq!(lines("<p style='hyphens:auto'>aaaaaaaaaa bbbbbbbbbbbbbbbb"), "aaaaaaaaaa|bbbbbbbbbbbbbbbb");
        assert_eq!(lines("<p lang=en>aaaaaaaaaa bbbbbbbbbbbbbbbb"), "aaaaaaaaaa|bbbbbbbbbbbbbbbb");
        assert_eq!(lines("<p>aaaaaaaaaa bbbb&shy;bbbbbbbbbbbb"), "aaaaaaaaaabbbb-|bbbbbbbbbbbb");
        assert_eq!(lines("<p style='hyphens:none'>aaaaaaaaaa bbbb&shy;bbbbbbbbbbbb").replace('\u{ad}', ""), "aaaaaaaaaa|bbbbbbbbbbbbbbbb");
    }

    #[test]
    fn spaces_and_lines_that_a_mail_keeps() {
        for (inside, high) in [
            ("<pre>\nx\n</pre>", 1), ("<pre>\n\nx\n\n</pre>", 3), ("<pre>x\n  </pre>", 2), ("<pre>  </pre>", 1), ("<div style='white-space:pre'>\nx\n</div>", 2), ("<div style='white-space:pre-line'>\n  x  \n   </div>", 2),
            ("<div>a<br></div>", 1), ("<div>a<br><br></div>", 2),
        ] {
            let one = boxes(&format!("{NEW}<style>*{{margin:0;font:16px a}}</style><div>x</div>"), 300.0, Tag::Div).0;
            let seen = boxes(&format!("{NEW}<style>*{{margin:0;font:16px a}}</style>{inside}"), 300.0, Tag::Div).0;
            assert_eq!((seen / one).round() as i32, high, "{inside}");
        }
    }

    #[test]
    fn words_know_what_they_stand_on() {
        let page = scene("<p>a</p><div style='background:#1293fd;color:#fff'>b</div><p>a</p>", &[]);
        let behind: Vec<_> = page.grounds().into_iter().zip(&page.items).filter(|(_, item)| matches!(item.what, scene::What::Text(_))).map(|(ground, _)| ground).collect();
        assert_eq!(behind, [Some(night::PAPER), Some([18, 147, 253, 255]), Some(night::PAPER)]);
    }

    #[test]
    fn columns_from_the_right() {
        let two = &format!("{NEW}<div dir=rtl><div dir=ltr style='display:inline-block;width:30px'>a</div><div dir=ltr style='display:inline-block;width:20px'>b</div></div>");
        assert_eq!(boxes(two, 100.0, Tag::Div).2[1..].iter().map(|r| r.x).collect::<Vec<_>>(), [70.0, 50.0]);
        assert!(!scene(two, &[]).unsure);
        let cells = "<table dir=rtl width=100 cellspacing=0 cellpadding=0><tr><td width=70><img width=9 height=9><td width=30></table>";
        assert_eq!(boxes(cells, 116.0, Tag::Td).2.iter().map(|r| r.x).collect::<Vec<_>>(), [30.0, 0.0]);
    }

    #[test]
    fn nesting_without_end_does_no_harm() {
        for one in ["<div>x", "<table><tr><td>x", "<b>x", "<div style='float:left'>x", "<div style='display:flex'>x"] {
            assert!(boxes(&one.repeat(3_000), 300.0, Tag::P).0 > 0.0);
        }
    }
}
