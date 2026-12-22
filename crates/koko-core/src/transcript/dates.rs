//! Elapsed, day, and clock labels.
//! Split from `transcript.rs` verbatim; public paths are
//! re-exported by the parent module.

/// Elapsed label for the working header (`45s`, `2m 5s`, `1h 5m`).
#[must_use]
pub fn clock_duration(ms: i64) -> String {
    let secs = (ms / 1000).max(0);
    if secs < 60 {
        return format!("{secs}s");
    }
    let mins = secs / 60;
    let rem = secs % 60;
    if mins < 60 {
        return if rem == 0 {
            format!("{mins}m")
        } else {
            format!("{mins}m {rem}s")
        };
    }
    let hours = mins / 60;
    let rem_mins = mins % 60;
    if rem_mins == 0 {
        format!("{hours}h")
    } else {
        format!("{hours}h {rem_mins}m")
    }
}

/// Day key (YYYY-MM-DD) of an RFC 3339 timestamp.
#[must_use]
pub fn day_key(at: &str, utc_offset_min: i64) -> String {
    let Some(ms) = crate::sidebar::parse_rfc3339_ms(at) else {
        return String::new();
    };
    let days = ms
        .saturating_add(shift_ms(utc_offset_min))
        .div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Date separator label: "Today · Wednesday, Dec 9, 2026".
#[must_use]
pub fn date_label(at: &str, now_ms: i64, utc_offset_min: i64) -> String {
    let Some(ms) = crate::sidebar::parse_rfc3339_ms(at) else {
        return String::new();
    };
    let shift = shift_ms(utc_offset_min);
    let days = ms.saturating_add(shift).div_euclid(86_400_000);
    let now_days = now_ms.saturating_add(shift).div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let weekday = weekday_name(days);
    let month_name = month_name(month);
    let base = format!("{weekday}, {month_name} {day}, {year}");
    match now_days - days {
        0 => format!("Today · {base}"),
        1 => format!("Yesterday · {base}"),
        _ => base,
    }
}

/// Clock time "2:32 PM" from an RFC 3339 timestamp, at the local offset.
#[must_use]
pub fn clock_time(at: &str, utc_offset_min: i64) -> String {
    let Some(ms) = crate::sidebar::parse_rfc3339_ms(at) else {
        return String::new();
    };
    let local = ms
        .saturating_add(shift_ms(utc_offset_min))
        .rem_euclid(86_400_000);
    let hour = local / 3_600_000;
    let minute = (local % 3_600_000) / 60_000;
    let suffix = if hour < 12 { "AM" } else { "PM" };
    let hour12 = (hour + 11) % 12 + 1;
    format!("{hour12}:{minute:02} {suffix}")
}

/// Offset shift in milliseconds, saturating so a corrupt host
/// offset cannot overflow the label math.
fn shift_ms(utc_offset_min: i64) -> i64 {
    utc_offset_min.saturating_mul(60_000)
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (
        year,
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
    )
}

fn weekday_name(days: i64) -> &'static str {
    // 1970-01-01 was a Thursday.
    match (days + 4).rem_euclid(7) {
        0 => "Sunday",
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        _ => "Saturday",
    }
}

fn month_name(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_duration_boundaries() {
        assert_eq!(clock_duration(0), "0s");
        assert_eq!(clock_duration(999), "0s");
        assert_eq!(clock_duration(59_999), "59s");
        assert_eq!(clock_duration(60_000), "1m");
        assert_eq!(clock_duration(125_000), "2m 5s");
        assert_eq!(clock_duration(3_599_000), "59m 59s");
        assert_eq!(clock_duration(3_600_000), "1h");
        assert_eq!(clock_duration(3_900_000), "1h 5m");
        // Seconds drop once hours show; no day rollover.
        assert_eq!(clock_duration(90_061_000), "25h 1m");
    }

    #[test]
    fn clock_duration_negative_clamps_to_zero() {
        assert_eq!(clock_duration(-1), "0s");
        assert_eq!(clock_duration(-3_600_000), "0s");
    }

    #[test]
    fn day_key_applies_offset_across_boundaries() {
        assert_eq!(day_key("2026-12-09T01:30:00Z", 0), "2026-12-09");
        // +07:00 pushes late UTC into the next local day.
        assert_eq!(day_key("2026-12-31T20:30:00Z", 420), "2027-01-01");
        // Negative offset pulls early UTC back over month/year ends.
        assert_eq!(day_key("2027-01-01T02:00:00Z", -300), "2026-12-31");
        assert_eq!(day_key("2026-03-01T00:30:00Z", -60), "2026-02-28");
        // Leap year: Feb 29 exists in 2024, not 2026.
        assert_eq!(day_key("2024-03-01T00:30:00Z", -60), "2024-02-29");
        assert_eq!(day_key("1970-01-01T00:00:00Z", 0), "1970-01-01");
        assert_eq!(day_key("1969-12-31T23:00:00Z", 120), "1970-01-01");
    }

    #[test]
    fn day_key_invalid_input_is_empty() {
        assert_eq!(day_key("", 0), "");
        assert_eq!(day_key("2026-12-09", 0), "");
        assert_eq!(day_key("not a timestamp", 420), "");
    }

    #[test]
    fn date_label_today_yesterday_and_older() {
        let now = crate::sidebar::parse_rfc3339_ms("2026-12-09T12:00:00Z").unwrap();
        assert_eq!(
            date_label("2026-12-09T01:00:00Z", now, 0),
            "Today · Wednesday, Dec 9, 2026"
        );
        assert_eq!(
            date_label("2026-12-08T23:59:00Z", now, 0),
            "Yesterday · Tuesday, Dec 8, 2026"
        );
        assert_eq!(
            date_label("2026-12-01T01:00:00Z", now, 0),
            "Tuesday, Dec 1, 2026"
        );
        // Future days get no relative prefix.
        assert_eq!(
            date_label("2026-12-10T01:00:00Z", now, 0),
            "Thursday, Dec 10, 2026"
        );
        assert_eq!(date_label("garbage", now, 0), "");
    }

    #[test]
    fn date_label_uses_local_day_for_relative_prefix() {
        // 20:30 UTC is already Dec 10 at +07:00; "now" 18:00 UTC
        // is Dec 10 01:00 local too, so the label is Today even
        // though the UTC days differ.
        let now = crate::sidebar::parse_rfc3339_ms("2026-12-09T18:00:00Z").unwrap();
        assert_eq!(
            date_label("2026-12-09T20:30:00Z", now, 420),
            "Today · Thursday, Dec 10, 2026"
        );
    }

    #[test]
    fn clock_time_twelve_hour_edges() {
        assert_eq!(clock_time("2026-12-09T00:00:00Z", 0), "12:00 AM");
        assert_eq!(clock_time("2026-12-09T00:05:00Z", 0), "12:05 AM");
        assert_eq!(clock_time("2026-12-09T11:59:00Z", 0), "11:59 AM");
        assert_eq!(clock_time("2026-12-09T12:00:00Z", 0), "12:00 PM");
        assert_eq!(clock_time("2026-12-09T13:07:00Z", 0), "1:07 PM");
        assert_eq!(clock_time("2026-12-09T23:59:00Z", 0), "11:59 PM");
    }

    #[test]
    fn clock_time_offset_wraps_both_ways() {
        // +07:00 crosses midnight forward; -05:00 crosses back.
        assert_eq!(clock_time("2026-12-09T20:30:00Z", 420), "3:30 AM");
        assert_eq!(clock_time("2026-12-09T02:30:00Z", -300), "9:30 PM");
        // Half-hour offsets keep minutes exact.
        assert_eq!(clock_time("2026-12-09T00:00:00Z", 330), "5:30 AM");
        assert_eq!(clock_time("garbage", 0), "");
    }

    #[test]
    fn extreme_offsets_do_not_overflow() {
        // A corrupt offset from the host must not panic the
        // label math (debug builds overflow-check).
        assert_ne!(day_key("2026-12-09T00:00:00Z", i64::MAX), "");
        assert_ne!(day_key("2026-12-09T00:00:00Z", i64::MIN), "");
        assert!(clock_time("2026-12-09T00:00:00Z", i64::MAX).ends_with('M'));
        assert!(clock_time("2026-12-09T00:00:00Z", i64::MIN).ends_with('M'));
        let now = crate::sidebar::parse_rfc3339_ms("2026-12-09T12:00:00Z").unwrap();
        assert_ne!(date_label("2026-12-09T00:00:00Z", now, i64::MAX), "");
    }
}
