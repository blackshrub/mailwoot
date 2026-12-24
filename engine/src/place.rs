//! The places in the sidebar and what belongs to each.
use crate::index::{BACK, DRAFT, FLAGGED, Filter, GONE, INBOX, LIST, PINNED, Row, SENT, SNOOZED, SPAM, TRASH, UNREAD};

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
    /// Everything that the person can unsubscribe from. It stays in the Inbox as well: this shows it once more, and moves nothing.
    Subscriptions,
    /// One of the person's own labels, by its number.
    Label(u32),
}

impl Folder {
    /// The ones under an open account, in Edison's order.
    pub const LISTED: [Self; 10] =
        [Self::Inbox, Self::Today, Self::Unread, Self::Flagged, Self::Pinned, Self::Snoozed, Self::Drafts, Self::Spam, Self::Trash, Self::Sent];

    /// The folder that `{:?}` wrote down.
    pub fn read(text: &str) -> Option<Self> {
        let label = || text.strip_prefix("Label(")?.strip_suffix(')')?.parse().ok().map(Self::Label);
        Self::LISTED.into_iter().chain([Self::Subscriptions]).find(|folder| format!("{folder:?}") == text).or_else(label)
    }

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
            Self::Subscriptions => "Subscriptions",
            // Its name is in the store.
            Self::Label(_) => "Label",
        }
    }

    /// The ones that gather the mail of all accounts, under "All Inboxes". Edison has them under the last account.
    pub const GATHERED: [Self; 6] = [Self::Unread, Self::Drafts, Self::Spam, Self::Trash, Self::Sent, Self::Subscriptions];

    /// What a person may write after `in:`.
    pub fn named(name: &str) -> Option<Self> {
        let name = name.trim().to_lowercase();
        Self::LISTED.into_iter().chain([Self::Subscriptions]).find(|folder| {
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
            Self::Unread => Filter { all: INBOX, near: UNREAD, ..usual },
            Self::Flagged => Filter { all: FLAGGED, ..usual },
            Self::Pinned => Filter { all: PINNED, ..usual },
            Self::Snoozed => Filter { all: SNOOZED, ..usual },
            Self::Drafts => Filter { all: DRAFT, ..usual },
            Self::Sent => Filter { all: SENT, ..usual },
            Self::Subscriptions => Filter { all: LIST, ..usual },
            Self::Spam => Filter { all: SPAM, none: GONE | TRASH, ..usual },
            Self::Trash => Filter { all: TRASH, none: GONE, ..usual },
            Self::Label(label) => Filter { label: Some(label), ..usual },
        }
    }
}

/// What the person pinned stands at the top of every place, and under it what is back after it was put off. `risen` names more of these: the
/// ones that were read since, which stay where they are until the person leaves the list.
pub fn first(rows: &mut [Row], risen: impl Fn(u32) -> bool) {
    let rank = |row: &Row| if row.flags & PINNED != 0 { 0 } else if row.flags & BACK != 0 || risen(row.thread) { 1 } else { 2 };
    // Nearly always there is none, and then this only looks.
    if rows.iter().any(|row| rank(row) < 2) {
        rows.sort_by_key(rank);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_what_counts_first() {
        let row = |mail, flags| Row { mail, count: 1, flags, thread: mail };
        let mut rows = vec![row(1, 0), row(2, BACK), row(3, 0), row(4, PINNED), row(5, 0)];
        first(&mut rows, |thread| thread == 5);
        assert_eq!(rows.iter().map(|row| row.mail).collect::<Vec<_>>(), [4, 2, 5, 1, 3]);
    }

    #[test]
    fn a_folder_comes_back_from_its_text() {
        for folder in Folder::LISTED.into_iter().chain([Folder::Subscriptions, Folder::Label(41)]) {
            assert_eq!(Folder::read(&format!("{folder:?}")), Some(folder));
        }
        assert!(["", "Label", "Label()", "Label(-1)", "inbox"].iter().all(|text| Folder::read(text).is_none()));
    }

    #[test]
    fn knows_its_names() {
        for (name, want) in [("inbox", Some(Folder::Inbox)), (" Trash ", Some(Folder::Trash)), ("draft", Some(Folder::Drafts)), ("junk", Some(Folder::Spam)), ("subscriptions", Some(Folder::Subscriptions)), ("sen", None), ("", None)] {
            assert_eq!(Folder::named(name), want, "{name}");
        }
    }
}
