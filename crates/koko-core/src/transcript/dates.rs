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
    let days = (ms + utc_offset_min * 60_000).div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Date separator label: "Today · Wednesday, Dec 9, 2026".
#[must_use]
pub fn date_label(at: &str, now_ms: i64, utc_offset_min: i64) -> String {
    let Some(ms) = crate::sidebar::parse_rfc3339_ms(at) else {
        return String::new();
    };
    let shift = utc_offset_min * 60_000;
    let days = (ms + shift).div_euclid(86_400_000);
    let now_days = (now_ms + shift).div_euclid(86_400_000);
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
    let local = (ms + utc_offset_min * 60_000).rem_euclid(86_400_000);
    let hour = local / 3_600_000;
    let minute = (local % 3_600_000) / 60_000;
    let suffix = if hour < 12 { "AM" } else { "PM" };
    let hour12 = (hour + 11) % 12 + 1;
    format!("{hour12}:{minute:02} {suffix}")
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
