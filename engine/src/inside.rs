//! Reads the words inside of an attachment, so that a search finds a file by what it says. Documents of Word, Excel, PowerPoint and OpenDocument, RTF,
//! web pages and plain text are read here. A PDF, a photo and an old Word document need macOS: `mac/src/inside.rs`.
//!
//! A file comes from a stranger. Nothing in it is run or followed, it can say no more than `MOST_TEXT`, and whatever is wrong with it only makes the
//! text shorter. The program that calls this does so in a process of its own.
use flate2::read::DeflateDecoder;
use std::io::Read;
use std::path::Path;
use std::time::Duration;

/// Larger files are not read. They are films and archives, and nobody waits for them.
pub const MOST_FILE: usize = 16 << 20;
/// So much of the text of one file is kept. It is about 150 pages.
pub const MOST_TEXT: usize = 512 << 10;
/// So much of one part of a document is unpacked, because a small file can say that it is endless.
const MOST_PART: u64 = 24 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A folder of XML files, packed: docx, xlsx, pptx, odt, ods, odp and the like.
    Packed,
    Rtf,
    Html,
    Plain,
    /// Only macOS can read these.
    Pdf,
    Photo,
    Old,
}

/// What a file is, by the end of its name, or else by what the mail says about it. `None` for a kind that has no words.
pub fn kind(name: &str, media: &str) -> Option<Kind> {
    let end = name.rsplit_once('.').map_or("", |(_, end)| end).to_ascii_lowercase();
    Some(match &*end {
        "docx" | "docm" | "dotx" | "xlsx" | "xlsm" | "xltx" | "pptx" | "pptm" | "ppsx" | "odt" | "ott" | "ods" | "ots" | "odp" | "otp" => Kind::Packed,
        "rtf" => Kind::Rtf,
        "htm" | "html" | "xhtml" => Kind::Html,
        "txt" | "text" | "csv" | "tsv" | "md" | "log" | "json" | "xml" | "yaml" | "yml" | "ini" | "vcf" | "srt" | "tex" => Kind::Plain,
        "pdf" => Kind::Pdf,
        "jpg" | "jpeg" | "png" | "heic" | "heif" | "tif" | "tiff" | "webp" => Kind::Photo,
        "doc" | "dot" => Kind::Old,
        _ => match media.split(';').next().unwrap_or_default().trim().to_ascii_lowercase().as_str() {
            "application/pdf" => Kind::Pdf,
            "application/msword" => Kind::Old,
            "application/rtf" | "text/rtf" => Kind::Rtf,
            "text/html" => Kind::Html,
            "text/plain" | "text/csv" | "text/markdown" => Kind::Plain,
            "image/jpeg" | "image/png" | "image/heic" | "image/tiff" | "image/webp" => Kind::Photo,
            media if media.starts_with("application/vnd.openxmlformats-officedocument.") || media.starts_with("application/vnd.oasis.opendocument.text") || media.starts_with("application/vnd.oasis.opendocument.spreadsheet") => Kind::Packed,
            _ => return None,
        },
    })
}

/// With this word the program only reads one file, says its words and ends.
pub const READER: &str = "--read";

/// All kinds, so that one letter can tell the other process which it is.
const KINDS: [Kind; 7] = [Kind::Packed, Kind::Rtf, Kind::Html, Kind::Plain, Kind::Pdf, Kind::Photo, Kind::Old];

/// The reader itself. `more` reads the kinds that need macOS.
pub fn be_reader(more: impl FnOnce(&[u8], Kind) -> Option<String>) {
    // Nobody waits for it, so it leaves the fast cores to those that somebody does wait for.
    crate::haste(crate::Haste::Later);
    crate::apart::answer(MOST_FILE + 1, |bytes| {
        let (kind, bytes) = bytes.split_first()?;
        let kind = *KINDS.get(usize::from(*kind))?;
        let mut text = if matches!(kind, Kind::Pdf | Kind::Photo | Kind::Old) { more(bytes, kind)? } else { read(bytes, kind)? };
        shorten(&mut text);
        Some(text.into_bytes())
    });
}

/// Reads a file in a process of its own. `None` when it has no words, or cannot be read.
pub fn read_apart(program: &Path, bytes: &[u8], kind: Kind) -> Option<String> {
    if bytes.len() > MOST_FILE {
        return None;
    }
    let which = KINDS.iter().position(|one| *one == kind)? as u8;
    // A long scan has many pages to look at.
    let patience = Duration::from_secs(if matches!(kind, Kind::Pdf | Kind::Photo) { 90 } else { 15 });
    let text = crate::apart::ask(program, &[READER], [&[which], bytes].concat(), MOST_TEXT, patience)?;
    String::from_utf8(text).ok().filter(|text| !text.trim().is_empty())
}

/// The words of a file, with a space or a new line where the file has something between them. `None` when nothing can be read, or not without macOS.
pub fn read(bytes: &[u8], kind: Kind) -> Option<String> {
    if bytes.len() > MOST_FILE {
        return None;
    }
    let mut text = match kind {
        Kind::Packed => packed(bytes)?,
        Kind::Rtf => rtf(bytes)?,
        Kind::Html => crate::text::from_html(&decode(bytes)),
        Kind::Plain => decode(bytes),
        Kind::Pdf | Kind::Photo | Kind::Old => return None,
    };
    shorten(&mut text);
    (!text.trim().is_empty()).then_some(text)
}

/// Cuts a text at `MOST_TEXT`.
pub fn shorten(text: &mut String) {
    text.truncate(text.floor_char_boundary(MOST_TEXT));
}

/// Plain text in the letters that its first bytes name, or in UTF-8, or else as Windows writes it in the West.
fn decode(bytes: &[u8]) -> String {
    // A sign takes four bytes at most, so this is enough for the text that is kept.
    let bytes = &bytes[..bytes.len().min(4 * MOST_TEXT)];
    let (how, _) = encoding_rs::Encoding::for_bom(bytes).unwrap_or((encoding_rs::UTF_8, 0));
    let (text, _, bad) = how.decode(bytes);
    if bad && how == encoding_rs::UTF_8 && std::str::from_utf8(bytes).is_err_and(|e| e.error_len().is_some()) { encoding_rs::WINDOWS_1252.decode(bytes).0.into_owned() } else { text.into_owned() }
}

/// One file in a packed folder.
struct Entry<'a> {
    name: &'a str,
    deflated: bool,
    bytes: &'a [u8],
}

/// The files in a ZIP archive, by the list at its end.
fn entries(zip: &[u8]) -> Option<Vec<Entry<'_>>> {
    let two = |at: usize| Some(u16::from_le_bytes(zip.get(at..at + 2)?.try_into().ok()?) as usize);
    let four = |at: usize| Some(u32::from_le_bytes(zip.get(at..at + 4)?.try_into().ok()?) as usize);
    // After the last list may stand a remark of up to 64 KB.
    let tail = zip.len().saturating_sub(66 << 10);
    let end = tail + memchr::memmem::rfind(&zip[tail..], b"PK\x05\x06")?;
    let (count, mut at) = (two(end + 10)?, four(end + 16)?);
    let mut all = vec![];
    for _ in 0..count.min(20_000) {
        if zip.get(at..at + 4) != Some(b"PK\x01\x02") {
            break;
        }
        let (flags, how, size) = (two(at + 8)?, two(at + 10)?, four(at + 20)?);
        let (name, extra, remark, start) = (two(at + 28)?, two(at + 30)?, two(at + 32)?, four(at + 42)?);
        let label = std::str::from_utf8(zip.get(at + 46..at + 46 + name)?).unwrap_or_default();
        at += 46 + name + extra + remark;
        // One that is locked with a password cannot be read, nor one that is packed in a rare way.
        if flags & 1 == 0 && matches!(how, 0 | 8) && let (Some(name), Some(extra)) = (two(start + 26), two(start + 28)) {
            let from = start + 30 + name + extra;
            all.extend(zip.get(from..from.saturating_add(size)).map(|bytes| Entry { name: label, deflated: how == 8, bytes }));
        }
    }
    Some(all)
}

impl Entry<'_> {
    fn unpack(&self) -> Vec<u8> {
        if !self.deflated {
            return self.bytes.to_vec();
        }
        let mut out = vec![];
        // What came before a fault still counts.
        let _ = DeflateDecoder::new(self.bytes).take(MOST_PART).read_to_end(&mut out);
        out
    }
}

/// The parts of a document that a person reads, in the order in which they are read.
fn rank(name: &str) -> Option<(u8, u32)> {
    let number = || name.trim_end_matches(".xml").rsplit(|c: char| !c.is_ascii_digit()).next().and_then(|n| n.parse().ok()).unwrap_or(0);
    let (folder, file) = name.rsplit_once('/').unwrap_or(("", name));
    if !file.ends_with(".xml") {
        return None;
    }
    Some(match folder {
        "" if file == "content.xml" => (0, 0),
        "word" if file == "document.xml" => (0, 0),
        "word" if ["header", "footer", "footnotes", "endnotes", "comments."].iter().any(|start| file.starts_with(start)) => (1, number()),
        "xl" if file == "sharedStrings.xml" => (0, 0),
        "xl/worksheets" => (1, number()),
        "ppt/slides" => (0, number()),
        "ppt/notesSlides" => (1, number()),
        _ => return None,
    })
}

fn packed(bytes: &[u8]) -> Option<String> {
    let mut parts: Vec<_> = entries(bytes)?.into_iter().filter_map(|entry| Some((rank(entry.name)?, entry))).collect();
    parts.sort_by_key(|(rank, _)| *rank);
    let mut out = String::new();
    for (_, entry) in parts {
        if out.len() >= MOST_TEXT {
            break;
        }
        xml(&entry.unpack(), &mut out);
        out.push('\n');
    }
    Some(out)
}

/// The text between the tags. A word may be cut into several pieces of different looks, so only certain tags stand for a space.
fn xml(bytes: &[u8], out: &mut String) {
    /// What a person does not see: commands of fields, words that were deleted, formulas, how a name is pronounced, and remarks about the look.
    const HIDDEN: [&str; 6] = ["instrText", "delText", "f", "rPh", "automatic-styles", "font-face-decls"];
    let text = String::from_utf8_lossy(bytes);
    let mut rest = &*text;
    let mut hidden: Option<&str> = None;
    // A cell with the number of a shared text in place of a value.
    let mut shared = false;
    while out.len() < MOST_TEXT {
        let Some(open) = memchr::memchr(b'<', rest.as_bytes()) else { break };
        if hidden.is_none() && !shared {
            unescape(&rest[..open], out);
        }
        let inside = &rest[open + 1..];
        let end = if inside.starts_with("!--") { "-->" } else if inside.starts_with("![CDATA[") { "]]>" } else { ">" };
        let Some(close) = inside.find(end) else { break };
        let tag = &inside[..close];
        rest = &inside[close + end.len()..];
        if let Some(plain) = tag.strip_prefix("![CDATA[") {
            out.push_str(if hidden.is_none() { plain } else { "" });
            continue;
        }
        let (closes, alone) = (tag.starts_with('/'), tag.ends_with('/'));
        let full = tag.trim_start_matches('/').split([' ', '/', '\t', '\r', '\n']).next().unwrap_or_default();
        let name = full.rsplit(':').next().unwrap_or_default();
        if let Some(what) = hidden {
            if closes && what == name {
                hidden = None;
            }
            continue;
        }
        match name {
            "c" if full == "c" => shared = !closes && !alone && (tag.contains("t=\"s\"") || tag.contains("t='s'")),
            _ if !closes && !alone => hidden = HIDDEN.into_iter().find(|one| *one == name),
            _ => {}
        }
        if closes && matches!(name, "p" | "h" | "tr" | "row" | "si" | "table-row") {
            out.push('\n');
        } else if closes && matches!(name, "c" | "tc" | "table-cell") || matches!(name, "br" | "cr" | "tab" | "line-break") || name == "s" && full != "s" {
            out.push(' ');
        }
    }
}

/// Adds a text of XML, in which five signs and any number stand between & and ;.
fn unescape(text: &str, out: &mut String) {
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let Some((name, after)) = rest.split_once(';').filter(|(name, _)| name.len() < 10) else {
            out.push('&');
            continue;
        };
        let number = || name.strip_prefix("#x").map_or_else(|| name.strip_prefix('#')?.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok()).and_then(char::from_u32);
        out.push(match name { "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'', _ => number().unwrap_or(' ') });
        rest = after;
    }
    out.push_str(rest);
}

fn rtf(bytes: &[u8]) -> Option<String> {
    /// Groups that say how the text looks, or hold a picture.
    const HIDDEN: [&str; 16] =
        ["fonttbl", "colortbl", "stylesheet", "info", "pict", "object", "themedata", "colorschememapping", "latentstyles", "datastore", "listtable", "listoverridetable", "rsidtbl", "generator", "fldinst", "xmlnstbl"];
    if !bytes.starts_with(b"{\\rtf") {
        return None;
    }
    let (mut out, mut at) = (String::new(), 0);
    // For each open group whether it is hidden, and how many signs stand after a \u for older programs.
    let mut open: Vec<(bool, usize)> = vec![];
    let (mut hidden, mut spare, mut skip) = (false, 1usize, 0usize);
    let mut letters = encoding_rs::WINDOWS_1252;
    // Letters of more than one byte come as several \'xx in a row.
    let mut raw: Vec<u8> = vec![];
    // The first half of a sign beyond the first 65,536.
    let mut half: Option<u16> = None;
    while at < bytes.len() && out.len() < MOST_TEXT {
        let byte = bytes[at];
        at += 1;
        let coded = byte == b'\\' && bytes.get(at) == Some(&b'\'');
        if !coded && !raw.is_empty() {
            out.push_str(&letters.decode_without_bom_handling(&raw).0);
            raw.clear();
        }
        match byte {
            b'{' => (open.push((hidden, spare)), skip = 0).0,
            b'}' => ((hidden, spare), skip) = (open.pop().unwrap_or((true, 1)), 0),
            b'\r' | b'\n' => {}
            b'\\' => {
                let Some(&next) = bytes.get(at) else { break };
                if coded {
                    let code = bytes.get(at + 1..at + 3).and_then(|two| std::str::from_utf8(two).ok()).and_then(|two| u8::from_str_radix(two, 16).ok());
                    at += 3;
                    if skip > 0 { skip -= 1 } else if !hidden { raw.extend(code) }
                } else if next.is_ascii_alphabetic() {
                    let end = at + bytes[at..].iter().position(|b| !b.is_ascii_alphabetic()).unwrap_or(bytes.len() - at);
                    let word = std::str::from_utf8(&bytes[at..end]).unwrap_or_default();
                    let stop = end + bytes[end..].iter().enumerate().position(|(n, b)| !(b.is_ascii_digit() || n == 0 && *b == b'-')).unwrap_or(bytes.len() - end);
                    let number: Option<i32> = std::str::from_utf8(&bytes[end..stop]).ok().and_then(|n| n.parse().ok());
                    at = stop + usize::from(bytes.get(stop) == Some(&b' '));
                    match (word, number) {
                        ("bin", Some(count)) => at = at.saturating_add(usize::try_from(count).unwrap_or(0)),
                        ("uc", Some(count)) => spare = usize::try_from(count).unwrap_or(1).min(16),
                        ("ansicpg", Some(page)) => letters = page_of(page),
                        ("u", Some(code)) => {
                            skip = spare;
                            if !hidden {
                                let unit = code as u16;
                                let sign = match half.take() { Some(first) => char::decode_utf16([first, unit]).next().and_then(Result::ok), None => char::from_u32(unit.into()) };
                                if (0xd800..0xdc00).contains(&unit) { half = Some(unit) } else { out.extend(sign) }
                            }
                        }
                        ("par" | "line" | "sect" | "page" | "row", _) if !hidden => out.push('\n'),
                        ("tab" | "cell" | "emspace" | "enspace", _) if !hidden => out.push(' '),
                        _ if HIDDEN.contains(&word) => hidden = true,
                        _ => {}
                    }
                } else {
                    at += 1;
                    match next {
                        // A group that a program may leave out when it does not know it.
                        b'*' => hidden = true,
                        b'~' if !hidden => out.push(' '),
                        b'_' if !hidden => out.push('-'),
                        b'\\' | b'{' | b'}' if !hidden => out.push(next as char),
                        _ => {}
                    }
                }
            }
            _ if skip > 0 => skip -= 1,
            _ if hidden => {}
            byte if byte.is_ascii() => out.push(byte as char),
            byte => raw.push(byte),
        }
    }
    out.push_str(&letters.decode_without_bom_handling(&raw).0);
    Some(out)
}

/// The letters that Windows gives this number.
fn page_of(number: i32) -> &'static encoding_rs::Encoding {
    let name = match number { 932 => "shift_jis".into(), 936 => "gbk".into(), 949 => "euc-kr".into(), 950 => "big5".into(), 65001 => "utf-8".into(), 874 => "windows-874".into(), n => format!("windows-{n}") };
    encoding_rs::Encoding::for_label(name.as_bytes()).unwrap_or(encoding_rs::WINDOWS_1252)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// A packed folder with these files.
    fn zip(files: &[(&str, &str)]) -> Vec<u8> {
        let (mut out, mut list) = (vec![], vec![]);
        for (n, (name, text)) in files.iter().enumerate() {
            let deflated = n % 2 == 0;
            let bytes = if deflated {
                let mut pack = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
                pack.write_all(text.as_bytes()).unwrap();
                pack.finish().unwrap()
            } else {
                text.as_bytes().to_vec()
            };
            let how = [if deflated { 8 } else { 0 }, 0];
            let start = out.len() as u32;
            let sizes = [(bytes.len() as u32).to_le_bytes(), (text.len() as u32).to_le_bytes()].concat();
            let names = (name.len() as u16).to_le_bytes();
            out.extend([b"PK\x03\x04\x14\0\0\0", &how[..], &[0; 8], &sizes, &names, &[4, 0], name.as_bytes(), b"more", &bytes].concat());
            list.extend([b"PK\x01\x02\x14\0\x14\0\0\0", &how[..], &[0; 8], &sizes, &names, &[0; 12], &start.to_le_bytes(), name.as_bytes()].concat());
        }
        let count = (files.len() as u16).to_le_bytes();
        let end = [b"PK\x05\x06\0\0\0\0", &count[..], &count, &(list.len() as u32).to_le_bytes(), &(out.len() as u32).to_le_bytes(), &[3, 0], b"end"].concat();
        [out, list, end].concat()
    }

    fn words(text: &str) -> String {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn documents_say_what_a_person_reads() {
        let word = zip(&[
            ("[Content_Types].xml", "<Types>nothing</Types>"),
            ("word/header1.xml", "<w:hdr><w:p><w:r><w:t>Harbor Bank</w:t></w:r></w:p></w:hdr>"),
            ("word/document.xml", r#"<?xml version="1.0"?><w:document><w:body><w:p><w:r><w:t>Rental contr</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">act &amp; key</w:t></w:r></w:p>
                <w:p><w:r><w:instrText>PAGE</w:instrText></w:r><w:r><w:t>Rp&#160;1.500.000</w:t><w:tab/><w:t>paid</w:t></w:r><w:del><w:r><w:delText>unpaid</w:delText></w:r></w:del></w:p><!-- <w:t>a remark</w:t> --></w:body></w:document>"#),
        ]);
        assert_eq!(words(&read(&word, Kind::Packed).unwrap()), "Rental contract & key Rp 1.500.000 paid Harbor Bank");
        let sheet = zip(&[
            ("xl/worksheets/sheet2.xml", r#"<worksheet><row><c t="inlineStr"><is><t>second</t></is></c></row></worksheet>"#),
            ("xl/sharedStrings.xml", "<sst><si><t>Item</t></si><si><r><t>Wood</t></r><r><t>en box</t></r><rPh><t>sound</t></rPh></si></sst>"),
            ("xl/worksheets/sheet1.xml", r#"<worksheet><row><c r="A1" t="s"><v>0</v></c><c r="B1"><f>SUM(B2)</f><v>1250</v></c><c r="C1"/><c r="D1"><v>77</v></c></row></worksheet>"#),
        ]);
        assert_eq!(words(&read(&sheet, Kind::Packed).unwrap()), "Item Wooden box 1250 77 second");
        let slides = zip(&[("ppt/slides/slide10.xml", "<p:sld><a:p><a:t>last</a:t></a:p></p:sld>"), ("ppt/slides/slide2.xml", "<p:sld><a:p><a:t>first</a:t><a:br/><a:t>line</a:t></a:p></p:sld>")]);
        assert_eq!(words(&read(&slides, Kind::Packed).unwrap()), "first line last");
        let open = zip(&[("content.xml", "<office:document-content><office:automatic-styles><style:p>none</style:p></office:automatic-styles><text:h>Minutes</text:h><text:p>of<text:s/>May<text:line-break/>5</text:p></office:document-content>")]);
        assert_eq!(words(&read(&open, Kind::Packed).unwrap()), "Minutes of May 5");
    }

    #[test]
    fn rich_and_plain_texts_say_what_a_person_reads() {
        let rich = br"{\rtf1\ansi\ansicpg1252{\fonttbl{\f0 Arial;}}{\*\generator Word}{\info{\title secret}}\f0\b Dear Ren\'e9\b0 ,\par \u8364\'80 25 \{net\}\tab caf\uc0\u233 {\pict 00ff}\line \u-10179\u-8704  end\~now}";
        assert_eq!(words(&read(rich, Kind::Rtf).unwrap()), "Dear Ren\u{e9}, \u{20ac} 25 {net} caf\u{e9} \u{1f600} end now");
        assert_eq!(read(br"{\rtf1\ansicpg932 \'93\'fa\'96\'7b}", Kind::Rtf).unwrap(), "\u{65e5}\u{672c}");
        assert_eq!(read(b"\xff\xfeh\0i\0", Kind::Plain).unwrap(), "hi");
        assert_eq!(read("caf\u{e9};12".as_bytes(), Kind::Plain).unwrap(), "caf\u{e9};12");
        assert_eq!(read(b"caf\xe9;12", Kind::Plain).unwrap(), "caf\u{e9};12");
        assert_eq!(words(&read(b"<style>p{}</style><p>Your <b>ord</b>er</p>", Kind::Html).unwrap()), "Your order");
        // The cut of a long text can fall inside of a letter.
        let long = "\u{20ac}".repeat(MOST_TEXT);
        let kept = read(long.as_bytes(), Kind::Plain).unwrap();
        assert!(kept.len() <= MOST_TEXT && kept.len() > MOST_TEXT - 3 && kept.chars().all(|c| c == '\u{20ac}'));
    }

    #[test]
    fn a_file_is_what_its_name_says() {
        for (name, media, want) in [
            ("Offer.DOCX", "application/octet-stream", Some(Kind::Packed)), ("scan.pdf", "", Some(Kind::Pdf)), ("letter", "application/pdf; name=x", Some(Kind::Pdf)), ("IMG_1.HEIC", "", Some(Kind::Photo)),
            ("old.doc", "application/msword", Some(Kind::Old)), ("film.mp4", "video/mp4", None), ("", "", None), ("notes", "text/plain; charset=utf-8", Some(Kind::Plain)), ("a.zip", "application/zip", None),
        ] {
            assert_eq!(kind(name, media), want, "{name}");
        }
    }

    #[test]
    fn a_bad_file_does_no_harm() {
        let good = [
            zip(&[("word/document.xml", "<w:p><w:t>one &amp; two</w:t></w:p><![CDATA[x]]><!-- y -->"), ("word/footer1.xml", "<w:p>three</w:p>")]),
            br"{\rtf1\ansicpg950{\fonttbl a}\uc2 b\u233 xx\'a4\'40\bin3 abc\par{\*\x y}z}".to_vec(),
        ];
        let mut seed = 5u64;
        let mut next = |below: usize| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed % below as u64) as usize };
        for round in 0..60_000 {
            let mut bad = good[round % 2].clone();
            for _ in 0..=next(4) {
                let at = next(bad.len());
                match next(3) { 0 => bad[at] = next(256) as u8, 1 => bad.truncate(at.max(1)), _ => bad[at] = [0, 255, b'<', b'{', b'\\', b'&'][next(6)] }
            }
            for kind in [Kind::Packed, Kind::Rtf, Kind::Plain, Kind::Html] {
                assert!(read(&bad, kind).is_none_or(|text| text.len() <= MOST_TEXT));
            }
        }
        // A small file that unpacks to a gigabyte is left after a part of it.
        let bomb = zip(&[("content.xml", &format!("<a>{}</a>", " ".repeat(40 << 20)))]);
        assert!(bomb.len() < 100_000 && read(&bomb, Kind::Packed).is_none());
        assert!(read(b"PK\x05\x06", Kind::Packed).is_none() && read(b"", Kind::Packed).is_none() && read(b"text", Kind::Rtf).is_none());
    }
}
