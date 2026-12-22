//! The places in the sidebar and what belongs to each.
use crate::index::{DRAFT, FLAGGED, Filter, GONE, INBOX, PINNED, Row, SENT, SNOOZED, SPAM, TRASH, UNREAD};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Folder {
    Inbox,
    Today,
    Unread,
    Flagged,
    Pinned,
    Snoozed,
    Drafts,
    Spam,
    Trash,
    Sent,
}

impl Folder {
    /// The ones under an open account, in Edison's order.
    pub const LISTED: [Self; 10] =
        [Self::Inbox, Self::Today, Self::Unread, Self::Flagged, Self::Pinned, Self::Snoozed, Self::Drafts, Self::Spam, Self::Trash, Self::Sent];

    pub fn name(self) -> &'static str {
        match self {
            Self::Inbox => "Inbox",
            Self::Today => "Today",
            Self::Unread => "Unread",
            Self::Flagged => "Flagged",
            Self::Pinned => "Pinned",
            Self::Snoozed => "Snoozed",
            Self::Drafts => "Drafts",
            Self::Spam => "Spam",
            Self::Trash => "Trash",
            Self::Sent => "Sent",
        }
    }

    /// The ones that gather the mail of all accounts, under "All Inboxes". Edison has them under the last account.
    pub const GATHERED: [Self; 4] = [Self::Unread, Self::Spam, Self::Trash, Self::Sent];

    /// What a person may write after `in:`.
    pub fn named(name: &str) -> Option<Self> {
        let name = name.trim().to_lowercase();
        Self::LISTED.into_iter().find(|folder| {
            let own = folder.name().to_lowercase();
            own == name || own.strip_suffix('s') == Some(&name) || matches!((folder, name.as_str()), (Self::Spam, "junk") | (Self::Trash, "bin" | "deleted") | (Self::Flagged, "starred"))
        })
    }

    /// `today` is when the local day began.
    pub fn filter(self, account: Option<u16>, today: u32) -> Filter {
        let usual = Filter { account, ..Filter::default() };
        match self {
            Self::Inbox => Filter { all: INBOX, ..usual },
            Self::Today => Filter { all: INBOX, since: today, ..usual },
            Self::Unread => Filter { all: INBOX | UNREAD, ..usual },
            Self::Flagged => Filter { all: FLAGGED, ..usual },
            Self::Pinned => Filter { all: PINNED, ..usual },
            Self::Snoozed => Filter { all: SNOOZED, ..usual },
            Self::Drafts => Filter { all: DRAFT, ..usual },
            Self::Sent => Filter { all: SENT, ..usual },
            Self::Spam => Filter { all: SPAM, none: GONE | TRASH, ..usual },
            Self::Trash => Filter { all: TRASH, none: GONE, ..usual },
        }
    }

    /// The number beside it: what is unread, and every draft.
    pub fn count(self, rows: &[Row]) -> u32 {
        rows.iter().filter(|row| self == Self::Drafts || row.flags & UNREAD != 0).count() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_counts() {
        for (name, want) in [("inbox", Some(Folder::Inbox)), (" Trash ", Some(Folder::Trash)), ("draft", Some(Folder::Drafts)), ("junk", Some(Folder::Spam)), ("sen", None), ("", None)] {
            assert_eq!(Folder::named(name), want, "{name}");
        }
        let rows = [UNREAD, 0, UNREAD | INBOX].map(|flags| Row { mail: 0, count: 1, flags, thread: 0 });
        assert_eq!((Folder::Inbox.count(&rows), Folder::Drafts.count(&rows)), (2, 3));
    }
}
