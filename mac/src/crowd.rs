//! Who is in a mail. One line of names stands under its sender, and a press opens everybody with their address, under From, Reply-To, To, Cc and Bcc.
use engine::people::{addresses, groups};
use engine::when;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSMenu, NSMenuItem};
use objc2_core_foundation::CGRect;
use objc2_foundation::NSString;

use crate::draw::{Font, Pen, Theme, rect};
use crate::touch::Touch;

/// A name, or nothing, and an address.
type Person = (String, String);

#[derive(Default)]
pub struct Crowd {
    /// How everybody is called whom the mail went to.
    names: Vec<String>,
    rows: Vec<(&'static str, Vec<Person>)>,
    date: String,
    draft: bool,
    /// Mail that came before the store kept To and Cc apart says it only after the mail service was asked.
    pub known: bool,
}

/// Where everything stands while it is open.
pub struct Placed {
    pub area: CGRect,
    /// The people of all rows, one after the other.
    pub people: Vec<CGRect>,
    /// How high the word before each row stands, and the date after them.
    labels: Vec<f64>,
}

/// The corners of the card with all of them.
pub const ROUND: f64 = 12.0;
const LABEL: f64 = 74.0;
const TOKEN: f64 = 24.0;
/// How far under a name its address stands where both do not fit beside each other.
const UNDER: f64 = 18.0;
const INSET: f64 = 14.0;

impl Crowd {
    /// `call` says how somebody is called in one word or two.
    pub fn new(from: &str, reply: &str, to: &str, date: u32, draft: bool, call: impl Fn(&Person) -> String) -> Self {
        let sender = addresses(from);
        let answers: Vec<Person> = addresses(reply).into_iter().filter(|one| !sender.iter().any(|sender| sender.1 == one.1)).collect();
        let all = addresses(to);
        let names = all.iter().map(call).collect();
        let mut rows = vec![("From", sender), ("Reply-To", answers)];
        let known = groups(to);
        match known {
            Some([to, cc, bcc]) => rows.extend([("To", addresses(to)), ("Cc", addresses(cc)), ("Bcc", addresses(bcc))]),
            None => rows.push((if all.len() > 1 { "To, Cc" } else { "To" }, all)),
        }
        rows.retain(|row| !row.1.is_empty());
        Self { names, rows, date: when::in_full(date), draft, known: known.is_some() }
    }

    /// "To: Me, Budi and 14 more", as many names as there is room for.
    pub fn line(&self, font: &Font, room: f64) -> String {
        if self.names.is_empty() {
            return if self.draft { "To: nobody yet" } else { "To: undisclosed recipients" }.into();
        }
        let whole = format!("To: {}", self.names.join(", "));
        if self.names.len() < 2 || self.names.len() < 200 && font.width(&whole) <= room {
            return whole;
        }
        let short = |count: usize| format!("To: {} and {} more", self.names[..count].join(", "), self.names.len() - count);
        let most = (self.names.len() - 1).min(40);
        (1..=most).rev().map(short).find(|line| font.width(line) <= room).unwrap_or_else(|| short(1))
    }

    /// The same for paper and for VoiceOver: a line for each row, with all addresses.
    pub fn lines(&self) -> Vec<String> {
        self.rows.iter().filter(|row| row.0 != "From").map(|(label, people)| format!("{label}: {}", together(people))).collect()
    }

    fn people(&self) -> impl Iterator<Item = &Person> {
        self.rows.iter().flat_map(|row| &row.1)
    }

    pub fn placed(&self, t: &Theme, y: f64, side: f64, wide: f64) -> Placed {
        let (left, right) = (side + INSET + LABEL, wide - side - INSET);
        let (mut people, mut labels, mut top) = (vec![], vec![], y + 10.0);
        for (_, row) in &self.rows {
            labels.push(top);
            let (mut x, mut high) = (left, TOKEN);
            for (name, address) in row {
                let (name, address) = (if name.is_empty() { 0.0 } else { t.note.width(name) + 6.0 }, t.note.width(address));
                // Half a name beside half an address says nothing, so then the address goes under the name.
                let apart = name > 0.0 && name + address + 14.0 > right - left;
                let room = (if apart { name.max(address) } else { name + address } + 14.0).min(right - left);
                if x > left && (apart || x + room > right) {
                    (x, top) = (left, top + high);
                }
                high = if apart { TOKEN + UNDER } else { TOKEN };
                people.push(rect(x - 7.0, top, room, high));
                x += if apart { right } else { room + 4.0 };
            }
            top += high + 4.0;
        }
        labels.push(top);
        Placed { area: rect(side, y, wide - 2.0 * side, top + TOKEN + 8.0 - y), people, labels }
    }

    /// `first` is the number that the first of the people has among everything that can be pressed.
    pub fn draw(&self, pen: &Pen, t: &Theme, placed: &Placed, touch: &Touch, first: usize, dirty: CGRect) {
        let (area, seen) = (placed.area, |y: f64| y < dirty.origin.y + dirty.size.height && y + TOKEN + UNDER > dirty.origin.y);
        pen.round(area, ROUND, &t.band);
        let words = self.rows.iter().map(|row| row.0).chain(["Date"]);
        for (label, y) in words.zip(&placed.labels) {
            pen.text(&t.note, &t.grey, label, area.origin.x + INSET, *y, TOKEN, LABEL - 10.0);
        }
        if let Some(y) = placed.labels.last() {
            pen.text(&t.note, &t.text, &self.date, area.origin.x + INSET + LABEL, *y, TOKEN, area.size.width - LABEL - 2.0 * INSET);
        }
        for (n, ((name, address), at)) in self.people().zip(&placed.people).enumerate().filter(|(_, (_, at))| seen(at.origin.y)) {
            touch.draw(pen, t, first + n, *at, 6.0);
            let (mut x, end) = (at.origin.x + 7.0, at.origin.x + at.size.width - 6.0);
            if at.size.height > TOKEN {
                pen.text(&t.note, &t.text, name, x, at.origin.y, TOKEN, end - x);
                pen.middle(&t.note, &t.grey, address, x, at.origin.y + UNDER, TOKEN, end - x);
                continue;
            }
            if !name.is_empty() {
                // The address says who it really is, so a long name leaves at least half of the room to it.
                let room = (end - x - t.note.width(address) - 6.0).max((end - x) / 2.0 - 6.0);
                x += pen.text(&t.note, &t.text, name, x, at.origin.y, TOKEN, room) + 6.0;
            }
            pen.middle(&t.note, if name.is_empty() { &t.text } else { &t.grey }, address, x, at.origin.y, TOKEN, end - x);
        }
    }

    /// What can be done with one of the people, and with everybody in the same row.
    /// Everybody's name, for VoiceOver.
    pub fn spoken(&self) -> String {
        format!("To {}", self.names.join(", "))
    }

    pub fn person(&self, n: usize) -> String {
        self.rows.iter().flat_map(|(label, row)| row.iter().map(move |one| format!("{label} {} {}", one.0, one.1))).nth(n).unwrap_or_default()
    }

    pub fn menu(&self, mtm: MainThreadMarker, n: usize) -> Option<Retained<NSMenu>> {
        let menu = NSMenu::new(mtm);
        let mut before = 0;
        for (label, row) in &self.rows {
            if let Some(one) = n.checked_sub(before).and_then(|n| row.get(n)) {
                deeds(mtm, &menu, one);
                if row.len() > 1 {
                    menu.addItem(&NSMenuItem::separatorItem(mtm));
                    add(mtm, &menu, &format!("Copy All {} Addresses in {label}", row.len()), sel!(copyLink:), &together(row));
                }
                return Some(menu);
            }
            before += row.len();
        }
        None
    }
}

/// `Ana Lee <ana@mail.example>, budi@mail.example`, as the field of a new mail takes it.
fn together(people: &[Person]) -> String {
    let one = |(name, address): &Person| match name.as_str() {
        "" => address.clone(),
        name if name.contains([',', '"', '<', '>', ';', '@']) => format!("\"{}\" <{address}>", name.replace(['"', '\\'], "")),
        name => format!("{name} <{address}>"),
    };
    people.iter().map(one).collect::<Vec<_>>().join(", ")
}

fn add(mtm: MainThreadMarker, menu: &NSMenu, words: &str, action: objc2::runtime::Sel, about: &str) {
    // SAFETY: the methods exist in the paper or on the delegate of the app, and take the sender. Any object may be kept with a menu item.
    unsafe {
        let item = NSMenuItem::initWithTitle_action_keyEquivalent(NSMenuItem::alloc(mtm), &NSString::from_str(words), Some(action), &NSString::new());
        item.setRepresentedObject(Some(&NSString::from_str(about)));
        menu.addItem(&item);
    }
}

pub fn deeds(mtm: MainThreadMarker, menu: &NSMenu, (name, address): &Person) {
    let short = if name.is_empty() { address } else { name };
    add(mtm, menu, &format!("Copy {address}"), sel!(copyLink:), address);
    add(mtm, menu, &format!("New Message to {short}"), sel!(openLink:), &format!("mailto:{address}"));
    add(mtm, menu, &format!("Search for {short}"), sel!(searchFor:), &format!("from:{address}"));
}
