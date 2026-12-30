// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Completes the findings about published vulnerabilities when they are read.
//!
//! A scan result is stored once, but the lists go on: a fix appears, a vulnerability starts to be used in
//! attacks. So the severity, the use in attacks, the fixed version and the deadline are taken from the
//! current lists every time, also for a result that an older version stored.

use super::running_images::RunningImages;
#[allow(unused_imports)]
use super::*;
use crate::repos::remediation_deadline;
use fdai_domain_core::code_security_rules::{is_vulnerability_id, severity_of_cvss};
use std::collections::HashSet;

fn text<'a>(issue: &'a Map<String, Value>, key: &str) -> &'a str {
    issue.get(key).and_then(Value::as_str).map_or("", str::trim)
}

pub(crate) fn advisory_ids(issue: &Map<String, Value>) -> Vec<String> {
    let ids = issue.get("advisory_ids").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
    let ids: Vec<String> = ids.map(|id| id.trim().to_ascii_uppercase()).filter(|id| is_vulnerability_id(id)).collect();
    if !ids.is_empty() {
        return ids;
    }
    // Results from before Go and Python names were known carry the name only here.
    Some(text(issue, "rule_id").to_ascii_uppercase()).filter(|id| is_vulnerability_id(id)).into_iter().collect()
}

/// A finding about a published vulnerability. That nobody maintains a package is none.
fn is_vulnerability(issue: &Map<String, Value>) -> bool {
    issue.get("unmaintained").and_then(Value::as_bool) != Some(true) && !advisory_ids(issue).is_empty()
}

/// The tier and the days to fix an issue. A published vulnerability gets those of the CVE list, so both
/// screens agree. Every other issue keeps the tier of its score.
pub(super) fn deadline(issue: &Map<String, Value>, tier_by_score: &'static str) -> (&'static str, i64) {
    let tier = if is_vulnerability(issue) {
        let used = issue.get("known_exploited").and_then(Value::as_bool) == Some(true);
        let cvss = issue.get("cvss_score").and_then(Value::as_f64).unwrap_or(0.0);
        remediation_deadline::tier(text(issue, "severity"), if used { "exploited" } else { "" }, false, cvss)
    } else {
        tier_by_score
    };
    (tier, remediation_deadline::days(tier))
}

/// The severity word of a published vulnerability follows its CVSS score. The word and the score came from
/// different raters before, so a "medium" could stand next to 7.8.
pub(crate) fn align_severity(issues: &mut [Value]) {
    for issue in issues.iter_mut().filter_map(Value::as_object_mut).filter(|issue| is_vulnerability(issue)) {
        if let Some(word) = issue.get("cvss_score").and_then(Value::as_f64).and_then(severity_of_cvss) {
            issue.insert(String::from("severity"), json!(word));
        }
    }
}

/// Adds what the current list of known exploited vulnerabilities says.
pub(super) fn mark_used_in_attacks(issues: &mut [Value], used: &HashSet<String>) {
    for issue in issues.iter_mut().filter_map(Value::as_object_mut) {
        if advisory_ids(issue).iter().any(|id| used.contains(id)) {
            issue.insert(String::from("known_exploited"), json!(true));
        }
    }
}

/// Tells for every checked image which resources run it, and whether that is known at all.
pub(super) fn add_running(issues: &mut [Value], running: &RunningImages, workloads: &[OntologyWorkloadRef]) {
    let public: HashSet<&str> =
        workloads.iter().filter(|w| w.internet_exposed).map(|w| w.resource_id.as_str()).collect();
    let mut known: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for issue in issues.iter_mut().filter_map(Value::as_object_mut) {
        let image = text(issue, "image_target").to_string();
        if image.is_empty() || !running.read {
            continue;
        }
        let on = known.entry(image).or_insert_with_key(|image| running.of(image, &public));
        issue.insert(String::from("running_on"), json!(on));
    }
}

/// Where a checked image runs. A name that only looks alike proves nothing for an image.
pub(super) fn reach_of_image(issue: &Map<String, Value>) -> Option<ReachabilityAssessment> {
    let on = issue.get("running_on")?.as_array()?;
    let internet = on.iter().any(|resource| resource["internet"] == true);
    let label = |resource: &Value| {
        Some(format!("{} ({})", resource["name"].as_str()?, resource["type"].as_str().unwrap_or("")))
    };
    Some(ReachabilityAssessment {
        deployed: !on.is_empty(),
        internet_exposed: internet,
        waf_mitigated: false,
        matched_workloads: on.iter().filter_map(label).collect(),
        exposure_label: String::from(match (on.is_empty(), internet) {
            (true, _) => "not_deployed",
            (false, true) => "deployed_internet_exposed",
            (false, false) => "deployed_internal_only",
        }),
        unless_guards: if on.is_empty() {
            vec![String::from("unless:not_deployed_in_observed_ontology")]
        } else {
            Vec::new()
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(issue: Value) -> Value {
        let mut issues = vec![issue];
        align_severity(&mut issues);
        issues.remove(0)
    }

    #[test]
    fn severity_and_score_of_a_vulnerability_say_the_same() {
        let cve = |severity: &str, score: Value| json!({ "advisory_ids": ["CVE-2026-1"], "severity": severity, "cvss_score": score });
        assert_eq!(done(cve("medium", json!(7.8)))["severity"], "high");
        assert_eq!(done(cve("critical", json!(7.5)))["severity"], "high");
        assert_eq!(done(cve("low", Value::Null))["severity"], "low");
        // A weakness in code has no published score, so its own rating stays.
        assert_eq!(done(json!({ "severity": "medium", "cvss_score": 7.8 }))["severity"], "medium");
    }

    #[test]
    fn a_published_vulnerability_has_the_deadline_of_the_list() {
        let issue = json!({ "advisory_ids": ["GHSA-1"], "severity": "critical", "cvss_score": 9.8 });
        let mut issues = vec![issue, json!({ "severity": "critical" })];
        let tier = |issue: &Value| deadline(issue.as_object().unwrap(), "P3").0;
        assert_eq!((tier(&issues[0]), tier(&issues[1])), ("P1", "P3"));
        mark_used_in_attacks(&mut issues, &HashSet::from([String::from("GHSA-1")]));
        assert_eq!((tier(&issues[0]), tier(&issues[1])), ("P0", "P3"));
    }

    #[test]
    fn an_image_is_exposed_only_through_a_resource_that_runs_it() {
        let reach = |on: Value| reach_of_image(json!({ "running_on": on }).as_object().unwrap());
        assert!(reach(json!([])).is_some_and(|r| !r.deployed && r.exposure_label == "not_deployed"));
        let public = reach(json!([{ "name": "web", "type": "app", "internet": true }])).unwrap();
        assert!(public.internet_exposed && public.matched_workloads == ["web (app)"]);
        assert!(reach(Value::Null).is_none());
    }
}
