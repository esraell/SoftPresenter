//! Dates and times, with jiff, in the computer's own time zone, and the few ways the app writes
//! and reads them. The formats are the strftime ones the app has always used (and its
//! translations hold), written byte for byte as before.

use jiff::fmt::strtime::BrokenDownTime;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

/// Now, in the computer's own time zone.
pub fn now() -> ZonedDateTime {
    ZonedDateTime::now()
}

/// The seconds since 1970 began (UTC): Unix time.
pub fn unix_now() -> i64 {
    Timestamp::now().as_second()
}

/// The computer's own time at the Unix time `seconds`, or `None` out of range.
pub fn local_at(seconds: i64) -> Option<ZonedDateTime> {
    Timestamp::from_second(seconds).ok().map(|at| at.to_zoned_datetime(TimeZone::system()))
}

/// The hours, minutes and seconds of `time` (`[15, 4, 5]`).
pub fn hms(time: jiff::civil::Time) -> [u32; 3] {
    [time.hour(), time.minute(), time.second()].map(|n| u32::from(n.unsigned_abs()))
}

/// The seconds since midnight at `time`.
pub fn seconds_into_day(time: jiff::civil::Time) -> u32 {
    let [hour, minute, second] = hms(time);
    hour * 3600 + minute * 60 + second
}

/// How long the day has lasted at `time`, to the nanosecond.
pub fn into_day(time: jiff::civil::Time) -> std::time::Duration {
    std::time::Duration::new(u64::from(seconds_into_day(time)), time.subsec_nanosecond().unsigned_abs())
}

/// The day `months` months before `day` (the month's last day when it is shorter: 31 March less
/// one month is 28 or 29 February), or `None` out of range.
pub fn months_before(day: jiff::civil::Date, months: i32) -> Option<jiff::civil::Date> {
    day.checked_sub(jiff::Span::new().months(months)).ok()
}

/// The day `days` days after `day` (before it when negative), kept to the calendar's range.
pub fn days_after(day: jiff::civil::Date, days: i64) -> jiff::civil::Date {
    jiff::Span::new().try_days(days).map_or(day, |span| day.saturating_add(span))
}

/// The time of day `ago` before now, to the thousandth of a second, as the log writes times
/// (`15:04:05.026`).
pub fn time_of_day_ago(ago: std::time::Duration) -> String {
    let now = now();
    now.checked_sub(ago).unwrap_or(now).strftime("%H:%M:%S%.3f").to_string()
}

/// `time` written in the strftime `format`, or nothing when the format can't be read (a
/// translation's) or the time can't be written in it, rather than a stop.
pub fn written(format: &str, time: impl Into<BrokenDownTime>) -> String {
    jiff::fmt::strtime::format(format, time).unwrap_or_default()
}

/// `time` in RFC 3339, the fraction of a second in none, 3, 6 or 9 digits as it needs and the
/// offset as `+hh:mm` (`2026-12-16T15:04:05.026789-06:00`), as the app has always written it.
pub fn rfc3339(time: &ZonedDateTime) -> String {
    let nanoseconds = time.subsec_nanosecond();
    let fraction = match nanoseconds {
        0 => "",
        _ if nanoseconds % 1_000_000 == 0 => "%.3f",
        _ if nanoseconds % 1_000 == 0 => "%.6f",
        _ => "%.9f",
    };
    written(&format!("%Y-%m-%dT%H:%M:%S{fraction}%:z"), time)
}

/// `time` in RFC 3339 to the second (`2026-12-16T15:04:05-06:00`).
pub fn rfc3339_seconds(time: &ZonedDateTime) -> String {
    written("%Y-%m-%dT%H:%M:%S%:z", time)
}

/// An RFC 3339 time read with the offset it was written in kept (so its date is the one written
/// there), or `None` when it isn't one.
pub fn read_rfc3339(text: &str) -> Option<ZonedDateTime> {
    use jiff::fmt::temporal::{Pieces, PiecesOffset};
    if !rfc3339_shaped(text) {
        return None;
    }
    let pieces = Pieces::parse(text).ok()?;
    let offset = match pieces.offset()? {
        PiecesOffset::Zulu => jiff::tz::Offset::UTC,
        PiecesOffset::Numeric(numeric) => numeric.offset(),
        _ => return None,
    };
    let time = pieces.time()?;
    pieces.date().to_datetime(time).to_zoned_datetime(TimeZone::fixed(offset)).ok()
}

/// Whether `text` has RFC 3339's shape: `2026-12-16T15:04:05` (`t` or a space for the `T`), a
/// fraction or none, then `Z` or `+hh:mm`. jiff reads ISO 8601's other ways too (`+0100`, no
/// seconds, a zone's name in brackets), which the app has never taken.
fn rfc3339_shaped(text: &str) -> bool {
    let bytes = text.as_bytes();
    let digits = |from: usize, to: usize| bytes.get(from..to).is_some_and(|run| run.iter().all(u8::is_ascii_digit));
    let at = |index: usize, allowed: &[u8]| bytes.get(index).is_some_and(|byte| allowed.contains(byte));
    let date_and_time = digits(0, 4)
        && at(4, b"-")
        && digits(5, 7)
        && at(7, b"-")
        && digits(8, 10)
        && at(10, b"Tt ")
        && digits(11, 13)
        && at(13, b":")
        && digits(14, 16)
        && at(16, b":")
        && digits(17, 19);
    if !date_and_time {
        return false;
    }
    let mut rest = &bytes[19..];
    if let [b'.', fraction @ ..] = rest {
        let figures = fraction.iter().take_while(|byte| byte.is_ascii_digit()).count();
        if figures == 0 {
            return false;
        }
        rest = &fraction[figures..];
    }
    match rest {
        [b'Z' | b'z'] => true,
        [b'+' | b'-', hours @ .., b':', _, _] if hours.len() == 2 => {
            rest[1..3].iter().chain(&rest[4..6]).all(u8::is_ascii_digit)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(offset_hours: i32, nanosecond: i32) -> ZonedDateTime {
        let offset = jiff::tz::Offset::from_seconds(offset_hours * 3600).unwrap();
        jiff::civil::date(2026, 12, 16).at(15, 4, 5, nanosecond).to_zoned_datetime(TimeZone::fixed(offset)).unwrap()
    }

    /// The lines below are what chrono's `to_rfc3339` and `to_rfc3339_opts(Secs, false)` wrote,
    /// checked side by side with chrono 0.4.46.
    #[test]
    fn rfc3339_is_written_as_before() {
        assert_eq!(rfc3339(&at(-6, 0)), "2026-12-16T15:04:05-06:00");
        assert_eq!(rfc3339(&at(1, 26_000_000)), "2026-12-16T15:04:05.026+01:00");
        assert_eq!(rfc3339(&at(0, 26_789_000)), "2026-12-16T15:04:05.026789+00:00");
        assert_eq!(rfc3339(&at(0, 1)), "2026-12-16T15:04:05.000000001+00:00");
        assert_eq!(rfc3339_seconds(&at(1, 26_000_000)), "2026-12-16T15:04:05+01:00");
    }

    #[test]
    fn rfc3339_is_read_with_its_own_offset() {
        let read = read_rfc3339("2026-12-16T23:30:00-06:00").unwrap();
        assert_eq!(read.date(), jiff::civil::date(2026, 12, 16), "the date where it was written");
        assert_eq!(read.timestamp().as_second(), 1_797_485_400);
        assert_eq!(read_rfc3339("2026-12-16T21:04:05Z").unwrap().timestamp().as_second(), 1_797_455_045);
        assert_eq!(read_rfc3339("2026-12-16 21:04:05.5+00:00").unwrap().subsec_nanosecond(), 500_000_000);
        assert!(read_rfc3339("2026-12-16t21:04:05z").is_some(), "lower case, as RFC 3339 allows");
        // What chrono refused, the app still does: no offset, an offset without its colon, no
        // seconds, a zone's name after the offset.
        for refused in [
            "2026-12-16T21:04:05",
            "2026-12-16T21:04:05+0100",
            "2026-12-16T21:04Z",
            "2026-12-16T21:04:05+01:00[Europe/Berlin]",
            "2026-12-16T21:04:05.Z",
            "garbage",
            "",
        ] {
            assert!(read_rfc3339(refused).is_none(), "{refused}");
        }
    }

    #[test]
    fn months_before_keep_to_the_months_end() {
        let date = jiff::civil::date;
        assert_eq!(months_before(date(2026, 3, 31), 1), Some(date(2026, 2, 28)));
        assert_eq!(months_before(date(2028, 2, 29), 24), Some(date(2026, 2, 28)));
        assert_eq!(months_before(date(2026, 12, 16), 3), Some(date(2026, 9, 16)));
        assert_eq!(months_before(jiff::civil::Date::MIN, 1), None);
    }

    #[test]
    fn a_time_of_day_in_seconds() {
        assert_eq!(hms(jiff::civil::time(15, 4, 5, 999_999_999)), [15, 4, 5]);
        assert_eq!(seconds_into_day(jiff::civil::time(0, 0, 0, 0)), 0);
        assert_eq!(seconds_into_day(jiff::civil::time(23, 59, 59, 0)), 86_399);
    }

    /// Every format the app writes a time in, in its code and its translations, with what chrono
    /// (which the app used before) wrote for the same time: logs, file and folder names, saved
    /// times, what Remote Control and the window say. A Sunday morning with a fraction of a
    /// second, then an afternoon.
    #[test]
    fn every_format_writes_what_chrono_wrote() {
        let morning = jiff::civil::date(2026, 12, 6).at(9, 5, 3, 26_789_000);
        for (format, chrono_wrote) in [
            ("%Y-%m-%d %H:%M:%S%.3f", "2026-12-06 09:05:03.026"),
            ("%H:%M:%S%.3f", "09:05:03.026"),
            ("%Y-%m-%dT%H:%M:%S", "2026-12-06T09:05:03"),
            ("%Y-%m-%d %H.%M.%S", "2026-12-06 09.05.03"),
            ("%Y-%m-%d", "2026-12-06"),
            ("%m-%d-%y", "12-06-26"),
            ("%A %-I.%M %p", "Sunday 9.05 AM"),
            ("%A, %-d %B %Y", "Sunday, 6 December 2026"),
            ("%A %-d %B, %-I:%M %p", "Sunday 6 December, 9:05 AM"),
            ("%-d %b, %-I:%M %p", "6 Dec, 9:05 AM"),
            ("%a %-d %b", "Sun 6 Dec"),
            ("%-d %b %Y", "6 Dec 2026"),
            ("%-I:%M %p", "9:05 AM"),
            ("%-I:%M", "9:05"),
            ("%-I:%M:%S", "9:05:03"),
            ("%H:%M", "09:05"),
            ("%H:%M:%S", "09:05:03"),
            ("%Y-%m-%d %H:%M", "2026-12-06 09:05"),
            ("%Y-%m-%d %H:%M:%S", "2026-12-06 09:05:03"),
            ("%Y-%m-%dT%H:%M:%SZ", "2026-12-06T09:05:03Z"),
            ("%a, %d %b %Y %H:%M:%S GMT", "Sun, 06 Dec 2026 09:05:03 GMT"),
            ("%-d/%-m/%Y, %H:%M", "6/12/2026, 09:05"),
            ("%d.%m.%Y, %H:%M", "06.12.2026, 09:05"),
            ("%-d/%-m, %H:%M", "6/12, 09:05"),
            ("%d.%m, %H:%M", "06.12, 09:05"),
            ("%d.%m., %H:%M", "06.12., 09:05"),
            ("%-d/%-m/%Y", "6/12/2026"),
            ("%d.%m.%Y", "06.12.2026"),
        ] {
            assert_eq!(written(format, morning), chrono_wrote, "{format}");
        }
        let afternoon = jiff::civil::date(2026, 11, 22).at(15, 4, 5, 0);
        for (format, chrono_wrote) in [
            ("%Y-%m-%d %H:%M:%S%.3f", "2026-11-22 15:04:05.000"),
            ("%A %-I.%M %p", "Sunday 3.04 PM"),
            ("%A %-d %B, %-I:%M %p", "Sunday 22 November, 3:04 PM"),
            ("%-d %b, %-I:%M %p", "22 Nov, 3:04 PM"),
            ("%-I:%M %p", "3:04 PM"),
            ("%-I:%M", "3:04"),
            ("%-I:%M:%S", "3:04:05"),
            ("%-d/%-m/%Y, %H:%M", "22/11/2026, 15:04"),
            ("%d.%m.%Y, %H:%M", "22.11.2026, 15:04"),
        ] {
            assert_eq!(written(format, afternoon), chrono_wrote, "{format}");
        }
    }

    /// The times the app saved before, as chrono wrote them (to the second, or with a fraction of
    /// 3, 6 or 9 figures), read back as the same moment, on the day where they were written.
    #[test]
    fn times_saved_before_read_back() {
        for (saved, second, nanosecond, day) in [
            ("2026-11-29T10:31:07-06:00", 1_795_969_867, 0, 29),
            ("2026-11-29T23:59:59-06:00", 1_796_018_399, 0, 29),
            ("2026-11-29T10:31:07.250+01:00", 1_795_944_667, 250_000_000, 29),
            ("2026-11-29T10:31:07.026789+00:00", 1_795_948_267, 26_789_000, 29),
            ("2026-11-30T05:01:07.000000001+05:30", 1_795_995_067, 1, 30),
        ] {
            let read = read_rfc3339(saved).unwrap_or_else(|| panic!("{saved}"));
            assert_eq!((read.timestamp().as_second(), read.subsec_nanosecond()), (second, nanosecond), "{saved}");
            assert_eq!(read.date(), jiff::civil::date(2026, 11, day), "{saved}");
            let again = if nanosecond == 0 { rfc3339_seconds(&read) } else { rfc3339(&read) };
            assert_eq!(again, saved, "written again as it was");
        }
    }

    #[test]
    fn a_format_that_cant_be_read_writes_nothing() {
        assert_eq!(written("%Y-%m-%d", jiff::civil::date(2026, 2, 3)), "2026-02-03");
        assert_eq!(written("%-d/%-m/%Y", jiff::civil::date(2026, 2, 3)), "3/2/2026");
        assert_eq!(written("%Q%", jiff::civil::date(2026, 2, 3)), "");
    }
}
