//! Which mail lies in which folder of one account, and what changed there since when. IMAP knows folders and numbers in them, the rest of the
//! engine knows mails with labels, and this is where the one becomes the other.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use graviola::hashing::{Hash, HashContext, Sha256};
use rusqlite::{Connection, OptionalExtension, Result, params};

use crate::mime::header;

pub const SEEN: u8 = 1;
pub const STAR: u8 = 2;
/// Marked to be thrown away by a program that has not done so yet. For the person it is gone.
pub const DOOMED: u8 = 4;

/// So many changes are remembered. Who was away for longer compares everything.
const REMEMBERED: i64 = 200_000;

pub type Labels = BTreeSet<String>;

/// What a folder is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Inbox,
    Sent,
    Drafts,
    Trash,
    Spam,
    /// Mail in it has no label.
    Archive,
    /// One of the person's own.
    Own,
}

const ROLES: [(Role, &str); 7] = [(Role::Inbox, "INBOX"), (Role::Sent, "SENT"), (Role::Drafts, "DRAFT"), (Role::Trash, "TRASH"), (Role::Spam, "SPAM"), (Role::Archive, ""), (Role::Own, "Label_")];

impl Role {
    fn number(self) -> u8 {
        ROLES.iter().position(|(role, _)| *role == self).unwrap_or(6) as u8
    }
}

#[derive(Clone, Debug)]
pub struct Folder {
    pub id: i64,
    /// As the service writes it.
    pub name: String,
    /// What stands between the names of a folder and one in it.
    pub between: String,
    pub role: Role,
    pub validity: u32,
    /// The number that the next mail will have. 0 when nobody has looked into it yet.
    pub next: u32,
    /// Mails with a number below this one are still to be listed. 1 when all are.
    pub low: u32,
    pub modseq: u64,
}

impl Folder {
    pub fn label(&self) -> String {
        if self.role == Role::Own { format!("Label_{}", self.id) } else { ROLES[usize::from(self.role.number())].1.into() }
    }
}

/// What a folder says about one of its mails.
#[derive(Clone, Debug, Default)]
pub struct Head {
    pub uid: u32,
    pub flags: u8,
    pub size: usize,
    /// When it came into the folder, in milliseconds.
    pub came: i64,
    pub headers: Vec<(String, String)>,
    /// Its own number and that of its conversation, where the service knows them better than the headers do.
    pub id: Option<u64>,
    pub thread: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub folder: i64,
    pub uid: u32,
    pub flags: u8,
    pub size: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct Known {
    pub n: i64,
    pub id: u64,
    pub thread: u64,
    pub date: i64,
}

/// How far a mail is on its way out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sending {
    Not = 0,
    /// The last line went out, and no answer came yet.
    Maybe = 1,
    /// Nobody knows, and the person was told so.
    Nobody = 2,
    /// It went out. The copy for the folder of sent mail is still to be put there.
    Gone = 3,
    /// The copy is there too.
    Done = 4,
}

pub enum What {
    Came,
    Gone,
    Labels(Vec<String>, Vec<String>),
}

pub struct Record {
    pub n: i64,
    pub id: u64,
    pub what: What,
}

pub struct Books {
    db: Connection,
    folders: Vec<Folder>,
    /// How each mail was before the changes that are not in the journal yet. `None` for one that was not there.
    was: BTreeMap<i64, (u64, Option<Labels>)>,
    /// The ones among them that were not there.
    new: BTreeSet<i64>,
    /// When this was opened, in milliseconds.
    opened: i64,
}

/// A number for a text, always the same one. The top bit stays free, for SQLite and for whoever writes it as a number with a sign.
pub fn number(parts: &[&str]) -> u64 {
    let mut all = Sha256::new();
    for part in parts {
        all.update(&(part.len() as u64).to_le_bytes());
        all.update(part.as_bytes());
    }
    let hash = all.finish();
    let eight: [u8; 8] = hash.as_ref()[..8].try_into().expect("a hash has 32 bytes");
    (u64::from_le_bytes(eight) >> 1).max(1)
}

/// The identities in a header such as `References`, without their brackets.
fn names(text: &str) -> impl DoubleEndedIterator<Item = &str> {
    text.split('<').filter_map(|one| Some(one.split_once('>')?.0.trim())).filter(|one| !one.is_empty())
}

/// The number of a Message-ID, by which drafts and sent mails are found again.
pub fn mark(marker: &str) -> u64 {
    number(&["marker", marker.trim().trim_matches(['<', '>'])])
}

/// The Message-ID that the sender gave a mail. Outlook puts its own in the place of it, and keeps the first one in another line.
pub fn marker(headers: &[(String, String)]) -> Option<&str> {
    ["X-Microsoft-Original-Message-ID", "Message-ID"].iter().map(|name| header(headers, name).trim()).find(|text| !text.is_empty()).map(|text| names(text).next().unwrap_or(text))
}

/// The marker of a mail that came without one.
pub fn nameless(id: u64) -> String {
    format!("{id:x}@nameless.invalid")
}

/// The number of a mail, the same in every folder. `at` tells apart those that have nothing of their own.
pub fn identity(headers: &[(String, String)], at: &str) -> u64 {
    let get = |name: &str| header(headers, name).trim();
    let marker = marker(headers).unwrap_or_default();
    number(&[marker, get("Date"), get("From"), get("Subject"), if marker.is_empty() && get("Date").is_empty() { at } else { "" }])
}

/// The time in a `Date` header, in milliseconds since 1970: `Tue, 1 Jul 2003 10:52:37 +0200 (CEST)`.
pub fn date(text: &str) -> Option<i64> {
    let text = text.rsplit_once(',').map_or(text, |(_, rest)| rest).replace('-', " -");
    let words: Vec<&str> = text.split(['(']).next()?.split_whitespace().collect();
    let day: i64 = words.first()?.parse().ok()?;
    let month = words.get(1)?.trim_start_matches('-').get(..3)?.to_ascii_lowercase();
    let month = 1 + ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"].iter().position(|one| *one == month)? as i64;
    let year: i64 = words.get(2)?.trim_start_matches('-').parse().ok()?;
    let year = match year { 0..50 => year + 2000, 50..1000 => year + 1900, year => year };
    let mut clock = words.get(3)?.split(':').map(|part| part.parse::<i64>().ok());
    let (hour, minute, second) = (clock.next()??, clock.next()??, clock.next().flatten().unwrap_or(0));
    if !(1..=31).contains(&day) || !(0..24).contains(&hour) || !(0..60).contains(&minute) || !(1900..2200).contains(&year) {
        return None;
    }
    let zone = words.get(4).copied().unwrap_or("+0000");
    let zone = match zone.strip_prefix(['+', '-']).and_then(|digits| digits.parse::<i64>().ok()) {
        Some(digits) if digits < 1500 => (digits / 100 * 60 + digits % 100) * if zone.starts_with('-') { -60 } else { 60 },
        _ => match zone { "EST" | "CDT" => -5 * 3600, "EDT" => -4 * 3600, "CST" | "MDT" => -6 * 3600, "MST" | "PDT" => -7 * 3600, "PST" => -8 * 3600, _ => 0 },
    };
    // Days since 1970, counted from March so that the leap day comes last.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = 365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + day - 1 - 719_468;
    Some((days * 86_400 + hour * 3600 + minute * 60 + second - zone) * 1000)
}

/// What a folder is for, by what the service says of it or else by its name.
fn role(name: &str, attributes: &[String], between: &str) -> Role {
    if name.eq_ignore_ascii_case("INBOX") {
        return Role::Inbox;
    }
    for (word, role) in [("\\sent", Role::Sent), ("\\drafts", Role::Drafts), ("\\trash", Role::Trash), ("\\junk", Role::Spam), ("\\spam", Role::Spam), ("\\archive", Role::Archive)] {
        if attributes.iter().any(|one| one == word) {
            return role;
        }
    }
    let plain = super::talk::plain(name).to_lowercase();
    let plain = plain.strip_prefix(&format!("inbox{between}")).unwrap_or(&plain);
    match plain {
        "sent" | "sent items" | "sent messages" | "sent mail" | "sent-mail" | "gesendet" | "gesendete objekte" | "gesendete elemente" | "envoyés" | "éléments envoyés" | "enviados" | "elementos enviados" | "inviata" | "posta inviata"
        | "verzonden" | "verzonden items" | "terkirim" | "item terkirim" | "itens enviados" | "отправленные" | "送信済み" | "已发送" => Role::Sent,
        "drafts" | "draft" | "entwürfe" | "brouillons" | "borradores" | "bozze" | "concepten" | "draf" | "rascunhos" | "черновики" | "下書き" | "草稿" => Role::Drafts,
        "trash" | "deleted" | "deleted items" | "deleted messages" | "bin" | "papierkorb" | "gelöschte objekte" | "gelöschte elemente" | "corbeille" | "éléments supprimés" | "papelera" | "elementos eliminados" | "cestino"
        | "prullenbak" | "verwijderde items" | "sampah" | "lixeira" | "корзина" | "ゴミ箱" | "已删除" => Role::Trash,
        "junk" | "spam" | "junk e-mail" | "junk email" | "bulk mail" | "junk mail" | "spamverdacht" | "indésirables" | "courrier indésirable" | "correo no deseado" | "posta indesiderata" | "ongewenste e-mail" | "спам" | "迷惑メール" => Role::Spam,
        "archive" | "archives" | "archiv" | "archivo" | "archivio" | "archief" | "arsip" | "arquivo" | "архив" => Role::Archive,
        _ => Role::Own,
    }
}

impl Books {
    /// A file that cannot be read is made anew. Everything in it can be had from the service again.
    pub fn open(file: &Path, now: i64) -> Result<Self> {
        Self::try_open(file, now).or_else(|_| {
            for end in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{end}", file.display()));
            }
            Self::try_open(file, now)
        })
    }

    fn try_open(file: &Path, now: i64) -> Result<Self> {
        let db = Connection::open(file)?;
        db.set_prepared_statement_cache_capacity(64);
        // In words, because rusqlite's `busy_timeout` needs a newer SQLite than macOS 14 and 15 have.
        db.execute_batch("PRAGMA busy_timeout = 10000; PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA cache_size = -2000; PRAGMA temp_store = MEMORY;
            CREATE TABLE IF NOT EXISTS facts (name TEXT PRIMARY KEY, value INTEGER NOT NULL) WITHOUT ROWID;
            CREATE TABLE IF NOT EXISTS folders (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE, between_ TEXT NOT NULL, role INTEGER NOT NULL, validity INTEGER NOT NULL DEFAULT 0, next INTEGER NOT NULL DEFAULT 0, low INTEGER NOT NULL DEFAULT 0, modseq INTEGER NOT NULL DEFAULT 0);
            CREATE TABLE IF NOT EXISTS mails (n INTEGER PRIMARY KEY AUTOINCREMENT, id INTEGER NOT NULL UNIQUE, mark INTEGER NOT NULL, thread INTEGER NOT NULL, date INTEGER NOT NULL);
            CREATE INDEX IF NOT EXISTS by_mark ON mails (mark);
            CREATE INDEX IF NOT EXISTS by_thread ON mails (thread);
            CREATE TABLE IF NOT EXISTS places (folder INTEGER NOT NULL, uid INTEGER NOT NULL, mail INTEGER NOT NULL, flags INTEGER NOT NULL, size INTEGER NOT NULL, PRIMARY KEY (folder, uid)) WITHOUT ROWID;
            CREATE INDEX IF NOT EXISTS by_mail ON places (mail, folder, flags);
            CREATE TABLE IF NOT EXISTS journal (n INTEGER PRIMARY KEY, id INTEGER NOT NULL, kind INTEGER NOT NULL, added TEXT NOT NULL, removed TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS origins (id INTEGER PRIMARY KEY, folder INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS sending (mark INTEGER PRIMARY KEY, step INTEGER NOT NULL, raw BLOB NOT NULL);
            CREATE TABLE IF NOT EXISTS talks (theirs INTEGER PRIMARY KEY, ours INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS links (folder INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, link TEXT NOT NULL DEFAULT '');
            CREATE TABLE IF NOT EXISTS names (uid INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE, marker TEXT NOT NULL DEFAULT '', thread INTEGER NOT NULL DEFAULT 0, row TEXT NOT NULL DEFAULT '');")?;
        // A new file starts at a number that no earlier one can have reached, so nobody goes on from a place that this one does not know.
        db.execute("INSERT OR IGNORE INTO facts VALUES ('first', ?)", [now])?;
        let mut this = Self { db, folders: vec![], was: BTreeMap::new(), new: BTreeSet::new(), opened: now };
        this.read_folders()?;
        Ok(this)
    }

    /// From here to `end` it is all or nothing, so that no change is ever known without being in the journal.
    pub fn begin(&self) -> Result<()> {
        self.db.execute_batch("BEGIN IMMEDIATE")
    }

    pub fn end(&mut self, good: bool) -> Result<()> {
        if good && self.db.execute_batch("COMMIT").is_ok() {
            return Ok(());
        }
        self.was.clear();
        self.new.clear();
        self.db.execute_batch("ROLLBACK")?;
        self.read_folders()
    }

    pub fn fact(&self, name: &str) -> Result<i64> {
        Ok(self.db.prepare_cached("SELECT value FROM facts WHERE name = ?")?.query_row([name], |row| row.get(0)).optional()?.unwrap_or(0))
    }

    pub fn set_fact(&self, name: &str, value: i64) -> Result<()> {
        self.db.prepare_cached("INSERT OR REPLACE INTO facts VALUES (?, ?)")?.execute(params![name, value]).map(drop)
    }

    fn read_folders(&mut self) -> Result<()> {
        self.folders = self.db.prepare_cached("SELECT id, name, between_, role, validity, next, low, modseq FROM folders ORDER BY role, id")?.query_map([], |row| {
            Ok(Folder { id: row.get(0)?, name: row.get(1)?, between: row.get(2)?, role: ROLES[usize::from(row.get::<_, u8>(3)?.min(6))].0, validity: row.get(4)?, next: row.get(5)?, low: row.get(6)?, modseq: row.get::<_, i64>(7)?.cast_unsigned() })
        })?.collect::<Result<_>>()?;
        Ok(())
    }

    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    pub fn folder(&self, id: i64) -> Option<&Folder> {
        self.folders.iter().find(|folder| folder.id == id)
    }

    pub fn with_role(&self, role: Role) -> Option<&Folder> {
        self.folders.iter().find(|folder| folder.role == role)
    }

    /// The folder behind a label. A mail without labels lies in the archive.
    pub fn of_label(&self, label: &str) -> Option<&Folder> {
        self.folders.iter().find(|folder| folder.label() == label)
    }

    /// What the service lists: what each folder is like, what stands between its names, and its name.
    pub fn list_folders(&mut self, listed: &[(Vec<String>, String, String)]) -> Result<()> {
        let is_real = |like: &[String]| !like.iter().any(|one| ["\\noselect", "\\nonexistent", "\\all", "\\flagged", "\\important", "\\allmail", "\\starred"].contains(&&**one));
        let mut taken: Vec<Role> = vec![];
        let mut now: Vec<(&str, &str, Role)> = vec![];
        // Those that the service itself gives a role come before those that only have the name for it.
        let mut listed: Vec<_> = listed.iter().filter(|(like, ..)| is_real(like)).collect();
        listed.sort_by_key(|(like, ..)| !like.iter().any(|one| ["\\sent", "\\drafts", "\\trash", "\\junk", "\\spam", "\\archive"].contains(&&**one)));
        for (like, between, name) in listed {
            let mut what = role(name, like, between);
            if what != Role::Own {
                if taken.contains(&what) { what = Role::Own } else { taken.push(what) }
            }
            now.push((name, between, what));
        }
        if !taken.contains(&Role::Inbox) {
            // An answer without it is a broken one.
            return Ok(());
        }
        let gone: Vec<i64> = self.folders.iter().filter(|folder| !now.iter().any(|(name, ..)| *name == folder.name)).map(|folder| folder.id).collect();
        for id in gone {
            self.forget(id)?;
            self.db.prepare_cached("DELETE FROM folders WHERE id = ?")?.execute([id])?;
        }
        for (name, between, role) in now {
            let known = self.folders.iter().find(|folder| folder.name == name);
            if let Some(folder) = known.filter(|folder| folder.role != role) {
                let id = folder.id;
                self.touch_all(id)?;
            }
            self.db.prepare_cached("INSERT INTO folders (name, between_, role) VALUES (?1, ?2, ?3) ON CONFLICT (name) DO UPDATE SET between_ = ?2, role = ?3")?.execute(params![name, between, role.number()])?;
        }
        self.read_folders()
    }

    /// The folder has another name now, and so have those in it.
    pub fn rename(&mut self, id: i64, name: &str) -> Result<()> {
        let Some(folder) = self.folder(id).cloned() else { return Ok(()) };
        let under = format!("{}{}", folder.name, folder.between);
        let inside: Vec<(i64, String)> = self.folders.iter().filter_map(|one| Some((one.id, format!("{name}{}{}", folder.between, one.name.strip_prefix(&under)?)))).collect();
        for (id, name) in inside.iter().map(|(id, name)| (*id, &**name)).chain([(id, name)]) {
            self.db.prepare_cached("UPDATE OR REPLACE folders SET name = ? WHERE id = ?")?.execute(params![name, id])?;
        }
        self.read_folders()
    }

    pub fn looked(&mut self, seen: &Folder) -> Result<()> {
        self.db.prepare_cached("UPDATE folders SET validity = ?, next = ?, low = ?, modseq = ? WHERE id = ?")?.execute(params![seen.validity, seen.next, seen.low, seen.modseq.cast_signed(), seen.id])?;
        if let Some(folder) = self.folders.iter_mut().find(|folder| folder.id == seen.id) {
            *folder = seen.clone();
        }
        Ok(())
    }

    /// How many mails are known in a folder, and how many of them are unread.
    pub fn count(&self, folder: i64) -> Result<(u32, u32)> {
        self.db.prepare_cached("SELECT count(*), ifnull(sum(flags & 1 = 0), 0) FROM places WHERE folder = ?")?.query_row([folder], |row| Ok((row.get(0)?, row.get(1)?)))
    }

    /// Everything that was known of a folder, because its numbers count no more.
    pub fn forget(&mut self, folder: i64) -> Result<()> {
        self.touch_all(folder)?;
        self.db.prepare_cached("DELETE FROM places WHERE folder = ?")?.execute([folder]).map(drop)
    }

    fn touch_all(&mut self, folder: i64) -> Result<()> {
        let mails: Vec<i64> = self.db.prepare_cached("SELECT DISTINCT mail FROM places WHERE folder = ?")?.query_map([folder], |row| row.get(0))?.collect::<Result<_>>()?;
        mails.into_iter().try_for_each(|mail| self.touch(mail))
    }

    /// Remembers how a mail was, before something about it changes.
    fn touch(&mut self, n: i64) -> Result<()> {
        if !self.was.contains_key(&n) {
            let id: i64 = self.db.prepare_cached("SELECT id FROM mails WHERE n = ?")?.query_row([n], |row| row.get(0))?;
            let labels = self.labels(n)?;
            self.was.insert(n, (id.cast_unsigned(), labels));
        }
        Ok(())
    }

    /// The labels of a mail, or nothing when it is nowhere.
    pub fn labels(&self, n: i64) -> Result<Option<Labels>> {
        let mut places = self.db.prepare_cached("SELECT folder, flags FROM places WHERE mail = ?")?;
        let places = places.query_map([n], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<Result<Vec<(i64, u8)>>>()?;
        Ok(self.as_labels(&places))
    }

    fn as_labels(&self, places: &[(i64, u8)]) -> Option<Labels> {
        let there: Vec<(&Folder, u8)> = places.iter().filter(|(_, flags)| flags & DOOMED == 0).filter_map(|(folder, flags)| Some((self.folder(*folder)?, *flags))).collect();
        if there.is_empty() {
            return None;
        }
        // A copy that was thrown away says nothing about the one that was kept.
        let away = |role: Role| matches!(role, Role::Trash | Role::Spam);
        let kept: Vec<_> = there.iter().filter(|(folder, _)| !away(folder.role)).collect();
        let there: Vec<_> = if kept.is_empty() { there.iter().collect() } else { kept };
        let mut labels: Labels = there.iter().map(|(folder, _)| folder.label()).filter(|label| !label.is_empty()).collect();
        if labels.contains("TRASH") {
            labels.remove("SPAM");
        }
        if there.iter().any(|(_, flags)| flags & SEEN == 0) {
            labels.insert("UNREAD".into());
        }
        if there.iter().any(|(_, flags)| flags & STAR != 0) {
            labels.insert("STARRED".into());
        }
        Some(labels)
    }

    /// Mails that lie in this folder. `loud` when somebody waits to hear of them, which nobody does while all mail is listed for the first time.
    pub fn put(&mut self, folder: &Folder, heads: &[Head]) -> Result<()> {
        for head in heads {
            let get = |name: &str| header(&head.headers, name).trim();
            let at = format!("{}.{}.{}", folder.id, folder.validity, head.uid);
            // Each version of a draft is a mail of its own, although its marker stays the same.
            let id = if folder.role == Role::Drafts { number(&["draft", &at]) } else { head.id.unwrap_or_else(|| identity(&head.headers, &at)) };
            let marker = marker(&head.headers).map_or_else(|| nameless(id), String::from);
            let known: Option<i64> = self.db.prepare_cached("SELECT n FROM mails WHERE id = ?")?.query_row([id.cast_signed()], |row| row.get(0)).optional()?;
            let n = match known {
                Some(n) => {
                    self.touch(n)?;
                    n
                }
                None => {
                    // The folder counts from when the mail came. After a move from another service that is the day of the move, and the mail knows better.
                    let written = date(get("Date")).filter(|date| *date > 0);
                    let date = match written { Some(date) if head.came == 0 || head.came - date > 7 * 86_400_000 => date, _ => head.came };
                    let thread = head.thread.map_or_else(|| self.belongs(&head.headers, &marker), Ok)?;
                    self.db.prepare_cached("INSERT INTO mails (id, mark, thread, date) VALUES (?, ?, ?, ?)")?.execute(params![id.cast_signed(), mark(&marker).cast_signed(), thread.cast_signed(), date])?;
                    let n = self.db.last_insert_rowid();
                    self.was.insert(n, (id, None));
                    self.new.insert(n);
                    n
                }
            };
            self.db.prepare_cached("INSERT OR REPLACE INTO places VALUES (?, ?, ?, ?, ?)")?.execute(params![folder.id, head.uid, n, head.flags, head.size as i64])?;
        }
        Ok(())
    }

    /// The conversation of a mail, by the mails that it answers.
    pub fn belongs(&self, headers: &[(String, String)], marker: &str) -> Result<u64> {
        let get = |name: &str| header(headers, name).trim();
        let refs = get("References");
        let mut before = names(refs).chain(names(get("In-Reply-To")));
        let parent = names(get("In-Reply-To")).chain(names(refs).rev()).take(20).find_map(|one| {
            self.db.prepare_cached("SELECT thread FROM mails WHERE mark = ? LIMIT 1").and_then(|mut one_| one_.query_row([mark(one).cast_signed()], |row| row.get::<_, i64>(0)).optional()).transpose()
        }).transpose()?;
        Ok(parent.map_or_else(|| before.next().map(mark), |thread| Some(thread.cast_unsigned())).unwrap_or_else(|| mark(names(get("Message-ID")).next().unwrap_or(marker))))
    }

    /// A mail that was moved or copied by us, and whose new number the service told.
    pub fn place(&mut self, n: i64, place: Place) -> Result<()> {
        self.touch(n)?;
        self.db.prepare_cached("INSERT OR REPLACE INTO places VALUES (?, ?, ?, ?, ?)")?.execute(params![place.folder, place.uid, n, place.flags, place.size as i64]).map(drop)
    }

    pub fn flag(&mut self, folder: i64, uid: u32, flags: u8) -> Result<()> {
        let known: Option<(i64, u8)> = self.db.prepare_cached("SELECT mail, flags FROM places WHERE folder = ? AND uid = ?")?.query_row(params![folder, uid], |row| Ok((row.get(0)?, row.get(1)?))).optional()?;
        if let Some((mail, old)) = known.filter(|(_, old)| *old != flags) {
            let _ = old;
            self.touch(mail)?;
            self.db.prepare_cached("UPDATE places SET flags = ? WHERE folder = ? AND uid = ?")?.execute(params![flags, folder, uid])?;
        }
        Ok(())
    }

    pub fn remove(&mut self, folder: i64, uid: u32) -> Result<()> {
        let mail: Option<i64> = self.db.prepare_cached("SELECT mail FROM places WHERE folder = ? AND uid = ?")?.query_row(params![folder, uid], |row| row.get(0)).optional()?;
        if let Some(mail) = mail {
            self.touch(mail)?;
            self.db.prepare_cached("DELETE FROM places WHERE folder = ? AND uid = ?")?.execute(params![folder, uid])?;
        }
        Ok(())
    }

    /// Whether a mail that something happened to is nowhere now. It may be in a folder that nobody has looked into since.
    pub fn is_missing_one(&self) -> Result<bool> {
        for (n, (_, was)) in &self.was {
            if was.is_some() && self.labels(*n)?.is_none() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Writes down what became of the mails that something happened to. Quietly while all mail is listed for the first time: new mails are then
    /// told by the list.
    pub fn settle(&mut self, quiet: bool) -> Result<bool> {
        let (mut any, listed, new) = (false, self.fact("listed")? == 1, std::mem::take(&mut self.new));
        for (n, (id, was)) in std::mem::take(&mut self.was) {
            let now = self.labels(n)?;
            let (kind, added, removed) = match (&was, &now) {
                (None, Some(_)) if quiet && new.contains(&n) => continue,
                // While some folders are still to be listed it may lie in one of these. `finish` tells.
                (Some(_), None) if !listed => continue,
                (None, Some(_)) => (0, String::new(), String::new()),
                (_, None) => {
                    // A place that is only marked still belongs to it.
                    if self.places(n)?.is_empty() {
                        self.db.prepare_cached("DELETE FROM mails WHERE n = ?")?.execute([n])?;
                    }
                    if was.is_none() {
                        continue;
                    }
                    (1, String::new(), String::new())
                }
                (Some(was), Some(now)) => {
                    let join = |a: &Labels, b: &Labels| a.difference(b).cloned().collect::<Vec<_>>().join(" ");
                    (2, join(now, was), join(was, now))
                }
            };
            if kind == 2 && added.is_empty() && removed.is_empty() {
                continue;
            }
            any = true;
            self.write(id, kind, &added, &removed)?;
        }
        Ok(any)
    }

    fn write(&self, id: u64, kind: u8, added: &str, removed: &str) -> Result<()> {
        // When the Mac lost its power, the last lines may be gone although somebody has read them. So each start has numbers of its own.
        let next = (self.top()? + 1).max(self.opened);
        self.db.prepare_cached("INSERT INTO journal VALUES (?, ?, ?, ?, ?)")?.execute(params![next, id.cast_signed(), kind, added, removed])?;
        if next % 1000 == 0 {
            self.db.prepare_cached("DELETE FROM journal WHERE n < (SELECT n FROM journal ORDER BY n DESC LIMIT 1 OFFSET ?)")?.execute([REMEMBERED])?;
        }
        Ok(())
    }

    /// All folders are listed. What was nowhere until now is gone.
    pub fn finish(&mut self) -> Result<()> {
        self.begin()?;
        let done = (|| {
            let away = "FROM mails WHERE NOT EXISTS (SELECT 1 FROM places WHERE mail = n AND flags & ?1 = 0)";
            let gone = self.db.prepare(&format!("SELECT id {away}"))?.query_map([DOOMED], |row| row.get::<_, i64>(0))?.collect::<Result<Vec<_>>>()?;
            for id in gone {
                self.write(id.cast_unsigned(), 1, "", "")?;
            }
            self.db.execute(&format!("DELETE {away} AND NOT EXISTS (SELECT 1 FROM places WHERE mail = n)"), [DOOMED])?;
            self.set_fact("listed", 1)
        })();
        self.end(done.is_ok())?;
        done
    }

    /// The number of the newest change.
    pub fn top(&self) -> Result<i64> {
        let last: Option<i64> = self.db.prepare_cached("SELECT max(n) FROM journal")?.query_row([], |row| row.get(0))?;
        last.map_or_else(|| self.fact("first"), Ok)
    }

    /// Changes after this one, or nothing when they are not all known any more.
    pub fn since(&self, start: i64, most: usize) -> Result<Option<Vec<Record>>> {
        let oldest: Option<i64> = self.db.prepare_cached("SELECT min(n) FROM journal")?.query_row([], |row| row.get(0))?;
        let (first, top) = (self.fact("first")?, self.top()?);
        if start > top || start < oldest.map_or(top, |oldest| oldest - 1).max(first) {
            return Ok(None);
        }
        let words = |text: String| text.split(' ').filter(|word| !word.is_empty()).map(String::from).collect::<Vec<_>>();
        self.db.prepare_cached("SELECT n, id, kind, added, removed FROM journal WHERE n > ? ORDER BY n LIMIT ?")?.query_map(params![start, most as i64], |row| {
            Ok(Record { n: row.get(0)?, id: row.get::<_, i64>(1)?.cast_unsigned(), what: match row.get::<_, u8>(2)? { 0 => What::Came, 1 => What::Gone, _ => What::Labels(words(row.get(3)?), words(row.get(4)?)) } })
        })?.collect::<Result<_>>().map(Some)
    }

    fn known(row: &rusqlite::Row) -> Result<Known> {
        Ok(Known { n: row.get(0)?, id: row.get::<_, i64>(1)?.cast_unsigned(), thread: row.get::<_, i64>(2)?.cast_unsigned(), date: row.get(3)? })
    }

    pub fn mail(&self, id: u64) -> Result<Option<Known>> {
        self.db.prepare_cached("SELECT n, id, thread, date FROM mails WHERE id = ?")?.query_row([id.cast_signed()], Self::known).optional()
    }

    /// Mails with this marker, the newest first.
    pub fn marked(&self, mark: u64) -> Result<Vec<Known>> {
        self.db.prepare_cached("SELECT n, id, thread, date FROM mails WHERE mark = ? ORDER BY n DESC")?.query_map([mark.cast_signed()], Self::known)?.collect()
    }

    pub fn mark_of(&self, n: i64) -> Result<u64> {
        self.db.prepare_cached("SELECT mark FROM mails WHERE n = ?")?.query_row([n], |row| row.get::<_, i64>(0)).map(i64::cast_unsigned)
    }

    pub fn thread(&self, thread: u64) -> Result<Vec<Known>> {
        self.db.prepare_cached("SELECT n, id, thread, date FROM mails WHERE thread = ? ORDER BY n")?.query_map([thread.cast_signed()], Self::known)?.collect()
    }

    /// Where a mail lies. Where it is only marked to go comes last.
    pub fn places(&self, n: i64) -> Result<Vec<Place>> {
        self.db.prepare_cached("SELECT folder, uid, flags, size FROM places WHERE mail = ? ORDER BY flags & 4, folder")?
            .query_map([n], |row| Ok(Place { folder: row.get(0)?, uid: row.get(1)?, flags: row.get(2)?, size: row.get::<_, i64>(3)? as usize }))?.collect()
    }

    pub fn at(&self, folder: i64, uid: u32) -> Result<Option<Known>> {
        self.db.prepare_cached("SELECT n, id, thread, date FROM mails WHERE n = (SELECT mail FROM places WHERE folder = ? AND uid = ?)")?.query_row(params![folder, uid], Self::known).optional()
    }

    /// The numbers of all mails in a folder, in order.
    pub fn uids(&self, folder: i64) -> Result<Vec<u32>> {
        self.db.prepare_cached("SELECT uid FROM places WHERE folder = ? ORDER BY uid")?.query_map([folder], |row| row.get(0))?.collect()
    }

    /// Mails in the order in which they were listed, after the one with this number. With a label only those that have it.
    pub fn listed(&self, label: Option<&str>, after: i64, most: usize) -> Result<Vec<(i64, u64)>> {
        let mut all = self.db.prepare_cached("SELECT places.mail, mails.id, places.folder, places.flags FROM places JOIN mails ON mails.n = places.mail WHERE places.mail > ? ORDER BY places.mail")?;
        let mut rows = all.query([after])?;
        let mut found: Vec<(i64, u64)> = vec![];
        let mut places: Vec<(i64, u8)> = vec![];
        let mut one: Option<(i64, u64)> = None;
        let mut end = |one: Option<(i64, u64)>, places: &mut Vec<(i64, u8)>| {
            if let Some(one) = one
                && self.as_labels(places).is_some_and(|labels| label.is_none_or(|label| labels.contains(label)))
            {
                found.push(one);
            }
            places.clear();
            found.len() >= most
        };
        while let Some(row) = rows.next()? {
            let n: i64 = row.get(0)?;
            if one.is_none_or(|(last, _)| last != n) {
                if end(one, &mut places) {
                    return Ok(found);
                }
                one = Some((n, row.get::<_, i64>(1)?.cast_unsigned()));
            }
            places.push((row.get(2)?, row.get(3)?));
        }
        end(one, &mut places);
        Ok(found)
    }

    /// Where a mail was before it was thrown away, so that it can go back there.
    pub fn origin(&self, id: u64) -> Result<Option<i64>> {
        self.db.prepare_cached("SELECT folder FROM origins WHERE id = ?")?.query_row([id.cast_signed()], |row| row.get(0)).optional()
    }

    pub fn set_origin(&self, id: u64, folder: i64) -> Result<()> {
        self.db.prepare_cached("INSERT OR REPLACE INTO origins VALUES (?, ?)")?.execute(params![id.cast_signed(), folder]).map(drop)
    }

    pub fn no_origin(&self, id: u64) -> Result<()> {
        self.db.prepare_cached("DELETE FROM origins WHERE id = ?")?.execute([id.cast_signed()]).map(drop)
    }

    /// How far a mail is on its way out.
    pub fn sending(&self, mark: u64) -> Result<Sending> {
        let step: Option<u8> = self.db.prepare_cached("SELECT step FROM sending WHERE mark = ?")?.query_row([mark.cast_signed()], |row| row.get(0)).optional()?;
        Ok(match step { None => Sending::Not, Some(1) => Sending::Maybe, Some(2) => Sending::Nobody, Some(3) => Sending::Gone, Some(_) => Sending::Done })
    }

    /// Is on the disk when this returns.
    pub fn set_sending(&self, mark: u64, step: Sending, raw: &[u8]) -> Result<()> {
        self.db.execute_batch("PRAGMA synchronous = FULL")?;
        let done = match step {
            Sending::Not => self.db.execute("DELETE FROM sending WHERE mark = ?", [mark.cast_signed()]),
            step => self.db.execute("INSERT OR REPLACE INTO sending VALUES (?, ?, ?)", params![mark.cast_signed(), step as u8, raw]),
        };
        self.db.execute_batch("PRAGMA synchronous = NORMAL")?;
        done.map(drop)
    }

    /// A mail that went out and is not among the sent ones yet.
    pub fn unfiled(&self) -> Result<Option<(u64, Vec<u8>)>> {
        self.db.prepare_cached("SELECT mark, raw FROM sending WHERE step = 3 LIMIT 1")?.query_row([], |row| Ok((row.get::<_, i64>(0)?.cast_unsigned(), row.get(1)?))).optional()
    }

    // For a service that has long names in place of numbers.

    /// What the service calls a folder, and from where its changes are read next.
    pub fn link(&self, folder: i64) -> Result<Option<(String, String)>> {
        self.db.prepare_cached("SELECT id, link FROM links WHERE folder = ?")?.query_row([folder], |row| Ok((row.get(0)?, row.get(1)?))).optional()
    }

    /// The folder that the service calls so.
    pub fn linked(&self, id: &str) -> Result<Option<i64>> {
        self.db.prepare_cached("SELECT folder FROM links WHERE id = ?")?.query_row([id], |row| row.get(0)).optional()
    }

    pub fn set_link(&self, folder: i64, id: &str, link: &str) -> Result<()> {
        self.db.prepare_cached("INSERT OR REPLACE INTO links VALUES (?, ?, ?)")?.execute(params![folder, id, link]).map(drop)
    }

    pub fn drop_links(&self) -> Result<()> {
        self.db.prepare_cached("DELETE FROM links WHERE folder NOT IN (SELECT id FROM folders)")?.execute([]).map(drop)
    }

    /// The number of a mail that the service calls so, which it gets when it has none.
    pub fn uid(&self, id: &str) -> Result<u32> {
        if let Some(uid) = self.db.prepare_cached("SELECT uid FROM names WHERE id = ?")?.query_row([id], |row| row.get(0)).optional()? {
            return Ok(uid);
        }
        self.db.prepare_cached("INSERT INTO names (id) VALUES (?)")?.execute([id])?;
        Ok(self.db.last_insert_rowid() as u32)
    }

    pub fn name(&self, uid: u32) -> Result<Option<String>> {
        self.db.prepare_cached("SELECT id FROM names WHERE uid = ?")?.query_row([uid], |row| row.get(0)).optional()
    }

    /// The marker and the conversation that we gave a mail when we wrote it. The service may give it others when it goes out.
    pub fn own(&self, uid: u32) -> Result<Option<(String, u64)>> {
        self.db.prepare_cached("SELECT marker, thread FROM names WHERE uid = ? AND marker != ''")?.query_row([uid], |row| Ok((row.get(0)?, row.get::<_, i64>(1)?.cast_unsigned()))).optional()
    }

    pub fn set_own(&self, uid: u32, marker: &str, thread: u64) -> Result<()> {
        self.db.prepare_cached("UPDATE names SET marker = ?, thread = ? WHERE uid = ?")?.execute(params![marker, thread.cast_signed(), uid]).map(drop)
    }

    /// To which conversation a draft belongs that is on its way to the service. When nobody hears how it is called there, it is still known by its marker.
    pub fn mean(&self, marker: &str, thread: u64) -> Result<()> {
        let uid = self.uid(&format!("draft {marker}"))?;
        self.set_own(uid, marker, thread)
    }

    pub fn meant(&self, marker: &str) -> Result<Option<u64>> {
        self.db.prepare_cached("SELECT thread FROM names WHERE id = ?")?.query_row([format!("draft {marker}")], |row| row.get::<_, i64>(0)).optional().map(|thread| thread.map(i64::cast_unsigned))
    }

    /// The service counts a mail of the person to this conversation, which has another number here.
    pub fn join_talk(&self, theirs: u64, ours: u64) -> Result<()> {
        if theirs == ours || !self.thread(theirs)?.is_empty() {
            return Ok(());
        }
        self.db.prepare_cached("INSERT OR IGNORE INTO talks VALUES (?, ?)")?.execute(params![theirs.cast_signed(), ours.cast_signed()]).map(drop)
    }

    /// The number here of a conversation at the service.
    pub fn talk(&self, theirs: u64) -> Result<u64> {
        Ok(self.db.prepare_cached("SELECT ours FROM talks WHERE theirs = ?")?.query_row([theirs.cast_signed()], |row| row.get::<_, i64>(0)).optional()?.map_or(theirs, i64::cast_unsigned))
    }

    /// What a list shows of a mail came with the listing. It is kept until somebody asks for it.
    pub fn set_row(&self, uid: u32, row: &str) -> Result<()> {
        self.db.prepare_cached("UPDATE names SET row = ? WHERE uid = ?")?.execute(params![row, uid]).map(drop)
    }

    pub fn row(&self, uid: u32) -> Result<Option<String>> {
        self.db.prepare_cached("SELECT row FROM names WHERE uid = ? AND row != ''")?.query_row([uid], |row| row.get(0)).optional()
    }

    /// Every mail with where it lies, for a look from outside.
    pub fn all(&self) -> Result<HashMap<u64, Labels>> {
        self.db.prepare_cached("SELECT id, n FROM mails")?.query_map([], |row| Ok((row.get::<_, i64>(0)?.cast_unsigned(), row.get::<_, i64>(1)?)))?
            .filter_map(|one| one.and_then(|(id, n)| Ok(self.labels(n)?.map(|labels| (id, labels)))).transpose()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(uid: u32, flags: u8, marker: &str, more: &[(&str, &str)]) -> Head {
        let mut headers = vec![("Message-ID".into(), format!("<{marker}>")), ("From".into(), "a@x.example".into())];
        headers.extend(more.iter().map(|(name, value)| ((*name).into(), (*value).into())));
        Head { uid, flags, size: 100, came: 1_800_000_000_000, headers, ..Head::default() }
    }

    fn books(name: &str) -> Books {
        let file = std::env::temp_dir().join(format!("books-{name}-{}", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let mut books = Books::open(&file, 5_000).unwrap();
        let like = |words: &[&str]| words.iter().map(|word| (*word).to_string()).collect::<Vec<_>>();
        books.list_folders(&[(like(&[]), "/".into(), "INBOX".into()), (like(&["\\sent"]), "/".into(), "Out".into()), (like(&[]), "/".into(), "Sent".into()), (like(&[]), "/".into(), "Papierkorb".into()), (like(&["\\noselect"]), "/".into(), "Shelf".into()),
            (like(&[]), "/".into(), "Shelf/Bills".into()), (like(&["\\all"]), "/".into(), "All Mail".into()), (like(&[]), "/".into(), "Archive".into()), (like(&[]), "/".into(), "Drafts".into())]).unwrap();
        std::fs::remove_file(&file).unwrap();
        books
    }

    #[test]
    fn folders_have_a_role() {
        let books = books("roles");
        let role = |name: &str| books.folders().iter().find(|folder| folder.name == name).map(|folder| folder.role);
        assert_eq!([role("INBOX"), role("Out"), role("Sent"), role("Papierkorb"), role("Shelf"), role("Shelf/Bills"), role("All Mail"), role("Archive")],
            [Some(Role::Inbox), Some(Role::Sent), Some(Role::Own), Some(Role::Trash), None, Some(Role::Own), None, Some(Role::Archive)]);
    }

    #[test]
    fn a_mail_in_several_folders_is_one() {
        let mut books = books("one");
        let of = |books: &Books, role: Role| books.with_role(role).unwrap().clone();
        let (inbox, sent, trash) = (of(&books, Role::Inbox), of(&books, Role::Sent), of(&books, Role::Trash));
        books.put(&inbox, &[head(1, 0, "a", &[]), head(2, SEEN, "b", &[("References", "<a> <x>")])]).unwrap();
        books.settle(true).unwrap();
        books.finish().unwrap();
        let start = books.top().unwrap();
        assert_eq!(start, 5_000, "the first list tells nothing");
        books.put(&sent, &[head(7, SEEN, "a", &[])]).unwrap();
        assert!(books.settle(false).unwrap());
        let (a, b) = (books.marked(mark("a")).unwrap()[0], books.marked(mark("<b>")).unwrap()[0]);
        assert_eq!(a.thread, b.thread);
        let show = |books: &Books, n: i64| books.labels(n).unwrap().map(|labels| labels.into_iter().collect::<Vec<_>>().join(" ")).unwrap_or_default();
        assert_eq!(show(&books, a.n), "INBOX SENT UNREAD");
        // One copy goes to the trash, and the other stays: then the mail is not in the trash.
        books.remove(inbox.id, 1).unwrap();
        books.place(a.n, Place { folder: trash.id, uid: 1, flags: 0, size: 100 }).unwrap();
        books.settle(false).unwrap();
        assert_eq!(show(&books, a.n), "SENT");
        books.flag(inbox.id, 2, SEEN | DOOMED).unwrap();
        assert!(books.is_missing_one().unwrap());
        books.settle(false).unwrap();
        let told: Vec<String> = books.since(start, 100).unwrap().unwrap().into_iter().map(|record| match record.what {
            What::Came => "came".into(),
            What::Gone => "gone".into(),
            What::Labels(added, removed) => format!("+{} -{}", added.join(" "), removed.join(" ")),
        }).collect();
        assert_eq!(told, ["+SENT -", "+ -INBOX UNREAD", "gone"]);
        assert!(books.since(4_999, 1).unwrap().is_none() && books.since(6_000, 1).unwrap().is_none());
        assert_eq!(books.listed(None, 0, 10).unwrap().len(), 1);
        assert_eq!(books.listed(Some("INBOX"), 0, 10).unwrap().len(), 0);
    }

    #[test]
    fn reads_the_time_of_a_mail() {
        assert_eq!(date("Tue, 1 Jul 2003 10:52:37 +0200 (CEST)"), Some(1_057_049_557_000));
        assert_eq!(date("1 Jul 03 08:52 GMT"), Some(1_057_049_520_000));
        assert_eq!(date(" 1-Jul-2003 10:52:37 +0200"), Some(1_057_049_557_000));
        assert_eq!(date("Thu, 29 Feb 2024 23:59:59 -0800"), Some(1_709_279_999_000));
        assert_eq!(date("yesterday"), None);
    }
}
