// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Statistics that Heimdall, Njord, Freyr, and Loki use. All input is oldest first.

/// The fewest earlier samples that make a comparison meaningful.
pub const MIN_HISTORY: usize = 12;
/// How many robust standard deviations count as unusual.
pub const UNUSUAL_SCORE: f64 = 4.0;

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    if values.is_empty() {
        0.0
    } else if values.len() % 2 == 1 {
        values[middle]
    } else {
        f64::midpoint(values[middle - 1], values[middle])
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unusual {
    pub latest: f64,
    pub expected: f64,
    /// Signed distance from the expected value in robust standard deviations.
    pub score: f64,
}

/// Compares the last value with the median of the earlier ones. One earlier outlier does not hide
/// the next one, because the median and its deviation ignore it.
#[must_use]
pub fn unusual_latest(values: &[f64], min_relative_change: f64) -> Option<Unusual> {
    let (latest, history) = values.split_last()?;
    if history.len() < MIN_HISTORY || values.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let expected = median(history.to_vec());
    let deviation = median(history.iter().map(|value| (value - expected).abs()).collect());
    let change = latest - expected;
    // A flat history has no deviation, so also ask for a real relative change.
    if change.abs() <= min_relative_change * expected.abs().max(f64::EPSILON) {
        return None;
    }
    // When more than half of the samples are equal, the median deviation is zero, and every other
    // value that occurs now and then would look unusual. The 90th percentile still knows them, and
    // it ignores a single outlier.
    let deviation = if deviation > 0.0 {
        1.4826 * deviation
    } else {
        let mut distances: Vec<f64> = history.iter().map(|value| (value - expected).abs()).collect();
        distances.sort_by(f64::total_cmp);
        distances[(distances.len() - 1) * 9 / 10] / 1.645
    };
    let spread = deviation.max(expected.abs() * 0.01).max(1e-9);
    let score = change / spread;
    (score.abs() >= UNUSUAL_SCORE).then_some(Unusual { latest: *latest, expected, score })
}

/// The direction in which a metric gets worse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Worse {
    Up,
    Down,
    /// Traffic and similar counts. A change in them is not a problem by itself.
    Neither,
}

const FULL_ENOUGH_PERCENT: f64 = 60.0;
/// Below this share, failed log lines that occur now and then are usual.
const SMALL_LOG_ERROR_SHARE: f64 = 0.01;

fn is_share(concept: &str) -> bool {
    ["percent", "pct", "utilization"].iter().any(|word| concept.contains(word))
}

#[must_use]
pub fn worse_when(concept: &str) -> Worse {
    let concept = concept.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| concept.contains(word));
    if has(&["availab", "success_rate"]) {
        Worse::Down
    } else if has(&[
        "error", "fail", "latency", "responsetime", "response_time", "5xx", "degraded", "throttl",
        "unhealthy", "dropped", "deadletter", "dead_letter", "dead-letter", "backlog", "queue_length",
        "queue_depth", "delay", "duration", "timeout", "timed_out", "restart", "evict",
    ]) || is_share(&concept)
    {
        Worse::Up
    } else {
        Worse::Neither
    }
}

/// Reports a last value that is unusual and also bad. A processor that goes from 1% to 3% is
/// unusual, but nobody has to act on it.
#[must_use]
pub fn unusually_bad(concept: &str, values: &[f64]) -> Option<Unusual> {
    judged(concept, values).filter(|found| !is_usual_log_noise(concept, values, found.latest))
}

/// A share of failed log lines (0 to 1) below 1% that at least two earlier samples reached as well.
/// In a short history the 90th percentile leaves such samples out, so one failed line of a thousand
/// would look unusual again and again. A first or a new highest share stays a finding, and so does
/// every share of 1% or more.
fn is_usual_log_noise(concept: &str, values: &[f64], latest: f64) -> bool {
    let history = &values[..values.len().saturating_sub(1)];
    concept.to_ascii_lowercase().contains("log_error_rate_")
        && latest < SMALL_LOG_ERROR_SHARE
        && history.iter().filter(|value| **value >= latest).count() >= 2
}

/// A reading for a sentence: one decimal, and two significant digits for a value below 1, so that a
/// small share does not read as zero.
pub fn reading(value: f64) -> String {
    let size = value.abs();
    if !(1e-9..1.0).contains(&size) {
        return format!("{value:.1}");
    }
    let decimals = (1.0 - size.log10().floor()) as usize;
    let text = format!("{value:.decimals$}");
    let short = text.trim_end_matches('0');
    if short.ends_with('.') { format!("{short}0") } else { short.to_owned() }
}

fn judged(concept: &str, values: &[f64]) -> Option<Unusual> {
    let lower = concept.to_ascii_lowercase();
    match worse_when(concept) {
        Worse::Up => unusual_latest(values, 0.3)
            .filter(|found| found.score > 0.0)
            .filter(|found| !is_share(&lower) || found.latest >= FULL_ENOUGH_PERCENT),
        // Availability is close to 100% most of the time, so a small fall matters.
        Worse::Down => {
            let change = if lower.contains("availability") { 0.05 } else { 0.3 };
            unusual_latest(values, change).filter(|found| found.score < 0.0)
        }
        Worse::Neither => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing {
    pub steps: f64,
    pub slope: f64,
    /// Share of the variation that the trend explains, from 0 to 1.
    pub fit: f64,
}

/// Fits a line and reports when it reaches `limit`, if the trend is clear.
#[must_use]
pub fn steps_until(values: &[f64], limit: f64, max_steps: f64) -> Option<Crossing> {
    if values.len() < MIN_HISTORY || values.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let n = values.len() as f64;
    let mean_x = (n - 1.0) / 2.0;
    let mean_y = values.iter().sum::<f64>() / n;
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (index, value) in values.iter().enumerate() {
        let (dx, dy) = (index as f64 - mean_x, value - mean_y);
        sxy += dx * dy;
        sxx += dx * dx;
        syy += dy * dy;
    }
    let slope = sxy / sxx;
    let fit = if syy > 0.0 { sxy * sxy / (sxx * syy) } else { 0.0 };
    let now = mean_y + slope * (n - 1.0 - mean_x);
    if now >= limit {
        return Some(Crossing { steps: 0.0, slope, fit });
    }
    let steps = (limit - now) / slope;
    (slope > 0.0 && fit >= 0.6 && steps <= max_steps).then_some(Crossing { steps, slope, fit })
}

/// Resilience from 0 to 100. The score falls with failed changes and repeated incidents.
/// It needs evidence, so few samples give no score.
#[must_use]
pub fn resilience_score(succeeded: u32, failed: u32, incidents: u32) -> Option<u32> {
    let total = succeeded + failed + incidents;
    if total < 5 {
        return None;
    }
    Some(100 * (succeeded + 1) / (total + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_change_for_the_worse_is_bad() {
        let after = |usual: f64, latest: f64| [vec![usual; 24], vec![latest]].concat();
        assert!(unusually_bad("percentage_cpu", &after(20.0, 95.0)).is_some());
        assert!(unusually_bad("percentage_cpu", &after(1.0, 3.0)).is_none());
        assert!(unusually_bad("dipavailability", &after(100.0, 89.0)).is_some());
        assert!(unusually_bad("dipavailability", &after(50.0, 100.0)).is_none());
        assert!(unusually_bad("available_memory_bytes", &after(8e9, 1e9)).is_some());
        assert!(unusually_bad("http5xx", &after(0.0, 4.0)).is_some());
        assert!(unusually_bad("successfulpullcount", &after(1.0, 900.0)).is_none());
    }

    #[test]
    fn a_value_that_occurs_now_and_then_is_usual_and_a_first_or_larger_one_is_not() {
        let mostly_zero = |last: f64| [vec![0.0; 60], vec![4.0, 0.0, 5.0, 0.0, 4.0, 0.0, 0.0, 5.0, 0.0, 4.0], vec![0.0; 2], vec![last]].concat();
        assert_eq!(unusual_latest(&[vec![2.0, 3.0, 2.0, 1.0].repeat(4), vec![2.0, 3.0]].concat(), 0.3), None);
        assert!(unusually_bad("errors", &mostly_zero(40.0)).is_some());
        assert!(unusually_bad("errors", &[vec![0.0; 72], vec![1.0]].concat()).is_some(), "the first error ever");
    }

    #[test]
    fn a_small_log_error_share_that_came_before_is_usual_and_a_real_rise_is_not() {
        let hours = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.00276, 0.00027, 0.00351, 0.0, 0.0, 0.00009];
        let after = |last: f64| [hours.to_vec(), vec![last]].concat();
        for concept in ["log_error_rate_syslog", "resource_log_error_rate_syslog"] {
            assert!(unusually_bad(concept, &after(0.00151)).is_none(), "{concept}");
            for last in [0.003, 0.0051, 0.01, 0.05, 0.4] {
                assert!(unusually_bad(concept, &after(last)).is_some(), "{concept} {last}");
            }
            let first = [vec![0.0; 14], vec![0.0005]].concat();
            assert!(unusually_bad(concept, &first).is_some(), "the first errors ever");
        }
        // A large share stays a finding, also when it occurred twice before.
        let again = [vec![0.0; 40], vec![0.4, 0.4], vec![0.0; 10], vec![0.4]].concat();
        assert!(unusually_bad("log_error_rate_syslog", &again).is_some());
        // Other signals keep their rule.
        assert!(unusually_bad("errors", &after(0.00151)).is_some());
    }

    #[test]
    fn a_small_reading_does_not_read_as_zero() {
        for (value, text) in [(0.0, "0.0"), (0.001514, "0.0015"), (0.05, "0.05"), (0.4, "0.4"),
            (0.0996, "0.1"), (0.9999, "1.0"), (-0.25, "-0.25"), (1.0, "1.0"), (97.64, "97.6")] {
            assert_eq!(reading(value), text);
        }
    }

    #[test]
    fn work_that_waits_or_restarts_is_bad_and_more_traffic_is_not() {
        let usual = |then: f64| [vec![2.0, 3.0, 2.0, 1.0, 2.0, 3.0, 2.0, 1.0, 2.0, 3.0, 2.0, 1.0, 2.0], vec![then]].concat();
        for concept in ["DeadletteredMessages", "WatermarkDelay", "Duration", "queue_length", "pod_restart_count"] {
            assert!(unusually_bad(concept, &usual(60.0)).is_some(), "{concept}");
            assert!(unusually_bad(concept, &usual(3.0)).is_none(), "{concept} as usual");
            assert!(unusually_bad(concept, &usual(0.0)).is_none(), "{concept} got better");
        }
        for concept in ["Requests", "IncomingMessages", "Throughput", "active_connections"] {
            assert!(unusually_bad(concept, &usual(60.0)).is_none(), "{concept}");
        }
    }

    #[test]
    fn a_spike_is_unusual_and_normal_variation_is_not() {
        let mut values: Vec<f64> = (0..24).map(|n| 50.0 + f64::from(n % 3)).collect();
        assert_eq!(unusual_latest(&values, 0.2), None);
        values.push(95.0);
        assert!(unusual_latest(&values, 0.2).is_some_and(|found| found.score > UNUSUAL_SCORE));
        assert_eq!(unusual_latest(&[1.0, 99.0], 0.2), None);
        let flat = [vec![0.0; 20], vec![0.0]].concat();
        assert_eq!(unusual_latest(&flat, 0.2), None);
    }

    #[test]
    fn an_earlier_outlier_does_not_hide_a_new_one() {
        let mut values = vec![10.0; 20];
        values[7] = 500.0;
        values.push(40.0);
        assert!(unusual_latest(&values, 0.2).is_some());
    }

    #[test]
    fn only_a_clear_rising_trend_predicts_a_crossing() {
        let rising: Vec<f64> = (0..24).map(|n| 60.0 + f64::from(n)).collect();
        let found = steps_until(&rising, 90.0, 72.0);
        assert!(found.is_some_and(|crossing| (crossing.steps - 7.0).abs() < 1e-6));
        let falling: Vec<f64> = rising.iter().rev().copied().collect();
        assert_eq!(steps_until(&falling, 90.0, 72.0), None);
        let noisy: Vec<f64> = (0..24).map(|n| if n % 2 == 0 { 20.0 } else { 80.0 }).collect();
        assert_eq!(steps_until(&noisy, 90.0, 72.0), None);
    }

    #[test]
    fn resilience_needs_evidence() {
        assert_eq!(resilience_score(1, 0, 0), None);
        assert!(resilience_score(9, 0, 0) > resilience_score(3, 4, 2));
    }
}
