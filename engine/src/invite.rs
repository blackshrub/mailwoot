//! Invitations to a meeting, as calendars send them in a mail (RFC 5545 and 5546): reads one, and writes the answer to it.
use std::fmt::Write;

use crate::compose::{Letter, person};
use crate::when;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Said {
    #[default]
    Nothing,
    Yes,
    Maybe,
    No,
}

impl Said {
    const ALL: [(Self, &str); 4] = [(Self::Nothing, "NEEDS-ACTION"), (Self::Yes, "ACCEPTED"), (Self::Maybe, "TENTATIVE"), (Self::No, "DECLINED")];

    fn of(word: &str) -> Self {
        Self::ALL.iter().find(|(_, name)| name.eq_ignore_ascii_case(word)).map_or(Self::Nothing, |one| one.0)
    }

    fn word(self) -> &'static str {
        Self::ALL.iter().find(|one| one.0 == self).map_or("", |one| one.1)
    }

    /// As the subject of an answer begins, which organizers know from every calendar.
    pub fn name(self) -> &'static str {
        match self {
            Self::Nothing => "",
            Self::Yes => "Accepted",
            Self::Maybe => "Tentative",
            Self::No => "Declined",
        }
    }
}

/// What the mail wants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wants {
    /// To know whether the person comes.
    Answer,
    /// To say that the meeting does not take place, or no longer with this person.
    Cancel,
    /// To say whether somebody else comes.
    Report,
    /// Only to tell about it.
    Nothing,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guest {
    pub name: String,
    pub address: String,
    pub said: Said,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Invite {
    pub wants: Wants,
    pub title: String,
    pub place: String,
    /// In seconds since 1970. A day without hours begins at midnight here.
    pub start: u32,
    pub end: u32,
    pub all_day: bool,
    /// "Every week", or nothing.
    pub repeats: String,
    pub organizer: Guest,
    pub guests: Vec<Guest>,
    uid: String,
    sequence: String,
    /// The lines that an answer gives back as they are.
    same: Vec<String>,
}

/// A line without its folds: its name, what is said about it, and its value.
struct Line<'a> {
    name: &'a str,
    about: &'a str,
    value: &'a str,
}

impl<'a> Line<'a> {
    fn new(line: &'a str) -> Option<Self> {
        // A colon or a semicolon inside quotes does not end anything.
        let mut quoted = false;
        let colon = line.bytes().position(|b| { quoted ^= b == b'"'; b == b':' && !quoted })?;
        let (head, value) = (&line[..colon], &line[colon + 1..]);
        let (name, about) = head.split_once(';').unwrap_or((head, ""));
        Some(Self { name, about, value })
    }

    fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }

    fn about(&self, name: &str) -> &'a str {
        let mut quoted = false;
        self.about.split(|c| { quoted ^= c == '"'; c == ';' && !quoted })
            .find_map(|one| one.split_once('=').filter(|(key, _)| key.eq_ignore_ascii_case(name))).map_or("", |(_, value)| value.trim_matches('"'))
    }

    fn guest(&self) -> Guest {
        let address = self.value.trim();
        let address = if address.get(..7).is_some_and(|start| start.eq_ignore_ascii_case("mailto:")) { &address[7..] } else { address };
        // Some calendars write the address where the name belongs.
        let name = Some(self.about("CN")).filter(|name| !name.eq_ignore_ascii_case(address)).unwrap_or_default();
        Guest { name: name.into(), address: address.into(), said: Said::of(self.about("PARTSTAT")) }
    }
}

fn plain(value: &str) -> String {
    let (mut out, mut chars) = (String::new(), value.chars());
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next() { Some('n' | 'N') => '\n', Some(other) => other, None => break },
            other => other,
        });
    }
    out.trim().into()
}

fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\n', "\\n").replace(';', "\\;").replace(',', "\\,")
}

/// Days since 1970 of a date in the calendar of today.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + (153 * month + 2) / 5 + day - 1 - 719_468
}

/// "20261226T140000" by the hands of some clock, as if that clock stood in Greenwich.
fn by_hands(value: &str) -> Option<i64> {
    let part = |from: usize, to: usize| value.get(from..to)?.parse::<i64>().ok();
    let day = days(part(0, 4)?, part(4, 6).filter(|month| (1..13).contains(month))?, part(6, 8).filter(|day| (1..32).contains(day))?);
    let time = if value.as_bytes().get(8) == Some(&b'T') { part(9, 11)? * 3600 + part(11, 13)? * 60 + part(13, 15).unwrap_or(0) } else { 0 };
    Some(day * 86_400 + time)
}

/// "+0730" in seconds.
fn shift(value: &str) -> Option<i64> {
    let (sign, rest) = value.strip_prefix('-').map_or((1, value.trim_start_matches('+')), |rest| (-1, rest));
    Some(sign * (rest.get(..2)?.parse::<i64>().ok()? * 3600 + rest.get(2..4)?.parse::<i64>().ok()? * 60))
}

/// One half of the year of a time zone: when it began, how it comes back, and how far its clock is from Greenwich.
#[derive(Default)]
struct Half {
    from: i64,
    month: i64,
    /// The second Sunday is (2, 0), the last one (-1, 0).
    day: Option<(i64, i64)>,
    shift: i64,
}

impl Half {
    /// When it last began before this moment, by the hands of the clock.
    fn began(&self, at: i64) -> Option<i64> {
        let Some((nth, weekday)) = self.day.filter(|_| self.month > 0) else { return Some(self.from).filter(|from| *from <= at) };
        let year = 1970 + at.div_euclid(86_400) * 400 / 146_097;
        (year - 1..=year + 1).rev().find_map(|year| {
            let first = days(year, self.month, 1);
            // The first of January 1970 was a Thursday.
            let day = if nth > 0 {
                first + (weekday - (first + 4)).rem_euclid(7) + (nth - 1) * 7
            } else {
                let last = days(if self.month == 12 { year + 1 } else { year }, self.month % 12 + 1, 1) - 1;
                last - ((last + 4) - weekday).rem_euclid(7) + (nth + 1) * 7
            };
            let at_that = day * 86_400 + self.from.rem_euclid(86_400);
            (at_that <= at && at_that >= self.from).then_some(at_that)
        })
    }
}

const WEEK: [&str; 7] = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];

/// The time zones that the invitation describes, by name.
fn zones(lines: &[Line]) -> Vec<(String, Vec<Half>)> {
    let mut zones: Vec<(String, Vec<Half>)> = vec![];
    let mut inside = false;
    for line in lines {
        match line.name.to_ascii_uppercase().as_str() {
            "BEGIN" if line.value.eq_ignore_ascii_case("VTIMEZONE") => (inside, _) = (true, zones.push((String::new(), vec![]))),
            "END" if line.value.eq_ignore_ascii_case("VTIMEZONE") => inside = false,
            _ if !inside => {}
            name => {
                let Some(zone) = zones.last_mut() else { continue };
                if name == "TZID" {
                    zone.0 = line.value.into();
                } else if name == "BEGIN" {
                    zone.1.push(Half::default());
                } else if let Some(half) = zone.1.last_mut() {
                    match name {
                        "DTSTART" => half.from = by_hands(line.value).unwrap_or(0),
                        "TZOFFSETTO" => half.shift = shift(line.value).unwrap_or(0),
                        "RRULE" => for rule in line.value.split(';').filter_map(|rule| rule.split_once('=')) {
                            match rule {
                                ("BYMONTH", month) => half.month = month.parse().ok().filter(|month| (1..=12).contains(month)).unwrap_or(0),
                                ("BYDAY", day) if day.len() > 2 && day.is_ascii() => {
                                    let (nth, name) = day.split_at(day.len() - 2);
                                    half.day = nth.parse().ok().filter(|nth: &i64| *nth != 0 && nth.abs() <= 5).zip(WEEK.iter().position(|one| *one == name).map(|n| n as i64));
                                }
                                _ => {}
                            }
                        },
                        _ => {}
                    }
                }
            }
        }
    }
    zones
}

/// The moment that a line names, in seconds since 1970, and whether it is a whole day.
fn moment(line: &Line, zones: &[(String, Vec<Half>)]) -> Option<(u32, bool)> {
    let value = line.value.trim();
    let hands = by_hands(value)?;
    let here = |hands: i64| {
        // Asked twice, because the clock may change between the first guess and the answer.
        let guess = hands - i64::from(when::offset(u32::try_from(hands).unwrap_or(0)));
        hands - i64::from(when::offset(u32::try_from(guess).unwrap_or(0)))
    };
    let whole = value.len() == 8;
    let at = if whole {
        here(hands)
    } else if value.ends_with('Z') {
        hands
    } else {
        let zone = zones.iter().find(|(name, _)| name == line.about("TZID"));
        // A time without a place, or in one that the mail does not describe, is meant by the clock of whoever reads it.
        zone.and_then(|(_, halves)| halves.iter().filter_map(|half| Some((half.began(hands)?, half.shift))).max()).map_or_else(|| here(hands), |(_, shift)| hands - shift)
    };
    Some((u32::try_from(at).ok()?, whole))
}

/// "P1DT2H30M" in seconds.
fn lasts(value: &str) -> u32 {
    let (mut all, mut number) = (0_u32, 0_u32);
    for c in value.chars() {
        match c {
            '0'..='9' => number = number.saturating_mul(10).saturating_add(c as u32 - 48),
            _ => {
                let unit = match c { 'W' => 604_800, 'D' => 86_400, 'H' => 3600, 'M' => 60, 'S' => 1, _ => 0 };
                (all, number) = (all.saturating_add(number.saturating_mul(unit)), 0);
            }
        }
    }
    all
}

fn repeats(rule: &str) -> String {
    let of = |name: &str| rule.split(';').find_map(|one| one.split_once('=').filter(|(key, _)| *key == name)).map_or("", |one| one.1);
    let unit = match of("FREQ") { "DAILY" => "day", "WEEKLY" => "week", "MONTHLY" => "month", "YEARLY" => "year", _ => return String::new() };
    match of("INTERVAL").parse::<u32>() {
        Ok(many @ 2..) => format!("Every {many} {unit}s"),
        _ => format!("Every {unit}"),
    }
}

/// Reads what a mail has as `text/calendar`.
pub fn read(text: &str) -> Option<Invite> {
    // A line goes on in the next one when that begins with a space.
    let text = text.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");
    let lines: Vec<Line> = text.lines().filter_map(Line::new).collect();
    let zones = zones(&lines);
    let method = lines.iter().find(|line| line.is("METHOD")).map_or("", |line| line.value.trim());
    let from = lines.iter().position(|line| line.is("BEGIN") && line.value.eq_ignore_ascii_case("VEVENT"))?;
    let mut invite = Invite {
        wants: match method.to_ascii_uppercase().as_str() { "REQUEST" => Wants::Answer, "CANCEL" => Wants::Cancel, "REPLY" => Wants::Report, _ => Wants::Nothing },
        title: String::new(), place: String::new(), start: 0, end: 0, all_day: false, repeats: String::new(), organizer: Guest::default(), guests: vec![],
        uid: String::new(), sequence: "0".into(), same: vec![],
    };
    let (mut start, mut end, mut long, mut deep) = (None, None, None, 0);
    for line in &lines[from + 1..] {
        match line.name.to_ascii_uppercase().as_str() {
            // An alarm inside has lines with the same names.
            "BEGIN" => deep += 1,
            "END" if deep == 0 => break,
            "END" => deep -= 1,
            _ if deep > 0 => {}
            "SUMMARY" => invite.title = plain(line.value).replace('\n', " "),
            "LOCATION" => invite.place = plain(line.value).replace('\n', ", "),
            "UID" => invite.uid = line.value.into(),
            "SEQUENCE" => invite.sequence = line.value.trim().into(),
            "DTSTART" => start = moment(line, &zones),
            "DTEND" => end = moment(line, &zones),
            "DURATION" => long = Some(lasts(line.value)),
            "RRULE" => invite.repeats = repeats(line.value),
            "ORGANIZER" => {
                invite.organizer = line.guest();
                invite.same.push(format!("ORGANIZER{}{}:{}", if line.about.is_empty() { "" } else { ";" }, line.about, line.value));
            }
            "ATTENDEE" => invite.guests.push(line.guest()),
            // Which one of a meeting that repeats.
            "RECURRENCE-ID" => {
                let at = moment(line, &zones)?;
                invite.same.push(if at.1 { format!("RECURRENCE-ID;VALUE=DATE:{}", line.value) } else { format!("RECURRENCE-ID:{}", in_greenwich(at.0)) });
                invite.repeats.clear();
            }
            "STATUS" if line.value.eq_ignore_ascii_case("CANCELLED") => invite.wants = Wants::Cancel,
            _ => {}
        }
    }
    (invite.start, invite.all_day) = start?;
    let least = if invite.all_day { 86_400 } else { 0 };
    invite.end = end.map_or(invite.start.saturating_add(long.unwrap_or(least)), |end| end.0).max(invite.start);
    // Without these there is nobody to answer, and nothing to say what the answer is about.
    if invite.wants == Wants::Answer && (invite.uid.is_empty() || !invite.organizer.address.contains('@')) {
        invite.wants = Wants::Nothing;
    }
    Some(invite)
}

/// "20261226T140000Z", as calendars write a moment.
pub fn in_greenwich(time: u32) -> String {
    let (day, second) = (i64::from(time) / 86_400, time % 86_400);
    // The other way round than `days`.
    let of = day + 719_468;
    let era = of.div_euclid(146_097);
    let of_era = of - era * 146_097;
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month = (5 * of_year + 2) / 153;
    let (day, month) = (of_year - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z", second / 3600, second / 60 % 60, second % 60)
}

impl Invite {
    /// Whether both are about the same meeting, or the same one of a meeting that repeats.
    pub fn is_same(&self, other: &Self) -> bool {
        let which = |one: &Self| one.same.iter().find(|line| line.starts_with("RECURRENCE-ID")).cloned();
        self.uid == other.uid && which(self) == which(other)
    }

    /// The guest who is one of these addresses.
    pub fn me(&self, mine: &[&str]) -> Option<&Guest> {
        self.guests.iter().find(|guest| mine.iter().any(|one| one.eq_ignore_ascii_case(&guest.address)))
    }

    /// "Friday, December 26, 14:00 to 15:00", by the clock of this Mac.
    pub fn when(&self) -> String {
        let last = if self.all_day { self.end.saturating_sub(3600).max(self.start) } else { self.end };
        let same = when::midnight(self.start, 0) == when::midnight(last, 0);
        let day = |time| when::on_which_day(time, when::now());
        match (self.all_day, same) {
            (true, true) => format!("{}, all day", day(self.start)),
            (true, false) => format!("{} to {}", day(self.start), day(last)),
            (false, true) if self.end == self.start => format!("{}, {}", day(self.start), when::at(self.start)),
            (false, true) => format!("{}, {} to {}", day(self.start), when::at(self.start), when::at(self.end)),
            (false, false) => format!("{}, {} to {}, {}", day(self.start), when::at(self.start), day(self.end), when::at(self.end)),
        }
    }

    /// The mail that tells the organizer. `from` is the line of the guest, a name and an address.
    pub fn letter(&self, from: (&str, &str), said: Said, now: u32) -> Letter {
        let (name, address) = from;
        let who = if name.is_empty() { address } else { name };
        let what = if self.title.is_empty() { "this meeting" } else { &self.title };
        let text = match said {
            Said::Yes => format!("{who} accepted the invitation to {what}."),
            Said::Maybe => format!("{who} may come to {what}."),
            _ => format!("{who} declined the invitation to {what}."),
        };
        Letter {
            from: person(name, address), to: person(&self.organizer.name, &self.organizer.address), subject: format!("{}: {}", said.name(), self.title),
            html: crate::message::to_html(&text),
            calendar: Some(self.answer(name, address, said, now)), ..Letter::default()
        }
    }

    /// The answer for the organizer's calendar, from the guest with this name and address.
    pub fn answer(&self, name: &str, address: &str, said: Said, now: u32) -> String {
        let mut out = String::new();
        let mut line = |text: String| {
            // No line may be longer than 75 bytes, and the next one goes on after a space.
            let mut room = 75;
            for c in text.chars() {
                if c.len_utf8() > room {
                    out.push_str("\r\n ");
                    room = 74;
                }
                room -= c.len_utf8();
                out.push(c);
            }
            out.push_str("\r\n");
        };
        for text in ["BEGIN:VCALENDAR", "PRODID:-//Mailwoot//Mailwoot//EN", "VERSION:2.0", "METHOD:REPLY", "BEGIN:VEVENT"] {
            line(text.into());
        }
        line(format!("UID:{}", self.uid));
        line(format!("SEQUENCE:{}", self.sequence));
        line(format!("DTSTAMP:{}", in_greenwich(now)));
        self.same.iter().for_each(|same| line(same.clone()));
        if self.all_day {
            // The calendar's day, which began here at midnight.
            let day = |time: u32| in_greenwich(time.saturating_add_signed(when::offset(time)))[..8].to_string();
            line(format!("DTSTART;VALUE=DATE:{}", day(self.start)));
            line(format!("DTEND;VALUE=DATE:{}", day(self.end)));
        } else {
            line(format!("DTSTART:{}", in_greenwich(self.start)));
            line(format!("DTEND:{}", in_greenwich(self.end)));
        }
        line(format!("SUMMARY:{}", escaped(&self.title)));
        let mut who = "ATTENDEE".to_string();
        let name = name.replace(['"', '\r', '\n'], "");
        if !name.is_empty() {
            let _ = write!(who, ";CN=\"{name}\"");
        }
        let _ = write!(who, ";PARTSTAT={}:mailto:{address}", said.word());
        line(who);
        line("END:VEVENT".into());
        line("END:VCALENDAR".into());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFFICE: &str = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VTIMEZONE\r\nTZID:Eastern Standard Time\r\nBEGIN:STANDARD\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=1SU;BYMONTH=11\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=2SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nORGANIZER;CN=\"Whitlock; Hannah\":mailto:hannah@office.example\r\nATTENDEE;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=TRUE;CN=me@mail.exa\r\n mple:MAILTO:Me@mail.example\r\nATTENDEE;PARTSTAT=ACCEPTED;CN=Tomas:mailto:tomas@office.example\r\nSUMMARY;LANGUAGE=en-US:Pump caps\\, second round\r\nUID:0400A1\r\nDTSTART;TZID=Eastern Standard Time:20260710T140000\r\nDTEND;TZID=Eastern Standard Time:20260710T153000\r\nRRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=FR\r\nLOCATION:Room 4\\nThird floor\r\nSEQUENCE:3\r\nBEGIN:VALARM\r\nDESCRIPTION:REMINDER\r\nSUMMARY:no\r\nEND:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn reads_an_invitation_of_an_office() {
        let one = read(OFFICE).unwrap();
        assert_eq!((one.wants, one.title.as_str(), one.place.as_str(), one.repeats.as_str(), one.all_day), (Wants::Answer, "Pump caps, second round", "Room 4, Third floor", "Every 2 weeks", false));
        // Two in the afternoon of a summer in New York.
        assert_eq!((in_greenwich(one.start), in_greenwich(one.end)), ("20260710T180000Z".into(), "20260710T193000Z".into()));
        assert_eq!(one.organizer, Guest { name: "Whitlock; Hannah".into(), address: "hannah@office.example".into(), said: Said::Nothing });
        assert_eq!((one.guests.len(), one.me(&["x@y.example", "me@MAIL.example"]).unwrap().name.as_str(), one.guests[1].said), (2, "", Said::Yes));
        // The clocks change on the first Sunday of November and the second one of March.
        for (at, want) in [("20261101T010000", "20261101T050000Z"), ("20261101T030000", "20261101T080000Z"), ("20270313T120000", "20270313T170000Z"), ("20270315T120000", "20270315T160000Z")] {
            assert_eq!(in_greenwich(read(&OFFICE.replace("20260710T140000", at)).unwrap().start), want);
        }
    }

    #[test]
    fn answers_as_calendars_expect() {
        let one = read(OFFICE).unwrap();
        let answer = one.answer("Budi \"B\"", "me@mail.example", Said::Yes, 1_800_000_000);
        assert!(answer.lines().all(|line| line.len() <= 75));
        assert!(answer.contains("METHOD:REPLY\r\nBEGIN:VEVENT\r\nUID:0400A1\r\nSEQUENCE:3\r\nDTSTAMP:20270115T080000Z\r\nORGANIZER;CN=\"Whitlock; Hannah\":mailto:hannah@office.example\r\n"));
        let back = read(&answer).unwrap();
        assert_eq!((back.wants, back.start, back.end, back.title.as_str()), (Wants::Report, one.start, one.end, one.title.as_str()));
        assert_eq!(back.guests, [Guest { name: "Budi B".into(), address: "me@mail.example".into(), said: Said::Yes }]);
    }

    #[test]
    fn reads_whole_days_and_single_ones() {
        let day = "BEGIN:VCALENDAR\nMETHOD:CANCEL\nBEGIN:VEVENT\nUID:1\nSUMMARY:Fair\nDTSTART;VALUE=DATE:20261224\nDTEND;VALUE=DATE:20261226\nORGANIZER:mailto:a@b.example\nEND:VEVENT\nEND:VCALENDAR";
        let one = read(day).unwrap();
        assert_eq!((one.wants, one.all_day, one.end - one.start), (Wants::Cancel, true, 2 * 86_400));
        assert_eq!(read(&one.answer("", "me@mail.example", Said::No, 0)).unwrap().start, one.start);
        let single = read(&OFFICE.replace("RRULE:", "RECURRENCE-ID;TZID=Eastern Standard Time:20260710T140000\r\nRRULE:")).unwrap();
        assert!(single.answer("", "me@mail.example", Said::Maybe, 0).contains("\r\nRECURRENCE-ID:20260710T180000Z\r\n"));
        // Nobody to answer, a wrong date, no meeting at all.
        assert_eq!(read(&OFFICE.replace("ORGANIZER", "X-NOBODY")).unwrap().wants, Wants::Nothing);
        assert!(read(&day.replace("20261224", "20261324")).is_none() && read("BEGIN:VCALENDAR\nEND:VCALENDAR").is_none() && read("").is_none());
        assert_eq!((lasts("P1DT2H30M"), lasts("PT45M"), repeats("FREQ=DAILY")), (95_400, 2_700, "Every day".into()));
    }
}
