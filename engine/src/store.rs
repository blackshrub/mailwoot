//! Every mail on disk, in one SQLite file. What changes often is a narrow table of its own, so it loads and saves quickly.
use std::cell::Cell;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;

use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use rusqlite::{Connection, OptionalExtension, Result, Transaction, TransactionBehavior, params};

use crate::bits::Bits;
use crate::bring::TABLE;
use crate::invite::{self, Said};
use crate::changes::by_gmail;
use crate::cited::{Cited, cited};
use crate::message::{Message, beginning};
use crate::index::{DRAFT, FILES, GONE, INBOX, Index, LIST, Mail, SENT, SPAM, TRASH, UNREAD};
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
    /// The mail service, as a person knows it. Empty for Gmail.
    pub service: String,
}

impl Account {
    pub fn service(&self) -> &str {
        if self.service.is_empty() { "Gmail" } else { &self.service }
    }
}

#[derive(Clone, Debug)]
pub struct New {
    /// The number that Gmail gives a mail for good, within its account.
    pub gmail: u64,
    pub mail: Mail,
    /// The last change of this mail that Gmail had counted when it was fetched.
    pub history: u64,
    pub head: Head,
    /// Always HTML. A plain text is made into HTML when it comes in.
    pub body: Option<String>,
    /// How to leave the list that it came from, as `leave::kept` gives it.
    pub leave: String,
    /// What it has for a calendar, as `invite::read` takes it, or the name under which Gmail keeps that.
    pub event: (String, String),
    /// The mail service found that it does not come from the place that its sender names.
    pub unproven: bool,
    /// The mail service did not check that.
    pub unchecked: bool,
    /// The bytes of each file that its head names, in the same order.
    pub sizes: Vec<u32>,
    /// Where answers go, if that is somewhere else than to the sender.
    pub reply: String,
}

pub struct Store(pub(crate) Connection);

thread_local! {
    static STOP: Cell<u32> = const { Cell::new(u32::MAX) };
}

/// For trials: the thread's store fails right after so many more steps, as if the program had been killed there.
pub fn stop_after(steps: u32) {
    STOP.set(steps);
}

const TABLES: &str = "
    CREATE TABLE accounts (id INTEGER PRIMARY KEY, name TEXT NOT NULL, address TEXT NOT NULL UNIQUE, color INTEGER NOT NULL,
        -- Changes at Gmail are read from here on. 0 before the first contact, or when Gmail no longer knows the number.
        history INTEGER NOT NULL DEFAULT 0,
        -- Where the listing of all mails goes on. 'inbox' before it begins, NULL when it is done, 'compare' when everything has to be compared, and
        -- 'compare files' when the old mails that have files are listed after that.
        listing TEXT,
        -- When all mails and labels are compared with Gmail the next time, in milliseconds since 1970.
        checked INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE mails (
        -- A number is never used again, because the lists and the word index know mails by it.
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        account INTEGER NOT NULL,
        gmail INTEGER NOT NULL,
        thread INTEGER NOT NULL,
        date INTEGER NOT NULL,
        flags INTEGER NOT NULL,
        labels BLOB NOT NULL,
        history INTEGER NOT NULL DEFAULT 0,
        UNIQUE (account, gmail)
    );
    CREATE INDEX conversations ON mails (account, thread);
    CREATE TABLE heads (
        mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE,
        sender TEXT NOT NULL, recipients TEXT NOT NULL, subject TEXT NOT NULL, preview TEXT NOT NULL, files TEXT NOT NULL
    );
    CREATE TABLE bodies (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE, packed BLOB NOT NULL);
    -- The person's own labels and Gmail's categories. What has a bit in `flags` is not in here.
    CREATE TABLE labels (id INTEGER PRIMARY KEY, account INTEGER NOT NULL, gmail TEXT NOT NULL, name TEXT NOT NULL, UNIQUE (account, gmail));
    -- Mails at Gmail that are not here yet, or have to be looked at again. The lowest rank comes first.
    CREATE TABLE unfetched (account INTEGER NOT NULL, gmail INTEGER NOT NULL, rank INTEGER NOT NULL, PRIMARY KEY (account, gmail)) WITHOUT ROWID;
    CREATE INDEX next_fetch ON unfetched (account, rank);
    -- What the person changed and Gmail has not confirmed. `mails` already shows it, `server` is what Gmail had, NULL when that is unsure.
    CREATE TABLE changes (
        mail INTEGER NOT NULL REFERENCES mails (id) ON DELETE CASCADE,
        label TEXT NOT NULL,
        want INTEGER NOT NULL,
        server INTEGER,
        done INTEGER NOT NULL DEFAULT 0,
        -- When the last call about it ended, 0 before there was one, and whether its answer got lost.
        at INTEGER NOT NULL DEFAULT 0,
        lost INTEGER NOT NULL DEFAULT 0,
        -- Until when a call without an answer may still switch the label on or off. 0 again once the changes after that time are read.
        late_on INTEGER NOT NULL DEFAULT 0,
        late_off INTEGER NOT NULL DEFAULT 0,
        tries INTEGER NOT NULL DEFAULT 0,
        -- An earlier call about the same label may still show at Gmail, and look as if this one was carried out.
        again INTEGER NOT NULL DEFAULT 0,
        number INTEGER NOT NULL,
        PRIMARY KEY (mail, label)
    ) WITHOUT ROWID;
    -- Mails to send. See outbox.rs for the steps.
    CREATE TABLE outbox (
        -- Never used again either, or taking one mail back could take back another.
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        account INTEGER NOT NULL,
        after INTEGER NOT NULL,
        marker TEXT NOT NULL,
        raw BLOB NOT NULL,
        thread TEXT NOT NULL,
        draft TEXT NOT NULL DEFAULT '',
        step INTEGER NOT NULL DEFAULT 0,
        at INTEGER NOT NULL DEFAULT 0,
        first INTEGER NOT NULL DEFAULT 0,
        untidy INTEGER NOT NULL DEFAULT 0,
        trouble TEXT NOT NULL DEFAULT '',
        wish INTEGER NOT NULL DEFAULT 0,
        version INTEGER NOT NULL DEFAULT 1,
        known INTEGER NOT NULL DEFAULT 0,
        remind INTEGER NOT NULL DEFAULT 0
    );
    -- Whom the person deals with, counted when a mail comes in.
    CREATE TABLE people (address TEXT PRIMARY KEY, name TEXT NOT NULL, sent INTEGER NOT NULL, received INTEGER NOT NULL, last INTEGER NOT NULL) WITHOUT ROWID;
    -- When a mail that was put off comes back, or one that waits for an answer, in seconds since 1970. It counts for as long as the mail has the flag.
    CREATE TABLE later (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE, until INTEGER NOT NULL);
    -- Mails that just went out and are not among `mails` yet. The person wants to be told at this time if nobody has answered.
    CREATE TABLE wait (account INTEGER NOT NULL, gmail INTEGER NOT NULL, until INTEGER NOT NULL, PRIMARY KEY (account, gmail)) WITHOUT ROWID;
    -- How to leave the list that a mail came from.
    CREATE TABLE leave (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE, how TEXT NOT NULL);
    -- Invitations to a meeting, and what the person has said to them, a place in `SAID`. While the calendar is not here, `at` is its name at Gmail.
    CREATE TABLE events (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE, calendar TEXT NOT NULL, at TEXT NOT NULL, said INTEGER NOT NULL DEFAULT 0);
    CREATE INDEX absent ON events (mail) WHERE calendar = '';
    -- Mails that do not come from the place that their sender names, as the mail service found.
    CREATE TABLE unproven (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE);
    -- Mails whose words are not safely in the word index yet.
    CREATE TABLE unread_words (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE);
    PRAGMA user_version = 7;";

/// From the first version to the second: mails that are still being written.
const DRAFTS: &str = "ALTER TABLE outbox ADD COLUMN wish INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE outbox ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
    ALTER TABLE outbox ADD COLUMN known INTEGER NOT NULL DEFAULT 0;
    PRAGMA user_version = 2;";

/// To the third: putting mail off, and leaving lists.
const LATER: &str = "CREATE TABLE later (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE, until INTEGER NOT NULL);
    CREATE TABLE leave (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE, how TEXT NOT NULL);
    PRAGMA user_version = 3;";

/// To the fourth: senders that could not be confirmed.
const UNPROVEN: &str = "CREATE TABLE unproven (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE);
    PRAGMA user_version = 4;";

/// To the fifth: a flag on what came through a list. 2048 is `LIST`, and 16 is `SENT`.
const LISTS: &str = "UPDATE mails SET flags = flags | 2048 WHERE flags & 16 = 0 AND id IN (SELECT mail FROM leave);
    PRAGMA user_version = 5;";

/// To the sixth: waiting for an answer.
const WAITING: &str = "ALTER TABLE outbox ADD COLUMN remind INTEGER NOT NULL DEFAULT 0;
    CREATE TABLE wait (account INTEGER NOT NULL, gmail INTEGER NOT NULL, until INTEGER NOT NULL, PRIMARY KEY (account, gmail)) WITHOUT ROWID;
    PRAGMA user_version = 6;";

/// To the seventh: invitations. The ones that are here already are looked for where a mail brought a file for calendars.
const EVENTS: &str = "CREATE TABLE events (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE, calendar TEXT NOT NULL, at TEXT NOT NULL, said INTEGER NOT NULL DEFAULT 0);
    CREATE INDEX absent ON events (mail) WHERE calendar = '';
    INSERT INTO events SELECT mail, '', '', 0 FROM heads WHERE files LIKE '%.ics%';
    PRAGMA user_version = 7;";

/// To the ninth, after the one in bring.rs: whole conversations at once. `thread` is the conversation, 0 when it is not known or the mail has to be
/// fetched without the others. The list of what is still to come is read again, because it names the conversations.
const TALKS: &str = "ALTER TABLE unfetched ADD COLUMN thread INTEGER NOT NULL DEFAULT 0;
    CREATE INDEX talks ON unfetched (account, thread);
    UPDATE accounts SET listing = '' WHERE ifnull(listing, '') != 'compare' AND id IN (SELECT account FROM unfetched);
    PRAGMA user_version = 9;";

/// To the tenth: old mail comes without its text. `files` says that a mail has some, whose names only the whole mail tells.
const HEADS: &str = "ALTER TABLE unfetched ADD COLUMN files INTEGER NOT NULL DEFAULT 0;
    UPDATE accounts SET listing = '' WHERE ifnull(listing, '') != 'compare' AND id IN (SELECT account FROM unfetched);
    PRAGMA user_version = 10;";

/// To the eleventh: old mail whose row says nothing of its text comes whole once, after everything else and the newest first. 2305843009213693952
/// is `LAST`. What is here with its text gets its first words from that, before this.
const BLANK: &str = "INSERT OR IGNORE INTO unfetched (account, gmail, rank, thread, files)
        SELECT account, gmail, 2305843009213693952 + 4294967295 - date, thread, 0 FROM mails JOIN heads ON mail = id
        WHERE preview = '' AND NOT EXISTS (SELECT 1 FROM bodies WHERE bodies.mail = id);
    PRAGMA user_version = 11;";

/// To the twelfth: how large the files of a mail are. Of mail that is here already Gmail tells it when the person opens it.
const SIZES: &str = "CREATE TABLE IF NOT EXISTS sizes (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE, sizes BLOB NOT NULL);
    PRAGMA user_version = 12;";

/// To the thirteenth: accounts of other services than Gmail, some of which do not check who sent a mail.
const SERVICES: &str = "ALTER TABLE accounts ADD COLUMN service TEXT NOT NULL DEFAULT '';
    ALTER TABLE unproven ADD COLUMN checked INTEGER NOT NULL DEFAULT 1;
    PRAGMA user_version = 13;";

/// To the fourteenth: where answers to a mail go, if not to its sender.
const REPLIES: &str = "CREATE TABLE IF NOT EXISTS replies (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE, address TEXT NOT NULL);
    PRAGMA user_version = 14;";

/// To the fifteenth: what the files of a mail say, and the mails whose files nobody has read yet.
const INSIDES: &str = "CREATE TABLE IF NOT EXISTS insides (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE, packed BLOB NOT NULL);
    CREATE TABLE IF NOT EXISTS unopened (mail INTEGER PRIMARY KEY REFERENCES mails (id) ON DELETE CASCADE);
    INSERT OR IGNORE INTO unopened SELECT mail FROM bodies JOIN heads USING (mail) JOIN mails ON id = mail WHERE files != '' AND flags & 32 = 0;
    PRAGMA user_version = 15;";

/// Between the name of a file and its words, and after them.
const APART: char = '\0';

/// The text of a mail stays on this Mac for so long, in seconds. Older mail is listed and can be searched like any other, and its text is fetched
/// when somebody opens it, because nobody wants their disk full of mail that they no longer read.
pub const RECENT: u32 = 90 * 86_400;

/// Whether the text of such a mail belongs on this Mac.
pub(crate) fn stays(mail: &Mail, now: i64) -> bool {
    mail.flags & DRAFT != 0 || i64::from(mail.date) + i64::from(RECENT) > now / 1000
}

/// As a number in the store.
const SAID: [Said; 4] = [Said::Nothing, Said::Yes, Said::Maybe, Said::No];

/// The law of the United States gives a sender ten working days to take somebody off a list. Who writes after that did not do it.
pub const PATIENCE: u32 = 14 * 86_400;

/// Somebody whose mail the person can unsubscribe from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sender {
    pub name: String,
    pub address: String,
    /// The newest mail, and when it came.
    pub mail: u32,
    pub last: u32,
    /// The accounts that get its mail, and of each one that has not left yet the newest mail.
    pub accounts: Vec<u16>,
    pub newest: Vec<u32>,
    /// What lies in the Inbox, and what is unread there and elsewhere.
    pub inbox: Vec<u32>,
    pub unread: Vec<u32>,
    /// So many came lately, and so many of these were read.
    pub lately: u32,
    pub read: u32,
    /// When the person asked it to stop, or 0, and what came although it had time enough to do so.
    pub left: u32,
    pub still: u32,
    /// It seems to be a false one. The store cannot know that, so whoever asks fills it in.
    pub fake: bool,
}

/// To the sixteenth: which mail at Gmail the draft of a mail in the outbox is.
const POSTS: &str = "ALTER TABLE outbox ADD COLUMN mail INTEGER NOT NULL DEFAULT 0;
    PRAGMA user_version = 16;";

/// Mails that a search found are fetched after new mail, which has far lower ranks, and before all others.
pub(crate) const WANTED: i64 = 1_000_000;

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path)?;
        let version = db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?;
        if version == 0 {
            // Room that is no longer needed goes back to the disk. On a store that is already here this line would write to it, each time that
            // any part of the app opens it.
            db.execute_batch("PRAGMA auto_vacuum = INCREMENTAL;")?;
        }
        db.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON; PRAGMA mmap_size = 268435456;")?;
        // The steps from each version to the next one.
        let steps = [TABLES, DRAFTS, LATER, UNPROVEN, LISTS, WAITING, EVENTS, TABLE, TALKS, HEADS, BLANK, SIZES, SERVICES, REPLIES, INSIDES, POSTS];
        match version {
            // What the first one makes has all up to the seventh.
            0 => db.execute_batch(&format!("BEGIN; {TABLES} {TABLE} {TALKS} {HEADS} {BLANK} {SIZES} {SERVICES} {REPLIES} {INSIDES} {POSTS} COMMIT;"))?,
            old @ 1..16 => {
                let mut store = Self(db);
                store.begin_rows()?;
                store.0.execute_batch(&format!("BEGIN; {} COMMIT;", steps[old as usize..].concat()))?;
                return Ok(store);
            }
            16 => {}
            newer => return Err(rusqlite::Error::IntegralValueOutOfRange(0, newer)),
        }
        Ok(Self(db))
    }

    /// Takes the first words of a mail from its text where its row has none.
    fn begin_rows(&mut self) -> Result<()> {
        self.step(|step| {
            let blank = step.prepare("SELECT mail FROM heads JOIN bodies USING (mail) WHERE preview = ''")?.query_map([], |row| row.get(0))?.collect::<Result<Vec<u32>>>()?;
            let (mut text, mut head) = (step.prepare("SELECT packed FROM bodies WHERE mail = ?")?, step.prepare("UPDATE heads SET preview = ? WHERE mail = ?")?);
            for mail in blank {
                let begins = text.query_row([mail], |row| Ok(beginning(&unpack(row.get_ref(0)?.as_blob()?))))?;
                head.execute(params![begins, mail])?;
            }
            Ok(())
        })
    }

    /// How many mails of all accounts are still to be fetched, how many are here, and whether Gmail has yet to name more of them. Mails of which
    /// only the text is still to come count as here.
    pub fn progress(&self) -> Result<(u64, u64, bool)> {
        let left = self.0.prepare_cached("SELECT count(*) FROM unfetched WHERE rank < ?")?.query_row([crate::sync::TEXT], |row| row.get::<_, i64>(0))?;
        let listing = self.0.prepare_cached("SELECT EXISTS (SELECT 1 FROM accounts WHERE listing IS NOT NULL)")?.query_row([], |row| row.get(0))?;
        let here = if left > 0 || listing { self.0.prepare_cached("SELECT count(*) FROM mails")?.query_row([], |row| row.get::<_, i64>(0))? } else { 0 };
        Ok((left.cast_unsigned(), here.cast_unsigned(), listing))
    }

    /// How many rows were written so far. The same number again means that nothing changed.
    pub fn writes(&self) -> u64 {
        self.0.total_changes()
    }

    pub fn accounts(&self) -> Result<Vec<Account>> {
        let mut all = self.0.prepare("SELECT id, name, address, color, service FROM accounts ORDER BY id")?;
        let accounts = all.query_map([], |row| Ok(Account { id: row.get(0)?, name: row.get(1)?, address: row.get(2)?, color: row.get(3)?, service: row.get(4)? }))?;
        accounts.collect()
    }

    pub fn add_account(&self, account: &Account) -> Result<()> {
        self.0.execute("INSERT INTO accounts (id, name, address, color, service) VALUES (?, ?, ?, ?, ?)", params![account.id, account.name, account.address, account.color, account.service]).map(|_| ())
    }

    /// The account has another way to its mail now.
    pub fn set_service(&self, account: u16, service: &str) -> Result<()> {
        self.0.execute("UPDATE accounts SET service = ? WHERE id = ?", params![service, account]).map(drop)
    }

    /// Takes an account and all its mail off this Mac. Gives the mails that went, or nothing at all when some mail of it has not reached Gmail yet.
    /// The word index has their words until `Words::clean`.
    pub fn forget(&mut self, account: u16) -> Result<Option<Vec<u32>>> {
        self.step(|step| {
            if step.query_row("SELECT EXISTS (SELECT 1 FROM outbox WHERE account = ?)", [account], |row| row.get(0))? {
                return Ok(None);
            }
            let gone = step.prepare("SELECT id FROM mails WHERE account = ?")?.query_map([account], |row| row.get(0))?.collect::<Result<_>>()?;
            for from in ["mails WHERE account", "unfetched WHERE account", "labels WHERE account", "accounts WHERE id"] {
                step.execute(&format!("DELETE FROM {from} = ?"), [account])?;
            }
            Ok(Some(gone))
        })
    }

    /// The number that the next mail gets. All others are lower.
    pub fn next(&self) -> Result<u32> {
        self.0.query_row("SELECT ifnull(max(id), -1) + 1 FROM mails", [], |row| row.get(0))
    }

    /// The mails that are here, and the lowest number that no mail ever had. That can be higher than `next`, when the latest mails are gone again.
    pub fn known(&self) -> Result<(Bits, u32)> {
        let next = self.0.query_row("SELECT ifnull(max(seq), -1) + 1 FROM sqlite_sequence WHERE name = 'mails'", [], |row| row.get(0))?;
        let mut here = Bits::new(next as usize);
        let mut mails = self.0.prepare("SELECT id FROM mails")?;
        let mut rows = mails.query([])?;
        while let Some(row) = rows.next()? {
            here.set(row.get(0)?);
        }
        Ok((here, next))
    }

    /// Whether nothing waits here that a mail service does not know yet: no mail that was written, and nothing that was done with one.
    pub fn is_settled(&self) -> Result<bool> {
        self.0.query_row("SELECT NOT EXISTS (SELECT 1 FROM outbox) AND NOT EXISTS (SELECT 1 FROM changes WHERE done = 0)", [], |row| row.get(0))
    }

    /// The person's own labels of one account, by name: number, Gmail's name for it, and the name.
    pub fn labels(&self, account: u16) -> Result<Vec<(u32, String, String)>> {
        let mut all = self.0.prepare_cached("SELECT id, gmail, name FROM labels WHERE account = ? AND gmail LIKE 'Label!_%' ESCAPE '!' AND name != '' ORDER BY name COLLATE NOCASE")?;
        all.query_map([account], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?.collect()
    }

    /// The number that stands for a label of Gmail itself, such as `IMPORTANT`.
    pub fn label(&self, account: u16, gmail: &str) -> Result<Option<u32>> {
        self.0.prepare_cached("SELECT id FROM labels WHERE account = ? AND gmail = ?")?.query_row(params![account, gmail], |row| row.get(0)).optional()
    }

    /// The numbers of the labels on a mail.
    pub fn labels_of(&self, mail: u32) -> Result<Vec<u32>> {
        self.0.prepare_cached("SELECT labels FROM mails WHERE id = ?")?.query_row([mail], |row| Ok(numbers(row.get_ref(0)?.as_blob()?)))
    }

    /// How to leave the list that a mail came from. Empty when it does not say.
    pub fn leave(&self, mail: u32) -> Result<String> {
        self.0.prepare_cached("SELECT how FROM leave WHERE mail = ?")?.query_row([mail], |row| row.get(0)).optional().map(Option::unwrap_or_default)
    }

    /// Every mail in the lists. `apart` gives each a line of its own, not one to a conversation.
    pub fn load(&self, apart: bool) -> Result<Index> {
        let mut index = Index::new(apart);
        let mut all = self.0.prepare("SELECT id, account, thread, date, flags, labels FROM mails")?;
        let mut rows = all.query([])?;
        while let Some(row) = rows.next()? {
            let labels = numbers(row.get_ref(5)?.as_blob()?);
            let thread = row.get::<_, i64>(2)?.cast_unsigned();
            index.put(&Mail { id: row.get(0)?, account: row.get(1)?, thread, date: row.get(3)?, flags: row.get(4)?, labels });
        }
        Ok(index)
    }

    /// Adds mails in one step: either all of them are kept, or none. A mail that is there already stays as it is. Sets each `id`.
    pub fn add(&mut self, mails: &mut [New]) -> Result<()> {
        self.step(|step| mails.iter_mut().try_for_each(|new| add(step, new).map(|_| ())))
    }

    /// Everything that `run` writes is kept together, or nothing of it.
    pub(crate) fn step<T>(&mut self, run: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        // It takes its turn to write at the start. One that first reads and then wants to write fails at once when somebody else wrote in between.
        let step = self.0.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let out = run(&step)?;
        step.commit()?;
        match STOP.get() {
            u32::MAX => {}
            0 => return Err(rusqlite::Error::InvalidQuery),
            left => STOP.set(left - 1),
        }
        Ok(out)
    }

    pub fn people(&self) -> Result<People> {
        let mut all = self.0.prepare("SELECT address, name, sent, received, last FROM people")?;
        let people = all.query_map([], |row| Ok(Person { address: row.get(0)?, name: row.get(1)?, sent: row.get(2)?, received: row.get(3)?, last: row.get(4)? }))?;
        Ok(People::new(people.collect::<Result<_>>()?))
    }

    /// Account, conversation, date and flags of a mail, without its labels.
    /// Whom the person wrote to and who writes to them, for `doubt::Known`.
    pub fn friends(&self) -> Result<Vec<Person>> {
        let mut all = self.0.prepare("SELECT address, name, sent, received, last FROM people WHERE sent > 0 OR received > 2")?;
        all.query_map([], |row| Ok(Person { address: row.get(0)?, name: row.get(1)?, sent: row.get(2)?, received: row.get(3)?, last: row.get(4)? }))?.collect()
    }

    /// Everybody whose mail the person can unsubscribe from, with whoever writes most since `since` at the front. `left` names who was asked to
    /// stop: their address, the account, and when that was.
    pub fn senders(&self, since: u32, left: &[(String, u16, u32)]) -> Result<Vec<Sender>> {
        let mut all = self.0.prepare("SELECT id, account, date, flags, sender FROM mails JOIN heads ON heads.mail = id WHERE flags & ? = ? ORDER BY date DESC")?;
        let mut rows = all.query([LIST | SPAM | GONE | SENT, LIST])?;
        let (mut known, mut senders) = (HashMap::<String, usize>::new(), Vec::<Sender>::new());
        while let Some(row) = rows.next()? {
            let (mail, account, date, flags): (u32, u16, u32, u16) = (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
            let Some((name, address)) = addresses(row.get_ref(4)?.as_str()?).into_iter().next() else { continue };
            let address = address.to_lowercase();
            let n = *known.entry(address.clone()).or_insert_with(|| {
                senders.push(Sender { name, address, mail, last: date, ..Sender::default() });
                senders.len() - 1
            });
            let one = &mut senders[n];
            let asked = left.iter().find(|(who, own, _)| *own == account && *who == one.address).map(|(.., when)| *when);
            if !one.accounts.contains(&account) {
                one.accounts.push(account);
                match asked {
                    Some(when) => one.left = one.left.max(when),
                    None => one.newest.push(mail),
                }
            }
            if flags & (INBOX | TRASH) == INBOX {
                one.inbox.push(mail);
            }
            if flags & (UNREAD | TRASH) == UNREAD {
                one.unread.push(mail);
            }
            if date >= since {
                one.lately += 1;
                one.read += u32::from(flags & UNREAD == 0);
            }
            one.still += u32::from(asked.is_some_and(|when| date > when.saturating_add(PATIENCE)));
        }
        senders.sort_by_key(|one| (std::cmp::Reverse(one.lately), std::cmp::Reverse(one.last)));
        Ok(senders)
    }

    /// What a mail has for a calendar, and what the person has said to it here. The calendar is empty while it is not on this Mac.
    pub fn event(&self, mail: u32) -> Option<(String, Said)> {
        let mut event = self.0.prepare_cached("SELECT calendar, said FROM events WHERE mail = ?").ok()?;
        let (calendar, said): (_, u8) = event.query_row([mail], |row| Ok((row.get(0)?, row.get(1)?))).ok()?;
        Some((calendar, *SAID.get(usize::from(said))?))
    }

    /// Mails since this time whose calendar is still at Gmail.
    pub(crate) fn absent(&self, since: u32) -> Result<Vec<u32>> {
        self.0.prepare_cached("SELECT mail FROM events JOIN mails ON id = mail WHERE calendar = '' AND date > ? ORDER BY mail DESC LIMIT 100")?.query_map([since], |row| row.get(0))?.collect()
    }

    /// The name of the calendar of this mail at Gmail, which may be unknown, if it is not here yet.
    pub(crate) fn event_at(&self, mail: u32) -> Result<Option<String>> {
        self.0.prepare_cached("SELECT at FROM events WHERE mail = ? AND calendar = ''")?.query_row([mail], |row| row.get(0)).optional()
    }

    /// The calendar of this mail came, or its name at Gmail is another one. Without either it has none.
    pub(crate) fn set_event(&mut self, mail: u32, calendar: &str, at: &str) -> Result<()> {
        let calendar = Some(calendar).filter(|text| invite::read(text).is_some()).unwrap_or_default();
        self.step(|step| if calendar.is_empty() && at.is_empty() {
            step.execute("DELETE FROM events WHERE mail = ?", [mail]).map(|_| ())
        } else {
            step.execute("UPDATE events SET calendar = ?, at = ? WHERE mail = ?", params![calendar, at, mail]).map(|_| ())
        })
    }

    /// The name is not good any more. The mail itself will say the new one.
    pub(crate) fn forget_event_at(&mut self, mail: u32) -> Result<()> {
        self.step(|step| step.execute("UPDATE events SET at = '' WHERE mail = ?", [mail]).map(|_| ()))
    }

    /// The person answers an invitation, or takes that back.
    pub fn said(&mut self, mail: u32, said: Said) -> Result<()> {
        let said = SAID.iter().position(|one| *one == said).unwrap_or(0) as u8;
        self.step(|step| step.prepare_cached("UPDATE events SET said = ? WHERE mail = ?")?.execute(params![said, mail]).map(|_| ()))
    }

    /// Until when the person waits for an answer to this mail.
    pub fn waits(&self, mail: u32) -> Option<u32> {
        let mut until = self.0.prepare_cached("SELECT until FROM later JOIN mails ON id = mail WHERE mail = ? AND flags & 4096").ok()?;
        until.query_row([mail], |row| row.get(0)).ok()
    }

    pub fn is_unproven(&self, mail: u32) -> bool {
        self.0.prepare_cached("SELECT 1 FROM unproven WHERE mail = ? AND checked").and_then(|mut find| find.exists([mail])).unwrap_or(false)
    }

    /// Whether the mail service checked that a mail comes from the place that its sender names, and found nothing against it.
    pub fn is_checked(&self, mail: u32) -> bool {
        self.0.prepare_cached("SELECT 1 FROM unproven WHERE mail = ?").and_then(|mut find| find.exists([mail])).is_ok_and(|not| !not)
    }

    pub fn mail(&self, mail: u32) -> Result<Mail> {
        self.0.prepare_cached("SELECT id, account, thread, date, flags FROM mails WHERE id = ?")?.query_row([mail], |row| {
            Ok(Mail { id: row.get(0)?, account: row.get(1)?, thread: row.get::<_, i64>(2)?.cast_unsigned(), date: row.get(3)?, flags: row.get(4)?, labels: vec![] })
        })
    }

    /// The numbers at Gmail of all mails of an account that are here, with their own.
    pub fn gmails(&self, account: u16) -> Result<HashMap<u64, u32>> {
        let mut all = self.0.prepare_cached("SELECT gmail, id FROM mails WHERE account = ?")?;
        all.query_map([account], |row| Ok((row.get::<_, i64>(0)?.cast_unsigned(), row.get(1)?)))?.collect()
    }

    /// The account of a mail and its number at Gmail.
    pub fn gmail(&self, mail: u32) -> Result<(u16, u64)> {
        self.0.prepare_cached("SELECT account, gmail FROM mails WHERE id = ?")?.query_row([mail], |row| Ok((row.get(0)?, row.get::<_, i64>(1)?.cast_unsigned())))
    }

    /// Fetches these mails, which a search at Gmail found, before the ones that nobody asks for. Gives how many are not here yet.
    pub(crate) fn want(&mut self, account: u16, found: &[u64], after: usize) -> Result<usize> {
        self.step(|step| {
            let mut new = 0;
            for (n, gmail) in found.iter().enumerate() {
                new += step
                    .prepare_cached(
                        "INSERT INTO unfetched SELECT ?1, ?2, ?3, 0, 0 WHERE NOT EXISTS (SELECT 1 FROM mails WHERE account = ?1 AND gmail = ?2)
                         ON CONFLICT DO UPDATE SET rank = min(rank, excluded.rank)",
                    )?
                    .execute(params![account, gmail.cast_signed(), (after + n) as i64 - WANTED])?;
            }
            Ok(new)
        })
    }

    /// Nobody waits any longer for what an earlier search found.
    pub(crate) fn calm(&mut self) -> Result<()> {
        self.0.prepare_cached("UPDATE unfetched SET rank = 0 WHERE rank BETWEEN ? AND -1")?.execute([-WANTED]).map(|_| ())
    }

    /// Every mail of the conversation that `mail` is part of, oldest first, the ones in Trash and Spam too.
    pub fn conversation(&self, mail: u32) -> Result<Vec<(Mail, Head)>> {
        let mut all = self.0.prepare_cached(
            "SELECT m.id, m.account, m.thread, m.date, m.flags, h.sender, h.recipients, h.subject, h.preview, h.files
             FROM mails one JOIN mails m ON m.account = one.account AND m.thread = one.thread JOIN heads h ON h.mail = m.id
             WHERE one.id = ? AND m.flags & 32768 = 0 ORDER BY m.date, m.id",
        )?;
        let mails = all.query_map([mail], |row| {
            let mail = Mail { id: row.get(0)?, account: row.get(1)?, thread: row.get::<_, i64>(2)?.cast_unsigned(), date: row.get(3)?, flags: row.get(4)?, labels: vec![] };
            Ok((mail, Head { from: row.get(5)?, to: row.get(6)?, subject: row.get(7)?, preview: row.get(8)?, files: row.get(9)? }))
        })?;
        mails.collect()
    }

    /// How large each file of a mail is, in the order of their names. Empty when Gmail has not told it yet.
    pub fn sizes(&self, mail: u32) -> Result<Vec<u32>> {
        let sizes = self.0.prepare_cached("SELECT sizes FROM sizes WHERE mail = ?")?.query_row([mail], |row| Ok(numbers(row.get_ref(0)?.as_blob()?))).optional()?;
        Ok(sizes.unwrap_or_default())
    }

    /// Where answers to this mail go, if not to its sender.
    pub fn reply(&self, mail: u32) -> Result<String> {
        Ok(self.0.prepare_cached("SELECT address FROM replies WHERE mail = ?")?.query_row([mail], |row| row.get(0)).optional()?.unwrap_or_default())
    }

    pub fn head(&self, mail: u32) -> Result<Head> {
        self.0.prepare_cached("SELECT sender, recipients, subject, preview, files FROM heads WHERE mail = ?")?.query_row([mail], |row| {
            Ok(Head { from: row.get(0)?, to: row.get(1)?, subject: row.get(2)?, preview: row.get(3)?, files: row.get(4)? })
        })
    }

    pub fn body(&self, mail: u32) -> Result<Option<String>> {
        self.0.prepare_cached("SELECT packed FROM bodies WHERE mail = ?")?.query_row([mail], |row| Ok(unpack(row.get_ref(0)?.as_blob()?))).optional()
    }

    pub fn has_text(&self, mail: u32) -> bool {
        self.0.prepare_cached("SELECT EXISTS (SELECT 1 FROM bodies WHERE mail = ?)").and_then(|mut one| one.query_row([mail], |row| row.get(0))).unwrap_or(false)
    }

    /// Keeps the text of a mail that somebody opened, if only its head was here. Gives the number of the mail in that case.
    pub fn complete(&mut self, account: u16, gmail: u64, message: &Message) -> Result<Option<u32>> {
        self.step(|step| {
            let Some(old) = by_gmail(step, account, gmail)? else { return Ok(None) };
            let Some(new) = message.read(account, old.mail.flags & !FILES, vec![]) else { return Ok(None) };
            step.prepare_cached("DELETE FROM unfetched WHERE account = ? AND gmail = ? AND rank >= ?")?.execute(params![account, gmail.cast_signed(), crate::sync::TEXT])?;
            Ok(fill(step, old.mail.id, &new)?.then_some(old.mail.id))
        })
    }

    /// Drops the text of old mail, which Gmail keeps. Looks at `count` texts after the mail `after` and says whether there are more. A text
    /// that the word index has not read yet stays until then.
    pub fn trim(&mut self, now: i64, after: &mut u32, count: usize) -> Result<bool> {
        let from = *after;
        *after = self.step(|step| {
            let seen = step.prepare_cached("SELECT mail FROM bodies WHERE mail > ? ORDER BY mail LIMIT ?")?.query_map(params![from, count as i64], |row| row.get(0))?.collect::<Result<Vec<u32>>>()?;
            // After the last text comes nothing but what files say.
            let last = seen.get(count - 1).copied().unwrap_or(u32::MAX);
            for (table, drafts) in [("bodies", DRAFT), ("insides", 0), ("unopened", 0)] {
                step.prepare_cached(&format!(
                    "DELETE FROM {table} WHERE mail > ?1 AND mail <= ?2 AND mail IN (SELECT id FROM mails WHERE id > ?1 AND id <= ?2 AND date + ?3 <= ?4 AND flags & ?5 = 0)
                     AND NOT EXISTS (SELECT 1 FROM unread_words w WHERE w.mail = {table}.mail)",
                ))?.execute(params![from, last, RECENT, now / 1000, drafts])?;
            }
            Ok(if seen.len() < count { u32::MAX } else { last })
        })?;
        Ok(*after != u32::MAX)
    }

    /// Gives room that nothing uses back to the disk. An older store has to be written anew for that once, which takes a moment and is only done
    /// when `whole` says so. Without room for it on the disk everything stays as it is.
    pub fn shrink(&self, whole: bool) -> Result<()> {
        let number = |name: &str| self.0.pragma_query_value(None, name, |row| row.get::<_, i64>(0));
        let (free, all) = (number("freelist_count")?, number("page_count")?);
        if number("auto_vacuum")? == 2 {
            let mut some = self.0.prepare("PRAGMA incremental_vacuum")?;
            let mut rows = some.query([])?;
            while rows.next()?.is_some() {}
        } else if whole && free > 4_096 && free * 5 > all {
            let _ = self.0.execute_batch("PRAGMA auto_vacuum = INCREMENTAL; VACUUM;");
        } else {
            return Ok(());
        }
        // The file only gets shorter once everything is in it. While somebody reads, that comes by itself a little later.
        let _ = self.0.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        Ok(())
    }

    /// Hands up to `count` mails that are waiting to the word index and says how many there were.
    pub fn feed(&self, words: &Words, after: &mut u32, count: usize) -> Result<usize> {
        let mut waiting = self.0.prepare_cached("SELECT mail FROM unread_words WHERE mail > ? ORDER BY mail LIMIT ?")?;
        let mut rows = waiting.query(params![*after, count as i64])?;
        let mut done = 0;
        while let Some(row) = rows.next()? {
            *after = row.get(0)?;
            let texts = [self.read(*after, false)?, self.read(*after, true)?].concat();
            words.add(*after, &texts.iter().map(|(part, text)| (*part, text.as_str())).collect::<Vec<_>>());
            done += 1;
        }
        Ok(done)
    }

    /// The texts of a mail with the part that each belongs to: with `false` the ones of its head, with `true` what it says. Whatever a search finds,
    /// it finds in these.
    pub fn read(&self, mail: u32, body: bool) -> Result<Vec<(u8, String)>> {
        if !body {
            return self.0.prepare_cached("SELECT sender, recipients, subject, files FROM heads WHERE mail = ?")?.query_row([mail], |row| {
                Ok(vec![(words::FROM, row.get(0)?), (words::TO, row.get(1)?), (words::SUBJECT, row.get(2)?), (words::BODY, row.get(3)?)])
            });
        }
        // Old mail has only its first words here. Gmail searches the rest.
        let text = match self.body(mail)? {
            Some(html) => from_html(&html),
            None => self.0.prepare_cached("SELECT preview FROM heads WHERE mail = ?")?.query_row([mail], |row| row.get(0))?,
        };
        let mut texts = vec![(words::BODY, text)];
        texts.extend(self.words_of_files(mail)?.into_iter().map(|(_, text)| (words::BODY, text)));
        Ok(texts)
    }

    /// What the files of a mail say, each with its name. Files that say nothing, or that nobody has read yet, are not among them.
    pub fn words_of_files(&self, mail: u32) -> Result<Vec<(String, String)>> {
        let mut one = self.0.prepare_cached("SELECT packed FROM insides WHERE mail = ?")?;
        let all = one.query_row([mail], |row| Ok(unpack(row.get_ref(0)?.as_blob()?))).optional()?.unwrap_or_default();
        let mut parts = all.split(APART).map(String::from);
        Ok(std::iter::from_fn(|| parts.next().zip(parts.next())).collect())
    }

    /// The files in the conversation of `mail` that have the words of a search. When each mail has a row of its own only that mail counts.
    pub fn cited(&self, mail: u32, is_apart: bool, marks: &[String]) -> Result<Vec<Cited>> {
        let mut mails = self.conversation(mail)?;
        let Some(flags) = mails.iter().find(|(one, _)| one.id == mail).map(|(one, _)| one.flags) else { return Ok(vec![]) };
        mails.retain(|(one, head)| !head.files.is_empty() && if is_apart { one.id == mail } else { (one.flags ^ flags) & (TRASH | SPAM) == 0 });
        // The newest first, as on the row.
        let files = mails.into_iter().rev().map(|(one, head)| Ok((one.id, head.files, self.words_of_files(one.id)?))).collect::<Result<Vec<_>>>()?;
        Ok(cited(files, marks))
    }

    /// Keeps what the files of a mail say, or that they say nothing. Says whether there are words.
    pub(crate) fn keep_words(&mut self, mail: u32, files: &[(String, String)]) -> Result<bool> {
        let mut all = String::new();
        for (name, words) in files {
            for text in [name, words] {
                all.extend(text.chars().filter(|sign| *sign != APART));
                all.push(APART);
            }
        }
        self.step(|step| {
            step.prepare_cached("DELETE FROM unopened WHERE mail = ?")?.execute([mail])?;
            // The mail may have gone meanwhile.
            let is_here = step.prepare_cached("INSERT OR REPLACE INTO insides SELECT id, ? FROM mails WHERE id = ?")?.execute(params![pack(&all), mail])? > 0;
            if is_here && !all.is_empty() {
                step.prepare_cached("INSERT OR IGNORE INTO unread_words VALUES (?)")?.execute([mail])?;
            }
            Ok(is_here && !all.is_empty())
        })
    }

    /// The newest mail whose files nobody has read yet, with their names.
    pub(crate) fn unopened(&self, fits: impl Fn(u32, u16) -> bool) -> Result<Option<(u32, String)>> {
        let mut all = self.0.prepare_cached("SELECT mail, files, account FROM unopened JOIN mails ON id = mail JOIN heads USING (mail) WHERE flags & ? = 0 ORDER BY date DESC")?;
        let mut rows = all.query([SPAM | TRASH | GONE])?;
        while let Some(row) = rows.next()? {
            if fits(row.get(0)?, row.get(2)?) {
                return Ok(Some((row.get(0)?, row.get(1)?)));
            }
        }
        Ok(None)
    }

    /// The files of this mail are to be read, if nobody did that yet.
    pub(crate) fn open_files(&self, mail: u32) -> Result<()> {
        let mut one = self.0.prepare_cached("INSERT OR IGNORE INTO unopened SELECT mail FROM heads WHERE mail = ?1 AND files != '' AND NOT EXISTS (SELECT 1 FROM insides WHERE mail = ?1)")?;
        one.execute([mail]).map(drop)
    }

    /// The number of a mail that is here, by the one that its service gave it.
    pub fn here(&self, account: u16, gmail: u64) -> Result<Option<u32>> {
        self.0.prepare_cached("SELECT id FROM mails WHERE account = ? AND gmail = ?")?.query_row(params![account, gmail.cast_signed()], |row| row.get(0)).optional()
    }

    /// The word index starts from nothing, so all mails wait for it again.
    pub fn feed_all(&self) -> Result<()> {
        self.0.execute("INSERT OR IGNORE INTO unread_words SELECT id FROM mails", []).map(drop)
    }

    /// These mails are in the word index for good.
    pub fn fed(&mut self, mails: &[u32]) -> Result<()> {
        self.step(|step| {
            for mail in mails {
                step.prepare_cached("DELETE FROM unread_words WHERE mail = ?")?.execute([mail])?;
            }
            Ok(())
        })
    }
}

/// Adds a mail and sets its `id`. Says no when it is there already, and then changes nothing.
pub(crate) fn add(step: &Transaction, new: &mut New) -> Result<bool> {
    let (m, h) = (&mut new.mail, &new.head);
    if !new.leave.is_empty() && m.flags & SENT == 0 {
        m.flags |= LIST;
    }
    let gmail = new.gmail.cast_signed();
    // An insert that finds the mail here would still use up a number, and the lists in memory are as long as the highest number.
    if let Some(id) = step.prepare_cached("SELECT id FROM mails WHERE account = ? AND gmail = ?")?.query_row(params![m.account, gmail], |row| row.get(0)).optional()? {
        m.id = id;
        return Ok(false);
    }
    if m.flags & (DRAFT | TRASH) == DRAFT && crate::outbox::is_away(step, m.account, new.gmail)? {
        m.flags |= GONE;
    }
    let mut mail = step.prepare_cached("INSERT INTO mails (account, gmail, thread, date, flags, labels, history) VALUES (?, ?, ?, ?, ?, ?, ?)")?;
    mail.execute(params![m.account, gmail, m.thread.cast_signed(), m.date, m.flags, bytes(&m.labels), new.history.cast_signed()])?;
    m.id = u32::try_from(step.last_insert_rowid()).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(0, step.last_insert_rowid()))?;
    step.prepare_cached("INSERT INTO heads VALUES (?, ?, ?, ?, ?, ?)")?.execute(params![m.id, h.from, h.to, h.subject, h.preview, h.files])?;
    if let Some(text) = &new.body {
        step.prepare_cached("INSERT INTO bodies VALUES (?, ?)")?.execute(params![m.id, pack(text)])?;
        wait_for_files(step, m.id, h, m.flags)?;
    }
    if !new.leave.is_empty() {
        step.prepare_cached("INSERT INTO leave VALUES (?, ?)")?.execute(params![m.id, new.leave])?;
    }
    if new.event != Default::default() {
        step.prepare_cached("INSERT INTO events (mail, calendar, at) VALUES (?, ?, ?)")?.execute(params![m.id, new.event.0, new.event.1])?;
    }
    if new.unproven || new.unchecked {
        step.prepare_cached("INSERT INTO unproven VALUES (?, ?)")?.execute(params![m.id, new.unproven])?;
    }
    keep_sizes(step, m.id, &new.sizes)?;
    keep_reply(step, m.id, &new.reply)?;
    step.prepare_cached("INSERT INTO unread_words VALUES (?)")?.execute([m.id])?;
    if m.flags & (DRAFT | SPAM | TRASH) == 0 {
        let sent = m.flags & SENT != 0;
        let mut person = step.prepare_cached(
            "INSERT INTO people VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT DO UPDATE SET
             name = CASE WHEN excluded.name != '' AND (excluded.last >= last OR name = '') THEN excluded.name ELSE name END,
             sent = sent + excluded.sent, received = received + excluded.received, last = max(last, excluded.last)",
        )?;
        for (name, address) in addresses(if sent { &h.to } else { &h.from }) {
            // Whoever borrows an address does not make it better known.
            person.execute(params![address, name, sent, !sent && !new.unproven, m.date])?;
        }
    }
    Ok(true)
}

/// The text and the files of a mail that only had its head here, and its first words when Gmail did not send them with the head. Says no when all
/// of it was here.
pub(crate) fn fill(step: &Transaction, id: u32, new: &New) -> Result<bool> {
    keep_sizes(step, id, &new.sizes)?;
    // Mail that came before the store told To and Cc apart has all of them in one line.
    if new.head.to.contains('\n') {
        step.prepare_cached("UPDATE heads SET recipients = ? WHERE mail = ? AND instr(recipients, char(10)) = 0")?.execute(params![new.head.to, id])?;
        keep_reply(step, id, &new.reply)?;
    }
    let begins = !new.head.preview.is_empty() && step.prepare_cached("UPDATE heads SET preview = ? WHERE mail = ? AND preview = ''")?.execute(params![new.head.preview, id])? > 0;
    if begins {
        step.prepare_cached("INSERT OR IGNORE INTO unread_words VALUES (?)")?.execute([id])?;
    }
    let Some(text) = &new.body else {
        // Of an old mail that came whole only the names of its files stay.
        if !new.head.files.is_empty() {
            step.prepare_cached("UPDATE heads SET files = ? WHERE mail = ?")?.execute(params![new.head.files, id])?;
            step.prepare_cached("UPDATE mails SET flags = flags | ? WHERE id = ?")?.execute(params![FILES, id])?;
        }
        return Ok(begins);
    };
    if step.prepare_cached("INSERT INTO bodies VALUES (?, ?) ON CONFLICT DO NOTHING")?.execute(params![id, pack(text)])? == 0 {
        return Ok(begins);
    }
    step.prepare_cached("UPDATE heads SET files = ? WHERE mail = ?")?.execute(params![new.head.files, id])?;
    step.prepare_cached("UPDATE mails SET flags = (flags & ~?1) | ?2 WHERE id = ?3")?.execute(params![FILES, new.mail.flags & FILES, id])?;
    wait_for_files(step, id, &new.head, new.mail.flags)?;
    if new.event != Default::default() {
        step.prepare_cached("INSERT INTO events (mail, calendar, at) VALUES (?, ?, ?) ON CONFLICT DO NOTHING")?.execute(params![id, new.event.0, new.event.1])?;
    }
    step.prepare_cached("INSERT OR IGNORE INTO unread_words VALUES (?)")?.execute([id])?;
    Ok(true)
}

/// The files of a mail that came with its text are read later. What the person is still writing is not.
fn wait_for_files(step: &Transaction, id: u32, head: &Head, flags: u16) -> Result<()> {
    if !head.files.is_empty() && flags & DRAFT == 0 {
        step.prepare_cached("INSERT OR IGNORE INTO unopened VALUES (?)")?.execute([id])?;
    }
    Ok(())
}

fn keep_reply(step: &Transaction, id: u32, reply: &str) -> Result<()> {
    if !reply.is_empty() {
        step.prepare_cached("INSERT INTO replies VALUES (?, ?) ON CONFLICT DO NOTHING")?.execute(params![id, reply])?;
    }
    Ok(())
}

fn keep_sizes(step: &Transaction, id: u32, sizes: &[u32]) -> Result<()> {
    if !sizes.is_empty() {
        step.prepare_cached("INSERT OR REPLACE INTO sizes VALUES (?, ?)")?.execute(params![id, bytes(sizes)])?;
    }
    Ok(())
}

/// Label numbers as they are kept on disk, and back.
pub(crate) fn bytes(labels: &[u32]) -> Vec<u8> {
    labels.iter().flat_map(|n| n.to_le_bytes()).collect()
}

pub(crate) fn numbers(bytes: &[u8]) -> Vec<u32> {
    bytes.as_chunks().0.iter().map(|n| u32::from_le_bytes(*n)).collect()
}

pub fn pack(text: &str) -> Vec<u8> {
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
    use crate::index::Filter;

    fn new(gmail: u64, subject: &str, body: &str) -> New {
        let mail = Mail { id: 0, account: 2, thread: u64::MAX - gmail / 2, date: 1000 + (gmail % 100) as u32, flags: INBOX | UNREAD, labels: vec![4, 9] };
        New { gmail, mail, history: 0, head: Head { subject: subject.into(), from: if gmail < 9 { "Shop <Shop@mail.example>" } else { "" }.into(), ..Head::default() }, body: Some(body.into()), leave: String::new(), event: Default::default(), unproven: false, unchecked: false, sizes: vec![], reply: String::new() }
    }

    #[test]
    fn keeps_mails_and_hands_their_words_over_once() {
        let dir = std::env::temp_dir().join(format!("store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let long = "word that same ".repeat(5000);
        let mut store = Store::open(&dir.join("mail.db")).unwrap();
        let mut mails = [new(u64::MAX, "Hello", "text first"), new(7, "Stock", &long), new(6, "Glass", "")];
        store.add(&mut mails).unwrap();
        // The same mail again, as after a lost answer from the server.
        let mut again = [new(7, "Other", "other")];
        store.add(&mut again).unwrap();
        assert_eq!(again[0].mail.id, mails[1].mail.id);

        drop(store);
        let mut store = Store::open(&dir.join("mail.db")).unwrap();
        let mut index = store.load(false).unwrap();
        assert_eq!(index.place(&Filter { account: Some(2), label: Some(9), ..Filter::default() }).len(), 2);
        assert_eq!(store.head(mails[1].mail.id).unwrap().subject, "Stock");
        assert_eq!(store.body(mails[1].mail.id).unwrap().unwrap(), long);
        assert_eq!(store.body(99).unwrap(), None);
        let talk: Vec<_> = store.conversation(2).unwrap().into_iter().map(|(mail, head)| (mail.id, head.subject)).collect();
        assert_eq!(talk, [(3, "Glass".to_string()), (2, "Stock".to_string())]);
        let people = store.people().unwrap();
        let shop = people.suggest("shop", 0, &[], 9);
        assert_eq!(shop, [&Person { address: "shop@mail.example".into(), name: "Shop".into(), sent: 0, received: 2, last: 1007 }]);

        let words = Words::open(&dir.join("words")).unwrap();
        let hits = |words: &Words, word: &str| {
            let mut found = Bits::new(index.len());
            words.find(word, false, words::ANYWHERE, &mut found);
            found.count()
        };
        assert_eq!(store.feed(&words, &mut 0, 100).unwrap(), 3);
        assert_eq!((hits(&words, "same"), hits(&words, "glass"), hits(&words, "other")), (1, 1, 0));
        // Nothing was flushed, so after a crash all three come again. After the flush none do.
        assert_eq!(store.feed(&words, &mut 0, 100).unwrap(), 3);
        store.fed(&words.flush().unwrap()).unwrap();
        assert_eq!(store.feed(&words, &mut 0, 100).unwrap(), 0);
        assert!(!words.is_new());
        // Word files of an earlier version are thrown away, and everything is read again.
        for file in std::fs::read_dir(dir.join("words")).unwrap() {
            std::fs::write(file.unwrap().path(), "a list and wrd1").unwrap();
        }
        let again = Words::open(&dir.join("words")).unwrap();
        assert!(again.is_new() && std::fs::read_dir(dir.join("words")).unwrap().next().is_none());
        store.feed_all().unwrap();
        assert_eq!(store.feed(&again, &mut 0, 100).unwrap(), 3);
        store.fed(&again.flush().unwrap()).unwrap();
        assert_eq!(hits(&Words::open(&dir.join("words")).unwrap(), "same"), 1);
        // An account that goes takes its mail along, and no other. While a mail of it waits to leave, nothing goes.
        let mut other = [New { mail: Mail { account: 3, ..new(8, "Else", "kept").mail }, ..new(8, "Else", "kept") }];
        store.add(&mut other).unwrap();
        store.0.execute_batch("INSERT INTO outbox (account, after, marker, raw, thread) VALUES (2, 0, 'm', '', '')").unwrap();
        assert!(!store.is_settled().unwrap());
        assert_eq!(store.forget(2).unwrap(), None);
        store.0.execute_batch("DELETE FROM outbox").unwrap();
        assert_eq!(store.forget(2).unwrap(), Some(vec![1, 2, 3]));
        // The numbers of mails that are gone are not free again.
        let (here, next) = store.known().unwrap();
        assert!(next > 3 && !(1..=3).any(|mail| here.has(mail)), "{next}");
        assert!(store.head(2).is_err() && store.body(other[0].mail.id).unwrap().is_some());
        // Whoever borrows an address stays marked, and does not count as somebody who writes.
        let mut borrowed = [New { unproven: true, mail: Mail { account: 3, ..new(9, "", "").mail }, head: Head { from: "x@borrowed.example".into(), ..Head::default() }, ..new(9, "", "") }];
        store.add(&mut borrowed).unwrap();
        assert!(store.is_unproven(borrowed[0].mail.id) && !store.is_unproven(other[0].mail.id));
        assert!(!store.friends().unwrap().iter().any(|one| one.address == "x@borrowed.example"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tells_who_writes_through_a_list() {
        let mut store = Store::open(Path::new(":memory:")).unwrap();
        for (id, address) in [(1, "me@mail.example"), (2, "us@mail.example")] {
            store.add_account(&Account { id, name: String::new(), address: address.into(), color: 0, service: String::new() }).unwrap();
        }
        const DAY: u32 = 86_400;
        let mail = |gmail: u64, account, day: u32, flags, from: &str| {
            let mut new = new(gmail, "Offer", "x");
            (new.mail.account, new.mail.date, new.mail.flags, new.mail.thread, new.head.from) = (account, day * DAY, flags, gmail, from.into());
            new.mail.labels.clear();
            new
        };
        let mut mails = [
            mail(20, 1, 100, LIST | INBOX | UNREAD, "Shop <News@shop.example>"),
            mail(21, 2, 90, LIST | INBOX, "The Shop <news@shop.example>"),
            mail(22, 1, 80, LIST | TRASH | UNREAD, "Shop <news@shop.example>"),
            mail(23, 1, 10, LIST, "Shop <news@shop.example>"),
            mail(24, 1, 99, LIST | INBOX, "Paper <daily@paper.example>"),
            mail(25, 1, 99, INBOX, "Ana <ana@mail.example>"),
            mail(26, 1, 99, LIST | SPAM, "Prize <win@prize.example>"),
        ];
        store.add(&mut mails).unwrap();
        let id = |n: usize| mails[n].mail.id;
        let all = store.senders(50 * DAY, &[]).unwrap();
        assert_eq!(all.iter().map(|one| &*one.address).collect::<Vec<_>>(), ["news@shop.example", "daily@paper.example"]);
        let shop = &all[0];
        assert_eq!((&*shop.name, shop.mail, shop.lately, shop.read, shop.left, shop.still), ("Shop", id(0), 3, 1, 0, 0));
        assert_eq!((&shop.accounts, &shop.newest, &shop.inbox), (&vec![1, 2], &vec![id(0), id(1)], &vec![id(0), id(1)]));
        assert_eq!(shop.unread, [id(0)]);
        // One account has left. The other one still can, and what came in the first two weeks says nothing.
        let shop = |when: u32| store.senders(0, &[("news@shop.example".into(), 1, when * DAY)]).unwrap().remove(0);
        assert_eq!((shop(90).newest, shop(90).left, shop(90).still), (vec![id(1)], 90 * DAY, 0));
        assert_eq!(shop(60).still, 2);
        // Reading a mail leaves it where it is, and it stays one of a list.
        store.act(&[id(0)], crate::changes::Action::Read, 0).unwrap();
        let shop = store.senders(0, &[]).unwrap().remove(0);
        assert_eq!((shop.unread, shop.inbox), (vec![], vec![id(0), id(1)]));
        // An older store gets the flag from what it kept about the lists, and mail that the person sent has none.
        store.0.execute_batch("UPDATE mails SET flags = flags & ~2048; INSERT INTO leave SELECT id, '0<mailto:a@b.example>' FROM mails WHERE gmail = 24;").unwrap();
        store.0.execute_batch(LISTS).unwrap();
        assert_eq!(store.senders(0, &[]).unwrap().iter().map(|one| &*one.address).collect::<Vec<_>>(), ["daily@paper.example"]);
    }

    #[test]
    fn the_text_of_old_mail_goes_and_comes_back() {
        let path = std::env::temp_dir().join(format!("email-trim-{}.db", std::process::id()));
        let clean = || ["", "-wal", "-shm"].iter().for_each(|end| drop(std::fs::remove_file(format!("{}{end}", path.display()))));
        clean();
        let mut store = Store::open(&path).unwrap();
        let today = 1_800_000_000;
        let made = |n: u64, days: u32, flags: u16| {
            // Text that cannot be packed much smaller.
            let mut state = n;
            let mut one = new(n, "Plan", &(0..20_000).map(|_| {
                state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                char::from(b'a' + (state >> 60) as u8)
            }).collect::<String>());
            (one.mail.date, one.mail.flags) = (today - days * 86_400, flags);
            one
        };
        let mut mails: Vec<New> = (1..=60).map(|n| made(n, if n > 50 { 89 } else { 91 }, INBOX)).collect();
        mails.push(made(61, 500, DRAFT));
        store.add(&mut mails).unwrap();
        store.fed(&mails[1..].iter().map(|mail| mail.mail.id).collect::<Vec<_>>()).unwrap();
        let size = |store: &Store| store.0.pragma_query_value(None, "page_count", |row| row.get::<_, i64>(0)).unwrap();
        let (before, mut after) = (size(&store), 0);
        while store.trim(i64::from(today) * 1000, &mut after, 7).unwrap() {}
        store.shrink(false).unwrap();
        // What is recent, a draft, or not in the word index yet has its text. All others keep their head.
        let has: Vec<u64> = mails.iter().filter(|mail| store.has_text(mail.mail.id)).map(|mail| mail.gmail).collect();
        assert_eq!(has, [vec![1], (51..=61).collect()].concat());
        assert_eq!(store.head(mails[9].mail.id).unwrap().subject, "Plan");
        assert!(size(&store) * 3 < before, "{} of {before} pages", size(&store));
        // Somebody opens one, and it is whole again.
        let (id, mut whole) = (mails[9].mail.id, made(10, 91, INBOX | FILES));
        whole.head.files = "offer.pdf".into();
        whole.sizes = vec![48_211];
        assert!(store.step(|step| fill(step, id, &whole)).unwrap() && !store.step(|step| fill(step, id, &whole)).unwrap());
        assert_eq!(store.sizes(id).unwrap(), [48_211]);
        assert_eq!((store.body(id).unwrap(), store.head(id).unwrap().files, store.mail(id).unwrap().flags), (whole.body, "offer.pdf".into(), INBOX | FILES));
        // An older store cannot give room back until it was written anew.
        store.0.execute_batch("PRAGMA auto_vacuum = NONE; VACUUM;").unwrap();
        store.0.execute_batch("CREATE TABLE big (a); INSERT INTO big SELECT randomblob(4000) FROM (WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 9000) SELECT i FROM n); DROP TABLE big;").unwrap();
        let before = size(&store);
        store.shrink(false).unwrap();
        assert_eq!(size(&store), before);
        store.shrink(true).unwrap();
        assert!(size(&store) * 5 < before && store.body(id).unwrap().is_some());
        clean();
    }

    /// What the files of a mail say is found like its text, and leaves this Mac with it.
    #[test]
    fn words_of_files_are_kept_with_their_mail() {
        let dir = std::env::temp_dir().join(format!("store-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (mut store, words) = (Store::open(&dir.join("mail.db")).unwrap(), Words::open(&dir.join("words")).unwrap());
        let today = 1_800_000_000;
        let one = |n, date, flags, files: &str| {
            let mut one = new(n, "Plan", "<p>Attached</p>");
            (one.mail.date, one.mail.flags, one.head.files) = (date, flags, files.into());
            one
        };
        let old = today - RECENT - 86_400;
        let mut mails = vec![one(1, today - 50, FILES, "a.pdf\nb.txt"), one(2, today, FILES, "c.pdf"), one(3, today, FILES | SPAM, "d.pdf"), one(4, today, DRAFT | FILES, "e.pdf"), one(5, old, FILES, "f.pdf"), one(6, today, 0, "")];
        store.add(&mut mails).unwrap();
        let id = |n: usize| mails[n - 1].mail.id;
        // The newest comes first. What the person writes and what is spam is left alone.
        assert_eq!(store.unopened(|_, _| true).unwrap(), Some((id(2), "c.pdf".into())));
        assert_eq!(store.unopened(|mail, _| mail != id(2)).unwrap(), Some((id(1), "a.pdf\nb.txt".into())));
        let says = [("a.pdf".to_string(), "Lease of the harbour house".to_string()), ("b.txt".to_string(), "second\0 part".to_string())];
        assert!(store.keep_words(id(1), &says).unwrap() && !store.keep_words(id(2), &[]).unwrap() && !store.keep_words(4_000, &says).unwrap());
        assert_eq!(store.words_of_files(id(1)).unwrap(), [says[0].clone(), ("b.txt".into(), "second part".into())]);
        assert_eq!(store.read(id(1), true).unwrap().iter().map(|(_, text)| text.trim()).collect::<Vec<_>>(), ["Attached", "Lease of the harbour house", "second part"]);
        assert_eq!(store.unopened(|_, _| true).unwrap(), Some((id(5), "f.pdf".into())));
        store.open_files(id(2)).unwrap();
        assert_eq!(store.unopened(|_, _| true).unwrap().unwrap().0, id(5));

        // The words of a file that somebody opened in old mail go into the index, and then leave the store.
        store.keep_words(id(5), &says).unwrap();
        while store.trim(i64::from(today) * 1000, &mut 0, 100).unwrap() {}
        assert_eq!(store.words_of_files(id(5)).unwrap().len(), 2);
        assert_eq!(store.feed(&words, &mut 0, 100).unwrap(), 6);
        store.fed(&words.flush().unwrap()).unwrap();
        while store.trim(i64::from(today) * 1000, &mut 0, 100).unwrap() {}
        assert_eq!((store.words_of_files(id(5)).unwrap().len(), store.words_of_files(id(1)).unwrap().len()), (0, 2));
        let mut found = Bits::new(1000);
        words.find("harbour", true, words::ANYWHERE, &mut found);
        assert_eq!((1..=6).filter(|n| found.has(id(*n))).collect::<Vec<_>>(), [1, 5]);

        // A search knows which file it is, and in which mail of a conversation.
        let marks = ["harbour".to_string()];
        let found = store.cited(id(1), false, &marks).unwrap();
        assert_eq!(found.iter().map(|one| (one.mail, one.n, &*one.name, &*one.words)).collect::<Vec<_>>(), [(id(1), 0, "a.pdf", "Lease of the harbour house")]);
        assert!(store.cited(id(6), false, &marks).unwrap().is_empty() && store.cited(4_000, true, &marks).unwrap().is_empty());

        // A store from before knows which mails have files that nobody has read.
        store.0.execute_batch("DROP TABLE insides; DROP TABLE unopened; ALTER TABLE outbox DROP COLUMN mail; PRAGMA user_version = 14;").unwrap();
        let store = Store::open(&dir.join("mail.db")).unwrap();
        assert_eq!(store.0.prepare("SELECT mail FROM unopened").unwrap().query_map([], |row| row.get(0)).unwrap().collect::<Result<Vec<u32>>>().unwrap(), [id(1), id(2), id(3)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The head of a mail can come without its first words, and before its text. Then the row was blank for good, and a search did not find the text.
    #[test]
    fn a_text_that_comes_late_fills_the_row_and_the_search() {
        let dir = std::env::temp_dir().join(format!("store-late-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mail.db");
        let mut store = Store::open(&path).unwrap();
        let mut mails: Vec<New> = (1..=4).map(|n| New { body: None, ..new(n, "Plan", "") }).collect();
        store.add(&mut mails).unwrap();
        let words = Words::open(&dir.join("words")).unwrap();
        let mut after = 0;
        assert_eq!(store.feed(&words, &mut after, 9).unwrap(), 4);
        let id = mails[1].mail.id;
        let mut whole = new(2, "Plan", "<p>Your delivery is ready.</p>");
        whole.head.preview = "Your delivery is ready.".into();
        assert!(store.step(|step| fill(step, id, &whole)).unwrap());
        assert_eq!(store.head(id).unwrap().preview, whole.head.preview);
        store.feed(&words, &mut (id - 1), 1).unwrap();
        let mut found = Bits::new(9);
        words.find("ready", true, words::ANYWHERE, &mut found);
        assert_eq!(found.count(), 1);
        // Of old mail only the first words stay.
        let old = New { body: None, ..whole };
        let id = mails[2].mail.id;
        assert!(store.step(|step| fill(step, id, &old)).unwrap() && !store.step(|step| fill(step, id, &old)).unwrap());
        assert!(!store.has_text(id) && store.head(id).unwrap().preview == "Your delivery is ready.");
        // A store with blank rows mends itself: from the text that is here, or by fetching the mail.
        store.0.execute_batch("UPDATE heads SET preview = ''; ALTER TABLE outbox DROP COLUMN mail; ALTER TABLE accounts DROP COLUMN service; ALTER TABLE unproven DROP COLUMN checked; PRAGMA user_version = 10;").unwrap();
        drop(store);
        let store = Store::open(&path).unwrap();
        assert_eq!(store.head(mails[1].mail.id).unwrap().preview, "Your delivery is ready.");
        let waits = store.0.prepare("SELECT gmail FROM unfetched WHERE rank > ? ORDER BY rank").unwrap().query_map([crate::sync::LAST], |row| row.get::<_, i64>(0)).unwrap().collect::<Result<Vec<_>>>().unwrap();
        assert_eq!(waits, [4, 3, 1]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn old_mail_learns_who_stood_in_cc() {
        let path = std::env::temp_dir().join(format!("email-crowd-{}.db", std::process::id()));
        let clean = || ["", "-wal", "-shm"].iter().for_each(|end| drop(std::fs::remove_file(format!("{}{end}", path.display()))));
        clean();
        let mut store = Store::open(&path).unwrap();
        store.add_account(&Account { id: 2, name: "a".into(), address: "a@mail.example".into(), color: 0, service: String::new() }).unwrap();
        let head = |to: &str| Head { to: to.into(), subject: "Plan".into(), ..Head::default() };
        store.add(&mut [New { head: head("a@mail.example, b@mail.example"), ..new(7, "Plan", "text") }]).unwrap();
        store.0.execute_batch("DROP TABLE replies; ALTER TABLE outbox DROP COLUMN mail; PRAGMA user_version = 13;").unwrap();
        drop(store);
        let mut store = Store::open(&path).unwrap();
        let id = store.0.query_row("SELECT id FROM mails", [], |row| row.get(0)).unwrap();
        assert_eq!((store.reply(id).unwrap().as_str(), store.head(id).unwrap().to.contains('\n')), ("", false));
        // The whole mail tells it, and what the store knows by then stays.
        for (to, reply) in [("a@mail.example\nb@mail.example\n", "team@mail.example"), ("x@mail.example\n\n", "y@mail.example")] {
            store.step(|step| fill(step, id, &New { head: head(to), reply: reply.into(), ..new(7, "Plan", "text") })).unwrap();
            assert_eq!((store.head(id).unwrap().to.as_str(), store.reply(id).unwrap().as_str()), ("a@mail.example\nb@mail.example\n", "team@mail.example"));
        }
        clean();
    }

    /// Counting who writes through a list opens the store beside the engine. A click at that moment was lost.
    #[test]
    fn whoever_opens_the_store_disturbs_nobody_who_writes() {
        let path = std::env::temp_dir().join(format!("email-beside-{}.db", std::process::id()));
        let clean = || ["", "-wal", "-shm"].iter().for_each(|end| drop(std::fs::remove_file(format!("{}{end}", path.display()))));
        clean();
        let mut store = Store::open(&path).unwrap();
        store.add_account(&Account { id: 1, name: "a".into(), address: "a@mail.example".into(), color: 0, service: String::new() }).unwrap();
        store.step(|step| {
            step.query_row("SELECT count(*) FROM accounts", [], |row| row.get::<_, i64>(0))?;
            // Until now this wrote a line of its own, and then the write below was refused.
            let beside = path.clone();
            std::thread::spawn(move || Store::open(&beside).and_then(|store| store.accounts()).unwrap()).join().unwrap();
            step.execute("UPDATE accounts SET name = 'b'", [])
        }).unwrap();
        assert_eq!(store.accounts().unwrap()[0].name, "b");
        clean();
    }

    /// This is the store of everybody who has used the app until now.
    #[test]
    fn a_store_of_the_last_version_goes_on() {
        let path = std::env::temp_dir().join(format!("email-last-{}.db", std::process::id()));
        let clean = || ["", "-wal", "-shm"].iter().for_each(|end| drop(std::fs::remove_file(format!("{}{end}", path.display()))));
        clean();
        let store = Store::open(&path).unwrap();
        store.0.execute_batch("DROP INDEX talks; ALTER TABLE unfetched DROP COLUMN thread; ALTER TABLE unfetched DROP COLUMN files; ALTER TABLE accounts DROP COLUMN service; ALTER TABLE unproven DROP COLUMN checked; ALTER TABLE outbox DROP COLUMN mail; PRAGMA user_version = 8;
            INSERT INTO accounts (id, name, address, color) VALUES (1, 'a', 'a@mail.example', 0); INSERT INTO unfetched VALUES (1, 7, 7);").unwrap();
        drop(store);
        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.want(1, &[9], 0).unwrap(), 1);
        assert_eq!(store.0.query_row("SELECT listing, sum(thread) FROM accounts JOIN unfetched ON account = id", [], |row| Ok((row.get(0)?, row.get(1)?))), Ok((String::new(), 0)));
        clean();
    }

    #[test]
    fn an_older_store_learns_about_drafts() {
        let path = std::env::temp_dir().join(format!("email-older-{}.db", std::process::id()));
        let store = Store::open(&path).unwrap();
        store.0.execute_batch("ALTER TABLE outbox DROP COLUMN mail; ALTER TABLE outbox DROP COLUMN wish; ALTER TABLE outbox DROP COLUMN version; ALTER TABLE outbox DROP COLUMN known; ALTER TABLE outbox DROP COLUMN remind; ALTER TABLE accounts DROP COLUMN service; PRAGMA user_version = 1;
            DROP TABLE later; DROP TABLE leave; DROP TABLE unproven; DROP TABLE wait; DROP TABLE events; DROP TABLE bring;
            DROP INDEX talks; ALTER TABLE unfetched DROP COLUMN thread; ALTER TABLE unfetched DROP COLUMN files;
            INSERT INTO accounts (id, name, address, color) VALUES (1, 'a', 'a@mail.example', 0); INSERT INTO unfetched VALUES (1, 7, 7);
            INSERT INTO outbox (account, after, marker, raw, thread) VALUES (1, 0, 'old@mail.example', x'41', '');").unwrap();
        drop(store);
        let mut store = Store::open(&path).unwrap();
        let written = |marker| crate::outbox::Written { account: 1, raw: b"B", marker, thread: None, old: false, remind: 0 };
        // What is still to come is listed again, now with its conversations.
        assert_eq!(store.0.query_row("SELECT listing, thread FROM accounts JOIN unfetched ON account = id", [], |row| Ok((row.get(0)?, row.get(1)?))), Ok((String::new(), 0)));
        // The mail that waited is still to be sent, and a draft has room beside it.
        assert_eq!(store.0.query_row("SELECT wish FROM outbox", [], |row| row.get(0)), Ok(0));
        assert_eq!(store.write(&written("new@mail.example"), None).unwrap(), Some(2));
        assert_eq!(store.write(&written("new@mail.example"), Some(5)).unwrap(), Some(2));
        assert_eq!(store.write(&written(""), None).unwrap(), None);
        assert!(store.take_back(2).unwrap());
        store.throw_away(1, "new@mail.example", None, 0).unwrap();
        assert_eq!(store.write(&written("new@mail.example"), None).unwrap(), Some(2), "whoever goes on writing keeps the draft");
        drop(store);
        ["", "-wal", "-shm"].iter().for_each(|end| drop(std::fs::remove_file(format!("{}{end}", path.display()))));
    }
}
