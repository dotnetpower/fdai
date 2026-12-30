// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How many rules one resource breaks and keeps.

use super::*;

/// How many violated rules the answer names. The number counts all of them.
const NAMED_VIOLATIONS: usize = 12;

/// Counts each rule of a resource once: violated when anything says so, and otherwise by the last
/// check, or met when its violation was closed.
pub(super) fn rule_standing(findings: &[Vec<Option<String>>], outcomes: &[Vec<Option<String>>]) -> Value {
    let mut violated: Vec<String> = Vec::new();
    let mut others: BTreeMap<String, bool> = BTreeMap::new();
    let mut violate = |rule: String| {
        if !violated.contains(&rule) {
            violated.push(rule);
        }
    };
    for row in findings.iter().filter(|r| !cell_str(r, 0).is_empty()) {
        if cell_str(row, 1) == "t" {
            violate(cell_str(row, 0));
        } else {
            others.insert(cell_str(row, 0), true);
        }
    }
    for row in outcomes.iter().filter(|r| !cell_str(r, 0).is_empty()) {
        let name = cell_str(row, 0);
        let rule = name.strip_prefix("rule:").unwrap_or(&name).to_string();
        match cell_str(row, 1).to_ascii_lowercase().as_str() {
            "violated" => violate(rule),
            "compliant" => _ = others.insert(rule, true),
            "abstained" => _ = others.insert(rule, false),
            _ => {}
        }
    }
    others.retain(|rule, _| !violated.contains(rule));
    let compliant = others.values().filter(|met| **met).count();
    json!({
        "evaluated": !violated.is_empty() || !others.is_empty(),
        "violated_count": violated.len(),
        "compliant_count": compliant,
        "abstained_count": others.len() - compliant,
        "violated_rules": violated.iter().take(NAMED_VIOLATIONS).collect::<Vec<_>>(),
        "rules_truncated": violated.len() > NAMED_VIOLATIONS,
        "execution_authority": false
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_rule_that_two_sources_call_violated_counts_once_however_many_there_are() {
        let row = |a: String, b: &str| vec![Some(a), Some(b.to_string())];
        let mut findings: Vec<_> = (0..17).map(|i| row(format!("rule-{i:02}"), "t")).collect();
        findings.push(row("closed".into(), "f"));
        findings.push(row("closed-and-checked".into(), "f"));
        let mut outcomes: Vec<_> = (10..17).map(|i| row(format!("rule:rule-{i:02}"), "violated")).collect();
        outcomes.push(row("rule:closed-and-checked".into(), "compliant"));
        outcomes.push(row("rule:unknown".into(), "abstained"));
        let told = super::rule_standing(&findings, &outcomes);
        assert_eq!(told["violated_count"], 17);
        assert_eq!(told["compliant_count"], 2);
        assert_eq!(told["abstained_count"], 1);
        assert_eq!(told["violated_rules"].as_array().map(Vec::len), Some(12));
        assert_eq!(told["rules_truncated"], true);
        assert_eq!(super::rule_standing(&[], &[])["evaluated"], false);
    }
}
