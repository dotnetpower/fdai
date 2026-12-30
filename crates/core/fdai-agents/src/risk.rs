// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The risk table of the catalog, `rule-catalog/risk-classification.yaml`.
//!
//! The first rule that matches a proposed change decides whether the change is denied, needs a
//! person, or could start without one. The judge only uses the answer to become stricter.

use crate::judge::can_roll_back;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

/// The code that reads the table, for the version of a judgment.
pub const SOURCE: &str = include_str!("risk.rs");

/// What a rule may ask about, and what the judge knows before it decides.
const MEASURED: &[&str] = &[
    "destructive",
    "irreversible",
    "restart",
    "reversible",
    "blast_radius",
    "environment",
    "allowlist_prod_auto",
    "data_plane_touched",
    "cost_impact_monthly",
];
/// What the judge does not know, so a rule about it never matches here. Other code covers it: Thor
/// waits with a change while the resource graph is stale, a change that its adapter refuses never
/// starts, and a proposal of a model always needs a person.
const DECIDED_ELSEWHERE: &[&str] = &["graph_stale", "policy_violation", "verifier_confidence"];

/// Ordered from the most to the least restrictive, as the table must be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Deny,
    Hil,
    Auto,
}

#[derive(Clone, Debug)]
struct Rule {
    id: String,
    decision: Decision,
    quorum: usize,
    /// All of them must hold. The last rule of the table has none.
    conditions: Vec<(String, Value)>,
}

#[derive(Clone, Debug)]
pub struct RiskTable {
    version: String,
    rules: Vec<Rule>,
}

/// The rule that decided, with everything that is needed to understand it later.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskMatch {
    pub rule: String,
    pub decision: Decision,
    pub quorum: usize,
    pub table_version: String,
    pub facts: Map<String, Value>,
}

impl RiskMatch {
    /// Without a usable table, two people decide about every change.
    #[must_use]
    pub fn without_table(facts: Map<String, Value>) -> Self {
        Self {
            rule: "no-usable-table".into(),
            decision: Decision::Hil,
            quorum: 2,
            table_version: String::new(),
            facts,
        }
    }
}

impl RiskTable {
    /// # Errors
    /// Says what is wrong with the table. A table with a mistake must not decide anything.
    pub fn from_catalog(table: &Value) -> Result<Self, String> {
        let text = |value: &Value| value.as_str().unwrap_or("").trim().to_string();
        let version = text(&table["version"]);
        let entries = table["rules"].as_array().filter(|rules| !rules.is_empty());
        let (Some(entries), false) = (entries, version.is_empty()) else {
            return Err("the table has no version or no rules".into());
        };
        let (mut rules, mut ids) = (Vec::new(), BTreeSet::new());
        for (position, entry) in entries.iter().enumerate() {
            let id = text(&entry["id"]);
            let label = format!("rule {position} ({id})");
            let wrong = |what: &str| Err(format!("{label} {what}"));
            if id.is_empty() || !ids.insert(id.clone()) {
                return wrong("has no id of its own");
            }
            if text(&entry["reason"]).is_empty() {
                return wrong("has no reason");
            }
            let last = position + 1 == entries.len();
            let fallback = !entry["default"].is_null();
            let decision = if fallback { &entry["default"] } else { &entry["decision"] };
            let Ok(decision) = serde_json::from_value::<Decision>(decision.clone()) else {
                return wrong("has no decision");
            };
            let conditions = conditions(&entry["if"]).map_err(|what| format!("{label} {what}"))?;
            if last != fallback || fallback != conditions.is_empty() {
                return wrong("must be the only default, at the end, and every other rule needs a condition");
            }
            if fallback && decision == Decision::Auto {
                return wrong("must not let an unknown case start without a person");
            }
            let earlier = rules.last().map_or(Decision::Deny, |rule: &Rule| rule.decision);
            if !fallback && decision < earlier {
                return wrong("is stricter than the rule before it");
            }
            let quorum = match &entry["quorum"] {
                Value::Null => 1,
                known => match known.as_u64().and_then(|count| usize::try_from(count).ok()) {
                    Some(count) if count > 0 => count,
                    _ => return wrong("has no valid quorum"),
                },
            };
            rules.push(Rule { id, decision, quorum, conditions });
        }
        Ok(Self { version, rules })
    }

    /// The first rule that matches. A fact that nobody knows matches no condition, so a case with an
    /// unknown fact cannot reach `auto`.
    #[must_use]
    pub fn classify(&self, facts: Map<String, Value>) -> RiskMatch {
        let holds = |(name, expected): &(String, Value)| {
            facts.get(name).is_some_and(|known| matches(known, expected))
        };
        match self.rules.iter().find(|rule| rule.conditions.iter().all(holds)) {
            Some(rule) => RiskMatch {
                rule: rule.id.clone(),
                decision: rule.decision,
                quorum: rule.quorum,
                table_version: self.version.clone(),
                facts,
            },
            None => RiskMatch::without_table(facts),
        }
    }
}

/// Reads `{fact: value}` or `{all: [{fact: value}, ...]}`.
fn conditions(declared: &Value) -> Result<Vec<(String, Value)>, String> {
    let parts = match (declared, &declared["all"]) {
        (Value::Null, _) => return Ok(Vec::new()),
        (_, Value::Array(parts)) if declared.as_object().is_some_and(|known| known.len() == 1) => parts.clone(),
        _ => vec![declared.clone()],
    };
    let mut found = Vec::new();
    for part in parts {
        let Some(part) = part.as_object().filter(|part| !part.is_empty()) else {
            return Err("has a condition that is no fact".into());
        };
        for (name, expected) in part {
            if !MEASURED.contains(&name.as_str()) && !DECIDED_ELSEWHERE.contains(&name.as_str()) {
                return Err(format!("asks about the unknown fact {name}"));
            }
            let wants_number = matches!(name.as_str(), "cost_impact_monthly" | "verifier_confidence");
            if wants_number != expected.as_str().is_some_and(|text| comparison(text).is_some()) {
                return Err(format!("compares {name} in a way that it cannot"));
            }
            found.push((name.clone(), expected.clone()));
        }
    }
    Ok(found)
}

/// Reads a limit such as `>= 100`.
fn comparison(text: &str) -> Option<(&str, f64)> {
    let (operator, number) = text.trim().split_once(' ')?;
    let number = number.trim().parse::<f64>().ok().filter(|number| number.is_finite())?;
    matches!(operator, "<" | "<=" | ">" | ">=").then_some((operator, number))
}

fn matches(known: &Value, expected: &Value) -> bool {
    let limit = expected.as_str().and_then(comparison);
    let (Some((operator, limit)), Some(known)) = (limit, known.as_f64()) else {
        return known == expected;
    };
    match operator {
        "<" => known < limit,
        "<=" => known <= limit,
        ">" => known > limit,
        _ => known >= limit,
    }
}

/// `prod`, unless the tag of the resource group clearly says something else.
#[must_use]
pub fn environment(tag: &str) -> &'static str {
    match tag.trim().to_ascii_lowercase().as_str() {
        "non-prod" | "nonprod" | "dev" | "test" | "staging" | "qa" => "non-prod",
        _ => "prod",
    }
}

/// What is known about one change. A fact that nobody knows is left out.
///
/// `monthly_usd` is how much more the resource costs after the change.
#[must_use]
pub fn facts(entry: &Value, environment_tag: &str, monthly_usd: Option<f64>) -> Map<String, Value> {
    let irreversible = entry["irreversible"].as_bool().unwrap_or(true);
    let rollback = entry["rollback_contract"].as_str().unwrap_or("");
    let mut facts = Map::new();
    facts.insert("irreversible".into(), json!(irreversible));
    facts.insert("reversible".into(), json!(!irreversible && can_roll_back(rollback)));
    facts.insert("environment".into(), json!(environment(environment_tag)));
    // No rule has this permission yet. It would need a place where a person grants it.
    facts.insert("allowlist_prod_auto".into(), json!(false));
    if let Some(operation) = entry["operation"].as_str().filter(|name| !name.is_empty()) {
        let destructive = matches!(operation, "delete" | "drop" | "purge" | "detach");
        facts.insert("destructive".into(), json!(destructive));
        facts.insert("restart".into(), json!(operation == "restart"));
    }
    if let Some(interfaces) = entry["interfaces"].as_array() {
        facts.insert("data_plane_touched".into(), json!(interfaces.contains(&json!("DataPlaneMutating"))));
    }
    let blast = &entry["blast_radius"];
    if blast["computation"] == "static_enum" && blast["static_bucket"].is_string() {
        facts.insert("blast_radius".into(), blast["static_bucket"].clone());
    }
    if let Some(usd) = monthly_usd.filter(|usd| usd.is_finite()) {
        facts.insert("cost_impact_monthly".into(), json!(usd));
    }
    facts
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn table(rules: Value) -> Result<RiskTable, String> {
        RiskTable::from_catalog(&json!({"version": "1.0.0", "rules": rules}))
    }

    fn rules() -> Value {
        json!([
            {"id": "wide", "if": {"blast_radius": "subscription"}, "decision": "deny", "reason": "r"},
            {"id": "final", "if": {"irreversible": true}, "decision": "hil", "quorum": 2, "reason": "r"},
            {"id": "prod", "if": {"environment": "prod", "allowlist_prod_auto": false},
                "decision": "hil", "reason": "r"},
            {"id": "cost", "if": {"cost_impact_monthly": ">= 100"}, "decision": "hil", "reason": "r"},
            {"id": "low", "if": {"all": [{"reversible": true}, {"blast_radius": "resource"},
                {"cost_impact_monthly": "< 100"}, {"data_plane_touched": false}]},
                "decision": "auto", "reason": "r"},
            {"id": "else", "default": "hil", "reason": "r"},
        ])
    }

    fn entry() -> Value {
        json!({"name": "remediate.tag-add", "operation": "tag", "irreversible": false,
            "rollback_contract": "snapshot_restore", "interfaces": ["ControlPlane"],
            "blast_radius": {"computation": "static_enum", "static_bucket": "resource"}})
    }

    #[test]
    fn the_first_matching_rule_decides() {
        let table = table(rules()).expect("table");
        let rule = |entry: &Value, tag: &str, usd: Option<f64>| {
            let found = table.classify(facts(entry, tag, usd));
            (found.rule, found.decision, found.quorum)
        };
        assert_eq!(rule(&entry(), "dev", Some(0.0)), ("low".into(), Decision::Auto, 1));
        assert_eq!(rule(&entry(), "dev", Some(100.0)), ("cost".into(), Decision::Hil, 1));
        assert_eq!(rule(&entry(), "dev", None), ("else".into(), Decision::Hil, 1), "an unknown cost");
        for tag in ["prod", "", "something"] {
            assert_eq!(rule(&entry(), tag, Some(0.0)), ("prod".into(), Decision::Hil, 1), "{tag}");
        }
        let mut wide = entry();
        wide["blast_radius"]["static_bucket"] = json!("subscription");
        assert_eq!(rule(&wide, "dev", Some(0.0)), ("wide".into(), Decision::Deny, 1));
        assert_eq!(rule(&json!({"name": "x"}), "dev", Some(0.0)), ("final".into(), Decision::Hil, 2));
        for missing in ["interfaces", "blast_radius"] {
            let mut unknown = entry();
            unknown[missing] = Value::Null;
            assert_eq!(rule(&unknown, "dev", Some(0.0)).0, "else", "{missing}");
        }
    }

    #[test]
    fn a_table_with_a_mistake_decides_nothing() {
        assert!(table(rules()).is_ok());
        let wrong = |change: fn(&mut Vec<Value>)| {
            let mut rules = rules();
            change(rules.as_array_mut().expect("rules"));
            table(rules).expect_err("refused")
        };
        assert!(wrong(|rules| rules.swap(0, 4)).contains("stricter"));
        assert!(wrong(|rules| rules.swap(4, 5)).contains("default"));
        assert!(wrong(|rules| drop(rules.pop())).contains("default"));
        assert!(wrong(|rules| rules[5]["default"] = json!("auto")).contains("without a person"));
        assert!(wrong(|rules| rules[1]["id"] = json!("wide")).contains("id of its own"));
        assert!(wrong(|rules| rules[1]["reason"] = json!(" ")).contains("no reason"));
        assert!(wrong(|rules| rules[1]["quorum"] = json!(0)).contains("quorum"));
        assert!(wrong(|rules| rules[1]["if"] = json!({"irreversibel": true})).contains("unknown fact"));
        assert!(wrong(|rules| rules[3]["if"] = json!({"cost_impact_monthly": "100"})).contains("compares"));
        assert!(wrong(|rules| rules[1]["if"] = Value::Null).contains("needs a condition"));
        assert!(wrong(|rules| rules[1]["decision"] = json!("maybe")).contains("no decision"));
        assert!(RiskTable::from_catalog(&json!({"rules": rules()})).is_err());
    }
}
