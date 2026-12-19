//! Value constructors, numeric casts, and date/time labels.
//! Split from `shell_ui.rs` verbatim; public paths are
//! re-exported by the parent module.

use super::*;

pub(crate) fn text(value: &str) -> Value {
    Value::str(value)
}

pub(crate) fn num(value: f64) -> Value {
    Value::Number(value)
}

pub(crate) fn flag(value: bool) -> Value {
    Value::Bool(value)
}

/// Count to Contract number (counts stay far below 2^53).
#[allow(clippy::cast_precision_loss, reason = "display-only magnitude")]
pub(crate) fn usize_f64(value: usize) -> f64 {
    value as f64
}

/// Counter to Contract number.
#[allow(clippy::cast_precision_loss, reason = "display-only magnitude")]
pub(crate) fn u64_f64(value: u64) -> f64 {
    value as f64
}

/// Contract number to an index/id (values are small integers).
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "bounded by protocol ranges"
)]
pub(crate) fn f64_usize(value: f64) -> usize {
    value as usize
}

/// Contract number to a signed delta.
#[allow(
    clippy::cast_possible_truncation,
    reason = "bounded by protocol ranges"
)]
pub(crate) fn f64_i64(value: f64) -> i64 {
    value as i64
}

/// Index to a signed delta.
#[allow(clippy::cast_possible_wrap, reason = "bounded by protocol ranges")]
pub(crate) fn usize_i64(value: usize) -> i64 {
    value as i64
}

pub(crate) fn ok() -> Result<Answer, DataError> {
    Ok(Answer::Now(shapes::Reply { ok: true }.to_value()))
}

/// Days since the civil epoch (Howard Hinnant's algorithm).
#[must_use]
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = i64::from((month + 9) % 12);
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The day number of an RFC 3339 timestamp's date part.
#[must_use]
pub fn rfc3339_days(stamp: &str) -> Option<i64> {
    let bytes = stamp.as_bytes();
    if bytes.len() < 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    // Digits only: `parse` would otherwise accept a leading sign
    // (`+202-12-10`, `2026-+1-10`) as a date.
    if ![0, 1, 2, 3, 5, 6, 8, 9]
        .iter()
        .all(|&index| bytes[index].is_ascii_digit())
    {
        return None;
    }
    let year: i64 = stamp.get(0..4)?.parse().ok()?;
    let month: u32 = stamp.get(5..7)?.parse().ok()?;
    let day: u32 = stamp.get(8..10)?.parse().ok()?;
    // Reject impossible dates instead of letting the civil
    // conversion roll them into a neighbouring month: an
    // out-of-range stamp is not a date the filters/labels can
    // reason about.
    let leap = year.rem_euclid(4) == 0 && (year.rem_euclid(100) != 0 || year.rem_euclid(400) == 0);
    let month_days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if day == 0 || day > month_days {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

/// A short relative-time label for an RFC 3339 timestamp.
#[must_use]
pub fn relative_time_label(stamp: &str, now_ms: i64, utc_offset_min: i64) -> String {
    let Some(days) = rfc3339_days(stamp) else {
        return String::new();
    };
    let now_days = (now_ms + utc_offset_min * 60_000).div_euclid(86_400_000);
    match now_days - days {
        i64::MIN..=0 => "Today".to_string(),
        1 => "Yesterday".to_string(),
        n @ 2..=6 => format!("{n} days ago"),
        n @ 7..=29 => {
            let weeks = n / 7;
            if weeks == 1 {
                "1 week ago".to_string()
            } else {
                format!("{weeks} weeks ago")
            }
        }
        n => {
            let months = n / 30;
            if months <= 1 {
                "1 month ago".to_string()
            } else {
                format!("{months} months ago")
            }
        }
    }
}
