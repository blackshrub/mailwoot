//! Local time, and dates as the list and the reader write them.
//!
//! shortcut: always 24 hours and day before month, as Edison is set. Read both from the settings once there is a page for them.
use std::time::{SystemTime, UNIX_EPOCH};

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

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
        format!("{:02}:{:02}", t.tm_hour, t.tm_min)
    } else if t.tm_year == today.tm_year {
        format!("{} {}", t.tm_mday, &MONTHS[t.tm_mon as usize][..3])
    } else {
        format!("{:02}/{:02}/{:02}", t.tm_mday, t.tm_mon + 1, t.tm_year % 100)
    }
}

/// "Today, 10:50", "Yesterday, 10:50", "Mar 3, 10:50" or "December 28, 2025, 10:50".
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
        format!("{} {}", &month[..3], t.tm_mday)
    } else {
        format!("{month} {}, {}", t.tm_mday, t.tm_year + 1900)
    };
    format!("{day}, {:02}:{:02}", t.tm_hour, t.tm_min)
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

/// Edison's three times to put something off to, with their words. `at` has the minutes after midnight for today, for tomorrow and for Monday.
/// Today is left out when its time is over.
pub fn choices(now: u32, at: [u16; 3]) -> Vec<(String, String, u32)> {
    // Monday of next week is eight days off on a Sunday, because the week of tomorrow is this one to a person who begins it with Monday.
    let monday = (8 - local(now).tm_wday) % 7;
    let days = [0, 1, if monday < 2 { monday + 7 } else { monday }];
    let words = [("Later today", ""), ("Tomorrow", ""), ("Next week", "Monday at ")];
    let all = words.into_iter().zip(days).zip(at).map(|(((name, day), days), minutes)| {
        // By the hands of the clock, also on a day when the clock changes.
        let mut time = local(midnight(now, -days));
        (time.tm_hour, time.tm_min, time.tm_isdst) = (i32::from(minutes) / 60, i32::from(minutes) % 60, -1);
        // SAFETY: the pointer is valid.
        let when = (unsafe { libc::mktime(&raw mut time) }) as u32;
        (name.to_string(), format!("{day}{}:{:02}", minutes / 60, minutes % 60), when)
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
            let all = choices(now, [1080, 540, 545]);
            assert_eq!(all.iter().map(|one| one.1.as_str()).collect::<Vec<_>>(), ["18:00", "9:00", "Monday at 9:05"]);
            assert_eq!(all[0].2, midnight(now, 0) + 18 * 3600);
            assert!(in_mail(all[1].2, now) == "Tomorrow, 09:00", "{}", in_mail(all[1].2, now));
            assert_eq!(local(all[2].2).tm_wday, 1);
            assert!(all[2].2 > midnight(now, -2) && all[2].2 < midnight(now, -9), "day {day}");
            assert_eq!(choices(midnight(now, 0) + 19 * 3600, [1080, 540, 545]).len(), 2);
        }
    }

    #[test]
    fn writes_dates_as_edison_does() {
        // Counted from local midnight, so that it holds in every time zone.
        let now = midnight(1_797_897_600, 0) + 12 * 3600;
        let at = |days: i32, hour: u32| midnight(now, days) + hour * 3600 + 300;
        let both = |time| (in_list(time, now), in_mail(time, now));
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(both(at(0, 0)), pair("00:05", "Today, 00:05"));
        assert_eq!(both(at(1, 23)), pair("21 Dec", "Yesterday, 23:05"));
        assert_eq!(both(at(2, 9)), pair("20 Dec", "Dec 20, 09:05"));
        assert_eq!(both(at(356, 9)), pair("31/12/25", "December 31, 2025, 09:05"));
        assert_eq!(midnight(now, 0) as i64 + i64::from(offset(now)), 1_797_897_600 / 86_400 * 86_400);
    }
}
