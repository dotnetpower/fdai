// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Finds an action for a signal without a rule in the cases of similar signals.

use std::collections::{BTreeMap, BTreeSet};

/// Two signals must share at least this much of what they measure.
const ALIKE: f64 = 0.5;
/// One success can be luck.
const MIN_WORKED: usize = 2;

/// A finished case on the same kind of resource.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    pub id: String,
    pub rule_id: String,
    pub action_type: String,
    pub worked: bool,
}

/// An action that worked for similar signals, with the cases that show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Solution {
    pub action_type: String,
    pub cases: Vec<String>,
}

/// What a signal is about, without the way in which an agent found it.
fn subject(rule_id: &str) -> BTreeSet<String> {
    rule_id
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !matches!(*word, "" | "signal" | "anomaly" | "forecast" | "count" | "total"))
        .map(|word| match word {
            "percentage" | "pct" => String::from("percent"),
            word => word.trim_end_matches('s').to_string(),
        })
        .collect()
}

/// The shared part of the subjects of two signals, from 0 to 1.
#[must_use]
pub fn alike(a: &str, b: &str) -> f64 {
    let (a, b) = (subject(a), subject(b));
    let all = a.union(&b).count();
    if all == 0 { 0.0 } else { a.intersection(&b).count() as f64 / all as f64 }
}

/// The action that worked most often for similar signals and never failed for them.
#[must_use]
pub fn solution(rule_id: &str, cases: &[Case]) -> Option<Solution> {
    let mut known: BTreeMap<&str, (Vec<String>, bool)> = BTreeMap::new();
    for case in cases {
        // The same rule had this action before, and somebody took it away.
        if case.rule_id == rule_id || alike(rule_id, &case.rule_id) < ALIKE {
            continue;
        }
        let entry = known.entry(case.action_type.as_str()).or_default();
        if case.worked {
            entry.0.push(case.id.clone());
        } else {
            entry.1 = true;
        }
    }
    known
        .into_iter()
        .filter(|(_, (worked, failed))| !failed && worked.len() >= MIN_WORKED)
        .max_by_key(|(_, (worked, _))| worked.len())
        .map(|(action, (cases, _))| Solution { action_type: action.to_string(), cases })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(id: &str, rule: &str, action: &str, worked: bool) -> Case {
        Case { id: id.into(), rule_id: rule.into(), action_type: action.into(), worked }
    }

    #[test]
    fn only_repeated_success_for_a_similar_signal_is_a_solution() {
        let rule = "signal.anomaly.percentage_cpu";
        let good = |id: &str| case(id, "signal.forecast.cpu_percent", "ops.scale-out", true);
        let found = solution(rule, &[good("a"), good("b")]).map(|s| (s.action_type, s.cases.len()));
        assert_eq!(found, Some((String::from("ops.scale-out"), 2)));
        assert_eq!(solution(rule, &[good("a")]), None, "one success");
        let failed = case("c", "signal.forecast.cpu_percent", "ops.scale-out", false);
        assert_eq!(solution(rule, &[good("a"), good("b"), failed]), None);
        let other = |id: &str| case(id, "signal.anomaly.http5xx", "ops.scale-out", true);
        assert_eq!(solution(rule, &[other("a"), other("b")]), None);
        let same = |id: &str| case(id, rule, "ops.scale-out", true);
        assert_eq!(solution(rule, &[same("a"), same("b")]), None, "an owner removed it");
        assert_eq!(alike("signal.drift", "signal.capacity"), 0.0);
    }
}
