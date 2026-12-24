//! Local time, and dates as the list and the reader write them.
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::time::{SystemTime, UNIX_EPOCH};

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// The order of a date in its lowest bits, and 4 for a clock with twelve hours.
static HOW: AtomicU8 = AtomicU8::new(0);

/// How the person wants dates: 0 with the day first, 1 with the month first, 2 with the year first, and the clock with 24 hours or with 12.
pub fn write_as(order: u8, hours_24: bool) {
    HOW.store(order.min(2) | if hours_24 { 0 } else { 4 }, Relaxed);
}

/// "18:05" or "6:05 PM".
fn clock(hour: i32, minute: i32, how: u8) -> String {
    if how & 4 == 0 { format!("{hour:02}:{minute:02}") } else { format!("{}:{minute:02} {}", (hour + 11) % 12 + 1, if hour < 12 { "AM" } else { "PM" }) }
}

/// "28/12/25", "12/28/25" or "25/12/28".
fn numbers(day: i32, month: i32, year: i32, how: u8) -> String {
    let (a, b, c) = match how & 3 { 1 => (month, day, year), 2 => (year, month, day), _ => (day, month, year) };
    format!("{a:02}/{b:02}/{c:02}")
}

pub fn now() -> u32 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as u32)
}

fn local(time: u32) -> libc::tm {
    // SAFETY: both pointers are valid for the call, and all zeros is a valid value.
    unsafe {
        let mut parts: libc::tm = std::mem::zeroed();
        libc::localtime_r(&libc::time_t::from(time), &raw mut parts);
        parts
    }
}

/// What to add to a time to get the local one.
pub fn offset(time: u32) -> i32 {
    local(time).tm_gmtoff as i32
}

/// The start of the local day `days` before the one of `time`.
pub fn midnight(time: u32, days: i32) -> u32 {
    let mut day = local(time);
    (day.tm_sec, day.tm_min, day.tm_hour, day.tm_mday, day.tm_isdst) = (0, 0, 0, day.tm_mday - days, -1);
    // SAFETY: the pointer is valid. Days before the first of the month are allowed.
    (unsafe { libc::mktime(&raw mut day) }) as u32
}

/// "11:58" today, "3 Mar" this year, "28/12/25" before.
pub fn in_list(time: u32, now: u32) -> String {
    let (t, today) = (local(time), local(now));
    if (t.tm_year, t.tm_yday) == (today.tm_year, today.tm_yday) {
        clock(t.tm_hour, t.tm_min, HOW.load(Relaxed))
    } else if t.tm_year == today.tm_year {
        let month = &MONTHS[t.tm_mon as usize][..3];
        if (midnight(now, 1)..midnight(now, 0)).contains(&time) {
            "Yesterday".into()
        } else if HOW.load(Relaxed) & 3 == 0 {
            format!("{} {month}", t.tm_mday)
        } else {
            format!("{month} {}", t.tm_mday)
        }
    } else {
        numbers(t.tm_mday, t.tm_mon + 1, t.tm_year % 100, HOW.load(Relaxed))
    }
}

/// "Today, 10:50", "Yesterday, 10:50", "3 Mar, 10:50" or "28 December 2025, 10:50", with the month first for whoever writes dates like that.
pub fn in_mail(time: u32, now: u32) -> String {
    let (t, today) = (local(time), local(now));
    let month = MONTHS[t.tm_mon as usize];
    let day = if (t.tm_year, t.tm_yday) == (today.tm_year, today.tm_yday) {
        "Today".into()
    } else if (midnight(now, 1)..midnight(now, 0)).contains(&time) {
        "Yesterday".into()
    } else if (midnight(now, -1)..midnight(now, -2)).contains(&time) {
        "Tomorrow".into()
    } else if t.tm_year == today.tm_year {
        if HOW.load(Relaxed) & 3 == 0 { format!("{} {}", t.tm_mday, &month[..3]) } else { format!("{} {}", &month[..3], t.tm_mday) }
    } else {
        let (day, year) = (t.tm_mday, t.tm_year + 1900);
        match HOW.load(Relaxed) & 3 { 1 => format!("{month} {day}, {year}"), 2 => format!("{year} {month} {day}"), _ => format!("{day} {month} {year}") }
    };
    format!("{day}, {}", clock(t.tm_hour, t.tm_min, HOW.load(Relaxed)))
}

/// "23 December 2026 at 05:53", for words that somebody else reads on another day.
pub fn in_full(time: u32) -> String {
    let t = local(time);
    format!("{} at {}", date(&t), clock(t.tm_hour, t.tm_min, HOW.load(Relaxed)))
}

/// "23 December 2026".
fn date(t: &libc::tm) -> String {
    let (month, day, year) = (MONTHS[t.tm_mon as usize], t.tm_mday, t.tm_year + 1900);
    match HOW.load(Relaxed) & 3 { 1 => format!("{month} {day}, {year}"), 2 => format!("{year} {month} {day}"), _ => format!("{day} {month} {year}") }
}

/// A time as a person would name it, from one moment up to but not including another: "in 2025", "in March 2025", "on 22 December 2026",
/// "since 1 March 2026".
pub fn span(since: Option<u32>, before: Option<u32>) -> String {
    let (since, end) = (since.map(local), before.map(|before| (local(before), local(before.saturating_sub(1)))));
    match (since, end) {
        (Some(a), Some((next, last))) => {
            let year = a.tm_year + 1900;
            if (a.tm_mday, a.tm_mon, next.tm_mday, next.tm_mon, next.tm_year) == (1, 0, 1, 0, a.tm_year + 1) {
                format!("in {year}")
            } else if a.tm_mday == 1 && next.tm_mday == 1 && (last.tm_mon, last.tm_year) == (a.tm_mon, a.tm_year) {
                format!("in {} {year}", MONTHS[a.tm_mon as usize])
            } else if (a.tm_yday, a.tm_year) == (last.tm_yday, last.tm_year) {
                format!("on {}", date(&a))
            } else {
                format!("from {} to {}", date(&a), date(&last))
            }
        }
        (Some(a), None) => format!("since {}", date(&a)),
        (None, Some((next, _))) => format!("before {}", date(&next)),
        (None, None) => String::new(),
    }
}

/// What the clock of this Mac is called now, such as "WIB".
pub fn zone(time: u32) -> String {
    let name = local(time).tm_zone;
    if name.is_null() {
        return String::new();
    }
    // SAFETY: the system gives a string that stays for as long as the program runs.
    unsafe { std::ffi::CStr::from_ptr(name) }.to_string_lossy().into_owned()
}

/// "14:00".
pub fn at(time: u32) -> String {
    let t = local(time);
    clock(t.tm_hour, t.tm_min, HOW.load(Relaxed))
}

/// "Friday, December 26", and the year where it is another one.
pub fn on_which_day(time: u32, now: u32) -> String {
    let (t, today) = (local(time), local(now));
    let (week, month, day) = (DAYS[t.tm_wday as usize], MONTHS[t.tm_mon as usize], t.tm_mday);
    let date = if HOW.load(Relaxed) & 3 == 0 { format!("{week}, {day} {month}") } else { format!("{week}, {month} {day}") };
    if t.tm_year == today.tm_year { date } else { format!("{date}, {}", t.tm_year + 1900) }
}

/// The month and the day of a leaf of the calendar: "DEC" would shout, so it is "Dec" and "26".
pub fn leaf(time: u32) -> (String, String) {
    let t = local(time);
    (MONTHS[t.tm_mon as usize][..3].into(), t.tm_mday.to_string())
}

pub const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// By the hands of the clock, also on a day when the clock changes: so many days after today, and minutes after midnight.
fn on_day(now: u32, days: i32, minutes: u16) -> u32 {
    let mut time = local(midnight(now, -days));
    (time.tm_hour, time.tm_min, time.tm_isdst) = (i32::from(minutes) / 60, i32::from(minutes) % 60, -1);
    // SAFETY: the pointer is valid.
    (unsafe { libc::mktime(&raw mut time) }) as u32
}

fn short_clock(minutes: u16) -> String {
    clock(i32::from(minutes) / 60, i32::from(minutes) % 60, HOW.load(Relaxed))
}

/// How long somebody may take to answer: until this minute of a later day.
pub fn waits(now: u32, minutes: u16) -> Vec<(String, String, u32)> {
    let all = [("Tomorrow", 1), ("In 3 days", 3), ("In a week", 7)].map(|(name, days)| {
        let (when, time) = (on_day(now, days, minutes), short_clock(minutes));
        (name.to_string(), if days == 1 { time } else { format!("{} at {time}", DAYS[local(when).tm_wday as usize]) }, when)
    });
    all.into()
}

/// Edison's three times to put something off to, with their words. `at` has the minutes after midnight for today, for tomorrow and for the day
/// `on` of next week, counted from Sunday. Today is left out when its time is over.
pub fn choices(now: u32, at: [u16; 3], on: u8) -> Vec<(String, String, u32)> {
    // A day that is today or tomorrow is meant a week later: nobody calls tomorrow next week.
    let days = (i32::from(on) + 7 - local(now).tm_wday) % 7;
    let days = [0, 1, if days < 2 { days + 7 } else { days }];
    let next = format!("{} at ", DAYS[usize::from(on) % 7]);
    let words = [("Later today", ""), ("Tomorrow", ""), ("Next week", &next)];
    let all = words.into_iter().zip(days).zip(at).map(|(((name, day), days), minutes)| {
        (name.to_string(), format!("{day}{}", short_clock(minutes)), on_day(now, days, minutes))
    });
    all.filter(|(_, _, when)| *when > now + 60).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_off_to_the_right_day() {
        let noon = midnight(1_797_897_600, 0) + 12 * 3600;
        for day in 0..14 {
            let now = midnight(noon, -day) + 12 * 3600;
            let all = choices(now, [1080, 540, 545], 1);
            assert_eq!(all.iter().map(|one| one.1.as_str()).collect::<Vec<_>>(), ["18:00", "09:00", "Monday at 09:05"]);
            assert_eq!(all[0].2, midnight(now, 0) + 18 * 3600);
            assert!(in_mail(all[1].2, now) == "Tomorrow, 09:00", "{}", in_mail(all[1].2, now));
            assert_eq!(local(all[2].2).tm_wday, 1);
            assert!(all[2].2 > midnight(now, -2) && all[2].2 < midnight(now, -9), "day {day}");
            assert_eq!(choices(midnight(now, 0) + 19 * 3600, [1080, 540, 545], 1).len(), 2);
        }
    }

    #[test]
    fn gives_somebody_days_to_answer() {
        let now = midnight(1_797_897_600, 0) + 23 * 3600;
        let all = waits(now, 540);
        assert_eq!(all.iter().map(|one| (one.0.as_str(), one.1.as_str())).collect::<Vec<_>>(), [("Tomorrow", "09:00"), ("In 3 days", "Friday at 09:00"), ("In a week", "Tuesday at 09:00")]);
        assert_eq!(in_mail(all[0].2, now), "Tomorrow, 09:00");
    }

    #[test]
    fn names_a_time() {
        let day = |ago: i32| Some(midnight(1_797_897_600, ago));
        // 22 December 2026 less so many days, by the clock of this machine.
        for (since, before, want) in [
            (day(720), day(355), "in 2025"), (day(21), day(-10), "in December 2026"), (day(1), day(0), "on 21 December 2026"), (day(8), day(1), "from 14 December 2026 to 20 December 2026"),
            (day(21), None, "since 1 December 2026"), (None, day(21), "before 1 December 2026"),
        ] {
            assert_eq!(span(since, before), want);
        }
    }

    #[test]
    fn writes_dates_as_others_do() {
        assert_eq!([0, 9, 12, 23].map(|hour| clock(hour, 5, 4)), ["12:05 AM", "9:05 AM", "12:05 PM", "11:05 PM"]);
        assert_eq!([0, 1, 2].map(|how| numbers(28, 12, 25, how)), ["28/12/25", "12/28/25", "25/12/28"]);
    }

    #[test]
    fn writes_dates_as_edison_does() {
        // Counted from local midnight, so that it holds in every time zone.
        let now = midnight(1_797_897_600, 0) + 12 * 3600;
        let at = |days: i32, hour: u32| midnight(now, days) + hour * 3600 + 300;
        let both = |time| (in_list(time, now), in_mail(time, now));
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(both(at(0, 0)), pair("00:05", "Today, 00:05"));
        assert_eq!(both(at(1, 23)), pair("Yesterday", "Yesterday, 23:05"));
        assert_eq!(both(at(2, 9)), pair("20 Dec", "20 Dec, 09:05"));
        assert_eq!(both(at(356, 9)), pair("31/12/25", "31 December 2025, 09:05"));
        assert_eq!(in_full(at(1, 23)), "21 December 2026 at 23:05");
        assert_eq!(midnight(now, 0) as i64 + i64::from(offset(now)), 1_797_897_600 / 86_400 * 86_400);
    }
}
