//! Mail that comes from other programs: files in the forms mbox, eml and emlx, alone or in folders, as Apple Mail, Thunderbird, Google Takeout
//! and others write them. `look` finds the mails in them, and `Sync` hands one after the other to Gmail, which puts them into the account
//! without sending anything. Only where a mail lies is kept meanwhile, so nothing is on the disk twice.
use std::collections::HashMap;
use std::fs::{self, File};
use std::hash::Hasher;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use memchr::memmem;
use rusqlite::{OptionalExtension, Result, Transaction, params};

use crate::hash::Hash;
use crate::store::Store;

/// The label that every mail gets which comes in like this. The folders it lay in are labels under it.
pub const LABEL: &str = "Imported";
/// Gmail takes no larger mail.
const MOST: u64 = 150 << 20;

/// To the eighth version of the store. `step` is one of those below.
pub(crate) const TABLE: &str = "CREATE TABLE bring (id INTEGER PRIMARY KEY, account INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE, file TEXT NOT NULL, at INTEGER NOT NULL,
        long INTEGER NOT NULL, mbox INTEGER NOT NULL, flagged INTEGER NOT NULL, marker TEXT NOT NULL, labels TEXT NOT NULL, step INTEGER NOT NULL DEFAULT 0);
    CREATE INDEX bringing ON bring (account, step);
    PRAGMA user_version = 8;";

/// Whether Gmail has the mail already is not known yet.
pub(crate) const ASK: u8 = 0;
/// Gmail does not have it.
pub(crate) const NEW: u8 = 1;
/// It is on its way. When the program ended meanwhile, Gmail is asked again.
pub(crate) const GOING: u8 = 2;
pub(crate) const CAME: u8 = 3;
pub(crate) const THERE: u8 = 4;
pub(crate) const FAILED: u8 = 5;

/// A mail in a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub file: PathBuf,
    pub at: u64,
    pub long: u64,
    pub mbox: bool,
    pub flagged: bool,
    /// Its Message-ID without the brackets, or one that is made from what it says.
    pub marker: String,
    /// The folders that it lay in.
    pub labels: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Looked {
    pub mails: Vec<Found>,
    pub bytes: u64,
    /// macOS or the disk did not let us read these.
    pub closed: Vec<PathBuf>,
    /// Mails that Apple Mail keeps without their attachments. Without them they would only look complete.
    pub torn: usize,
}

/// How far it is, and how it ended.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brought {
    pub came: u64,
    pub there: u64,
    pub failed: u64,
    pub all: u64,
}

impl Brought {
    pub fn is_over(&self) -> bool {
        self.came + self.there + self.failed == self.all
    }
}

/// Finds every mail in these files and folders. `goes_on` hears how many there are so far, and ends it with `false`.
pub fn look(paths: &[PathBuf], goes_on: &mut dyn FnMut(usize) -> bool) -> Looked {
    let (mut looked, mut known) = (Looked::default(), HashMap::new());
    let mut waiting: Vec<(PathBuf, usize)> = paths.iter().rev().map(|path| (path.clone(), path.components().count() - 1)).collect();
    while let Some((path, top)) = waiting.pop() {
        if !goes_on(looked.mails.len()) {
            break;
        }
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        // A link could lead back to where it came from.
        if path.components().count() > top + 1 && (name.starts_with('.') || path.is_symlink()) {
            continue;
        }
        if path.is_dir() {
            match fs::read_dir(&path) {
                Ok(all) => {
                    let mut all: Vec<PathBuf> = all.filter_map(|one| Some(one.ok()?.path())).collect();
                    all.sort();
                    waiting.extend(all.into_iter().rev().map(|one| (one, top)));
                }
                Err(_) => looked.closed.push(path),
            }
        } else if name.ends_with(".partial.emlx") {
            looked.torn += 1;
        } else {
            match read(&path) {
                Ok(found) => for (at, long, mbox, flagged, head) in found {
                    let mut labels: Vec<String> = head.labels;
                    if labels.is_empty() {
                        labels.extend(folder(&path, top, mbox));
                    }
                    // The same mail often lies in several folders. It comes once, with all their labels.
                    if let Some(n) = known.get(&head.marker) {
                        let mail: &mut Found = &mut looked.mails[*n];
                        mail.flagged |= flagged;
                        labels.retain(|label| !mail.labels.contains(label));
                        mail.labels.extend(labels);
                        continue;
                    }
                    known.insert(head.marker.clone(), looked.mails.len());
                    looked.bytes += long;
                    looked.mails.push(Found { file: path.clone(), at, long, mbox, flagged, marker: head.marker, labels });
                },
                Err(_) => looked.closed.push(path),
            }
        }
    }
    looked
}

/// What the lines above a mail say about it.
#[derive(Default)]
struct Head {
    marker: String,
    labels: Vec<String>,
    flagged: bool,
    /// Its own program had thrown it away already, or it was never a mail.
    away: bool,
}

type Piece = (u64, u64, bool, bool, Head);

fn read(path: &Path) -> io::Result<Vec<Piece>> {
    let mut file = File::open(path)?;
    let mut start = vec![];
    (&mut file).take(8 << 10).read_to_end(&mut start)?;
    let first = start.split(|b| *b == b'\n').next().unwrap_or_default();
    let after = &start[(first.len() + 1).min(start.len())..];
    if start.starts_with(b"From ") && is_field(after) {
        // SAFETY: a file that shrinks meanwhile would end the program, as with every map of a file. Nobody else writes to an export.
        let all = unsafe { memmap2::Mmap::map(&file)? };
        return Ok(mbox(&all));
    }
    let number = first.trim_ascii();
    let emlx = !number.is_empty() && number.iter().all(u8::is_ascii_digit) && is_field(after);
    let known = |name: &str| field(&start, name).is_some();
    if !emlx && !(is_field(&start) && ["From", "Date", "Subject", "Received", "Message-ID"].into_iter().filter(|name| known(name)).count() > 1) {
        return Ok(vec![]);
    }
    let mut all = start;
    file.read_to_end(&mut all)?;
    let (at, long) = if emlx {
        let at = first_line(&all);
        (at, std::str::from_utf8(all[..at].trim_ascii()).ok().and_then(|long| long.parse().ok()).unwrap_or(0).min(all.len() - at))
    } else {
        (0, all.len())
    };
    let mut head = head(&all[at..at + long]);
    if emlx {
        // After the mail comes a list of what Apple Mail knows about it.
        let list = &all[at + long..];
        let flags: u64 = memmem::find(list, b"<key>flags</key>").and_then(|n| list[n..].split(|b| b"<>".contains(b)).find_map(|part| std::str::from_utf8(part).ok()?.parse().ok())).unwrap_or(0);
        (head.away, head.flagged) = (head.away || flags & 2 != 0, flags & 16 != 0);
    }
    // In a Maildir the name of the file says it.
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    if let Some((_, flags)) = name.rsplit_once("2,").filter(|(before, flags)| before.ends_with([':', ';', '!']) && flags.bytes().all(|b| b.is_ascii_alphabetic())) {
        head.away |= flags.contains('T');
        head.flagged |= flags.contains('F');
    }
    Ok(if head.away { vec![] } else { vec![(at as u64, long as u64, false, head.flagged, head)] })
}

fn first_line(text: &[u8]) -> usize {
    memchr::memchr(b'\n', text).map_or(text.len(), |n| n + 1)
}

/// Whether a line like `Subject: x` stands here.
fn is_field(text: &[u8]) -> bool {
    let name = text.iter().position(|b| !(b'!'..=b'~').contains(b) || *b == b':').unwrap_or(0);
    name > 0 && text[name] == b':'
}

/// One file with many mails. Each begins after an empty line with `From ` and something that differs from program to program, or nothing at all.
/// A line of a letter can look the same, but no field of a mail stands under that.
fn mbox(all: &[u8]) -> Vec<Piece> {
    let begins = |at: usize| is_field(&all[at + first_line(&all[at..])..]);
    let is_free = |at: usize| all[..at].ends_with(b"\n\n") || all[..at].ends_with(b"\n\r\n");
    let starts: Vec<usize> = std::iter::once(0).chain(memmem::find_iter(all, b"\nFrom ").map(|n| n + 1).filter(|at| is_free(*at) && begins(*at))).collect();
    let mut found = vec![];
    for (n, start) in starts.iter().enumerate() {
        let (at, end) = (start + first_line(&all[*start..]), starts.get(n + 1).copied().unwrap_or(all.len()));
        let head = head(&all[at..end]);
        if !head.away {
            found.push((at as u64, (end - at) as u64, true, head.flagged, head));
        }
    }
    found
}

/// The lines above the text of a mail.
fn above(mail: &[u8]) -> &[u8] {
    let end = memmem::find(mail, b"\n\n").into_iter().chain(memmem::find(&mail[..mail.len().min(1 << 20)], b"\n\r\n")).min().unwrap_or(mail.len());
    &mail[..end]
}

/// The value of the first field with this name, on one line.
fn field(head: &[u8], name: &str) -> Option<String> {
    let mut lines = head.split(|b| *b == b'\n');
    let mut value = lines.find_map(|line| {
        let (own, value) = line.split_at_checked(name.len())?;
        value.strip_prefix(b":").filter(|_| own.eq_ignore_ascii_case(name.as_bytes())).map(<[u8]>::to_vec)
    })?;
    for more in lines.take_while(|line| line.first().is_some_and(|b| b" \t".contains(b)) && !line.trim_ascii().is_empty()) {
        value.push(b' ');
        value.extend(more.trim_ascii());
    }
    Some(String::from_utf8_lossy(value.trim_ascii()).into_owned())
}

fn head(mail: &[u8]) -> Head {
    let lines = above(mail);
    let text = |name: &str| field(lines, name).unwrap_or_default();
    let mut out = Head { marker: text("Message-ID").split(['<', '>']).map(str::trim).find(|part| !part.is_empty()).unwrap_or_default().into(), ..Head::default() };
    if out.marker.is_empty() {
        out.marker = made(mail);
    }
    // Thunderbird and its relatives keep what was thrown away until they tidy up.
    let mozilla = u32::from_str_radix(&text("X-Mozilla-Status"), 16).unwrap_or(0);
    let status = text("Status") + &text("X-Status");
    out.flagged = mozilla & 4 != 0 || status.contains('F');
    // Some servers keep notes of their own as the first mail of a folder.
    out.away = mozilla & 8 != 0 || status.contains('D') || !text("X-IMAP").is_empty() || !text("X-IMAPbase").is_empty() && text("Subject").contains("INTERNAL DATA") || !["From", "Date", "Subject"].iter().any(|name| field(lines, name).is_some());
    // Google Takeout writes down the labels.
    for label in crate::message::words(&text("X-Gmail-Labels")).split(',').map(|label| label.trim().trim_matches('"')).filter(|label| !label.is_empty()) {
        match label.to_ascii_lowercase().as_str() {
            "spam" | "trash" => out.away = true,
            "starred" => out.flagged = true,
            "inbox" | "sent" | "important" | "opened" | "unread" | "archived" | "drafts" | "chat" => {}
            own if own.starts_with("category ") => {}
            _ => out.labels.push(label.into()),
        }
    }
    out
}

/// A mail without a number of its own gets one that is the same each time, so that it does not come twice.
fn made(mail: &[u8]) -> String {
    let (mut one, mut two) = (Hash::default(), Hash::default());
    two.write_u64(1);
    one.write(mail);
    two.write(mail);
    format!("{:016x}{:016x}@imported.invalid", one.finish(), two.finish())
}

/// The folders that a file lies in, from the one that the person chose.
fn folder(path: &Path, top: usize, mbox: bool) -> Option<String> {
    let all: Vec<String> = path.components().skip(top).map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
    let (file, folders) = all.split_last()?;
    let plain = |name: &str| ["mbox", "mbx", "sbd"].iter().find_map(|end| name.strip_suffix(end)?.strip_suffix('.')).unwrap_or(name).trim().to_string();
    // What programs put between, for themselves: numbers, long keys and the three folders of a Maildir.
    let own = |name: &String| {
        let key = name.len() >= 32 && name.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
        !(name.is_empty() || key || ["cur", "new", "tmp", "mbox", "Messages", "Data", "Attachments"].contains(&name.as_str()) || name.trim_start_matches('V').bytes().all(|b| b.is_ascii_digit()))
    };
    let mut names: Vec<String> = folders.iter().map(|name| plain(name)).filter(own).collect();
    names.extend(Some(plain(file)).filter(|name| mbox && own(name)));
    names.dedup();
    // Gmail takes 225 letters, and the name above them needs some.
    Some(names.join("/").chars().take(200).collect::<String>()).filter(|name| !name.is_empty())
}

impl Found {
    /// The mail as it would come over the net.
    pub fn raw(&self) -> io::Result<Vec<u8>> {
        if self.long > MOST {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let mut file = File::open(&self.file)?;
        file.seek(SeekFrom::Start(self.at))?;
        let mut mail = vec![0; self.long as usize];
        file.read_exact(&mut mail)?;
        let head = head(&mail);
        // Somebody wrote to the file since.
        if head.marker != self.marker {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut out = Vec::with_capacity(mail.len() + mail.len() / 32 + 80);
        if field(above(&mail), "Message-ID").is_none() {
            out.extend(format!("Message-ID: <{}>\r\n", self.marker).as_bytes());
        }
        for line in mail.split_inclusive(|b| *b == b'\n') {
            // A line of the text that begins with `From ` has a sign before it in such a file.
            let signs = line.iter().take_while(|b| **b == b'>').count();
            let line = if self.mbox && signs > 0 && line[signs..].starts_with(b"From ") { &line[1..] } else { line };
            match line.strip_suffix(b"\n") {
                Some(line) => out.extend([line.strip_suffix(b"\r").unwrap_or(line), b"\r\n"].concat()),
                None => out.extend(line),
            }
        }
        // The empty line before the next mail belongs to the file.
        if self.mbox && out.ends_with(b"\r\n\r\n") {
            out.truncate(out.len() - 2);
        }
        Ok(out)
    }
}

/// The names of the labels of a mail, and whether it gets them itself. It gets its folder and the label that holds all, so that everything can be
/// thrown away in one go. The ones between only have to exist, or Gmail does not show them in each other.
pub(crate) fn names(labels: &str) -> Vec<(String, bool)> {
    let mut all = vec![(LABEL.to_string(), true)];
    for label in labels.lines() {
        let mut name = LABEL.to_string();
        for part in label.split('/').map(str::trim).filter(|part| !part.is_empty()) {
            name = format!("{name}/{part}");
            if !all.iter().any(|(known, _)| *known == name) {
                all.push((name.clone(), false));
            }
        }
        all.iter_mut().filter(|(known, _)| *known == name).for_each(|(_, own)| *own = true);
    }
    all
}

impl Store {
    /// These mails shall come into this account.
    pub fn bring(&mut self, account: u16, mails: &[Found]) -> Result<()> {
        self.step(|step| {
            let mut row = step.prepare_cached("INSERT INTO bring (account, file, at, long, mbox, flagged, marker, labels) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")?;
            for mail in mails {
                row.execute(params![account, mail.file.to_string_lossy(), mail.at as i64, mail.long as i64, mail.mbox, mail.flagged, mail.marker, mail.labels.join("\n")])?;
            }
            Ok(())
        })
    }

    /// The person wants no more of it. What came stays.
    pub fn stop_bringing(&mut self) -> Result<()> {
        self.step(|step| step.execute("DELETE FROM bring WHERE step <= ?", [NEW]).map(drop))
    }

    pub fn brought(&self) -> Result<Brought> {
        let mut out = Brought::default();
        let mut all = self.0.prepare_cached("SELECT step, count(*) FROM bring GROUP BY step")?;
        let mut rows = all.query([])?;
        while let Some(row) = rows.next()? {
            let (step, count) = (row.get::<_, u8>(0)?, row.get::<_, i64>(1)?.cast_unsigned());
            out.all += count;
            match step {
                CAME => out.came = count,
                THERE => out.there = count,
                FAILED => out.failed = count,
                _ => {}
            }
        }
        Ok(out)
    }

    /// All is done and told.
    pub fn end_bringing(&mut self) -> Result<()> {
        self.step(|step| step.execute("DELETE FROM bring", []).map(drop))
    }
}

/// The next mail for this account that nothing goes on with, and its step.
pub(crate) fn next(step: &Transaction, account: u16, busy: &std::collections::HashSet<i64>) -> Result<Option<(i64, u8, Found, String)>> {
    let mut some = step.prepare_cached("SELECT id, step, file, at, long, mbox, flagged, marker, labels FROM bring WHERE account = ? AND step <= ? ORDER BY step DESC, id LIMIT 20")?;
    let mut rows = some.query(params![account, GOING])?;
    while let Some(row) = rows.next()? {
        let id = row.get(0)?;
        if !busy.contains(&id) {
            let found = Found { file: row.get::<_, String>(2)?.into(), at: row.get::<_, i64>(3)?.cast_unsigned(), long: row.get::<_, i64>(4)?.cast_unsigned(), mbox: row.get(5)?, flagged: row.get(6)?, marker: row.get(7)?, labels: vec![] };
            return Ok(Some((id, row.get(1)?, found, row.get(8)?)));
        }
    }
    Ok(None)
}

pub(crate) fn set(step: &Transaction, id: i64, to: u8) -> Result<()> {
    step.prepare_cached("UPDATE bring SET step = ? WHERE id = ?")?.execute(params![to, id]).map(drop)
}

/// Gmail's name for a label of the person.
pub(crate) fn label(step: &Transaction, account: u16, name: &str) -> Result<Option<String>> {
    step.prepare_cached("SELECT gmail FROM labels WHERE account = ? AND name = ? COLLATE NOCASE")?.query_row(params![account, name], |row| row.get(0)).optional()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_mails_of_other_programs() {
        let top = std::env::temp_dir().join(format!("bring-{}", std::process::id()));
        let write = |name: &str, text: &str| {
            let path = top.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        let mail = |n: u32, more: &str, text: &str| format!("Message-ID: <{n}@x.example>\nFrom: a@x.example\nDate: Mon, 1 Jan 2024 10:00:00 +0000\n{more}Subject: {n}\n\n{text}\n");
        // An mbox of Thunderbird: one that was thrown away, one with a flag, and a line of a letter that only looks like a beginning.
        write("Local Folders/Work.sbd/Clients", &format!("From \n{}\nFrom - Tue Jan 02 2024\n{}\nFrom - x\n{}", mail(1, "X-Mozilla-Status: 0009\n", "gone"),
            mail(2, "X-Mozilla-Status: 0005\n", "Hello\n\nFrom here on: nothing\n>From the start\n>>From two"), mail(3, "", "last")));
        write("Local Folders/Work.sbd/Clients.msf", "// <!-- <mdb:mork:z v=\"1.4\"/> -->");
        // Apple Mail as it exports, and as it keeps mail.
        write("Old.mbox/mbox", &format!("From a@x.example Mon Jan  1 10:00:00 2024\n{}", mail(4, "", "exported").replace('\n', "\r\n")));
        write("Old.mbox/table_of_contents", "\0\0\u{1}");
        let kept = mail(5, "", "kept");
        write("Mail/V10/0A1B2C3D-0000-0000-0000-000000000000/Trips.mbox/9A1B2C3D-0000-0000-0000-000000000000/Data/3/Messages/5.emlx",
            &format!("{}\n{kept}<?xml version=\"1.0\"?><plist><dict><key>flags</key><integer>8590195729</integer></dict></plist>", kept.len()));
        write("Mail/V10/x/6.partial.emlx", "12\n");
        // Google Takeout, a Maildir, a single mail without a number, and what is no mail.
        write("All mail.mbox", &format!("From 1@xxx Mon Jan 01 10:00:00 +0000 2024\n{}\nFrom 2@xxx x\n{}", mail(7, "X-Gmail-Labels: Archived,\n Clients/North,Starred,Opened\n", "a"), mail(8, "X-Gmail-Labels: Spam\n", "b")));
        write("maildir/cur/1700.host:2,FS", &mail(9, "", "flagged"));
        write("maildir/cur/1701.host:2,ST", &mail(10, "", "away"));
        write("maildir/new/1702.host", &mail(3, "", "the same as in Clients"));
        write("one.eml", "From: b@x.example\r\nSubject: no number\r\n\r\nx");
        write("notes.txt", "Dear all: this is no mail.\n\nFrom me");
        let looked = look(std::slice::from_ref(&top), &mut |_| true);
        let base = top.file_name().unwrap().to_string_lossy().into_owned();
        let of = |marker: &str| looked.mails.iter().find(|mail| mail.marker == marker).unwrap_or_else(|| panic!("{marker} is missing"));
        let label = |name: &str| if name.is_empty() { base.clone() } else { format!("{base}/{name}") };
        assert_eq!((looked.mails.len(), looked.torn, looked.closed.len()), (7, 1, 0));
        assert_eq!((&of("2@x.example").labels, of("2@x.example").flagged), (&vec![label("Local Folders/Work/Clients")], true));
        assert_eq!(of("3@x.example").labels, [label("Local Folders/Work/Clients"), label("maildir")]);
        assert_eq!((&of("4@x.example").labels, of("4@x.example").flagged), (&vec![label("Old")], false));
        assert_eq!((&of("5@x.example").labels, of("5@x.example").flagged), (&vec![label("Mail/Trips")], true));
        assert_eq!((&of("7@x.example").labels, of("7@x.example").flagged), (&vec!["Clients/North".to_string()], true));
        assert!(of("9@x.example").flagged);
        let own = |labels| names(labels).into_iter().map(|(name, own)| format!("{name}{}", if own { "+" } else { "" })).collect::<Vec<_>>();
        assert_eq!(own("Clients/North\nOld"), ["Imported+", "Imported/Clients", "Imported/Clients/North+", "Imported/Old+"]);
        assert_eq!(own(""), ["Imported+"]);

        let text = |marker: &str| String::from_utf8(of(marker).raw().unwrap()).unwrap();
        assert!(text("2@x.example").ends_with("\r\n\r\nHello\r\n\r\nFrom here on: nothing\r\nFrom the start\r\n>From two\r\n"));
        assert_eq!(text("5@x.example"), kept.replace('\n', "\r\n"));
        assert_eq!(text("4@x.example"), mail(4, "", "exported").replace('\n', "\r\n"));
        let single = looked.mails.iter().find(|mail| mail.marker.ends_with("@imported.invalid")).unwrap();
        assert_eq!((single.labels.as_slice(), String::from_utf8(single.raw().unwrap()).unwrap()), ([base.clone()].as_slice(), format!("Message-ID: <{}>\r\nFrom: b@x.example\r\nSubject: no number\r\n\r\nx", single.marker)));
        // One file that the person picked itself has no folder, and an mbox has its name.
        assert!(look(&[top.join("one.eml")], &mut |_| true).mails[0].labels.is_empty());
        assert_eq!(look(&[top.join("Old.mbox")], &mut |_| true).mails[0].labels, ["Old"]);
        // A file that changed since is not taken for the same one.
        write("one.eml", "From: b@x.example\r\nSubject: other one\r\n\r\nx");
        assert!(single.raw().is_err());
        fs::remove_dir_all(&top).unwrap();
    }
}
