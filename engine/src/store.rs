//! Every mail on disk, in one SQLite file. What changes often is a narrow table of its own, so it loads and saves quickly.
use std::io::{Read, Write};
use std::path::Path;

use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use rusqlite::{Connection, OptionalExtension, Result, params};

use crate::index::{DRAFT, Index, Mail, SENT, SPAM, TRASH};
use crate::people::{People, Person, addresses};
use crate::text::from_html;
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

#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub id: u16,
    pub name: String,
    pub address: String,
    /// Red, green and blue of the bar beside its mails.
    pub color: u32,
}

pub struct New {
    /// The number that Gmail gives a mail for good, within its account.
    pub gmail: u64,
    pub mail: Mail,
    pub head: Head,
    /// Always HTML. A plain text is made into HTML when it comes in.
    pub body: Option<String>,
}

pub struct Store(Connection);

const TABLES: &str = "
    CREATE TABLE accounts (id INTEGER PRIMARY KEY, name TEXT NOT NULL, address TEXT NOT NULL UNIQUE, color INTEGER NOT NULL);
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
    CREATE INDEX conversations ON mails (account, thread);
    CREATE TABLE heads (
        mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE,
        sender TEXT NOT NULL, recipients TEXT NOT NULL, subject TEXT NOT NULL, preview TEXT NOT NULL, files TEXT NOT NULL
    );
    CREATE TABLE bodies (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE, packed BLOB NOT NULL);
    -- Whom the person deals with, counted when a mail comes in.
    CREATE TABLE people (address TEXT PRIMARY KEY, name TEXT NOT NULL, sent INTEGER NOT NULL, received INTEGER NOT NULL, last INTEGER NOT NULL) WITHOUT ROWID;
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

    pub fn accounts(&self) -> Result<Vec<Account>> {
        let mut all = self.0.prepare("SELECT id, name, address, color FROM accounts ORDER BY id")?;
        let accounts = all.query_map([], |row| Ok(Account { id: row.get(0)?, name: row.get(1)?, address: row.get(2)?, color: row.get(3)? }))?;
        accounts.collect()
    }

    pub fn add_account(&self, account: &Account) -> Result<()> {
        self.0.execute("INSERT INTO accounts VALUES (?, ?, ?, ?)", params![account.id, account.name, account.address, account.color]).map(|_| ())
    }

    pub fn load(&self) -> Result<Index> {
        let mut index = Index::default();
        let mut all = self.0.prepare("SELECT id, account, thread, date, flags, labels FROM mails")?;
        let mut rows = all.query([])?;
        while let Some(row) = rows.next()? {
            let labels = row.get_ref(5)?.as_blob()?.as_chunks().0.iter().map(|n| u32::from_le_bytes(*n)).collect();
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
            let mut person = step.prepare_cached(
                "INSERT INTO people VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT DO UPDATE SET
                 name = CASE WHEN excluded.name != '' AND (excluded.last >= last OR name = '') THEN excluded.name ELSE name END,
                 sent = sent + excluded.sent, received = received + excluded.received, last = max(last, excluded.last)",
            )?;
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
                if m.flags & (DRAFT | SPAM | TRASH) == 0 {
                    let sent = m.flags & SENT != 0;
                    for (name, address) in addresses(if sent { &h.to } else { &h.from }) {
                        person.execute(params![address, name, sent, !sent, m.date])?;
                    }
                }
            }
        }
        step.commit()
    }

    pub fn people(&self) -> Result<People> {
        let mut all = self.0.prepare("SELECT address, name, sent, received, last FROM people")?;
        let people = all.query_map([], |row| Ok(Person { address: row.get(0)?, name: row.get(1)?, sent: row.get(2)?, received: row.get(3)?, last: row.get(4)? }))?;
        Ok(People::new(people.collect::<Result<_>>()?))
    }

    /// Account, conversation, date and flags of a mail, without its labels.
    pub fn mail(&self, mail: u32) -> Result<Mail> {
        self.0.prepare_cached("SELECT id, account, thread, date, flags FROM mails WHERE id = ?")?.query_row([mail], |row| {
            Ok(Mail { id: row.get(0)?, account: row.get(1)?, thread: row.get::<_, i64>(2)?.cast_unsigned(), date: row.get(3)?, flags: row.get(4)?, labels: vec![] })
        })
    }

    /// Every mail of the conversation that `mail` is part of, oldest first, the ones in Trash and Spam too.
    pub fn conversation(&self, mail: u32) -> Result<Vec<(Mail, Head)>> {
        let mut all = self.0.prepare_cached(
            "SELECT m.id, m.account, m.thread, m.date, m.flags, h.sender, h.recipients, h.subject, h.preview, h.files
             FROM mails one JOIN mails m ON m.account = one.account AND m.thread = one.thread JOIN heads h ON h.mail = m.id
             WHERE one.id = ? ORDER BY m.date, m.id",
        )?;
        let mails = all.query_map([mail], |row| {
            let mail = Mail { id: row.get(0)?, account: row.get(1)?, thread: row.get::<_, i64>(2)?.cast_unsigned(), date: row.get(3)?, flags: row.get(4)?, labels: vec![] };
            Ok((mail, Head { from: row.get(5)?, to: row.get(6)?, subject: row.get(7)?, preview: row.get(8)?, files: row.get(9)? }))
        })?;
        mails.collect()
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
            let body = row.get_ref(5)?.as_blob_or_null()?.map(|packed| from_html(&unpack(packed))).unwrap_or_default();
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
        New { gmail, mail, head: Head { subject: subject.into(), from: if gmail < 9 { "Toko <Toko@contoh.example>" } else { "" }.into(), ..Head::default() }, body: Some(body.into()) }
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
        let talk: Vec<_> = store.conversation(2).unwrap().into_iter().map(|(mail, head)| (mail.id, head.subject)).collect();
        assert_eq!(talk, [(3, "Botol".to_string()), (2, "Stok".to_string())]);
        let people = store.people().unwrap();
        let toko = people.suggest("toko", 0, &[], 9);
        assert_eq!(toko, [&Person { address: "toko@contoh.example".into(), name: "Toko".into(), sent: 0, received: 2, last: 1007 }]);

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
