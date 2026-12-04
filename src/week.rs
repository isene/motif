//! Weeks as the calendar counts them: Monday to Sunday, numbered the
//! ISO way, so week 1 is the week with the year's first Thursday.

/// Today's date on this machine, as days since 1 Jan 1970.
pub fn today() -> i64 {
    now_local().div_euclid(86400)
}

/// The local time now, in seconds since 1970 as if the clock ran on UTC.
pub fn now_local() -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    // SAFETY: localtime_r only fills the struct it is given.
    let off = unsafe {
        let t = now as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        tm.tm_gmtoff as i64
    };
    now + off
}

/// A day number as year, month and day.
pub fn civil(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((yoe + era * 400 + i64::from(m <= 2)) as i32, m, d)
}

/// Year, month and day as a day number.
pub fn days_from(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// Monday is 0, Sunday 6. 1 Jan 1970 was a Thursday.
pub fn weekday(days: i64) -> i64 {
    (days + 3).rem_euclid(7)
}

/// The week a day falls in, as its name: "2026-W49".
pub fn name(days: i64) -> String {
    let thursday = days - weekday(days) + 3;
    let year = civil(thursday).0;
    let week = (thursday - days_from(year, 1, 1)) / 7 + 1;
    format!("{year}-W{week:02}")
}

/// The Monday of a named week, or None for a name that is not a week.
pub fn monday(name: &str) -> Option<i64> {
    let (y, w) = name.split_once("-W")?;
    let (y, w): (i32, i64) = (y.parse().ok()?, w.parse().ok()?);
    if y.to_string().len() != 4 || !(1..=53).contains(&w) || name.len() != 8 {
        return None;
    }
    let jan4 = days_from(y, 1, 4);
    Some(jan4 - weekday(jan4) + (w - 1) * 7)
}

/// "30.11–6.12": the Monday and the Sunday of a week.
pub fn span(monday: i64) -> String {
    let ((_, m1, d1), (_, m2, d2)) = (civil(monday), civil(monday + 6));
    format!("{d1}.{m1}–{d2}.{m2}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weeks_are_counted_from_the_first_thursday() {
        let fri = days_from(2026, 12, 4);
        assert_eq!(civil(fri), (2026, 12, 4));
        assert_eq!(weekday(fri), 4);
        assert_eq!(name(fri), "2026-W49");
        assert_eq!(monday("2026-W49"), Some(days_from(2026, 11, 30)));
        assert_eq!(span(days_from(2026, 11, 30)), "30.11–6.12");
        // 1 Jan 2027 is a Friday, so it belongs to the last week of 2026.
        assert_eq!(name(days_from(2027, 1, 1)), "2026-W53");
        assert_eq!(name(days_from(2027, 1, 4)), "2027-W01");
        assert_eq!(monday("notes"), None);
        assert_eq!(monday("2026-W60"), None);
    }
}
