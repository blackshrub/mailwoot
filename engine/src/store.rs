//! Every mail on disk, in one SQLite file. What changes often is a narrow table of its own, so it loads and saves quickly.
use std::io::{Read, Write};
use std::path::Path;

use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use rusqlite::{Connection, OptionalExtension, Result, params};

use crate::index::{Index, Mail};
use crate::words::{self, Words};

/// What a list and the top of a mail show. It never changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Head {
    /// Name and address, as in the mail.
    pub from: String,
    pub to: String,
    pub subject: String,
    pub preview: String,
    /// File names, one to a line.
    pub files: String,
}

pub struct New {
    /// The number that Gmail gives a mail for good, within its account.
    pub gmail: u64,
    pub mail: Mail,
    pub head: Head,
    pub body: Option<String>,
}

pub struct Store(Connection);

const TABLES: &str = "
    CREATE TABLE mails (
        id INTEGER PRIMARY KEY,
        account INTEGER NOT NULL,
        gmail INTEGER NOT NULL,
        thread INTEGER NOT NULL,
        date INTEGER NOT NULL,
        flags INTEGER NOT NULL,
        labels BLOB NOT NULL,
        UNIQUE (account, gmail)
    );
    CREATE TABLE heads (
        mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE,
        sender TEXT NOT NULL, recipients TEXT NOT NULL, subject TEXT NOT NULL, preview TEXT NOT NULL, files TEXT NOT NULL
    );
    CREATE TABLE bodies (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE, packed BLOB NOT NULL);
    -- Mails whose words are not safely in the word index yet.
    CREATE TABLE unread_words (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE);
    PRAGMA user_version = 1;";

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON; PRAGMA mmap_size = 268435456;")?;
        match db.pragma_query_value(None, "user_version", |row| row.get(0))? {
            0 => db.execute_batch(&format!("BEGIN; {TABLES} COMMIT;"))?,
            1 => {}
            newer => return Err(rusqlite::Error::IntegralValueOutOfRange(0, newer)),
        }
        Ok(Self(db))
    }

    pub fn load(&self) -> Result<Index> {
        let mut index = Index::default();
        let mut all = self.0.prepare("SELECT id, account, thread, date, flags, labels FROM mails")?;
        let mut rows = all.query([])?;
        while let Some(row) = rows.next()? {
            let labels = row.get_ref(5)?.as_blob()?.chunks_exact(4).map(|n| u32::from_le_bytes(n.try_into().expect("four bytes"))).collect();
            let thread = row.get::<_, i64>(2)?.cast_unsigned();
            index.put(&Mail { id: row.get(0)?, account: row.get(1)?, thread, date: row.get(3)?, flags: row.get(4)?, labels });
        }
        Ok(index)
    }

    /// Adds mails in one step: either all of them are kept, or none. A mail that is there already stays as it is. Sets each `id`.
    pub fn add(&mut self, mails: &mut [New]) -> Result<()> {
        let step = self.0.transaction()?;
        {
            let mut mail = step.prepare_cached("INSERT INTO mails (account, gmail, thread, date, flags, labels) VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT DO NOTHING")?;
            let mut known = step.prepare_cached("SELECT id FROM mails WHERE account = ? AND gmail = ?")?;
            let mut head = step.prepare_cached("INSERT INTO heads VALUES (?, ?, ?, ?, ?, ?)")?;
            let mut body = step.prepare_cached("INSERT INTO bodies VALUES (?, ?)")?;
            let mut words = step.prepare_cached("INSERT INTO unread_words VALUES (?)")?;
            for new in mails {
                let (m, h) = (&mut new.mail, &new.head);
                let labels: Vec<u8> = m.labels.iter().flat_map(|n| n.to_le_bytes()).collect();
                if mail.execute(params![m.account, new.gmail.cast_signed(), m.thread.cast_signed(), m.date, m.flags, labels])? == 0 {
                    m.id = known.query_row(params![m.account, new.gmail.cast_signed()], |row| row.get(0))?;
                    continue;
                }
                m.id = u32::try_from(step.last_insert_rowid()).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(0, step.last_insert_rowid()))?;
                head.execute(params![m.id, h.from, h.to, h.subject, h.preview, h.files])?;
                if let Some(text) = &new.body {
                    body.execute(params![m.id, pack(text)])?;
                }
                words.execute([m.id])?;
            }
        }
        step.commit()
    }

    pub fn head(&self, mail: u32) -> Result<Head> {
        self.0.prepare_cached("SELECT sender, recipients, subject, preview, files FROM heads WHERE mail = ?")?.query_row([mail], |row| {
            Ok(Head { from: row.get(0)?, to: row.get(1)?, subject: row.get(2)?, preview: row.get(3)?, files: row.get(4)? })
        })
    }

    pub fn body(&self, mail: u32) -> Result<Option<String>> {
        self.0.prepare_cached("SELECT packed FROM bodies WHERE mail = ?")?.query_row([mail], |row| Ok(unpack(row.get_ref(0)?.as_blob()?))).optional()
    }

    /// Hands up to `count` mails that are waiting to the word index and says how many there were.
    pub fn feed(&self, words: &Words, after: &mut u32, count: usize) -> Result<usize> {
        let mut waiting = self.0.prepare_cached(
            "SELECT w.mail, h.sender, h.recipients, h.subject, h.files, b.packed FROM unread_words w JOIN heads h USING (mail) LEFT JOIN bodies b USING (mail)
             WHERE w.mail > ? ORDER BY w.mail LIMIT ?",
        )?;
        let mut rows = waiting.query(params![*after, count])?;
        let mut done = 0;
        while let Some(row) = rows.next()? {
            let text = |n: usize| row.get_ref(n).and_then(|t| Ok(t.as_str()?));
            let body = row.get_ref(5)?.as_blob_or_null()?.map(unpack).unwrap_or_default();
            *after = row.get(0)?;
            words.add(*after, &[(words::FROM, text(1)?), (words::TO, text(2)?), (words::SUBJECT, text(3)?), (words::BODY, text(4)?), (words::BODY, &body)]);
            done += 1;
        }
        Ok(done)
    }

    /// These mails are in the word index for good.
    pub fn fed(&mut self, mails: &[u32]) -> Result<()> {
        let step = self.0.transaction()?;
        for mail in mails {
            step.prepare_cached("DELETE FROM unread_words WHERE mail = ?")?.execute([mail])?;
        }
        step.commit()
    }
}

fn pack(text: &str) -> Vec<u8> {
    let mut packed = DeflateEncoder::new(vec![], Compression::new(6));
    packed.write_all(text.as_bytes()).and_then(|()| packed.finish()).expect("writing to memory cannot fail")
}

/// A damaged text comes back as far as it can be read.
fn unpack(packed: &[u8]) -> String {
    let mut text = vec![];
    let _ = DeflateDecoder::new(packed).read_to_end(&mut text);
    String::from_utf8(text).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bits::Bits;
    use crate::index::{Filter, INBOX, UNREAD};

    fn new(gmail: u64, subject: &str, body: &str) -> New {
        let mail = Mail { id: 0, account: 2, thread: u64::MAX - gmail / 2, date: 1000 + (gmail % 100) as u32, flags: INBOX | UNREAD, labels: vec![4, 9] };
        New { gmail, mail, head: Head { subject: subject.into(), ..Head::default() }, body: Some(body.into()) }
    }

    #[test]
    fn keeps_mails_and_hands_their_words_over_once() {
        let dir = std::env::temp_dir().join(format!("store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let long = "kata yang sama ".repeat(5000);
        let mut store = Store::open(&dir.join("mail.db")).unwrap();
        let mut mails = [new(u64::MAX, "Halo", "isi pertama"), new(7, "Stok", &long), new(6, "Botol", "")];
        store.add(&mut mails).unwrap();
        // The same mail again, as after a lost answer from the server.
        let mut again = [new(7, "Lain", "lain")];
        store.add(&mut again).unwrap();
        assert_eq!(again[0].mail.id, mails[1].mail.id);

        drop(store);
        let mut store = Store::open(&dir.join("mail.db")).unwrap();
        let mut index = store.load().unwrap();
        assert_eq!(index.place(&Filter { account: Some(2), label: Some(9), ..Filter::default() }).len(), 2);
        assert_eq!(store.head(mails[1].mail.id).unwrap().subject, "Stok");
        assert_eq!(store.body(mails[1].mail.id).unwrap().unwrap(), long);
        assert_eq!(store.body(99).unwrap(), None);

        let words = Words::open(&dir.join("words")).unwrap();
        let hits = |words: &Words, word: &str| {
            let mut found = Bits::new(index.len());
            words.find(word, false, words::ANYWHERE, &mut found);
            found.count()
        };
        assert_eq!(store.feed(&words, &mut 0, 100).unwrap(), 3);
        assert_eq!((hits(&words, "sama"), hits(&words, "botol"), hits(&words, "lain")), (1, 1, 0));
        // Nothing was flushed, so after a crash all three come again. After the flush none do.
        assert_eq!(store.feed(&words, &mut 0, 100).unwrap(), 3);
        store.fed(&words.flush().unwrap()).unwrap();
        assert_eq!(store.feed(&words, &mut 0, 100).unwrap(), 0);
        assert_eq!(hits(&Words::open(&dir.join("words")).unwrap(), "sama"), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
