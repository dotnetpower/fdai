// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust UTC calendar math, date/time range parsing, and fast timestamp pre-filtering.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_domain_core::subscription_security_shield::parse_iso8601_utc_ms;

pub const MS_PER_SEC: i64 = 1_000;
pub const MS_PER_MIN: i64 = 60_000;
pub const MS_PER_HOUR: i64 = 3_600_000;
pub const MS_PER_DAY: i64 = 86_400_000;

/// Howard Hinnant's civil-from-days algorithm: UTC epoch days -> (year, month 1..12, day 1..31).
#[must_use]
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}

/// Howard Hinnant's days-from-civil algorithm: (year, month 1..12, day 1..31) -> UTC epoch days.
#[must_use]
pub fn days_from_civil(year: i64, month: u32, day: u32) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + (doe as i64) - 719_468)
}

#[must_use]
pub fn unix_ms_to_date_str(ts_ms: i64) -> String {
    let days = ts_ms.div_euclid(MS_PER_DAY);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

#[must_use]
pub fn unix_ms_to_date_hour_str(ts_ms: i64) -> String {
    let days = ts_ms.div_euclid(MS_PER_DAY);
    let rem = ts_ms.rem_euclid(MS_PER_DAY);
    let hour = rem / MS_PER_HOUR;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02} {hour:02}:00")
}

#[must_use]
pub fn unix_ms_to_iso_utc(ts_ms: i64) -> String {
    let days = ts_ms.div_euclid(MS_PER_DAY);
    let rem = ts_ms.rem_euclid(MS_PER_DAY);
    let hour = rem / MS_PER_HOUR;
    let min = (rem % MS_PER_HOUR) / MS_PER_MIN;
    let sec = (rem % MS_PER_MIN) / MS_PER_SEC;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

/// Parse `"YYYY-MM-DD"` into UTC midnight epoch ms.
#[must_use]
pub fn parse_ymd_midnight_ms(ymd: &str) -> Option<i64> {
    let s = ymd.trim();
    if s.len() != 10 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let y: i64 = s[0..4].parse().ok()?;
    let m: u32 = s[5..7].parse().ok()?;
    let d: u32 = s[8..10].parse().ok()?;
    let days = days_from_civil(y, m, d)?;
    Some(days * MS_PER_DAY)
}

/// Parse `"HH:MM"` or `"HH:MM:SS"` into offset ms within a day.
#[must_use]
pub fn parse_hms_offset_ms(hms: &str) -> Option<i64> {
    let parts: Vec<&str> = hms.trim().split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let h: i64 = parts[0].parse().ok()?;
    let m: i64 = parts[1].parse().ok()?;
    let s: i64 = if parts.len() == 3 {
        parts[2].parse().ok()?
    } else {
        0
    };
    if !(0..=23).contains(&h) || !(0..=59).contains(&m) || !(0..=59).contains(&s) {
        return None;
    }
    Some(h * MS_PER_HOUR + m * MS_PER_MIN + s * MS_PER_SEC)
}

/// Resolve `--date` (`YYYY-MM-DD` or `YYYY-MM-DD..YYYY-MM-DD`) plus optional `--time-range` (`HH:MM-HH:MM`).
pub fn resolve_date_time_window(
    date_spec: Option<&str>,
    time_range: Option<&str>,
    from_iso: Option<&str>,
    to_iso: Option<&str>,
) -> Result<(Option<i64>, Option<i64>), String> {
    if from_iso.is_some() || to_iso.is_some() {
        let from_ms = match from_iso {
            Some(s) => Some(
                parse_iso8601_utc_ms(s)
                    .or_else(|| parse_ymd_midnight_ms(s))
                    .ok_or_else(|| format!("invalid --from timestamp: {s}"))?,
            ),
            None => None,
        };
        let to_ms = match to_iso {
            Some(s) => Some(
                parse_iso8601_utc_ms(s)
                    .or_else(|| parse_ymd_midnight_ms(s).map(|m| m + MS_PER_DAY - 1))
                    .ok_or_else(|| format!("invalid --to timestamp: {s}"))?,
            ),
            None => None,
        };
        if let (Some(f), Some(t)) = (from_ms, to_ms) {
            if f > t {
                return Err(String::from("--from must be earlier than or equal to --to"));
            }
        }
        return Ok((from_ms, to_ms));
    }

    let Some(raw_date) = date_spec.map(str::trim).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all")) else {
        return Ok((None, None));
    };

    let (start_day_ms, end_day_ms) = if let Some((a, b)) = raw_date.split_once("..") {
        let start = parse_ymd_midnight_ms(a)
            .ok_or_else(|| format!("invalid start date in --date: {a} (expected YYYY-MM-DD)"))?;
        let end = parse_ymd_midnight_ms(b)
            .ok_or_else(|| format!("invalid end date in --date: {b} (expected YYYY-MM-DD)"))?;
        if start > end {
            return Err(String::from("start date must be <= end date"));
        }
        (start, end)
    } else {
        let d = parse_ymd_midnight_ms(raw_date)
            .ok_or_else(|| format!("invalid --date: {raw_date} (expected YYYY-MM-DD or START..END)"))?;
        (d, d)
    };

    if let Some(tr) = time_range.map(str::trim).filter(|s| !s.is_empty()) {
        let (t1, t2) = tr
            .split_once('-')
            .ok_or_else(|| format!("invalid --time-range: {tr} (expected HH:MM-HH:MM)"))?;
        let off1 = parse_hms_offset_ms(t1)
            .ok_or_else(|| format!("invalid start time in --time-range: {t1}"))?;
        let off2 = parse_hms_offset_ms(t2)
            .ok_or_else(|| format!("invalid end time in --time-range: {t2}"))?;
        let from_ms = start_day_ms + off1;
        let to_ms = end_day_ms + off2 + 59_999;
        if from_ms > to_ms {
            return Err(String::from("--time-range start must be <= end"));
        }
        return Ok((Some(from_ms), Some(to_ms)));
    }

    Ok((Some(start_day_ms), Some(end_day_ms + MS_PER_DAY - 1)))
}

/// Parse US-locale Purview/M365 CSV timestamps (`M/D/YYYY H:MM:SS [AM|PM]`) as UTC epoch ms.
#[must_use]
pub fn parse_us_locale_datetime_ms(raw: &str) -> Option<i64> {
    let s = raw.trim().trim_matches('"');
    let mut parts = s.split_whitespace();
    let date_part = parts.next()?;
    let time_part = parts.next()?;
    let ampm = parts.next();

    let mut d_it = date_part.split('/');
    let month: u32 = d_it.next()?.parse().ok()?;
    let day: u32 = d_it.next()?.parse().ok()?;
    let year: i64 = d_it.next()?.parse().ok()?;
    if d_it.next().is_some() || !(1970..=2100).contains(&year) {
        return None;
    }
    let days = days_from_civil(year, month, day)?;

    let mut t_it = time_part.split(':');
    let mut hour: i64 = t_it.next()?.parse().ok()?;
    let min: i64 = t_it.next()?.parse().ok()?;
    let sec: i64 = t_it.next().unwrap_or("0").parse().ok()?;
    if !(0..=59).contains(&min) || !(0..=59).contains(&sec) {
        return None;
    }
    if let Some(meridiem) = ampm {
        let up = meridiem.to_ascii_uppercase();
        if up == "PM" {
            if !(1..=12).contains(&hour) {
                return None;
            }
            if hour < 12 {
                hour += 12;
            }
        } else if up == "AM" {
            if !(1..=12).contains(&hour) {
                return None;
            }
            if hour == 12 {
                hour = 0;
            }
        } else {
            return None;
        }
    } else if !(0..=23).contains(&hour) {
        return None;
    }

    Some(days * MS_PER_DAY + hour * MS_PER_HOUR + min * MS_PER_MIN + sec * MS_PER_SEC)
}

/// Parse ISO-8601 UTC or Purview US-locale (`M/D/YYYY H:MM:SS AM/PM`) timestamp string.
#[must_use]
pub fn parse_flexible_timestamp_ms(raw: &str) -> Option<i64> {
    parse_iso8601_utc_ms(raw).or_else(|| parse_us_locale_datetime_ms(raw))
}

/// Fast zero-allocation ISO-8601 and Purview US-locale timestamp pre-scanner for skipping
/// out-of-window JSON/CSV lines before incurring full deserialization.
#[must_use]
pub fn extract_fast_timestamp_ms(line: &str) -> Option<i64> {
    let bytes = line.as_bytes();
    if bytes.len() >= 19 {
        let limit = bytes.len().saturating_sub(19);
        let mut i = 0_usize;
        while i <= limit {
            // Match `20XX-MM-DD[T ]HH:MM:SS`
            if bytes[i] == b'2'
                && bytes[i + 1] == b'0'
                && bytes[i + 2].is_ascii_digit()
                && bytes[i + 3].is_ascii_digit()
                && bytes[i + 4] == b'-'
                && bytes[i + 5].is_ascii_digit()
                && bytes[i + 6].is_ascii_digit()
                && bytes[i + 7] == b'-'
                && bytes[i + 8].is_ascii_digit()
                && bytes[i + 9].is_ascii_digit()
                && (bytes[i + 10] == b'T' || bytes[i + 10] == b' ')
                && bytes[i + 11].is_ascii_digit()
                && bytes[i + 12].is_ascii_digit()
                && bytes[i + 13] == b':'
                && bytes[i + 14].is_ascii_digit()
                && bytes[i + 15].is_ascii_digit()
                && bytes[i + 16] == b':'
                && bytes[i + 17].is_ascii_digit()
                && bytes[i + 18].is_ascii_digit()
            {
                let mut end = i + 19;
                while end < bytes.len()
                    && (bytes[end].is_ascii_digit()
                        || matches!(bytes[end], b'.' | b'Z' | b'z' | b'+' | b'-' | b':'))
                    && end - i <= 35
                {
                    end += 1;
                }
                if let Some(slice) = line.get(i..end) {
                    if let Some(ms) = parse_iso8601_utc_ms(slice) {
                        return Some(ms);
                    }
                }
            }
            i += 1;
        }
    }
    // Fallback scan for Purview US-locale CSV cells (`M/D/YYYY H:MM:SS AM/PM`).
    for cell in line.split(',').take(6) {
        if cell.contains('/') && cell.contains(':') {
            if let Some(ms) = parse_us_locale_datetime_ms(cell) {
                return Some(ms);
            }
        }
    }
    None
}
