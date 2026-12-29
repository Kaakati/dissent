//! Day dividers and clock labels (a port of the web UI's `lib/time.ts`): a 12-hour clock with AM and PM, like Discord,
//! and relative day words for the last week. Every function takes the time zone (`chrono::Local` in the app) and the
//! current time, so labels are testable; the locale defaults to en-US, the web UI's only one.

use chrono::{DateTime, Datelike, TimeZone, Timelike};

/// The language and conventions of the labels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Locale {
    /// "Thursday, October 22", "10/21/2026", "5:02 PM". What the web UI shows.
    #[default]
    EnUs,
    /// "Thursday 22 October", "21/10/2026", "5:02 pm".
    EnGb,
}

const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

fn at<Tz: TimeZone>(ms: i64, tz: &Tz) -> DateTime<Tz> {
    DateTime::from_timestamp_millis(ms).unwrap_or_default().with_timezone(tz)
}

/// Whole calendar days from `ms` to `now_ms` in the zone: 0 today, 1 yesterday, negative in the future.
pub fn days_ago<Tz: TimeZone>(ms: i64, now_ms: i64, tz: &Tz) -> i64 {
    (at(now_ms, tz).date_naive() - at(ms, tz).date_naive()).num_days()
}

/// A key equal for two times on the same local day: "2026-9-21" (the month counts from 0, as the web UI's does).
pub fn day_key<Tz: TimeZone>(ms: i64, tz: &Tz) -> String {
    let d = at(ms, tz);
    format!("{}-{}-{}", d.year(), d.month0(), d.day())
}

/// The day divider: "Today", "Yesterday", "Thursday, October 22" within this year, else "October 21, 2025".
pub fn day_label<Tz: TimeZone>(ms: i64, now_ms: i64, tz: &Tz, locale: Locale) -> String {
    match days_ago(ms, now_ms, tz) {
        0 => return "Today".into(),
        1 => return "Yesterday".into(),
        _ => {}
    }
    let d = at(ms, tz);
    let month = MONTHS[d.month0() as usize];
    let weekday = WEEKDAYS[d.weekday().num_days_from_monday() as usize];
    let this_year = d.year() == at(now_ms, tz).year();
    match (locale, this_year) {
        (Locale::EnUs, true) => format!("{weekday}, {month} {}", d.day()),
        (Locale::EnUs, false) => format!("{month} {}, {}", d.day(), d.year()),
        (Locale::EnGb, true) => format!("{weekday} {} {month}", d.day()),
        (Locale::EnGb, false) => format!("{} {month} {}", d.day(), d.year()),
    }
}

/// The clock: "5:02 PM" (a plain space before the marker, not the browser's narrow no-break space).
pub fn clock_label<Tz: TimeZone>(ms: i64, tz: &Tz, locale: Locale) -> String {
    let d = at(ms, tz);
    let (pm, hour) = d.hour12();
    let marker = match (locale, pm) {
        (Locale::EnUs, false) => "AM",
        (Locale::EnUs, true) => "PM",
        (Locale::EnGb, false) => "am",
        (Locale::EnGb, true) => "pm",
    };
    format!("{hour}:{:02} {marker}", d.minute())
}

/// The date in digits: "10/21/2026" (en-US) or "21/10/2026" (en-GB).
pub fn date_digits<Tz: TimeZone>(ms: i64, tz: &Tz, locale: Locale) -> String {
    let d = at(ms, tz);
    match locale {
        Locale::EnUs => format!("{:02}/{:02}/{}", d.month(), d.day(), d.year()),
        Locale::EnGb => format!("{:02}/{:02}/{}", d.day(), d.month(), d.year()),
    }
}

/// A full stamp: "10/21/2026 5:02 PM". The message group header shows this too.
pub fn stamp_label<Tz: TimeZone>(ms: i64, tz: &Tz, locale: Locale) -> String {
    format!("{} {}", date_digits(ms, tz, locale), clock_label(ms, tz, locale))
}

/// The group header's stamp, as the reference UI shows it: the date always.
pub fn head_stamp_label<Tz: TimeZone>(ms: i64, tz: &Tz, locale: Locale) -> String {
    stamp_label(ms, tz, locale)
}

/// "Today 9:14 AM", "Yesterday 10:40 PM", "Thu 6:02 PM" within six days, else the full stamp.
pub fn when_label<Tz: TimeZone>(ms: i64, now_ms: i64, tz: &Tz, locale: Locale) -> String {
    let clock = clock_label(ms, tz, locale);
    match days_ago(ms, now_ms, tz) {
        0 => format!("Today {clock}"),
        1 => format!("Yesterday {clock}"),
        2..=6 => {
            let weekday = WEEKDAYS[at(ms, tz).weekday().num_days_from_monday() as usize];
            format!("{} {clock}", &weekday[..3])
        }
        _ => stamp_label(ms, tz, locale),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{FixedOffset, Utc};

    // Thursday 22 October 2026, 17:02 UTC.
    const NOW: i64 = 1_792_688_520_000;
    const HOUR: i64 = 3_600_000;
    const DAY: i64 = 24 * HOUR;

    #[test]
    fn the_fixture_is_the_time_it_says() {
        assert_eq!(at(NOW, &Utc).to_rfc3339(), "2026-10-22T17:02:00+00:00");
    }

    #[test]
    fn clock_is_12_hour_with_a_plain_space() {
        assert_eq!(clock_label(NOW, &Utc, Locale::EnUs), "5:02 PM");
        assert_eq!(clock_label(NOW - 17 * HOUR, &Utc, Locale::EnUs), "12:02 AM");
        assert_eq!(clock_label(NOW - 5 * HOUR, &Utc, Locale::EnUs), "12:02 PM");
        assert_eq!(clock_label(NOW, &Utc, Locale::EnGb), "5:02 pm");
    }

    #[test]
    fn day_labels_use_words_for_today_and_yesterday() {
        assert_eq!(day_label(NOW - HOUR, NOW, &Utc, Locale::EnUs), "Today");
        assert_eq!(day_label(NOW - DAY, NOW, &Utc, Locale::EnUs), "Yesterday");
        assert_eq!(day_label(NOW - 2 * DAY, NOW, &Utc, Locale::EnUs), "Tuesday, October 20");
        assert_eq!(day_label(NOW - 366 * DAY, NOW, &Utc, Locale::EnUs), "October 21, 2025");
        assert_eq!(day_label(NOW - 2 * DAY, NOW, &Utc, Locale::EnGb), "Tuesday 20 October");
        assert_eq!(day_label(NOW - 366 * DAY, NOW, &Utc, Locale::EnGb), "21 October 2025");
    }

    #[test]
    fn days_follow_the_local_calendar_not_24_hour_spans() {
        // 23:30 the day before is yesterday even an hour before midnight-crossing "now" at 00:30.
        let tz = FixedOffset::east_opt(7 * 3600).unwrap(); // NOW is 00:02 on the 23rd there
        assert_eq!(day_label(NOW - HOUR, NOW, &tz, Locale::EnUs), "Yesterday");
        assert_eq!(day_key(NOW, &tz), "2026-9-23");
        assert_eq!(day_key(NOW, &Utc), "2026-9-22");
    }

    #[test]
    fn when_and_stamp_labels() {
        assert_eq!(when_label(NOW - HOUR, NOW, &Utc, Locale::EnUs), "Today 4:02 PM");
        assert_eq!(when_label(NOW - DAY, NOW, &Utc, Locale::EnUs), "Yesterday 5:02 PM");
        assert_eq!(when_label(NOW - 6 * DAY, NOW, &Utc, Locale::EnUs), "Fri 5:02 PM");
        assert_eq!(when_label(NOW - 7 * DAY, NOW, &Utc, Locale::EnUs), "10/15/2026 5:02 PM");
        assert_eq!(when_label(NOW + 2 * DAY, NOW, &Utc, Locale::EnUs), "10/24/2026 5:02 PM", "the future gets a stamp");
        assert_eq!(head_stamp_label(NOW, &Utc, Locale::EnUs), "10/22/2026 5:02 PM");
        assert_eq!(stamp_label(NOW, &Utc, Locale::EnGb), "22/10/2026 5:02 pm");
    }
}
