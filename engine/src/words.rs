//! Which mails hold a word that starts like this? Asked again at every key, so it has to be done within one picture of the screen.
//!
//! Sorted files that never change once written, plus the newest mails in memory. A file has the words in order and one list of mails
//! for each. Everything here can be made again from the store. Several threads build it at once: 230,000 mails in 2.2 seconds and
//! 50.0 MB on 16 threads, and the median key takes 0.04 ms. Tantivy with 8 writers takes 10.5 seconds and 56.8 MB for the same (24 December 2026, `race/search`).
use std::cmp::Ordering as Order;
use std::fs::{self, File};
use std::hash::Hasher;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel, sync_channel};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;

use memmap2::Mmap;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::bits::Bits;
use crate::hash::Hash;

/// The parts of a mail, one bit each.
pub const FROM: u8 = 1;
pub const TO: u8 = 2;
pub const SUBJECT: u8 = 4;
pub const BODY: u8 = 8;
pub const ANYWHERE: u8 = 15;

/// So much of the newest mail stays in memory, in bytes, before it becomes a file.
const FULL: usize = 4 << 20;
/// While much comes in, each thread hands over its lists at this size. Larger ones cost memory and make nothing faster.
const PIECE: usize = 1 << 20;
/// So many pieces of that size become one file at a time while much comes in.
const AT_ONCE: usize = 16;
/// Longer words are cut. Nobody types more, and such "words" are codes and addresses.
const LONGEST: usize = 40;

/// Calls `each` with every word, in small letters and without accents. Chinese and Japanese have no spaces: there every sign is a word.
pub fn split(text: &str, mut each: impl FnMut(&str)) {
    let mut word = String::new();
    let mut end = |word: &mut String| {
        if !word.is_empty() {
            each(&word[..word.floor_char_boundary(LONGEST)]);
            word.clear();
        }
    };
    let mut rest = text;
    loop {
        // Most of a text are plain letters, and taking those a word at a time is three times as fast as one by one.
        let plain = rest.bytes().position(|b| !b.is_ascii_alphanumeric()).unwrap_or(rest.len());
        let start = word.len();
        word.push_str(&rest[..plain]);
        word[start..].make_ascii_lowercase();
        rest = &rest[plain..];
        let Some(c) = rest.chars().next() else { break };
        rest = &rest[c.len_utf8()..];
        if c.is_ascii() {
            end(&mut word);
        } else if matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}') {
            end(&mut word);
            word.push(c);
            end(&mut word);
        } else if is_combining_mark(c) {
            // Belongs to the letter before it.
        } else if c.is_alphanumeric() {
            word.extend(c.nfkd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase));
        } else {
            end(&mut word);
        }
    }
    end(&mut word);
}

/// Where words of `text` begin with one of `marks`, or are one of them if it has a space after it: from and to, counted in the UTF-16 units that Apple's text drawing uses.
pub fn marked(text: &str, marks: &[String]) -> Vec<(usize, usize)> {
    let mut found = vec![];
    seek(text, marks, |_, from, to| {
        found.push((from, to));
        true
    });
    found
}

/// Calls `hit` with the number of a mark, and with where a word of `text` fits it as in [`marked`], until it says that this is enough.
pub fn seek(text: &str, marks: &[String], mut hit: impl FnMut(usize, usize, usize) -> bool) {
    if marks.is_empty() {
        return;
    }
    let (mut at, mut start, mut open) = (0, 0, true);
    // For each mark, what is left to match in this word.
    let mut left: Vec<Option<&str>> = vec![None; marks.len()];
    let mut one = String::new();
    // Where the word ends that is being read.
    let mut end = 0;
    for c in text.chars().chain([' ']) {
        one.clear();
        if c.is_ascii_alphanumeric() { one.push(c.to_ascii_lowercase()) } else if !c.is_ascii() { split(c.encode_utf8(&mut [0; 4]), |word| one.push_str(word)) }
        if !open && (one.is_empty() && !is_combining_mark(c) || !c.is_alphanumeric() && !one.is_empty())
            && let Some(mark) = left.iter().position(|left| *left == Some(" ")) && !hit(mark, start, end)
        {
            return;
        }
        if one.is_empty() && !is_combining_mark(c) {
            open = true;
        } else if !one.is_empty() {
            if open || !c.is_alphanumeric() {
                (start, open) = (at, false);
                left.iter_mut().zip(marks).for_each(|(left, mark)| *left = Some(mark));
            }
            for (mark, rest) in left.iter_mut().enumerate() {
                *rest = rest.and_then(|rest| rest.strip_prefix(one.as_str()));
                if *rest == Some("") {
                    *rest = None;
                    if !hit(mark, start, at + c.len_utf16()) {
                        return;
                    }
                }
            }
        }
        at += c.len_utf16();
        if !open {
            end = at;
        }
    }
}

/// The newest mails. Every word has a number, and the entries lie in the order in which they came, so that adding one writes to one place
/// and does not look for the list of its word. An entry is the number of a word, and the number of a mail with four bits for its parts.
#[derive(Default)]
struct Fresh {
    /// The number of a word plus one, at the place that its hash gives.
    slots: Vec<u32>,
    terms: Vec<Term>,
    letters: Vec<u8>,
    entries: Vec<(u32, u32)>,
    mails: Vec<u32>,
}

struct Term {
    hash: u32,
    at: u32,
    /// Its newest entry.
    last: u32,
}

impl Fresh {
    fn word(&self, n: usize) -> &[u8] {
        &self.letters[self.terms[n].at as usize..self.terms.get(n + 1).map_or(self.letters.len(), |next| next.at as usize)]
    }

    /// The number of a word, or the free slot where it belongs.
    fn seek(&self, word: &[u8], hash: u32) -> Result<usize, usize> {
        let last = self.slots.len() - 1;
        let mut slot = hash as usize & last;
        while let Some(n) = (self.slots[slot] as usize).checked_sub(1) {
            if self.terms[n].hash == hash && self.word(n) == word {
                return Ok(n);
            }
            slot = (slot + 1) & last;
        }
        Err(slot)
    }

    fn grow(&mut self) {
        let size = (self.slots.len() * 2).max(1 << 12);
        self.slots = vec![0; size];
        for (n, term) in self.terms.iter().enumerate() {
            let mut slot = term.hash as usize & (size - 1);
            while self.slots[slot] != 0 {
                slot = (slot + 1) & (size - 1);
            }
            self.slots[slot] = n as u32 + 1;
        }
    }

    fn add(&mut self, mail: u32, part: u8, text: &str) {
        split(text, |word| {
            if self.terms.len() * 2 >= self.slots.len() {
                self.grow();
            }
            let hash = hash(word.as_bytes());
            let n = self.seek(word.as_bytes(), hash).unwrap_or_else(|slot| {
                self.terms.push(Term { hash, at: self.letters.len() as u32, last: u32::MAX });
                self.letters.extend(word.as_bytes());
                self.slots[slot] = self.terms.len() as u32;
                self.terms.len() - 1
            });
            let last = &mut self.terms[n].last;
            match self.entries.get_mut(*last as usize) {
                Some(entry) if entry.1 >> 4 == mail => entry.1 |= u32::from(part),
                _ => {
                    *last = self.entries.len() as u32;
                    self.entries.push((n as u32, mail << 4 | u32::from(part)));
                }
            }
        });
    }

    fn size(&self) -> usize {
        self.entries.len() * 8 + self.terms.len() * 12 + self.slots.len() * 4 + self.letters.len()
    }

    /// As a file has them.
    fn pack(&self) -> Vec<u8> {
        // Where the list of each word starts, then all entries by word.
        let mut ends = vec![0u32; self.terms.len() + 1];
        self.entries.iter().for_each(|(n, _)| ends[*n as usize + 1] += 1);
        for n in 1..ends.len() {
            ends[n] += ends[n - 1];
        }
        let starts = ends.clone();
        let mut lists = vec![0; self.entries.len()];
        for (n, entry) in &self.entries {
            let at = &mut ends[*n as usize];
            lists[*at as usize] = *entry;
            *at += 1;
        }
        let mut words: Vec<(u64, u32)> = (0..self.terms.len()).map(|n| (key(self.word(n)), n as u32)).collect();
        words.sort_unstable_by(|(a, n), (b, m)| a.cmp(b).then_with(|| self.word(*n as usize).cmp(self.word(*m as usize))));
        let (mut out, mut packed) = (Writer::new(vec![]), vec![]);
        for (_, n) in words {
            let n = n as usize;
            pack(&mut lists[starts[n] as usize..starts[n + 1] as usize], &mut packed);
            out.word(self.word(n), &packed).expect("memory takes everything");
        }
        out.close(vec![]).expect("memory takes everything")
    }

    fn find(&self, word: &[u8], whole: bool, mark: &mut impl FnMut(u32)) {
        let hits: Vec<bool> = (0..self.terms.len()).map(|n| if whole { self.word(n) == word } else { self.word(n).starts_with(word) }).collect();
        self.entries.iter().filter(|(n, _)| hits[*n as usize]).for_each(|(_, entry)| mark(*entry));
    }
}

fn hash(word: &[u8]) -> u32 {
    let mut hash = Hash::default();
    hash.write(word);
    hash.finish() as u32
}

fn four_letters(word: &[u8]) -> [u8; 4] {
    std::array::from_fn(|n| word.get(n).copied().unwrap_or(0))
}

/// The first eight letters as a number that sorts like the word.
fn key(word: &[u8]) -> u64 {
    let mut eight = [0; 8];
    let len = word.len().min(8);
    eight[..len].copy_from_slice(&word[..len]);
    u64::from_be_bytes(eight)
}

/// Where a list begins: how many low bits of a distance are written as they are, which part most entries have, and whether all have it.
/// Then for each entry the high bits of the distance to the mail before it as so many zeros and a one, its low bits, and the parts: a one
/// for the usual part, or a zero and the four bits. Zeros up to the end of the list are no entry. (Rice's code, which comes within a few
/// hundredths of what lists of numbers like these need at least.) One mail with the word in its text is the most common list by far, and
/// is three bytes.
fn pack(entries: &mut [u32], out: &mut Vec<u8>) {
    out.clear();
    // Mails come in any order, and the same one may come twice after a crash.
    if !entries.is_sorted_by(|a, b| a >> 4 < b >> 4) {
        // They are a few lists behind each other that are each in order, and this sort makes use of that.
        entries.sort();
    }
    let (mut count, mut of) = (0, [0; 16]);
    for n in 0..entries.len() {
        if count > 0 && entries[count - 1] >> 4 == entries[n] >> 4 {
            of[entries[count - 1] as usize & 15] -= 1;
            entries[count - 1] |= entries[n];
        } else {
            entries[count] = entries[n];
            count += 1;
        }
        of[entries[count - 1] as usize & 15] += 1;
    }
    let entries = &entries[..count];
    let Some(last) = entries.last().map(|entry| entry >> 4) else { return };
    if count == 1 && last >> 24 == 0 && entries[0] & 15 == u32::from(BODY) {
        return out.extend(&last.to_le_bytes()[..3]);
    }
    let usual = (0..4).max_by_key(|at| of[1 << at]).expect("there are four parts");
    let same = of[1 << usual] == count;
    if count >= LONG {
        return split_up(entries, usual, &of, out);
    }
    let low = ((u64::from(last) + 1) * 7 / 10 / count as u64).max(1).ilog2();
    out.push((low | usual << 5 | u32::from(same) << 7) as u8);
    let mut to = Put { out, bits: 0, full: 0 };
    let mut next = 0;
    for entry in entries {
        let far = (entry >> 4) - next;
        next = (entry >> 4) + 1;
        let mut high = far >> low;
        while high > 31 {
            to.put(0, 32);
            high -= 32;
        }
        to.put(1 << high, high + 1);
        let (rest, parts) = (u64::from(far) & ((1 << low) - 1), entry & 15);
        if same {
            to.put(rest, low);
        } else if parts == 1 << usual {
            to.put(rest | 1 << low, low + 1);
        } else {
            to.put(rest | u64::from(parts) << (low + 1), low + 5);
        }
    }
    to.end();
    // Three bytes mean something else.
    while out.len() < 4 {
        out.push(0);
    }
}

/// Bits behind each other. Not one byte at a time: this is where most of the time of building goes.
struct Put<'a> {
    out: &'a mut Vec<u8>,
    bits: u64,
    full: u32,
}

impl Put<'_> {
    /// Up to 32 bits.
    #[inline]
    fn put(&mut self, value: u64, count: u32) {
        self.bits |= value << self.full;
        self.full += count;
        if self.full >= 32 {
            self.out.extend((self.bits as u32).to_le_bytes());
            self.bits >>= 32;
            self.full -= 32;
        }
    }

    fn end(self) {
        self.out.extend(&self.bits.to_le_bytes()[..self.full.div_ceil(8) as usize]);
    }
}

/// From so many entries on, a list is written in three pieces: the low bits of all distances, the high bits of all distances, and the parts.
/// It is as long as before, but the place of an entry no longer depends on the one before it, so it is read several times as fast.
/// In a list with more than one mail in five there are no low bits. The high bits are then one bit for each mail there is, and a search
/// takes them over 64 at a time.
const LONG: usize = 256;
/// In the place of the number of low bits: this list is in pieces. Then follow the number of low bits, with three bits for the one of the
/// parts, the second most usual parts, the number of entries, the number of bytes of high bits, and the mail from which the distances count. Without that one, a file that begins with mail 200,000 would have no
/// dense list at all.
const PIECES: u8 = 31;

/// Bytes in front of a list in pieces.
const HEAD: usize = 15;

fn split_up(entries: &[u32], usual: u32, of: &[usize; 16], out: &mut Vec<u8>) {
    let (odd, second) = (entries.len() - of[1 << usual], (0..16).filter(|parts| *parts != 1 << usual).max_by_key(|parts| of[*parts]).expect("there are 15 others"));
    let first = entries[0] >> 4 & !63;
    let (count, all) = (entries.len(), ((entries[entries.len() - 1] >> 4) - first) as usize + 1);
    let low = if count * 5 >= all { 0 } else { (all * 7 / 10 / count).max(2).ilog2() };
    let apart = (count * 7 / 10 / odd.max(1)).max(1).ilog2().min(7);
    out.extend([PIECES | (usual << 5) as u8 | u8::from(odd == 0) << 7, (low | apart << 5) as u8, second as u8]);
    out.extend((count as u32).to_le_bytes());
    out.extend([0; 4]);
    out.extend(first.to_le_bytes());
    let far = || entries.iter().scan(first, |next, entry| Some((entry >> 4) - std::mem::replace(next, (entry >> 4) + 1)));
    let mut to = Put { out, bits: 0, full: 0 };
    if low > 0 {
        far().for_each(|far| to.put(u64::from(far) & ((1 << low) - 1), low));
    }
    to.end();
    let start = out.len();
    let mut to = Put { out, bits: 0, full: 0 };
    for far in far() {
        let mut high = far >> low;
        while high > 31 {
            to.put(0, 32);
            high -= 32;
        }
        to.put(1 << high, high + 1);
    }
    to.end();
    let bytes = (out.len() - start) as u32;
    out[7..11].copy_from_slice(&bytes.to_le_bytes());
    // Only the entries with other parts than the usual ones are written: how many lie before each, and a one for the second most usual parts, or a
    // zero and the four bits.
    let (mut to, mut before) = (Put { out, bits: 0, full: 0 }, 0u32);
    for parts in entries.iter().map(|entry| entry & 15) {
        if parts == 1 << usual {
            before += 1;
            continue;
        }
        let mut high = before >> apart;
        while high > 31 {
            to.put(0, 32);
            high -= 32;
        }
        to.put(1 << high, high + 1);
        to.put(u64::from(before) & ((1 << apart) - 1), apart);
        if parts == second as u32 { to.put(1, 1) } else { to.put(u64::from(parts) << 1, 5) }
        before = 0;
    }
    to.end();
}

/// A list in pieces.
struct Long<'a> {
    low: usize,
    first: u32,
    usual: u32,
    same: bool,
    second: u32,
    apart: usize,
    lows: &'a [u8],
    highs: &'a [u8],
    parts: &'a [u8],
}

impl<'a> Long<'a> {
    fn of(list: &'a [u8]) -> Option<Self> {
        let (head, rest) = list.split_at_checked(HEAD).filter(|(head, _)| head[0] & 31 == PIECES)?;
        let low = usize::from(head[1] & 31);
        let (lows, rest) = rest.split_at_checked((four(&head[3..], 0) * low).div_ceil(8))?;
        let (highs, parts) = rest.split_at_checked(four(&head[3..], 1))?;
        Some(Self { low, first: four(&head[3..], 2) as u32, usual: 1 << (head[0] >> 5 & 3), same: head[0] >> 7 == 1, second: u32::from(head[2]), apart: usize::from(head[1] >> 5), lows, highs, parts })
    }

    /// From bit `at` on: how many usual entries come before the next other one, and the parts of that.
    fn odd(&self, at: &mut usize) -> Option<(usize, u32)> {
        let from = *at;
        let mut seen = look(self.parts, *at);
        while seen == 0 {
            *at += 57;
            if *at >> 3 >= self.parts.len() {
                return None;
            }
            seen = look(self.parts, *at);
        }
        *at += seen.trailing_zeros() as usize;
        let (high, seen) = (*at - from, look(self.parts, *at + 1) as usize);
        let (before, seen) = (high << self.apart | seen & ((1 << self.apart) - 1), seen >> self.apart);
        *at += 1 + self.apart + if seen & 1 == 1 { 1 } else { 5 };
        Some((before, if seen & 1 == 1 { self.second } else { seen as u32 >> 1 & 15 }))
    }

    #[inline]
    fn mails(&self, mut each: impl FnMut(u32)) {
        let (mut n, mut sum, keep) = (0, self.first, (1 << self.low) - 1);
        for (eight, at) in self.highs.chunks(8).zip((0u32..).step_by(64)) {
            let mut ones = look(eight, 0);
            while ones != 0 {
                // Every one before this one is an entry, and everything else in between is a zero.
                let high = (at + ones.trailing_zeros()).wrapping_sub(n as u32);
                ones &= ones - 1;
                sum = sum.wrapping_add(look(self.lows, n * self.low) as u32 & keep);
                each((high << self.low).wrapping_add(sum).wrapping_add(n as u32));
                n += 1;
            }
        }
    }
}

/// At least 57 bits from bit `at` on, with zeros after the end.
#[inline]
fn look(bits: &[u8], at: usize) -> u64 {
    let from = at >> 3;
    let eight = match bits.get(from..from + 8) {
        Some(eight) => eight.try_into().expect("eight bytes"),
        None => {
            let (mut eight, rest) = ([0; 8], bits.get(from..).unwrap_or_default());
            eight[..rest.len()].copy_from_slice(rest);
            eight
        }
    };
    u64::from_le_bytes(eight) >> (at & 7)
}

/// Marks the mails of a list that have the word in one of `parts`.
fn mark(list: &[u8], parts: u8, found: &mut Bits) {
    match Long::of(list) {
        Some(long) if long.same && long.usual & u32::from(parts) == 0 => {}
        Some(long) if long.same || parts == ANYWHERE => {
            if long.low == 0 { found.or_bytes(long.first, long.highs) } else { long.mails(|mail| found.set(mail)) }
        }
        _ => unpack(list, |entry| {
            if entry & u32::from(parts) != 0 {
                found.set(entry >> 4);
            }
        }),
    }
}

#[inline]
fn unpack(list: &[u8], mut each: impl FnMut(u32)) {
    if let Some(long) = Long::of(list) {
        let mut at = 0;
        let mut odd = || long.odd(&mut at).unwrap_or((usize::MAX, 0));
        let (mut before, mut parts) = odd();
        return long.mails(|mail| {
            if before > 0 {
                before -= 1;
                each(mail << 4 | long.usual);
            } else {
                each(mail << 4 | parts);
                (before, parts) = odd();
            }
        });
    }
    if let [a, b, c] = *list {
        return each(u32::from_le_bytes([a, b, c, 0]) << 4 | u32::from(BODY));
    }
    let Some((&head, bits)) = list.split_first() else { return };
    let (low, usual, same) = (u32::from(head & 31), 1 << (head >> 5 & 3), head >> 7 == 1);
    let (mut at, mut next) = (0, 0u32);
    loop {
        let (mut seen, mut high) = (look(bits, at), 0);
        while seen == 0 {
            let zeros = 64 - (at & 7);
            at += zeros;
            high += zeros as u32;
            if at >> 3 >= bits.len() {
                return;
            }
            seen = look(bits, at);
        }
        let zeros = seen.trailing_zeros();
        at += zeros as usize + 1;
        // Low bits and parts are 32 at most.
        seen = if zeros < 24 { seen >> (zeros + 1) } else { look(bits, at) };
        let mail = next.wrapping_add((high + zeros) << low | seen as u32 & ((1 << low) - 1));
        next = mail.wrapping_add(1);
        at += low as usize;
        seen >>= low;
        let parts = if same {
            usual
        } else if seen & 1 == 1 {
            at += 1;
            usual
        } else {
            at += 5;
            seen as u32 >> 1 & 15
        };
        each(mail << 4 | parts);
    }
}

/// So many words lie together. Each is written as what differs from the one before it.
const BLOCK: usize = 64;
/// In front of a block: how many bytes its words take, and a bit for each word that only one mail has. Those are most words, and their lists
/// all have the same length, so it is not written for them.
const TOP: usize = 10;
/// The length of such a list.
const ONE: usize = 3;
/// A beginning of up to three letters whose words have lists that are more than this part of the file gets one list of its own, if that is much
/// shorter. A part and not a size, because the files of one index differ in size, and one without such lists would hold up all others.
const WIDE: usize = 800;
/// Much shorter means this many times. With 8 the index of 230,000 mails is 2 MB smaller, and a key takes 0.02 ms more.
const SHORTER: usize = 5;

/// blocks | lists of beginnings | first eight letters of each block | where each block starts | the beginnings with their lists |
/// number of words, of blocks and of beginnings, mark. A block: bytes of its words | words, each with the length of its list | lists.
struct Writer<W> {
    out: W,
    at: usize,
    count: usize,
    keys: Vec<u8>,
    starts: Vec<u8>,
    words: Vec<u8>,
    ones: u64,
    lists: Vec<u8>,
    last: Vec<u8>,
}

const MARK: &[u8; 4] = b"wrd4";
const FOOT: usize = 16;

fn small(n: usize) -> io::Result<[u8; 4]> {
    u32::try_from(n).map(u32::to_le_bytes).map_err(|_| io::Error::other("a word file may not pass 4 GB"))
}

impl<W: Write> Writer<W> {
    fn new(out: W) -> Self {
        Self { out, at: 0, count: 0, keys: vec![], starts: vec![], words: vec![], ones: 0, lists: vec![], last: vec![] }
    }

    /// Words must come in rising order.
    fn word(&mut self, word: &[u8], list: &[u8]) -> io::Result<()> {
        if self.count.is_multiple_of(BLOCK) {
            self.block()?;
            self.keys.extend(key(word).to_le_bytes());
            self.starts.extend(small(self.at)?);
            self.last.clear();
        }
        let shared = word.iter().zip(&self.last).take_while(|(a, b)| a == b).count();
        let own = word.len() - shared;
        if shared < 16 && own < 16 {
            self.words.push((shared << 4 | own) as u8);
        } else {
            self.words.extend([0, shared as u8, own as u8]);
        }
        self.words.extend(&word[shared..]);
        let mut len = list.len();
        if len == ONE {
            self.ones |= 1 << (self.count % BLOCK);
        } else {
            while len >= 128 {
                self.words.push(len as u8 | 128);
                len >>= 7;
            }
            self.words.push(len as u8);
        }
        self.lists.extend(list);
        self.last.truncate(shared);
        self.last.extend(&word[shared..]);
        self.count += 1;
        Ok(())
    }

    fn block(&mut self) -> io::Result<()> {
        if !self.words.is_empty() {
            self.out.write_all(&(self.words.len() as u16).to_le_bytes())?;
            self.out.write_all(&std::mem::take(&mut self.ones).to_le_bytes())?;
            self.out.write_all(&self.words)?;
            self.out.write_all(&self.lists)?;
            self.at += TOP + self.words.len() + self.lists.len();
            self.words.clear();
            self.lists.clear();
        }
        Ok(())
    }

    fn close(mut self, wide: Vec<Wide>) -> io::Result<W> {
        self.block()?;
        self.starts.extend(small(self.at)?);
        let mut table = vec![];
        for (start, list) in &wide {
            table.extend(start);
            table.extend(small(self.at)?);
            table.extend(small(list.len())?);
            self.out.write_all(list)?;
            self.at += list.len();
        }
        for part in [&self.keys, &self.starts, &table] {
            self.out.write_all(part)?;
        }
        for n in [self.count, self.keys.len() / 8, wide.len()] {
            self.out.write_all(&small(n)?)?;
        }
        self.out.write_all(MARK)?;
        Ok(self.out)
    }
}

/// A beginning, and the list of all mails that have a word like that.
type Wide = ([u8; 4], Vec<u8>);

/// The lists for beginnings, each first letter on its own, by as many threads as there are processors.
fn wide(blocks: Blocks, most: usize) -> Vec<Wide> {
    let letters: Vec<u8> = (b'0'..=b'9').chain(b'a'..=b'z').collect();
    let (next, done) = (AtomicUsize::new(0), Mutex::new(vec![]));
    std::thread::scope(|threads| {
        for _ in 0..self::threads() {
            threads.spawn(|| {
                let (mut parts, mut entries) = (vec![], vec![]);
                while let Some(first) = letters.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut starts = vec![vec![*first]];
                    while let Some(start) = starts.pop() {
                        if blocks.bytes_of(&start) < most {
                            continue;
                        }
                        if start.len() < 3 {
                            starts.extend(letters.iter().map(|next| [&start[..], &[*next]].concat()));
                        }
                        let mut bytes = 0;
                        parts.fill(0u8);
                        blocks.each(&start, false, |found| {
                            bytes += found.len();
                            unpack(found, |entry| {
                                let mail = entry as usize >> 4;
                                if mail >= parts.len() {
                                    parts.resize(mail + mail / 4 + 1, 0);
                                }
                                parts[mail] |= entry as u8 & 15;
                            });
                        });
                        entries.clear();
                        entries.extend(parts.iter().enumerate().filter(|(_, parts)| **parts != 0).map(|(mail, parts)| (mail as u32) << 4 | u32::from(*parts)));
                        let mut list = vec![];
                        pack(&mut entries, &mut list);
                        if bytes > most && list.len() * SHORTER < bytes {
                            done.lock().expect("no thread panics while it holds this").push((four_letters(&start), list));
                        }
                    }
                }
            });
        }
    });
    // In the same order each time, whichever thread was the first.
    let mut all = done.into_inner().expect("no thread panics while it holds this");
    all.sort_unstable_by_key(|(start, _)| *start);
    all
}

/// Makes a file that is either whole or not there.
fn keep(path: &Path, write: impl FnOnce(File) -> io::Result<File>) -> io::Result<()> {
    let part = path.with_extension("part");
    write(File::options().read(true).write(true).create(true).truncate(true).open(&part)?)?.sync_all()?;
    fs::rename(part, path)
}

fn four(bytes: &[u8], n: usize) -> usize {
    u32::from_le_bytes(bytes[4 * n..4 * n + 4].try_into().expect("four bytes")) as usize
}

/// The words of a file and their lists.
#[derive(Clone, Copy)]
struct Blocks<'a> {
    bytes: &'a [u8],
    keys: &'a [u8],
    starts: &'a [u8],
    count: usize,
}

impl<'a> Blocks<'a> {
    /// The first block whose first word does not come before `word`.
    fn seek(&self, word: &[u8]) -> usize {
        let (mut low, mut high, wanted) = (0, self.keys.len() / 8, key(word));
        while low < high {
            let middle = low.midpoint(high);
            let first = u64::from_le_bytes(self.keys[8 * middle..8 * middle + 8].try_into().expect("eight bytes"));
            let before = first < wanted || first == wanted && word.len() > 8 && {
                let mut words = self.from(middle);
                words.next() && words.word.as_slice() < word
            };
            if before { low = middle + 1 } else { high = middle }
        }
        low
    }

    /// Before the first word with this key or a higher one, by less than two blocks.
    fn near(self, key: u64) -> Cursor<'a> {
        self.from(self.keys.as_chunks().0.partition_point(|first| u64::from_le_bytes(*first) < key).saturating_sub(1))
    }

    fn from(self, block: usize) -> Cursor<'a> {
        Cursor { all: self, block, left: 0, words: &[], ones: 0, lists: &[], word: Vec::with_capacity(LONGEST), key: 0, list: &[] }
    }

    /// About how many bytes the words that begin like this have in the file, or somewhat more.
    fn bytes_of(&self, start: &[u8]) -> usize {
        let mut after = start.to_vec();
        *after.last_mut().expect("at least one letter") += 1;
        four(self.starts, self.seek(&after)) - four(self.starts, self.seek(start).saturating_sub(1))
    }

    /// Hands over the list of `word`, or of every word that begins like it.
    fn each(&self, word: &[u8], whole: bool, mut each: impl FnMut(&'a [u8])) {
        let mut words = self.from(self.seek(word).saturating_sub(1));
        while words.next() {
            if words.word.starts_with(word) && (!whole || words.word.len() == word.len()) {
                each(words.list);
            } else if words.word.as_slice() > word {
                return;
            }
        }
    }
}

struct Cursor<'a> {
    all: Blocks<'a>,
    /// The next block, and what is left of this one.
    block: usize,
    left: usize,
    words: &'a [u8],
    ones: u64,
    lists: &'a [u8],
    word: Vec<u8>,
    /// The start of the word as a number, which is faster to compare.
    key: u64,
    list: &'a [u8],
}

impl Cursor<'_> {
    fn next(&mut self) -> bool {
        if self.left == 0 {
            if self.block * BLOCK >= self.all.count {
                return false;
            }
            let block = &self.all.bytes[four(self.all.starts, self.block)..four(self.all.starts, self.block + 1)];
            (self.words, self.lists) = block[TOP..].split_at(usize::from(u16::from_le_bytes([block[0], block[1]])));
            self.ones = u64::from_le_bytes(*block[2..].first_chunk().expect("every block has a top"));
            self.left = (self.all.count - self.block * BLOCK).min(BLOCK);
            self.block += 1;
            self.word.clear();
        }
        self.left -= 1;
        let (shared, own, at) = match self.words[0] {
            0 => (usize::from(self.words[1]), usize::from(self.words[2]), 3),
            both => (usize::from(both >> 4), usize::from(both & 15), 1),
        };
        self.word.truncate(shared);
        self.word.extend(&self.words[at..at + own]);
        self.key = key(&self.word);
        self.words = &self.words[at + own..];
        let (mut len, mut shift) = (if self.ones & 1 == 1 { ONE } else { 0 }, 0);
        while self.ones & 1 == 0 {
            let byte = self.words[0];
            self.words = &self.words[1..];
            len |= usize::from(byte & 127) << shift;
            shift += 7;
            if byte < 128 {
                break;
            }
        }
        self.ones >>= 1;
        (self.list, self.lists) = self.lists.split_at(len);
        true
    }
}

/// Where the parts of a file are.
#[derive(Clone, Copy)]
struct Layout {
    count: usize,
    keys: usize,
    starts: usize,
    wide: usize,
}

impl Layout {
    fn of(bytes: &[u8]) -> io::Result<Self> {
        let broken = || io::Error::other("this word file is damaged");
        let foot = bytes.len().checked_sub(FOOT).filter(|_| bytes.ends_with(MARK)).ok_or_else(broken)?;
        let [count, blocks, wides] = [0, 1, 2].map(|n| four(&bytes[foot..], n));
        let keys = foot.checked_sub(12 * wides + 4 * (blocks + 1) + 8 * blocks).ok_or_else(broken)?;
        let starts = keys + 8 * blocks;
        if count.div_ceil(BLOCK) != blocks || four(&bytes[starts..], blocks) > keys {
            return Err(broken());
        }
        Ok(Self { count, keys, starts, wide: starts + 4 * (blocks + 1) })
    }

    fn blocks(self, bytes: &[u8]) -> Blocks<'_> {
        Blocks { bytes, keys: &bytes[self.keys..self.starts], starts: &bytes[self.starts..self.wide], count: self.count }
    }
}

struct Segment {
    map: Mmap,
    path: PathBuf,
    /// The first and last of the numbered files that went into this one.
    span: (u32, u32),
    layout: Layout,
}

impl Segment {
    /// None for a file of an earlier version.
    fn open(path: PathBuf, span: (u32, u32)) -> io::Result<Option<Self>> {
        // SAFETY: only this program writes the file, and never again once it has this name.
        let map = unsafe { Mmap::map(&File::open(&path)?)? };
        if map.last_chunk::<4>().is_some_and(|mark| mark.starts_with(b"wrd") && mark < MARK) {
            return Ok(None);
        }
        Ok(Some(Self { layout: Layout::of(&map)?, map, path, span }))
    }

    fn find(&self, word: &[u8], whole: bool, parts: u8, found: &mut Bits) {
        let start = four_letters(word);
        let mut wide = self.map[self.layout.wide..self.map.len() - FOOT].chunks_exact(12);
        match wide.find(|wide| !whole && word.len() < 4 && wide[..4] == start) {
            Some(wide) => mark(&self.map[four(wide, 1)..four(wide, 1) + four(wide, 2)], parts, found),
            None => self.layout.blocks(&self.map).each(word, whole, |list| mark(list, parts, found)),
        }
    }
}

/// Which mails stay. A mail that came after the look into the store has a higher number, and stays too.
struct Kept<'a>(&'a Bits, u32);

impl Kept<'_> {
    fn has(&self, entry: u32) -> bool {
        entry >> 4 >= self.1 || self.0.has(entry >> 4)
    }
}

/// Words in rising order with their lists: the letters and the lists behind each other, and where those of each word end.
#[derive(Default)]
struct Joined {
    words: Vec<u8>,
    lists: Vec<u8>,
    ends: Vec<(usize, usize)>,
}

/// Joins the words from one key up to another. With `kept` it leaves out those of all other mails.
fn join_some(parts: &[Blocks], from: u64, to: Option<u64>, kept: Option<&Kept>) -> Joined {
    let (mut out, mut entries, mut packed, mut same) = (Joined::default(), vec![], vec![], vec![]);
    let mut parts: Vec<Cursor> = parts.iter().map(|part| part.near(from)).collect();
    parts.retain_mut(|part| loop {
        match part.next() {
            true if part.key < from => {}
            more => break more,
        }
    });
    while let Some(first) = parts.iter().map(|part| part.key).min().filter(|first| to.is_none_or(|to| *first < to)) {
        same.clear();
        for n in (0..parts.len()).filter(|n| parts[*n].key == first) {
            match same.first().map_or(Order::Equal, |best: &usize| parts[n].word.cmp(&parts[*best].word)) {
                Order::Less => same = vec![n],
                Order::Equal => same.push(n),
                Order::Greater => {}
            }
        }
        if let ([only], None) = (&same[..], kept) {
            // A word of one file only is taken over as it is.
            packed.clear();
            packed.extend(parts[*only].list);
        } else {
            entries.clear();
            same.iter().for_each(|n| unpack(parts[*n].list, |entry| if kept.is_none_or(|kept| kept.has(entry)) { entries.push(entry) }));
            pack(&mut entries, &mut packed);
        }
        if !packed.is_empty() {
            out.words.extend(&parts[same[0]].word);
            out.lists.extend(&packed);
            out.ends.push((out.words.len(), out.lists.len()));
        }
        // From the back, so that the numbers of the others still hold when one is through.
        for n in same.iter().rev() {
            if !parts[*n].next() {
                parts.remove(*n);
            }
        }
    }
    out
}

/// Makes one file of several, a stretch of the alphabet at a time. Several threads each join every so many-th stretch, and this one writes them
/// in their order, so the file is the same as one thread would make it.
fn merge(parts: &[Blocks], path: &Path, kept: Option<&Kept>, beginnings: bool) -> io::Result<()> {
    let largest = parts.iter().max_by_key(|part| part.keys.len()).map_or(&[][..], |part| part.keys);
    let each = (largest.len() / 8 / 256).max(64);
    let mut starts: Vec<u64> = largest.as_chunks().0.iter().step_by(each).map(|key| u64::from_le_bytes(*key)).collect();
    starts.dedup();
    starts.first_mut().into_iter().for_each(|first| *first = 0);
    let (starts, threads) = (&starts, threads().min(starts.len()));
    keep(path, |file| {
        let mut out = Writer::new(BufWriter::with_capacity(1 << 18, file));
        thread::scope(|scope| {
            let joined: Vec<Receiver<Joined>> = (0..threads)
                .map(|thread| {
                    let (done, joined) = sync_channel(1);
                    scope.spawn(move || {
                        (thread..starts.len()).step_by(threads).all(|n| done.send(join_some(parts, starts[n], starts.get(n + 1).copied(), kept)).is_ok());
                    });
                    joined
                })
                .collect();
            for n in 0..starts.len() {
                let some = joined[n % threads].recv().map_err(|_| io::Error::other("a thread that joins words has stopped"))?;
                let mut from = (0, 0);
                for to in some.ends {
                    out.word(&some.words[from.0..to.0], &some.lists[from.1..to.1])?;
                    from = to;
                }
            }
            Ok::<_, io::Error>(())
        })?;
        out.block()?;
        out.out.flush()?;
        if !beginnings {
            return Ok(out.close(vec![])?.into_inner()?);
        }
        // SAFETY: only this program writes the file, and from here on only behind what is read.
        let map = unsafe { Mmap::map(out.out.get_ref())? };
        let starts = [&out.starts[..], &small(out.at)?].concat();
        let lists = wide(Blocks { bytes: &map, keys: &out.keys, starts: &starts, count: out.count }, (out.at / WIDE).max(1 << 10));
        Ok(out.close(lists)?.into_inner()?)
    })
}

#[derive(Default)]
struct State {
    files: Vec<Arc<Segment>>,
    /// Being written to a file right now. It stays here so that a search meanwhile still finds it.
    closing: Arc<Fresh>,
    fresh: Fresh,
    /// While much comes in, the texts wait here for the threads that take them apart.
    waiting: Option<Texts>,
    next: u32,
}

/// Texts behind each other, and for each piece its mail, its part and where it ends.
#[derive(Default)]
struct Texts {
    text: String,
    pieces: Vec<(u32, u8, usize)>,
}

/// So many threads take texts apart and join files. Half of the cores stay free for the person.
fn threads() -> usize {
    thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 8))
}

/// Can be searched from one thread while another one adds mail.
pub struct Words {
    dir: PathBuf,
    state: RwLock<State>,
    writing: Mutex<()>,
    cleaning: Mutex<()>,
}

/// Lies beside the word files for as long as they may have words of mails that are gone.
const UNCLEAN: &str = "unclean";

impl Words {
    pub fn open(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let mut files = vec![];
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            let span = name.strip_suffix(".words").and_then(|n| n.split_once('-')).and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)));
            match span {
                Some(span) => match Segment::open(path.clone(), span)? {
                    Some(file) => files.push(file),
                    None => fs::remove_file(path)?,
                },
                None if name.ends_with(".part") || name.ends_with(".clean") => fs::remove_file(path)?,
                None => {}
            }
        }
        // A crash between writing a joined file and removing its parts leaves both.
        files.sort_by_key(|f| (f.span.0, u32::MAX - f.span.1));
        let (mut kept, mut end) = (vec![], None);
        for file in files {
            if end.is_some_and(|end| file.span.1 <= end) {
                fs::remove_file(&file.path)?;
            } else {
                end = Some(file.span.1);
                kept.push(Arc::new(file));
            }
        }
        let state = State { files: kept, next: end.map_or(0, |end| end + 1), ..State::default() };
        Ok(Self { dir: dir.into(), state: RwLock::new(state), writing: Mutex::default(), cleaning: Mutex::default() })
    }

    /// Adds parts of one mail. They count as kept only once `flush` returns their number. Adding the same again does no harm.
    pub fn add(&self, mail: u32, parts: &[(u8, &str)]) {
        let mut state = self.state.write().expect("no thread panics while it holds this");
        if let Some(waiting) = &mut state.waiting {
            for (part, text) in parts {
                waiting.text.push_str(text);
                waiting.pieces.push((mail, *part, waiting.text.len()));
            }
            return;
        }
        state.fresh.mails.push(mail);
        for (part, text) in parts {
            state.fresh.add(mail, *part, text);
        }
    }

    pub fn is_full(&self) -> bool {
        self.state.read().expect("no thread panics while it holds this").fresh.size() > FULL
    }

    /// Takes in mails for as long as `more` adds some, and tells it which mails are now safely on disk. A few mails just join the newest ones. When
    /// there are many, several threads take the texts apart, another one writes the files, and a search finds those mails once they are in a file.
    pub fn fill<E: From<io::Error>>(&self, mut more: impl FnMut(&[u32]) -> Result<bool, E>) -> Result<(), E> {
        while more(&[])? {
            if self.is_full() {
                return self.fill_with_many(more);
            }
        }
        Ok(())
    }

    fn fill_with_many<E: From<io::Error>>(&self, mut more: impl FnMut(&[u32]) -> Result<bool, E>) -> Result<(), E> {
        let state = || self.state.write().expect("no thread panics while it holds this");
        let (mut first, since) = {
            let mut state = state();
            state.waiting = Some(Texts::default());
            (Some(std::mem::take(&mut state.fresh)), state.next)
        };
        thread::scope(|scope| {
            let (texts, waiting) = sync_channel::<Texts>(1);
            let (packed, joining) = sync_channel::<(Vec<u8>, Vec<u32>)>(1);
            let (safe, kept) = channel();
            // It ends with the last thread that reads from it, so that nobody waits for threads that are gone.
            let waiting = Arc::new(Mutex::new(waiting));
            for _ in 0..threads() {
                let (waiting, packed, mut fresh) = (waiting.clone(), packed.clone(), first.take().unwrap_or_default());
                scope.spawn(move || {
                    loop {
                        let texts = waiting.lock().expect("no thread panics while it holds this").recv();
                        let mut from = 0;
                        for (mail, part, to) in texts.iter().flat_map(|texts| &texts.pieces) {
                            if fresh.mails.last() != Some(mail) {
                                fresh.mails.push(*mail);
                            }
                            fresh.add(*mail, *part, &texts.as_ref().expect("it has pieces").text[from..*to]);
                            from = *to;
                        }
                        if fresh.size() > PIECE || texts.is_err() && !fresh.mails.is_empty() {
                            let full = std::mem::take(&mut fresh);
                            if packed.send((full.pack(), full.mails)).is_err() {
                                return;
                            }
                        }
                        if texts.is_err() {
                            return;
                        }
                    }
                });
            }
            drop((waiting, packed));
            let joined = scope.spawn(move || {
                let (mut lists, mut mails) = (vec![], vec![]);
                for (list, of) in joining {
                    lists.push(list);
                    mails.extend(of);
                    if lists.len() == AT_ONCE {
                        self.join(&lists, None)?;
                        lists.clear();
                        // Nobody listens any more when `more` has failed. The store then hands these over again, which does no harm.
                        let _ = safe.send(std::mem::take(&mut mails));
                    }
                }
                self.join(&lists, Some(since))?;
                Ok::<_, io::Error>(mails)
            });
            let mut fed = || {
                while more(&kept.try_iter().flatten().collect::<Vec<_>>())? {
                    let new = state().waiting.replace(Texts::default()).unwrap_or_default();
                    if texts.send(new).is_err() {
                        break;
                    }
                }
                Ok::<_, E>(())
            };
            let fed = fed();
            let rest = state().waiting.take().unwrap_or_default();
            let _ = texts.send(rest);
            drop(texts);
            let last = joined.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            fed?;
            let mut safe: Vec<u32> = kept.try_iter().flatten().collect();
            safe.extend(last?);
            more(&safe).map(|_| ())
        })
    }

    /// Writes the newest mails to a file and returns the mails that are now safely on disk.
    pub fn flush(&self) -> io::Result<Vec<u32>> {
        let closing = {
            let mut state = self.state.write().expect("no thread panics while it holds this");
            if state.closing.mails.is_empty() {
                state.closing = Arc::new(std::mem::take(&mut state.fresh));
            }
            state.closing.clone()
        };
        let packed = if closing.mails.is_empty() { vec![] } else { vec![closing.pack()] };
        self.join(&packed, Some(u32::MAX))?;
        Ok(closing.mails.clone())
    }

    /// Makes one file of new lists. The last of many takes along the files from number `since` on, and all that are not much larger, which keeps
    /// their number small. Only such a file gets lists of beginnings: the others are soon joined again.
    fn join(&self, new: &[Vec<u8>], since: Option<u32>) -> io::Result<()> {
        let _one_at_a_time = self.writing.lock().expect("no thread panics while it holds this");
        let state = || self.state.write().expect("no thread panics while it holds this");
        let (files, next) = {
            let state = state();
            (state.files.clone(), state.next)
        };
        let (mut from, mut size) = (files.len(), new.iter().map(Vec::len).sum::<usize>());
        while let (Some(since), Some(file)) = (since, from.checked_sub(1).map(|n| &files[n])) {
            if file.span.1 < since && file.map.len() >= (2 * size).max(FULL) {
                break;
            }
            from -= 1;
            size += file.map.len();
        }
        if new.is_empty() && files.len() - from < 2 {
            return Ok(());
        }
        let n = if new.is_empty() { next - 1 } else { next };
        let span = (files.get(from).map_or(n, |file| file.span.0), n);
        let path = self.dir.join(format!("{}-{}.words", span.0, span.1));
        if let ([only], true) = (new, from == files.len()) {
            keep(&path, |mut file| file.write_all(only).map(|()| file))?;
        } else {
            let mut parts: Vec<Blocks> = files[from..].iter().map(|file| file.layout.blocks(&file.map)).collect();
            for list in new {
                parts.push(Layout::of(list)?.blocks(list));
            }
            merge(&parts, &path, None, since.is_some())?;
        }
        let file = Arc::new(Segment::open(path, span)?.expect("it was just written"));
        {
            let mut state = state();
            state.files.splice(from.., [file]);
            if since == Some(u32::MAX) {
                state.closing = Arc::default();
            }
            state.next = n + 1;
        }
        for old in &files[from..] {
            fs::remove_file(&old.path)?;
        }
        Ok(())
    }

    /// Many mails are about to go. Until `clean` has run to its end, the words say after each start that they are not clean.
    pub fn soil(&self) -> io::Result<()> {
        File::create(self.dir.join(UNCLEAN)).map(drop)
    }

    pub fn is_unclean(&self) -> bool {
        self.dir.join(UNCLEAN).exists()
    }

    /// Writes the files again without the words of mails that are not in `kept`. Those from number `next` on are newer than that and stay. Call `flush`
    /// before, because this only looks into the files. A search and new mail go on meanwhile: the long part of it works on files that nobody changes,
    /// and only the exchange at the end takes the lock.
    pub fn clean(&self, kept: &Bits, next: u32) -> io::Result<()> {
        let _one_at_a_time = self.cleaning.lock().expect("no thread panics while it holds this");
        self.soil()?;
        loop {
            let files = self.state.read().expect("no thread panics while it holds this").files.clone();
            let (Some(first), Some(last)) = (files.first(), files.last()) else { break };
            let span = (first.span.0, last.span.1);
            let (path, clean) = (self.dir.join(format!("{}-{}.words", span.0, span.1)), self.dir.join("all.clean"));
            merge(&files.iter().map(|file| file.layout.blocks(&file.map)).collect::<Vec<_>>(), &clean, Some(&Kept(kept, next)), true)?;
            let _writing = self.writing.lock().expect("no thread panics while it holds this");
            let mut state = self.state.write().expect("no thread panics while it holds this");
            if state.files.len() < files.len() || !files.iter().zip(&state.files).all(|(a, b)| Arc::ptr_eq(a, b)) {
                // New mail was joined with one of these files, so that one would be lost.
                continue;
            }
            fs::rename(&clean, &path)?;
            let file = Arc::new(Segment::open(path.clone(), span)?.expect("it was just written"));
            state.files.splice(..files.len(), [file]);
            drop(state);
            for old in files.iter().filter(|old| old.path != path) {
                fs::remove_file(&old.path)?;
            }
            break;
        }
        fs::remove_file(self.dir.join(UNCLEAN))
    }

    /// Marks every mail with a word that is `word`, or only starts like it, in one of `parts`.
    pub fn find(&self, word: &str, whole: bool, parts: u8, found: &mut Bits) {
        let word = &word.as_bytes()[..word.floor_char_boundary(LONGEST)];
        if word.is_empty() {
            return;
        }
        let mut mark = |entry: u32| {
            if entry & u32::from(parts) != 0 {
                found.set(entry >> 4);
            }
        };
        let (files, closing) = {
            let state = self.state.read().expect("no thread panics while it holds this");
            state.fresh.find(word, whole, &mut mark);
            (state.files.clone(), state.closing.clone())
        };
        closing.find(word, whole, &mut mark);
        files.iter().for_each(|file| file.find(word, whole, parts, found));
    }

    /// Nothing is kept yet, or it was of an earlier version and is gone. The store then has to hand over all mails again.
    pub fn is_new(&self) -> bool {
        self.state.read().expect("no thread panics while it holds this").next == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> Vec<String> {
        let mut words = vec![];
        split(text, |w| words.push(w.into()));
        words
    }

    #[test]
    fn splits_like_a_person_reads() {
        assert_eq!(list("Re: Invoice-0231, café Ångström <budi.s@mail.example>"), ["re", "invoice", "0231", "cafe", "angstrom", "budi", "s", "mail", "example"]);
        assert_eq!(list("價格 ok 价格表"), ["價", "格", "ok", "价", "格", "表"]);
        assert_eq!(list("cafe\u{301} ﬁnal"), ["cafe", "final"]);
        assert_eq!(list(&"x".repeat(99))[0].len(), LONGEST);
    }

    /// Random mails added in random order, some twice, flushed and reopened at random moments, against a plain look at every text.
    #[test]
    fn finds_what_a_plain_look_finds() {
        let dir = std::env::temp_dir().join(format!("words-{}", std::process::id()));
        for seed in 0..20 {
            let _ = fs::remove_dir_all(&dir);
            let mut state = seed * 7919 + 1;
            let mut random = |n: usize| {
                state = (state as u64).wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407) as usize;
                (state >> 33) % n
            };
            let mut words = Words::open(&dir).unwrap();
            let mut mails: Vec<Option<[String; 2]>> = vec![None; 400];
            let mut kept = std::collections::HashSet::new();
            for _ in 0..600 {
                let mail = random(400);
                let text = mails[mail].get_or_insert_with(|| {
                    [2, 12].map(|n| (0..1 + random(n)).map(|_| "abcde"[..].chars().cycle().skip(random(5)).step_by(1 + random(3)).take(1 + random(4)).collect::<String>()).collect::<Vec<_>>().join(" "))
                });
                words.add(mail as u32, &[(SUBJECT, &text[0]), (BODY, &text[1])]);
                if random(25) == 0 {
                    kept.extend(words.flush().unwrap());
                    if random(3) == 0 {
                        // A crash loses what was not flushed. The store then hands those mails over again.
                        words = Words::open(&dir).unwrap();
                    }
                    for n in (0..400).filter(|n| mails[*n].is_some() && !kept.contains(&(*n as u32))) {
                        let text = mails[n].as_ref().unwrap();
                        words.add(n as u32, &[(SUBJECT, &text[0]), (BODY, &text[1])]);
                    }
                }
            }
            for word in ["a", "ab", "abc", "bd", "c", "ca", "e", "eb", "zz", "abcd"] {
                for (whole, parts) in [(false, ANYWHERE), (true, ANYWHERE), (false, SUBJECT), (true, BODY)] {
                    let (mut found, mut real) = (Bits::new(400), Bits::new(400));
                    words.find(word, whole, parts, &mut found);
                    for (n, text) in mails.iter().enumerate() {
                        let Some(text) = text else { continue };
                        let hit = |bit: u8, text: &str| parts & bit != 0 && text.split(' ').any(|w| if whole { w == word } else { w.starts_with(word) });
                        if hit(SUBJECT, &text[0]) || hit(BODY, &text[1]) {
                            real.set(n as u32);
                        }
                    }
                    assert_eq!(found, real, "{word} whole {whole} parts {parts} seed {seed}");
                }
            }
            assert!(words.state.read().unwrap().files.len() < 9);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn filling_keeps_every_mail_once() {
        let dir = std::env::temp_dir().join(format!("words-fill-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let words = Words::open(&dir).unwrap();
        let (mut next, mut kept) = (0u32, vec![]);
        words.fill(|safe| {
            kept.extend(safe);
            let from = next;
            next = (next + 500).min(20_000);
            (from..next).for_each(|mail| words.add(mail, &[(BODY, &(0..90).map(|n| format!("w{} ", mail * 7 % 1000 + n)).collect::<String>())]));
            Ok::<_, io::Error>(from < next)
        })
        .unwrap();
        kept.extend(words.flush().unwrap());
        kept.sort_unstable();
        assert_eq!(kept, (0..20_000).collect::<Vec<_>>());
        let files = words.state.read().unwrap().files.iter().filter(|file| file.map.len() < FULL).count();
        assert!(files < 2, "{files} small files are left");
        let mut found = Bits::new(20_000);
        words.find("w0", true, ANYWHERE, &mut found);
        assert_eq!(found.count(), 20);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn lists_come_back_as_they_went() {
        let mut state = 7u64;
        let mut random = |below: u64| {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) % below
        };
        for round in 0..400 {
            // From one mail to thousands, side by side or with the largest gaps there are.
            let (count, far, own) = (1 + random(1 << (round % 13)), 1 + random(1 << (round % 28)), random(3));
            let (mut mail, mut entries) = (random(1 << (round % 28)), vec![]);
            for _ in 0..count {
                if mail >= 1 << 28 {
                    break;
                }
                entries.push((mail as u32) << 4 | if random(3) < own { 1 + random(15) as u32 } else { u32::from(BODY) });
                mail += 1 + if random(9) == 0 { random(far) } else { random(1 + far / 99) };
            }
            let (mut list, mut back) = (vec![], vec![]);
            pack(&mut entries.clone(), &mut list);
            unpack(&list, |entry| back.push(entry));
            assert_eq!(back, entries, "round {round}");
        }
    }

    #[test]
    fn lists_of_beginnings_hold_what_their_words_hold() {
        let mut fresh = Fresh::default();
        for n in 0..90_000u32 {
            fresh.add(n * 7919 % 20_000, [FROM, SUBJECT, BODY][n as usize % 3], &format!("ab{n} c{}", n % 5));
        }
        let packed = fresh.pack();
        let blocks = Layout::of(&packed).unwrap().blocks(&packed);
        let lists = wide(blocks, 64 << 10);
        assert!(lists.iter().any(|(start, _)| start == b"ab\0\0") && !lists.iter().any(|(start, _)| start[0] == b'c'));
        for (start, list) in lists {
            let word: Vec<u8> = start.into_iter().take_while(|letter| *letter != 0).collect();
            let (mut one, mut all) = (std::collections::BTreeMap::new(), std::collections::BTreeMap::new());
            unpack(&list, |entry| *one.entry(entry >> 4).or_insert(0) |= entry & 15);
            blocks.each(&word, false, |list| unpack(list, |entry| *all.entry(entry >> 4).or_insert(0) |= entry & 15));
            assert_eq!(one, all);
        }
    }

    /// Mails come in and are looked for while the words of others are taken out, against an index that never had them.
    #[test]
    fn a_removed_account_leaves_no_words() {
        let dir = std::env::temp_dir().join(format!("words-clean-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let text = |n: u32| format!("all{} w{} x{} {}", n % 7, n * 7919 % 5_000, n % 90, if n % 3 == 0 { format!("secret{n}") } else { format!("open{n}") });
        const OLD: u32 = 30_000;
        const ALL: u32 = 36_000;
        let (words, never) = (Words::open(&dir.join("a")).unwrap(), Words::open(&dir.join("b")).unwrap());
        for n in 0..OLD {
            words.add(n, &[(SUBJECT, &text(n))]);
            if n % 9_000 == 0 {
                words.flush().unwrap();
            }
        }
        let mut kept = Bits::new(OLD as usize);
        (0..OLD).filter(|n| n % 3 != 0).for_each(|n| kept.set(n));
        words.flush().unwrap();
        words.soil().unwrap();
        thread::scope(|scope| {
            scope.spawn(|| words.clean(&kept, OLD).unwrap());
            for n in OLD..ALL {
                words.add(n, &[(SUBJECT, &text(n))]);
                if n % 500 == 0 {
                    words.flush().unwrap();
                    let mut found = Bits::new(ALL as usize);
                    words.find(&format!("open{}", n - n % 3 - 2), true, ANYWHERE, &mut found);
                    assert_eq!(found.count(), 1);
                }
            }
        });
        words.flush().unwrap();
        (0..ALL).filter(|n| *n >= OLD || kept.has(*n)).for_each(|n| never.add(n, &[(SUBJECT, &text(n))]));
        never.flush().unwrap();
        for words in [words, Words::open(&dir.join("a")).unwrap()] {
            assert!(!words.is_unclean());
            for look in ["all3", "w", "w77", "x5", "secret", "secret3", "secret30003", "open", "open1", "o"] {
                for whole in [false, true] {
                    let (mut a, mut b) = (Bits::new(ALL as usize), Bits::new(ALL as usize));
                    words.find(look, whole, ANYWHERE, &mut a);
                    never.find(look, whole, ANYWHERE, &mut b);
                    assert_eq!(a, b, "{look}");
                }
            }
        }
        // Joined into one file each, both are the same to the last byte: as if those mails had never been here.
        let words = Words::open(&dir.join("a")).unwrap();
        let file = |words: &Words| {
            words.clean(&kept, OLD).unwrap();
            let files: Vec<PathBuf> = fs::read_dir(&words.dir).unwrap().map(|file| file.unwrap().path()).collect();
            assert_eq!(files.len(), 1, "{files:?}");
            fs::read(&files[0]).unwrap()
        };
        assert!(file(&words) == file(&never));
        // The last account goes, and then comes another one.
        never.flush().unwrap();
        never.clean(&Bits::default(), ALL).unwrap();
        never.add(ALL, &[(BODY, "again")]);
        never.flush().unwrap();
        let never = Words::open(&dir.join("b")).unwrap();
        let mut found = Bits::new(ALL as usize + 1);
        never.find("a", false, ANYWHERE, &mut found);
        assert_eq!((found.count(), found.has(ALL), never.is_unclean()), (1, true, false));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore = "a measurement"]
    fn how_long_the_words_of_an_account_take_to_go() {
        let dir = std::env::temp_dir().join(format!("words-long-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (words, all) = (Words::open(&dir).unwrap(), 230_000u32);
        let mut n = 0;
        words.fill(|_| {
            for _ in 0..1000 {
                // Few words are in many mails, and many are in few.
                let body: String = (0..120u64).map(|k| { let h = (u64::from(n) * 120 + k).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40; format!("w{} ", (1u64 << (h % 18)) + h / 18 % (1u64 << (h % 18))) }).collect();
                words.add(n, &[(BODY, &body)]);
                n += 1;
            }
            Ok::<_, io::Error>(n < all)
        }).unwrap();
        words.flush().unwrap();
        let size = || fs::read_dir(&dir).unwrap().map(|file| file.unwrap().metadata().unwrap().len()).sum::<u64>() as f64 / 1e6;
        let (before, started, mut kept) = (size(), std::time::Instant::now(), Bits::new(all as usize));
        (0..all / 3).for_each(|n| kept.set(n));
        words.clean(&kept, all).unwrap();
        println!("{all} mails: {before:.1} MB before, {:.1} MB without two thirds of them, in {:.0} ms", size(), started.elapsed().as_secs_f64() * 1000.0);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn marks_the_beginnings_of_words() {
        let find = |text: &str, marks: &[&str]| marked(text, &marks.iter().map(|m| m.to_string()).collect::<Vec<_>>());
        assert_eq!(find("Glass vase, GLASS-glassware", &["glass"]), [(0, 5), (12, 17), (18, 23)]);
        assert_eq!(find("😀 Café cafétéria", &["cafet", "ca"]), [(3, 5), (8, 10), (8, 13)]);
        assert_eq!(find("Bill, the billiard bill-é bill", &["bill "]), [(0, 4), (19, 23), (26, 30)]);
        assert_eq!(find("車 car cars", &["車 ", "car "]), [(0, 1), (2, 5)]);
        assert!(find("hourglass", &["glass"]).is_empty());
        assert!(find("glass", &[]).is_empty());
    }

    #[test]
    fn a_crash_while_joining_files_leaves_nothing_behind() {
        let dir = std::env::temp_dir().join(format!("words-crash-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let words = Words::open(&dir).unwrap();
        words.add(1, &[(BODY, "one")]);
        words.flush().unwrap();
        fs::copy(dir.join("0-0.words"), dir.join("copy")).unwrap();
        words.add(2, &[(BODY, "two")]);
        words.flush().unwrap();
        // The joined file is there, one of its parts still too, and a third file was only half written.
        fs::rename(dir.join("copy"), dir.join("0-0.words")).unwrap();
        fs::write(dir.join("2-2.part"), "half").unwrap();
        fs::write(dir.join("all.clean"), "not in its place yet").unwrap();
        let words = Words::open(&dir).unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().map(|f| f.unwrap().file_name()).collect::<Vec<_>>(), ["0-1.words"]);
        assert_eq!(words.state.read().unwrap().next, 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_damaged_file_is_refused() {
        let dir = std::env::temp_dir().join(format!("words-bad-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("0-0.words"), b"nothing like a word file").unwrap();
        assert!(Words::open(&dir).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
