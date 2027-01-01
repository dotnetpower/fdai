// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an answer was based on, for a question that FDAI asks again. Two answers from the same records can
//! differ in what they mention, so the records decide whether something changed, and not the words.

use super::planned_evidence::PlannedEvidence;
use crate::repos::chat::LookupResult;
use serde_json::Value;
use std::collections::BTreeSet;

/// What is kept of the records of one answer. The rest is kept as a checksum.
const KEPT_CHARS: usize = 16_000;
/// What a model sees of the records that are gone, and of the new ones.
const SHOWN_CHARS: usize = 4000;

/// The plan and the records of one answer. It travels beside the answer and never to a browser.
#[derive(Clone, Debug, Default)]
pub(super) struct TurnBasis {
    /// The plan as the model wrote it. Null when it must be made again the next time.
    pub(super) plan: Value,
    /// Empty when the records do not stand for the answer.
    pub(super) records: Vec<String>,
}

/// A plan with fixed dates asks for the past of another day, and one that reads nothing was no good plan.
fn can_repeat(plan: &Value) -> bool {
    let lookups = plan["lookups"].as_array().map_or(&[][..], Vec::as_slice);
    let is_fixed = |lookup: &Value| ["since", "until"].iter().any(|key| lookup[key].as_str().is_some_and(|date| !date.is_empty()));
    plan["intent"] == "answer" && !lookups.is_empty() && !lookups.iter().any(is_fixed)
}

/// A late collection says how old a record is, not what it says.
fn without_age(line: &str) -> String {
    match line.split_once(" (collection is LATE") {
        Some((before, rest)) => format!("{before}{}", rest.split_once(')').map_or("", |(_, after)| after)),
        None => line.to_string(),
    }
}

fn lines_of(result: &LookupResult) -> Vec<String> {
    let count = match result.total {
        _ if result.before_records => String::from("before the first record"),
        _ if result.name_not_found => String::from("nothing has this name"),
        Some(total) => total.to_string(),
        None => String::from("not read"),
    };
    std::iter::once(format!("{}: {count}", result.source)).chain(result.lines.iter().map(|line| format!("{}: {}", result.source, without_age(line.trim())))).collect()
}

fn kept(mut lines: Vec<String>) -> Vec<String> {
    let mut chars = 0;
    let fits = lines.iter().take_while(|line| {
        chars += line.chars().count();
        chars <= KEPT_CHARS
    });
    let fits = fits.count();
    let rest = lines.split_off(fits);
    if !rest.is_empty() {
        lines.push(format!("{} more: {}", rest.len(), fdai_contracts::digest::sha256_hex_raw(rest.join("\n").as_bytes())));
    }
    lines
}

impl TurnBasis {
    pub(super) fn of(planned: &PlannedEvidence) -> Self {
        // A look into the live Azure chooses its own queries every time, so its records cannot be compared.
        let records = if planned.has_azure() { Vec::new() } else { kept(planned.results.iter().flat_map(lines_of).collect()) };
        let plan = planned.asked_plan.as_ref().filter(|plan| can_repeat(plan)).cloned().unwrap_or(Value::Null);
        Self { plan, records }
    }
}

/// The records that are gone and the new ones. `None` when one of the two answers has no records.
pub(super) fn records_that_differ(before: &[String], after: &[String]) -> Option<(String, String)> {
    if before.is_empty() || after.is_empty() {
        return None;
    }
    let only_in = |these: &[String], those: &[String]| {
        let those: BTreeSet<&String> = those.iter().collect();
        let mut chars = 0;
        let lines: Vec<&str> = these.iter().filter(|line| !those.contains(line)).map(String::as_str).take_while(|line| {
            let is_first = chars == 0;
            chars += line.chars().count() + 1;
            is_first || chars <= SHOWN_CHARS
        }).collect();
        lines.join("\n").chars().take(SHOWN_CHARS).collect::<String>()
    };
    Some((only_in(before, after), only_in(after, before)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lines(these: &[&str]) -> Vec<String> {
        these.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn the_records_say_what_is_new_and_their_order_says_nothing() {
        let before = lines(&["resource: 2", "resource: vm-a stopped", "resource: vm-b stopped"]);
        let other_order = lines(&["resource: vm-b stopped", "resource: 2", "resource: vm-a stopped"]);
        assert_eq!(records_that_differ(&before, &other_order), Some(Default::default()));
        let after = lines(&["resource: 1", "resource: vm-b stopped"]);
        assert_eq!(records_that_differ(&before, &after), Some((String::from("resource: 2\nresource: vm-a stopped"), String::from("resource: 1"))));
        assert_eq!(records_that_differ(&[], &after), None);
    }

    #[test]
    fn a_change_far_down_a_long_list_is_still_seen() {
        let long = |last: &str| kept((0..3000).map(|n| format!("resource: server-{n}")).chain([last.to_string()]).collect());
        let (before, after) = (long("a"), long("b"));
        assert!(before.iter().map(|line| line.len()).sum::<usize>() < KEPT_CHARS + 200);
        let (gone, new) = records_that_differ(&before, &after).expect("records");
        assert!(gone.contains("more: ") && new.contains("more: ") && gone != new, "{gone} {new}");
    }

    #[test]
    fn a_failed_read_is_no_zero() {
        let read = |total| lines_of(&LookupResult { source: String::from("alert"), total, ..LookupResult::default() });
        assert_eq!(read(Some(0)), ["alert: 0"]);
        assert_eq!(read(None), ["alert: not read"]);
    }

    #[test]
    fn a_late_collection_is_no_change() {
        assert_eq!(without_age("vm-a | state running (collection is LATE for this subscription: say so) | size=D2"), "vm-a | state running | size=D2");
        assert_eq!(without_age("vm-a | state running"), "vm-a | state running");
    }

    #[test]
    fn a_plan_with_fixed_dates_is_made_again() {
        let plan = |since: &str| json!({"intent": "answer", "lookups": [{"source": "alert", "since": since, "last_minutes": 1440}]});
        assert!(can_repeat(&plan("")));
        assert!(!can_repeat(&plan("2027-01-01")));
        assert!(!can_repeat(&json!({"intent": "answer", "lookups": []})));
        assert!(!can_repeat(&json!({"intent": "chat", "lookups": [{"source": "alert"}]})));
    }
}
