// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The safeguards of one change, in a form that Core and the isolated executor both check.
//!
//! The action type catalog declares when a change must stop and how many resources it may affect.
//! Core reads the declaration, sends it as data, and watches the parts that it can measure. The
//! executor reads the same declaration again, so a caller can neither weaken it nor invent one.

use serde_json::{json, Value};

/// An observed undo proves for this long that the same kind of change can be undone.
pub const UNDO_PROOF_LASTS_S: i64 = 90 * 24 * 3600;
/// The change waits, because nobody has seen this kind of change undone yet.
pub const UNDO_NOT_TESTED: &str = "undo_not_tested";
/// The resource no longer has the value that the approver saw.
pub const VALUE_CHANGED: &str = "the_value_changed_since_the_dry_run";
/// The outcome with which Heimdall confirms that the earlier value is back.
pub const UNDO_VERIFIED: &str = "undo_verified";
/// Injects a fault on purpose, so other rules say when it goes too far.
pub const DRILL_ACTION: &str = "tool.run-chaos-experiment";

const STOP_SCHEMA: &str = "fdai.stop-condition.v1";
/// The most that a declared limit may allow. A larger one is a mistake in the catalog.
const MAX_SECONDS: u64 = 86_400;
const MAX_ERRORS: u64 = 20;
const MAX_DEPTH: u64 = 5;
/// Without a declared limit, the resource graph may be this old.
const GRAPH_FRESH_S: u64 = 900;

/// One condition that some part of the runtime measures while a change is under way.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Clause {
    /// The executor counts failed provider calls in a row.
    ProviderErrors { count: u64 },
    /// The executor measures how long the provider works on the change.
    TimeBox { seconds: u64 },
    /// Heimdall finds a serious anomaly on a resource that depends on the target.
    DependentDegraded,
    /// Heimdall finds a serious anomaly on the target.
    TargetDegraded,
}

impl Clause {
    fn read(value: &Value) -> Option<Self> {
        let number = |field: &str, max: u64| {
            value[field].as_u64().filter(|number| (1..=max).contains(number))
        };
        match value["kind"].as_str()? {
            "provider_api_error_streak" => {
                Some(Self::ProviderErrors { count: number("count", MAX_ERRORS)? })
            }
            "time_box_exceeded_seconds" => {
                Some(Self::TimeBox { seconds: number("seconds", MAX_SECONDS)? })
            }
            "dependent_resource_degraded" => Some(Self::DependentDegraded),
            "target_resource_degraded" => Some(Self::TargetDegraded),
            _ => None,
        }
    }

    fn to_value(&self) -> Value {
        match self {
            Self::ProviderErrors { count } => {
                json!({"kind": "provider_api_error_streak", "count": count})
            }
            Self::TimeBox { seconds } => {
                json!({"kind": "time_box_exceeded_seconds", "seconds": seconds})
            }
            Self::DependentDegraded => json!({"kind": "dependent_resource_degraded"}),
            Self::TargetDegraded => json!({"kind": "target_resource_degraded"}),
        }
    }
}

/// An anomaly that was found after the change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anomaly {
    pub symptom: String,
    pub severity: String,
    pub reason: String,
}

impl Anomaly {
    fn is_serious(&self) -> bool {
        matches!(self.severity.as_str(), "high" | "critical")
    }
}

/// When a change must stop. Any single clause is enough.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopCondition {
    clauses: Vec<Clause>,
    /// Declared conditions that nothing measures, so that the approver knows about them.
    not_evaluated: Vec<String>,
}

impl StopCondition {
    /// Reads the condition that the catalog declares for an action type.
    ///
    /// # Errors
    /// Returns a stable code when the catalog declares none, or none that anything can evaluate.
    pub fn from_catalog(entry: &Value) -> Result<Self, &'static str> {
        let declared = entry["stop_conditions"].as_array().filter(|declared| !declared.is_empty());
        let mut clauses = Vec::new();
        let mut not_evaluated = Vec::new();
        for value in declared.ok_or("the_catalog_declares_no_stop_condition")? {
            match Clause::read(value) {
                Some(clause) => clauses.push(clause),
                None => not_evaluated.push(value["kind"].as_str().unwrap_or("unknown").to_string()),
            }
        }
        if clauses.is_empty() {
            return Err("no_declared_stop_condition_can_be_evaluated");
        }
        // Heimdall always watches the target, whatever else the action type declares. A drill
        // disturbs its target on purpose, so the resources behind it matter more.
        let mut always = vec![Clause::TargetDegraded];
        if entry["name"] == DRILL_ACTION {
            always.push(Clause::DependentDegraded);
        }
        for clause in always {
            if !clauses.contains(&clause) {
                clauses.push(clause);
            }
        }
        Ok(Self { clauses, not_evaluated })
    }

    /// Reads a condition that another service sent or stored.
    ///
    /// # Errors
    /// Returns a stable code for every text and every clause that this version cannot evaluate.
    pub fn parse(value: &Value) -> Result<Self, &'static str> {
        let unknown = "unknown_stop_condition";
        if value["schema"] != STOP_SCHEMA {
            return Err(unknown);
        }
        let any_of = value["any_of"].as_array().ok_or(unknown)?;
        let clauses: Option<Vec<Clause>> = any_of.iter().map(Clause::read).collect();
        let clauses = clauses.filter(|clauses| !clauses.is_empty()).ok_or(unknown)?;
        let not_evaluated = value["not_evaluated"].as_array().into_iter().flatten();
        let not_evaluated = not_evaluated.filter_map(Value::as_str).map(String::from).collect();
        Ok(Self { clauses, not_evaluated })
    }

    /// What Heimdall watches after a change that an older version started.
    #[must_use]
    pub fn of_an_older_run() -> Self {
        Self {
            clauses: vec![Clause::TargetDegraded, Clause::DependentDegraded],
            not_evaluated: Vec::new(),
        }
    }

    #[must_use]
    pub fn to_value(&self) -> Value {
        json!({
            "schema": STOP_SCHEMA,
            "any_of": self.clauses.iter().map(Clause::to_value).collect::<Vec<_>>(),
            "not_evaluated": self.not_evaluated,
        })
    }

    /// The seconds that the provider may work on the change. A drill lasts this long.
    #[must_use]
    pub fn time_box_s(&self) -> Option<u64> {
        self.clauses.iter().find_map(|clause| match clause {
            Clause::TimeBox { seconds } => Some(*seconds),
            _ => None,
        })
    }

    /// Whether this many failed provider calls in a row are too many.
    #[must_use]
    pub fn too_many_errors(&self, in_a_row: u64) -> bool {
        self.clauses
            .iter()
            .any(|clause| matches!(clause, Clause::ProviderErrors { count } if in_a_row >= *count))
    }

    #[must_use]
    pub fn watches_dependents(&self) -> bool {
        self.clauses.contains(&Clause::DependentDegraded)
    }

    /// Why the health of the resources ends the change, or `None` while it may go on.
    ///
    /// A drill disturbs its target on purpose, so one high anomaly there is the expected result.
    /// The drill still ends for a critical one, for two different serious symptoms at once, and
    /// for any serious anomaly on a resource that depends on the target.
    #[must_use]
    pub fn met_by_health(
        &self,
        drill: bool,
        target: &[Anomaly],
        dependents: &[Anomaly],
    ) -> Option<String> {
        if self.watches_dependents() {
            if let Some(found) = dependents.iter().find(|anomaly| anomaly.is_serious()) {
                return Some(format!("dependent_resource_degraded: {}", found.reason));
            }
        }
        if !self.clauses.contains(&Clause::TargetDegraded) {
            return None;
        }
        let mut serious = target.iter().filter(|anomaly| anomaly.is_serious());
        let found = if drill {
            let first = serious.clone().next();
            serious.find(|anomaly| {
                anomaly.severity == "critical"
                    || first.is_some_and(|first| first.symptom != anomaly.symptom)
            })
        } else {
            serious.next()
        };
        found.map(|found| format!("target_resource_degraded: {}", found.reason))
    }

    /// The condition in words, for the person who approves the change.
    #[must_use]
    pub fn describe(&self) -> String {
        let parts: Vec<String> = self
            .clauses
            .iter()
            .map(|clause| match clause {
                Clause::ProviderErrors { count } => format!("{count} provider errors in a row"),
                Clause::TimeBox { seconds } => format!("no result after {seconds} seconds"),
                Clause::DependentDegraded => {
                    String::from("a serious anomaly on a dependent resource")
                }
                Clause::TargetDegraded => String::from("a serious anomaly on the resource"),
            })
            .collect();
        let mut text = parts.join(", ");
        if !self.not_evaluated.is_empty() {
            text.push_str(&format!(". Nothing measures: {}", self.not_evaluated.join(", ")));
        }
        text
    }
}

/// How many resources a change may affect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImpactLimit {
    /// The catalog says that the change stays on its target.
    Target,
    /// The affected resources must be in the resource group of the target.
    ResourceGroup,
    Count(u64),
}

/// Which resources count as affected, and the limit that the catalog sets for them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImpactScope {
    pub limit: ImpactLimit,
    pub depth: u64,
    /// The link types that lead to an affected resource, or empty for every type.
    pub links: Vec<String>,
    /// The graph must be at most this old.
    pub graph_fresh_s: i64,
}

impl ImpactScope {
    /// # Errors
    /// Returns a stable code when the catalog sets no limit that a change can respect.
    pub fn from_catalog(entry: &Value) -> Result<Self, &'static str> {
        let declared = &entry["blast_radius"];
        let limit = match (declared["computation"].as_str(), declared["static_bucket"].as_str()) {
            (Some("static_enum"), Some("resource")) => ImpactLimit::Target,
            (Some("static_enum"), Some("resource_group")) => ImpactLimit::ResourceGroup,
            (Some("static_enum"), Some("subscription")) => {
                return Err("no_change_may_affect_a_whole_subscription")
            }
            (Some("graph_derived"), _) => ImpactLimit::Count(
                declared["max_affected_resources"]
                    .as_u64()
                    .filter(|max| *max > 0)
                    .ok_or("the_catalog_declares_no_impact_limit")?,
            ),
            _ => return Err("the_catalog_declares_no_impact_limit"),
        };
        let links = declared["traversal_links"].as_array().into_iter().flatten();
        let fresh = entry["preconditions"].as_array().into_iter().flatten().find_map(|known| {
            known["value"].as_u64().filter(|_| known["kind"] == "graph_fresh_within_seconds")
        });
        let fresh = fresh.unwrap_or(GRAPH_FRESH_S).clamp(1, MAX_SECONDS);
        Ok(Self {
            limit,
            depth: declared["traversal_depth"].as_u64().unwrap_or(2).clamp(1, MAX_DEPTH),
            links: links.filter_map(Value::as_str).map(str::to_ascii_lowercase).collect(),
            graph_fresh_s: i64::try_from(fresh).unwrap_or(900),
        })
    }

    /// Whether a caller may use this limit. A group has no fixed size, so there the count decides.
    #[must_use]
    pub const fn allows_limit(&self, limit: u64) -> bool {
        match self.limit {
            ImpactLimit::Target => limit == 1,
            ImpactLimit::ResourceGroup => limit > 0,
            ImpactLimit::Count(max) => limit > 0 && limit <= max,
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn entry(conditions: Value) -> Value {
        json!({"name": "ops.scale-in", "stop_conditions": conditions})
    }

    fn found(symptom: &str, severity: &str) -> Anomaly {
        Anomaly { symptom: symptom.into(), severity: severity.into(), reason: symptom.into() }
    }

    #[test]
    fn only_conditions_that_something_measures_count() {
        let known = json!([{"kind": "provider_api_error_streak", "count": 3},
            {"kind": "time_box_exceeded_seconds", "seconds": 300},
            {"kind": "error_rate_above", "threshold": 0.02, "window_seconds": 300}]);
        let condition = StopCondition::from_catalog(&entry(known)).expect("condition");
        assert_eq!(condition.time_box_s(), Some(300));
        assert!(condition.too_many_errors(3) && !condition.too_many_errors(2));
        assert!(condition.describe().contains("Nothing measures: error_rate_above"));
        assert_eq!(StopCondition::parse(&condition.to_value()), Ok(condition));

        let only_unknown = json!([{"kind": "latency_p99_above_ms", "threshold": 500}]);
        assert_eq!(StopCondition::from_catalog(&entry(only_unknown)),
            Err("no_declared_stop_condition_can_be_evaluated"));
        for nothing in [json!([]), Value::Null] {
            assert_eq!(StopCondition::from_catalog(&entry(nothing)),
                Err("the_catalog_declares_no_stop_condition"));
        }
        // A count of zero would stop at once and a huge one never, so neither is a condition.
        for count in [0, 1000] {
            let wrong = json!([{"kind": "provider_api_error_streak", "count": count}]);
            assert!(StopCondition::from_catalog(&entry(wrong)).is_err());
        }
    }

    #[test]
    fn a_text_or_an_unknown_clause_is_no_condition() {
        for wrong in [
            json!("a_high_or_critical_anomaly_on_the_resource_after_the_change"),
            json!({"any_of": [{"kind": "target_resource_degraded"}]}),
            json!({"schema": STOP_SCHEMA, "any_of": []}),
            json!({"schema": STOP_SCHEMA, "any_of": [{"kind": "target_resource_degraded"},
                {"kind": "the_moon_is_full"}]}),
        ] {
            assert_eq!(StopCondition::parse(&wrong), Err("unknown_stop_condition"), "{wrong}");
        }
    }

    #[test]
    fn a_drill_survives_the_disturbance_that_it_causes_and_nothing_more() {
        let drill = json!({"name": DRILL_ACTION,
            "stop_conditions": [{"kind": "time_box_exceeded_seconds", "seconds": 600}]});
        let condition = StopCondition::from_catalog(&drill).expect("condition");
        let met = |target: &[Anomaly], dependents: &[Anomaly]| {
            condition.met_by_health(true, target, dependents).is_some()
        };
        assert!(!met(&[found("anomaly", "high"), found("anomaly", "high")], &[]));
        assert!(!met(&[found("cpu", "medium"), found("anomaly", "high")], &[found("cpu", "medium")]));
        assert!(met(&[found("metric_stress_critical", "critical")], &[]));
        assert!(met(&[found("anomaly", "high"), found("availability", "high")], &[]));
        assert!(met(&[], &[found("anomaly", "high")]));
        assert!(condition.met_by_health(false, &[found("anomaly", "high")], &[]).is_some());
    }

    #[test]
    fn the_impact_limit_comes_from_the_catalog() {
        let scope = |blast: Value| {
            ImpactScope::from_catalog(&json!({"blast_radius": blast, "preconditions": [
                {"kind": "graph_fresh_within_seconds", "value": 300}]}))
        };
        let derived = scope(json!({"computation": "graph_derived", "max_affected_resources": 15,
            "traversal_depth": 2, "traversal_links": ["depends_on"]})).expect("scope");
        assert_eq!((derived.limit, derived.depth, derived.graph_fresh_s), (ImpactLimit::Count(15), 2, 300));
        assert!(derived.allows_limit(15) && !derived.allows_limit(16) && !derived.allows_limit(0));
        let target = scope(json!({"computation": "static_enum", "static_bucket": "resource"}));
        assert!(target.is_ok_and(|scope| scope.allows_limit(1) && !scope.allows_limit(2)));
        assert!(scope(json!({"computation": "static_enum", "static_bucket": "subscription"})).is_err());
        assert!(scope(json!({"computation": "graph_derived"})).is_err());
        assert!(scope(Value::Null).is_err());
    }
}
