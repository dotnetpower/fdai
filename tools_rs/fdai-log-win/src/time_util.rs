//! Pure-Rust UTC calendar math, Windows FILETIME conversion, and flexible timestamp parsing
//! for EVTX, Windows XML, IIS W3C, Exchange CSV, and localized Windows log exports.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_domain_core::subscription_security_shield::parse_iso8601_utc_ms;

pub const MS_PER_SEC: i64 = 1_000;
pub const MS_PER_MIN: i64 = 60_000;
pub const MS_PER_HOUR: i64 = 3_600_000;
pub const MS_PER_DAY: i64 = 86_400_000;

/// Difference between Windows FILETIME epoch (1601-01-01) and Unix epoch (1970-01-01) in 100ns ticks.
const FILETIME_UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;

/// Convert a Windows 64-bit FILETIME (100-nanosecond intervals since 1601-01-01T00:00:00Z)
/// to Unix epoch milliseconds.
#[must_use]
pub fn filetime_to_unix_ms(ft: u64) -> Option<i64> {
    if ft < FILETIME_UNIX_EPOCH_TICKS {
        return None;
    }
    let ms = (ft - FILETIME_UNIX_EPOCH_TICKS) / 10_000;
    i64::try_from(ms).ok()
}

/// Convert Unix epoch milliseconds to Windows 64-bit FILETIME.
#[must_use]
pub fn unix_ms_to_filetime(unix_ms: i64) -> Option<u64> {
    if unix_ms < 0 {
        return None;
    }
    let ticks = (unix_ms as u64).checked_mul(10_000)?;
    ticks.checked_add(FILETIME_UNIX_EPOCH_TICKS)
}

/// Howard Hinnant's civil-from-days algorithm: UTC epoch days -> `(year, month 1..12, day 1..31)`.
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

/// Howard Hinnant's days-from-civil algorithm: `(year, month 1..12, day 1..31)` -> UTC epoch days.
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
pub fn unix_ms_to_iso_utc(ts_ms: i64) -> String {
    let days = ts_ms.div_euclid(MS_PER_DAY);
    let rem = ts_ms.rem_euclid(MS_PER_DAY);
    let hour = rem / MS_PER_HOUR;
    let min = (rem % MS_PER_HOUR) / MS_PER_MIN;
    let sec = (rem % MS_PER_MIN) / MS_PER_SEC;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

#[must_use]
pub fn parse_ymd_midnight_ms(ymd: &str) -> Option<i64> {
    let s = ymd.trim();
    if s.len() != 10 {
        return None;
    }
    let bytes = s.as_bytes();
    if !matches!(bytes[4], b'-' | b'/') || !matches!(bytes[7], b'-' | b'/') {
        return None;
    }
    let y: i64 = s[0..4].parse().ok()?;
    let m: u32 = s[5..7].parse().ok()?;
    let d: u32 = s[8..10].parse().ok()?;
    let days = days_from_civil(y, m, d)?;
    Some(days * MS_PER_DAY)
}

#[must_use]
pub fn parse_hms_offset_ms(hms: &str) -> Option<i64> {
    let clean = hms.trim().split('.').next().unwrap_or(hms.trim());
    let parts: Vec<&str> = clean.split(':').collect();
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

/// Parse IIS/Exchange W3C split `date` (`YYYY-MM-DD`) and `time` (`HH:MM:SS`) columns.
#[must_use]
pub fn parse_w3c_date_time_ms(date_str: &str, time_str: &str) -> Option<i64> {
    let day_ms = parse_ymd_midnight_ms(date_str)?;
    let hms_ms = parse_hms_offset_ms(time_str)?;
    Some(day_ms + hms_ms)
}

/// Parse common Windows/Exchange/Event Viewer timestamps:
/// - ISO 8601 (`2026-12-15T14:22:10.1234567Z`, `2026-12-15 14:22:10`, `+09:00` offsets)
/// - US locale (`12/15/2026 2:22:10 PM` or `12/15/2026 14:22:10`)
/// - Slash YMD (`2026/12/15 14:22:10`)
#[must_use]
pub fn parse_flexible_timestamp_ms(raw: &str) -> Option<i64> {
    let s = raw.trim().trim_matches('"');
    if s.len() < 10 {
        return None;
    }
    if let Some(ms) = parse_iso8601_utc_ms(s) {
        return Some(ms);
    }
    // Space-separated YYYY-MM-DD HH:MM:SS(.frac)?(Z)?
    if let Some((date_part, rest)) = s.split_once(' ') {
        if let Some(day_ms) = parse_ymd_midnight_ms(date_part) {
            let time_token = rest.trim().trim_end_matches('Z');
            if let Some(hms_ms) = parse_hms_offset_ms(time_token) {
                return Some(day_ms + hms_ms);
            }
        }
        // US locale: M/D/YYYY H:MM:SS [AM|PM]
        if let Some(ms) = parse_us_datetime_ms(date_part, rest) {
            return Some(ms);
        }
    }
    parse_ymd_midnight_ms(s)
}

fn parse_us_datetime_ms(date_part: &str, rest: &str) -> Option<i64> {
    let mut d_it = date_part.split('/');
    let m: u32 = d_it.next()?.parse().ok()?;
    let d: u32 = d_it.next()?.parse().ok()?;
    let y: i64 = d_it.next()?.parse().ok()?;
    if !(1970..=2100).contains(&y) {
        return None;
    }
    let days = days_from_civil(y, m, d)?;
    let mut tokens = rest.split_whitespace();
    let time_part = tokens.next()?;
    let ampm = tokens.next().unwrap_or("");
    let clean_time = time_part.split('.').next().unwrap_or(time_part);
    let mut t_it = clean_time.split(':');
    let mut h: i64 = t_it.next()?.parse().ok()?;
    let min: i64 = t_it.next()?.parse().ok()?;
    let sec: i64 = t_it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    if ampm.eq_ignore_ascii_case("pm") && h < 12 {
        h += 12;
    } else if ampm.eq_ignore_ascii_case("am") && h == 12 {
        h = 0;
    }
    if !(0..=23).contains(&h) || !(0..=59).contains(&min) || !(0..=59).contains(&sec) {
        return None;
    }
    Some(days * MS_PER_DAY + h * MS_PER_HOUR + min * MS_PER_MIN + sec * MS_PER_SEC)
}

/// Fast scan for an embedded ISO-like timestamp anywhere in a raw text line.
#[must_use]
pub fn extract_fast_timestamp_ms(line: &str) -> Option<i64> {
    let bytes = line.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    for i in 0..=bytes.len().saturating_sub(19) {
        if bytes[i] == b'2'
            && bytes[i + 1] == b'0'
            && bytes[i + 4] == b'-'
            && bytes[i + 7] == b'-'
            && matches!(bytes[i + 10], b'T' | b' ')
            && bytes[i + 13] == b':'
            && bytes[i + 16] == b':'
        {
            let end = (i + 32).min(bytes.len());
            let slice = &line[i..end];
            let token = slice
                .split([',', '"', '\'', '<', '>', ';', '|'])
                .next()
                .unwrap_or(slice);
            if let Some(ms) = parse_flexible_timestamp_ms(token) {
                return Some(ms);
            }
        }
    }
    None
}

/// Resolve CLI `--date`, `--time-range`, `--from`, `--to` into UTC epoch ms bounds.
pub fn resolve_date_time_window(
    date_spec: Option<&str>,
    time_range: Option<&str>,
    from_iso: Option<&str>,
    to_iso: Option<&str>,
) -> Result<(Option<i64>, Option<i64>), String> {
    if from_iso.is_some() || to_iso.is_some() {
        let from_ms = match from_iso {
            Some(s) => Some(
                parse_flexible_timestamp_ms(s)
                    .ok_or_else(|| format!("invalid --from timestamp: {s}"))?,
            ),
            None => None,
        };
        let to_ms = match to_iso {
            Some(s) => Some(
                parse_iso8601_utc_ms(s)
                    .or_else(|| parse_ymd_midnight_ms(s).map(|m| m + MS_PER_DAY - 1))
                    .or_else(|| parse_flexible_timestamp_ms(s))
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

    let Some(raw_date) = date_spec
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    else {
        return Ok((None, None));
    };

    let (start_day_ms, end_day_ms) = if let Some((a, b)) = raw_date.split_once("..") {
        let start = parse_ymd_midnight_ms(a)
            .ok_or_else(|| format!("invalid start date in --date: {a} (expected YYYY-MM-DD)"))?;
        let end = parse_ymd_midnight_ms(b)
            .ok_or_else(|| format!("invalid end date in --date: {b} (expected YYYY-MM-DD)"))?;
        if start > end {
            return Err(format!(
                "invalid --date range `{raw_date}`: start date is after end date"
            ));
        }
        (start, end)
    } else {
        let day = parse_ymd_midnight_ms(raw_date)
            .ok_or_else(|| format!("invalid --date value: {raw_date} (expected YYYY-MM-DD or START..END)"))?;
        (day, day)
    };

    let (from_ms, to_ms) = if let Some(tr) = time_range.map(str::trim).filter(|s| !s.is_empty()) {
        let (start_hm, end_hm) = tr
            .split_once('-')
            .ok_or_else(|| format!("invalid --time-range `{tr}` (expected HH:MM-HH:MM)"))?;
        let s_off = parse_hms_offset_ms(start_hm)
            .ok_or_else(|| format!("invalid start time in --time-range: {start_hm}"))?;
        let e_off = parse_hms_offset_ms(end_hm)
            .ok_or_else(|| format!("invalid end time in --time-range: {end_hm}"))?;
        if s_off > e_off {
            return Err(format!(
                "invalid --time-range `{tr}`: start time must not exceed end time"
            ));
        }
        (start_day_ms + s_off, end_day_ms + e_off + 59_999)
    } else {
        (start_day_ms, end_day_ms + MS_PER_DAY - 1)
    };

    Ok((Some(from_ms), Some(to_ms)))
}
