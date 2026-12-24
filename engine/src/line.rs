//! What the list shows of a conversation. Ported from Edison's `thread-list-participants.jsx`, `thread-list-columns.jsx`,
//! `email-avatar.jsx` and `attachment-list.jsx`.
use crate::index::{BACK, DRAFT, FLAGGED, Mail, PINNED, Row, SENT, SPAM, TRASH, UNREAD};
use crate::names::{picture, shown};
use crate::people::addresses;
use crate::store::{Account, Head};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub names: String,
    /// Mails in the conversation, "(3)". Empty for one.
    pub count: String,
    pub subject: String,
    pub preview: String,
    pub date: u32,
    pub account: u16,
    pub letter: String,
    pub colors: (u32, u32),
    /// Whose picture stands beside it, and the mail that says so.
    pub who: (String, String),
    pub said_by: u32,
    /// Nothing is odd about them, so that their logo may stand there. Told by whoever knows the senders.
    pub trusted: bool,
    pub files: Vec<Card>,
    /// How many files there are, also the ones without a card.
    pub filed: usize,
    pub unread: bool,
    pub flagged: bool,
    pub pinned: bool,
    /// Somebody started an answer.
    pub draft: bool,
    /// When it goes out by itself, if the person scheduled it. Told by whoever knows the outbox.
    pub leaves: Option<u32>,
    /// It should have left, and does not get any further without the person. Told by the same.
    pub stuck: bool,
    /// What any mail of the conversation has.
    pub flags: u16,
    /// Gmail thinks that it matters to the person. Told by whoever knows the labels.
    pub important: bool,
}

/// The card of a file: its name, and which file of which mail it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Card {
    pub name: String,
    pub mail: u32,
    pub n: usize,
}

/// The end of the name of a file, which says what it is.
pub fn kind(name: &str) -> String {
    name.rsplit_once('.').map_or(String::new(), |(_, kind)| kind.to_lowercase())
}

type Contact = (String, String);

/// `mails` is the whole conversation, oldest first.
pub fn line(row: Row, mails: &[(Mail, Head)], mine: &[Account]) -> Line {
    let Some((newest, first_head)) = mails.iter().find(|(mail, _)| mail.id == row.mail) else { return Line::default() };
    // In Trash and Spam only what lies there belongs to the line, and everywhere else only the rest.
    let shown: Vec<&(Mail, Head)> = mails.iter().filter(|(mail, _)| (mail.flags ^ newest.flags) & (TRASH | SPAM) == 0).collect();
    let text = shown.iter().rev().map(|(_, head)| &head.preview).find(|text| !text.is_empty()).cloned().unwrap_or_default();
    // It came back because nobody wrote. Without a word the person would wonder what their own mail does up here.
    let waited = shown.last().is_some_and(|(mail, _)| mail.flags & (BACK | SENT) == BACK | SENT);
    let (who, said_by) = avatar(&shown, newest.account, mine);
    let (letter, colors) = picture(&who.0, &who.1);
    Line {
        names: names(&shown, newest.account, mine),
        count: if row.count > 1 { format!("({})", row.count) } else { String::new() },
        subject: if first_head.subject.trim().is_empty() { "(No Subject)".into() } else { first_head.subject.clone() },
        preview: if waited { format!("No answer yet. {text}") } else { text },
        date: newest.date,
        account: newest.account,
        letter,
        colors,
        who,
        said_by,
        trusted: false,
        files: shown.iter().rev().flat_map(|(mail, head)| head.files.lines().enumerate().map(|(n, name)| Card { name: name.into(), mail: mail.id, n })).take(10).collect(),
        filed: shown.iter().map(|(_, head)| head.files.lines().count()).sum(),
        unread: row.flags & UNREAD != 0,
        flagged: row.flags & FLAGGED != 0,
        pinned: row.flags & PINNED != 0,
        draft: row.flags & DRAFT != 0,
        leaves: None,
        stuck: false,
        flags: row.flags,
        important: false,
    }
}

/// "Ratna", "Ratna, Budi", or "Ratna, ...Budi" when more people are in it.
fn names(mails: &[&(Mail, Head)], account: u16, mine: &[Account]) -> String {
    let only_mine = mails.iter().all(|(mail, _)| mail.flags & (SENT | DRAFT) != 0);
    let only_drafts = mails.iter().all(|(mail, _)| mail.flags & DRAFT != 0);
    let mut people: Vec<Contact> = vec![];
    for (mail, head) in mails {
        if mail.flags & DRAFT != 0 && !only_drafts {
            continue;
        }
        people.extend(addresses(if only_mine { &head.to } else { &head.from }));
        if only_drafts && people.is_empty() {
            return "No Recipients".into();
        }
    }
    people.dedup();
    while people.len() > 1 && people.first() == people.last() {
        people.pop();
    }
    if people.is_empty() {
        return "No Sender".into();
    }
    let several = people.len() > 1;
    let name = |(name, address): &Contact| shown(name, address, several, account, mine);
    let last = name(&people[people.len() - 1]);
    if !several {
        return last;
    }
    let full = name(&people[0]);
    let cut: String = full.chars().take(12).collect();
    let many = people.len() > 2;
    let first = match (cut == full, many) {
        (true, _) => format!("{full}, "),
        (false, true) => format!("{cut}., "),
        (false, false) => format!("{cut}... "),
    };
    format!("{first}{}{last}", if many { "..." } else { "" })
}

/// The newest person in the conversation who is not the owner of the account: a sender if there is one, else a recipient.
fn avatar(mails: &[&(Mail, Head)], account: u16, mine: &[Account]) -> (Contact, u32) {
    let own = mine.iter().find(|own| own.id == account).map(|own| own.address.as_str());
    let last = |part: fn(&Head) -> &str| {
        mails.iter().rev().find_map(|(mail, head)| addresses(part(head)).into_iter().rfind(|(_, address)| Some(address.as_str()) != own).map(|who| (who, mail.id)))
    };
    let newest = || mails.last().and_then(|(mail, head)| addresses(&head.from).into_iter().next().map(|who| (who, mail.id)));
    last(|head| &head.from).or_else(|| last(|head| &head.to)).or_else(newest).unwrap_or_default()
}

/// The name of a file in at most so many letters. The end stays, because it tells the kind and often the number: "Quotation for the harbor 0231.pdf"
/// becomes "Quota…231.pdf".
pub fn cut(name: &str, letters: usize) -> String {
    let all: Vec<char> = name.chars().collect();
    if all.len() <= letters {
        return name.into();
    }
    let end = (kind(name).chars().count() + 4).min(letters * 2 / 3);
    let start: String = all[..letters.saturating_sub(end + 1)].iter().collect();
    let end: String = all[all.len() - end..].iter().collect();
    format!("{}…{}", start.trim_end(), end.trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::FILES;

    #[test]
    fn shows_a_conversation_as_edison_does() {
        let mine = [Account { id: 0, name: "Office".into(), address: "me@mail.example".into(), color: 0, service: String::new() }];
        let me = "Me Myself <me@mail.example>";
        let row = |mails: &[(u16, &str, &str, &str)]| {
            let mails: Vec<_> = mails.iter().enumerate().map(|(n, (flags, from, to, files))| {
                let head = Head { from: from.to_string(), to: to.to_string(), subject: " ".into(), preview: n.to_string(), files: files.replace('|', "\n") };
                (Mail { id: n as u32, account: 0, thread: 1, date: n as u32, flags: *flags, labels: vec![] }, head)
            }).collect();
            let flags = mails.iter().fold(0, |all, (mail, _)| all | mail.flags);
            line(Row { mail: mails.len() as u32 - 1, count: mails.len() as u16, flags, thread: 0 }, &mails, &mine)
        };
        let ratna = "Ratna Puspitasari <r@mail.example>";
        let budi = "Bambangsuryadiningrat Budi <b@mail.example>";
        let names = |mails: &[(u16, &str, &str, &str)]| row(mails).names;
        assert_eq!(names(&[(0, ratna, me, "")]), "Ratna Puspitasari");
        assert_eq!(names(&[(0, ratna, me, ""), (SENT, me, ratna, "")]), "Ratna, Me");
        assert_eq!(names(&[(0, ratna, me, ""), (SENT, me, ratna, ""), (0, ratna, me, "")]), "Ratna, Me");
        assert_eq!(names(&[(0, budi, me, ""), (0, ratna, me, "")]), "Bambangsurya... Ratna");
        assert_eq!(names(&[(0, budi, me, ""), (SENT, me, budi, ""), (0, ratna, me, "")]), "Bambangsurya., ...Ratna");
        assert_eq!(names(&[(SENT, me, ratna, "")]), "Ratna Puspitasari");
        assert_eq!(names(&[(DRAFT, me, "", "")]), "No Recipients");
        assert_eq!(names(&[(TRASH, budi, me, ""), (0, ratna, me, "")]), "Ratna Puspitasari");

        let answered = row(&[(FILES, ratna, me, "Penawaran-0231.PDF|a.doc"), (SENT, me, ratna, ""), (DRAFT, me, ratna, "")]);
        let cards: Vec<_> = answered.files.iter().map(|card| (cut(&card.name, 13), kind(&card.name), card.n)).collect();
        assert_eq!(cards, [("Penaw\u{2026}231.PDF".into(), "pdf".into(), 0), ("a.doc".into(), "doc".into(), 1)]);
        assert_eq!((answered.filed, cut("no kind of file at all", 13), cut("a.averylongendofaname", 13)), (2, "no kind\u{2026}all".into(), "a.av\u{2026}dofaname".into()));
        assert!(answered.files.iter().all(|card| card.mail == answered.files[0].mail));
        assert_eq!((answered.letter.as_str(), answered.draft, answered.count.as_str(), answered.preview.as_str()), ("R", true, "(3)", "2"));
        assert_eq!(answered.subject, "(No Subject)");
        assert_eq!(line(Row { mail: 7, count: 1, flags: 0, thread: 0 }, &[], &mine), Line::default());
    }
}
