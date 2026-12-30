// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Service objectives: how much of its error budget a service used, and how fast it uses the rest.

/// An objective covers this many days, so each one holds the same number of weekends.
pub const WINDOW_DAYS: i64 = 28;
/// Uses 2 percent of the budget of the whole window within one hour.
const FAST_BURN: f64 = 14.4;
/// Uses 5 percent of the budget of the whole window within six hours.
const SLOW_BURN: f64 = 6.0;
/// One error among a few requests is no rate.
const MIN_REQUESTS: f64 = 100.0;

/// What tells good from bad: a metric of bad requests with its metric of all requests, or a metric
/// that Azure already reports as a percentage. The first one that a resource has counts.
pub const MEASURES: &[(&str, Option<&str>)] = &[
    ("http5xx", Some("requests")),
    ("failedrequests", Some("totalrequests")),
    ("failedrequests", Some("requests")),
    ("availability", None),
];

/// All requests and bad requests of a period. For a percentage, each measurement counts as one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub total: f64,
    pub bad: f64,
}

impl Counts {
    pub fn of_requests(bad: f64, total: f64) -> Self {
        Self { total, bad: bad.clamp(0.0, total.max(0.0)) }
    }

    /// From the sum and the number of percentages.
    pub fn of_percentages(sum: f64, count: f64) -> Self {
        Self { total: count, bad: (count - sum / 100.0).clamp(0.0, count.max(0.0)) }
    }

    /// The share of good requests in percent. No measurement is not the same as no error.
    pub fn good_percent(self) -> Option<f64> {
        (self.total > 0.0).then(|| 100.0 * (1.0 - self.bad / self.total))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetState {
    NotMeasured,
    Kept,
    BurnsFast,
    BurnsSlowly,
    UsedUp,
}

impl BudgetState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotMeasured => "not_measured",
            Self::Kept => "kept",
            Self::BurnsFast => "burns_fast",
            Self::BurnsSlowly => "burns_slowly",
            Self::UsedUp => "used_up",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Judgment {
    pub state: BudgetState,
    /// The part of the error budget that is left, in percent. Negative when it was exceeded.
    pub left_percent: Option<f64>,
    /// How many times faster than allowed the last hour and the last six hours used the budget.
    pub hour_burn: Option<f64>,
    pub six_hour_burn: Option<f64>,
}

/// Compares what was measured with an objective, which is a percentage of good requests below 100.
pub fn judge(target: f64, requests: bool, window: Counts, six_hours: Counts, hour: Counts) -> Judgment {
    let allowed = 1.0 - target / 100.0;
    let burn = |counts: Counts| {
        let enough = if requests { MIN_REQUESTS } else { 1.0 };
        (counts.total >= enough && allowed > 0.0).then(|| counts.bad / counts.total / allowed)
    };
    let (hour_burn, six_hour_burn) = (burn(hour), burn(six_hours));
    let left_percent = burn(window).map(|used| 100.0 * (1.0 - used));
    // The state that needs the quickest answer wins.
    let state = if hour_burn.is_some_and(|burn| burn >= FAST_BURN) {
        BudgetState::BurnsFast
    } else if six_hour_burn.is_some_and(|burn| burn >= SLOW_BURN) {
        BudgetState::BurnsSlowly
    } else {
        match left_percent {
            None => BudgetState::NotMeasured,
            Some(left) if left <= 0.0 => BudgetState::UsedUp,
            Some(_) => BudgetState::Kept,
        }
    };
    Judgment { state, left_percent, hour_burn, six_hour_burn }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUIET: Counts = Counts { total: 1_000.0, bad: 0.0 };

    fn state(window: Counts, six_hours: Counts, hour: Counts) -> BudgetState {
        judge(99.9, true, window, six_hours, hour).state
    }

    #[test]
    fn a_budget_is_kept_until_the_allowed_errors_are_used() {
        let half = judge(99.9, true, Counts::of_requests(500.0, 1_000_000.0), QUIET, QUIET);
        assert_eq!(half.state, BudgetState::Kept);
        assert!((half.left_percent.unwrap() - 50.0).abs() < 1e-6);
        let over = judge(99.9, true, Counts::of_requests(1_500.0, 1_000_000.0), QUIET, QUIET);
        assert_eq!(over.state, BudgetState::UsedUp);
        assert!((over.left_percent.unwrap() + 50.0).abs() < 1e-6);
    }

    #[test]
    fn a_fast_burn_comes_before_a_slow_one_and_before_a_used_budget() {
        let window = Counts::of_requests(1_500.0, 1_000_000.0);
        let (slow, fast) = (Counts::of_requests(7.0, 1_000.0), Counts::of_requests(15.0, 1_000.0));
        assert_eq!(state(window, slow, fast), BudgetState::BurnsFast);
        assert_eq!(state(window, slow, QUIET), BudgetState::BurnsSlowly);
        assert_eq!(state(window, QUIET, slow), BudgetState::UsedUp);
    }

    #[test]
    fn no_measurement_and_a_few_requests_say_nothing() {
        let none = Counts::default();
        assert_eq!(state(none, none, none), BudgetState::NotMeasured);
        assert_eq!(none.good_percent(), None);
        assert_eq!(state(QUIET, QUIET, Counts::of_requests(1.0, 5.0)), BudgetState::Kept);
    }

    #[test]
    fn a_percentage_counts_each_measurement_once() {
        let counts = Counts::of_percentages(1_150.0, 12.0);
        assert!((counts.bad - 0.5).abs() < 1e-9);
        assert!((counts.good_percent().unwrap() - 1_150.0 / 12.0).abs() < 1e-9);
        assert_eq!(judge(99.9, false, counts, counts, counts).state, BudgetState::BurnsFast);
    }
}
