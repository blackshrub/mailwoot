//! The top of the first list, kept in a small file. The window shows it at once and gets the real list a moment later, so starting takes the
//! same time with a thousand mails as with a million.
use std::io;
use std::path::Path;

use crate::index::{NONE, Row};

/// Enough rows for the highest window.
const ROWS: usize = 40;
const KIND: u32 = 2;

/// Conversation numbers are left out, because they can differ after a restart. `counts` are the numbers in the sidebar.
pub fn save(path: &Path, rows: &[Row], counts: &[u32]) -> io::Result<()> {
    let rows = &rows[..rows.len().min(ROWS)];
    let numbers = [KIND, rows.len() as u32].into_iter();
    let numbers = numbers.chain(rows.iter().flat_map(|row| [row.mail, u32::from(row.count) | u32::from(row.flags) << 16])).chain(counts.iter().copied());
    let bytes: Vec<u8> = numbers.flat_map(u32::to_le_bytes).collect();
    if std::fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    let part = path.with_extension("part");
    std::fs::write(&part, bytes)?;
    std::fs::rename(part, path)
}

/// The rows and the counts, or `None` when there is no such file yet.
pub fn read(path: &Path) -> Option<(Vec<Row>, Vec<u32>)> {
    let bytes = std::fs::read(path).ok()?;
    let mut numbers = bytes.as_chunks().0.iter().map(|n| u32::from_le_bytes(*n));
    if numbers.next()? != KIND {
        return None;
    }
    let count = numbers.next()? as usize;
    let rows = (0..count.min(ROWS)).map(|_| {
        let (mail, both) = (numbers.next()?, numbers.next()?);
        Some(Row { mail, count: both as u16, flags: (both >> 16) as u16, thread: NONE })
    });
    Some((rows.collect::<Option<_>>()?, numbers.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::place_of;

    #[test]
    fn finds_a_conversation_again() {
        let row = |mail, thread| Row { mail, count: 1, flags: 0, thread };
        let rows = [row(9, 4), row(5, 2), row(3, 1)];
        assert_eq!(place_of(row(3, NONE), &rows), Some(2));
        // A newer mail came into conversation 4.
        assert_eq!(place_of(row(8, 4), &rows), Some(0));
        // Its number went to another conversation while the program was closed.
        assert_eq!(place_of(row(5, NONE), &rows), Some(1));
        assert_eq!(place_of(row(7, NONE), &rows), None);
    }

    #[test]
    fn comes_back_as_it_was() {
        let path = std::env::temp_dir().join(format!("first-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert_eq!(read(&path), None);
        let rows: Vec<Row> = (0..90).map(|n| Row { mail: n, count: 700 + n as u16, flags: 1 << 15 | 9, thread: NONE }).collect();
        save(&path, &rows, &[0, 4, 26]).unwrap();
        assert_eq!(read(&path), Some((rows[..ROWS].to_vec(), vec![0, 4, 26])));
        save(&path, &[], &[]).unwrap();
        assert_eq!(read(&path), Some((vec![], vec![])));
        std::fs::write(&path, [2, 0, 0, 0, 3, 0, 0, 0, 5]).unwrap();
        assert_eq!(read(&path), None);
        std::fs::remove_file(&path).unwrap();
    }
}
