// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Web application firewall rules that hold off an attack until the servers have their patch.
//!
//! The rules come only from `waf_rules.json`, a reviewed copy of what Microsoft published. Neither a
//! person in chat nor a model can hand over a rule, because a wrong pattern would block real visitors
//! or let the attack through. A request names vulnerabilities, and code finds their rules here.

use serde_json::{json, Map, Value};
use std::sync::OnceLock;

pub const ADD: &str = "remediate.add-waf-rule";
pub const POLICY: &str = "microsoft.network/applicationgatewaywebapplicationfirewallpolicies";
/// The parameters of the actions.
pub const CVES: &str = "cves";
pub const EFFECT: &str = "effect";

/// The page is a copy, so its content can't change without a review.
const CATALOG: &str = include_str!("waf_rules.json");
/// Azure accepts custom rules with these priorities.
const PRIORITIES: std::ops::RangeInclusive<u64> = 1..=100;
const MAX_CVES: usize = 8;
/// A rule with one of our names that has another content.
const UNKNOWN: &str = "another_content";

/// What the rule does with a request that looks like the attack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Write it to the log and let it pass.
    Log,
    Block,
}

impl Effect {
    #[must_use]
    pub fn azure(self) -> &'static str {
        match self {
            Self::Log => "Log",
            Self::Block => "Block",
        }
    }
}

/// One published rule and the managed rule sets that it was written for.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    /// Names this content, such as `CVE-2026-105519 v4.0 #1`.
    pub id: String,
    /// Empty for every rule set.
    pub rule_sets: Vec<String>,
    pub document: Value,
}

/// A vulnerability that Microsoft published rules for.
#[derive(Clone, Debug, PartialEq)]
pub struct Mitigation {
    pub cve: String,
    pub title: String,
    pub title_ko: String,
    pub affects: String,
    pub affects_ko: String,
    /// What really removes the vulnerability.
    pub fix: String,
    pub fix_ko: String,
    pub source: String,
    pub source_updated: String,
    pub copied: String,
    /// Managed rules that the page wants to be on.
    pub managed_rules: Vec<String>,
    pub rules: Vec<Rule>,
}

impl Mitigation {
    fn read(entry: &Value) -> Option<Self> {
        let text = |name: &str| entry[name].as_str().map(String::from);
        let texts = |list: &Value| -> Vec<String> {
            list.as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
        };
        let cve = text("cve")?;
        let version = text("source_version")?;
        let rules = entry["rules"].as_array()?.iter().enumerate().map(|(at, rule)| Rule {
            id: format!("{cve} v{version} #{}", at + 1),
            rule_sets: texts(&rule["rule_sets"]),
            document: rule["rule"].clone(),
        });
        Some(Self {
            rules: rules.collect(),
            title: text("title")?,
            title_ko: text("title_ko")?,
            affects: text("affects")?,
            affects_ko: text("affects_ko")?,
            fix: text("fix")?,
            fix_ko: text("fix_ko")?,
            source: text("source")?,
            source_updated: text("source_updated")?,
            copied: text("copied")?,
            managed_rules: texts(&entry["managed_rules"]),
            cve,
        })
    }

    /// The name of the rule in Azure.
    #[must_use]
    pub fn rule_name(&self) -> &str {
        self.rules.first().and_then(|rule| rule.document["name"].as_str()).unwrap_or("")
    }

    /// The rule for a managed rule set such as `OWASP 3.2`.
    #[must_use]
    pub fn rule_for(&self, rule_set: &str) -> Option<&Rule> {
        self.rules.iter().find(|rule| {
            rule.rule_sets.is_empty() || rule.rule_sets.iter().any(|known| known.eq_ignore_ascii_case(rule_set))
        })
    }
}

/// Every vulnerability with a reviewed rule.
#[must_use]
pub fn mitigations() -> &'static [Mitigation] {
    static KNOWN: OnceLock<Vec<Mitigation>> = OnceLock::new();
    KNOWN.get_or_init(|| {
        let catalog: Value = serde_json::from_str(CATALOG).unwrap_or(Value::Null);
        catalog["mitigations"].as_array().into_iter().flatten().filter_map(Mitigation::read).collect()
    })
}

#[must_use]
pub fn find(cve: &str) -> Option<&'static Mitigation> {
    mitigations().iter().find(|known| known.cve.eq_ignore_ascii_case(cve.trim()))
}

/// The vulnerabilities and the effect that a request names.
///
/// # Errors
/// Returns a stable code when a value is missing or has no reviewed rule.
pub fn wanted(parameters: &Value) -> Result<(Vec<&'static Mitigation>, Effect), &'static str> {
    let named = parameters[CVES].as_array().filter(|named| (1..=MAX_CVES).contains(&named.len()));
    let mut found: Vec<&'static Mitigation> = Vec::new();
    for cve in named.ok_or("cves_missing_or_invalid")? {
        let known = cve.as_str().and_then(find).ok_or("no_reviewed_rule_for_this_vulnerability")?;
        if !found.contains(&known) {
            found.push(known);
        }
    }
    let effect = match parameters[EFFECT].as_str() {
        Some("log") => Effect::Log,
        Some("block") => Effect::Block,
        _ => return Err("effect_missing_or_invalid"),
    };
    Ok((found, effect))
}

/// What decides which requests a rule matches, without the differences in writing that Azure allows.
fn matches(rule: &Value) -> Value {
    let lower = |value: &Value| value.as_str().unwrap_or("").to_ascii_lowercase();
    let conditions = rule["matchConditions"].as_array().into_iter().flatten().map(|condition| {
        let variables = condition["matchVariables"].as_array().into_iter().flatten().map(|variable| {
            json!([lower(&variable["variableName"]), lower(&variable["selector"])])
        });
        let transforms = condition["transforms"].as_array().into_iter().flatten().map(lower);
        json!({
            "variables": variables.collect::<Vec<_>>(),
            "operator": lower(&condition["operator"]),
            // Azure spells this field so.
            "negated": condition["negationConditon"] == true,
            "transforms": transforms.collect::<Vec<_>>(),
            "values": condition["matchValues"],
        })
    });
    json!({"type": lower(&rule["ruleType"]), "conditions": conditions.collect::<Vec<_>>()})
}

fn content_of(rule: &Value, mitigation: &Mitigation) -> String {
    let content = matches(rule);
    let same = mitigation.rules.iter().find(|known| matches(&known.document) == content);
    same.map_or_else(|| String::from(UNKNOWN), |known| known.id.clone())
}

fn is_enabled(state: &Value) -> bool {
    state.as_str().is_none_or(|state| state.eq_ignore_ascii_case("Enabled"))
}

/// What a firewall policy shows: each wanted rule by its name, or `null` for a missing one, and beside
/// them what decides where a new rule fits. `None` means that the answer holds no policy.
#[must_use]
pub fn state(properties: &Value, wanted: &[&Mitigation]) -> Option<Value> {
    let sets = properties["managedRules"]["managedRuleSets"].as_array()?;
    let main = sets.iter().find_map(|set| {
        let kind = set["ruleSetType"].as_str()?;
        let is_main = ["OWASP", "Microsoft_DefaultRuleSet"].iter().any(|main| main.eq_ignore_ascii_case(kind));
        is_main.then(|| format!("{kind} {}", set["ruleSetVersion"].as_str().unwrap_or("")))
    });
    let rules: Vec<&Value> = properties["customRules"].as_array().into_iter().flatten().collect();
    let mut seen = Map::new();
    let named = |rule: &Value, name: &str| rule["name"].as_str().is_some_and(|known| known.eq_ignore_ascii_case(name));
    for mitigation in wanted {
        let name = mitigation.rule_name();
        let found = rules.iter().find(|rule| named(rule, name)).map(|rule| {
            json!({
                "action": rule["action"], "priority": rule["priority"], "enabled": is_enabled(&rule["state"]),
                "content": content_of(rule, mitigation),
            })
        });
        seen.insert(name.to_string(), json!(found));
    }
    let others = || rules.iter().filter(|rule| !wanted.iter().any(|one| named(rule, one.rule_name())));
    let priority = |rule: &&&Value| rule["priority"].as_u64();
    let mut taken: Vec<u64> = others().filter_map(|rule| priority(&rule)).collect();
    taken.sort_unstable();
    // Azure reads the rules in the order of their priorities and stops at one that allows.
    let allow = others().filter(|rule| rule["action"].as_str().is_some_and(|action| action.eq_ignore_ascii_case("Allow")));
    seen.insert(String::from("_first_allow"), json!(allow.filter_map(|rule| priority(&rule)).min()));
    seen.insert(String::from("_taken"), json!(taken));
    seen.insert(String::from("_rule_set"), json!(main));
    let settings = &properties["policySettings"];
    seen.insert(String::from("_mode"), json!(settings["mode"].as_str().unwrap_or("Detection")));
    seen.insert(String::from("_on"), json!(is_enabled(&settings["state"])));
    Some(Value::Object(seen))
}

/// The managed rules of this list that somebody turned off in the policy.
#[must_use]
pub fn managed_rules_off(properties: &Value, wanted: &[String]) -> Vec<String> {
    let list = |value: &Value, name: &str| value[name].as_array().cloned().unwrap_or_default();
    let mut off = Vec::new();
    for set in list(&properties["managedRules"], "managedRuleSets") {
        for rule in list(&set, "ruleGroupOverrides").iter().flat_map(|group| list(group, "rules")) {
            let id = rule["ruleId"].as_str().unwrap_or("");
            // An override without a state turns the rule off.
            let is_off = rule["state"].as_str().is_none_or(|state| state.eq_ignore_ascii_case("Disabled"));
            if is_off && wanted.iter().any(|known| known == id) && !off.iter().any(|known| known == id) {
                off.push(id.to_string());
            }
        }
    }
    off
}

fn free_priority(published: u64, taken: &[u64], first_allow: Option<u64>) -> Option<u64> {
    let last = first_allow.map_or(*PRIORITIES.end(), |allow| allow.saturating_sub(1));
    let fits = |priority: &u64| *priority <= last && !taken.contains(priority);
    Some(published).filter(fits).or_else(|| (*PRIORITIES.start()..=last).rev().find(fits))
}

/// The rules to write, or `None` when every wanted rule already works at least as strictly.
///
/// # Errors
/// Returns a stable code when the policy cannot take a rule.
pub fn goal(current: &Value, wanted: &[&Mitigation], effect: Effect) -> Result<Option<Value>, &'static str> {
    if current["_on"] == false {
        return Err("the_waf_policy_is_turned_off");
    }
    let rule_set = current["_rule_set"].as_str().unwrap_or("");
    let mut taken: Vec<u64> = current["_taken"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
    let own = wanted.iter().filter_map(|one| current[one.rule_name()]["priority"].as_u64());
    taken.extend(own.collect::<Vec<_>>());
    let mut changed = Map::new();
    for mitigation in wanted {
        let rule = mitigation.rule_for(rule_set).ok_or("no_published_rule_for_this_rule_set")?;
        let now = &current[mitigation.rule_name()];
        if now["content"] == UNKNOWN {
            return Err("another_rule_has_this_name");
        }
        // A request to only watch never weakens a rule that already blocks.
        let blocks = now["action"].as_str().is_some_and(|action| action.eq_ignore_ascii_case("Block"));
        let action = if blocks { Effect::Block } else { effect }.azure();
        let priority = match now["priority"].as_u64() {
            Some(priority) => priority,
            None => {
                let published = rule.document["priority"].as_u64().unwrap_or(1);
                let free = free_priority(published, &taken, current["_first_allow"].as_u64());
                let free = free.ok_or("no_free_priority_before_a_rule_that_allows")?;
                taken.push(free);
                free
            }
        };
        let next = json!({"action": action, "priority": priority, "enabled": true, "content": rule.id});
        if *now != next {
            changed.insert(mitigation.rule_name().to_string(), next);
        }
    }
    Ok((!changed.is_empty()).then_some(Value::Object(changed)))
}

/// The document of a rule for Azure.
fn document(mitigation: &Mitigation, value: &Value) -> Option<Value> {
    let rule = mitigation.rules.iter().find(|rule| value["content"] == rule.id.as_str())?;
    let mut document = rule.document.clone();
    document["action"] = value["action"].clone();
    document["priority"] = value["priority"].clone();
    document["state"] = json!(if value["enabled"] == true { "Enabled" } else { "Disabled" });
    Some(document)
}

/// Writes the named rules into a whole firewall policy and leaves every other field as it is.
///
/// # Errors
/// Returns a stable code when one of these rules no longer looks like `now`.
pub fn put(policy: &mut Value, wanted: &[&Mitigation], value: &Value, now: &Value) -> Result<(), &'static str> {
    const CHANGED: &str = "the_waf_rules_changed_meanwhile";
    let current = state(&policy["properties"], wanted).ok_or(CHANGED)?;
    if !policy["properties"]["customRules"].is_array() {
        policy["properties"]["customRules"] = json!([]);
    }
    let rules = policy["properties"]["customRules"].as_array_mut().ok_or(CHANGED)?;
    for (name, next) in value.as_object().into_iter().flatten() {
        let mitigation = wanted.iter().find(|one| one.rule_name() == name).ok_or(CHANGED)?;
        if current[name] != now[name] {
            return Err(CHANGED);
        }
        rules.retain(|rule| !rule["name"].as_str().is_some_and(|known| known.eq_ignore_ascii_case(name)));
        if !next.is_null() {
            rules.push(document(mitigation, next).ok_or("the_rule_is_not_in_the_catalog")?);
        }
    }
    Ok(())
}

/// The rules of a [`state`] in words, for the person who decides.
#[must_use]
pub fn in_words(value: &Value, wanted: &[&Mitigation]) -> String {
    let one = |mitigation: &&Mitigation| {
        let rule = value.get(mitigation.rule_name())?;
        let what = match rule["action"].as_str() {
            None => String::from("no rule"),
            Some(_) if rule["enabled"] == false => String::from("a rule that is turned off"),
            Some("Log") => String::from("a rule that only logs"),
            Some("Block") => String::from("a rule that blocks"),
            Some(other) => format!("a rule with the action {other}"),
        };
        Some(format!("{}: {what}", mitigation.cve))
    };
    wanted.iter().filter_map(one).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    const NET: &str = "CVE-2026-142748";
    const IIS: &str = "CVE-2026-105519";

    fn both() -> Vec<&'static Mitigation> {
        vec![find(NET).expect("known"), find(IIS).expect("known")]
    }

    fn policy(rule_set: (&str, &str), rules: Value) -> Value {
        json!({"location": "koreacentral", "properties": {
            "policySettings": {"state": "Enabled", "mode": "Prevention"}, "customRules": rules,
            "managedRules": {"managedRuleSets": [
                {"ruleSetType": "Microsoft_BotManagerRuleSet", "ruleSetVersion": "1.0"},
                {"ruleSetType": rule_set.0, "ruleSetVersion": rule_set.1},
            ]},
        }})
    }

    fn other(name: &str, priority: u64, action: &str) -> Value {
        json!({"name": name, "priority": priority, "action": action, "ruleType": "MatchRule", "matchConditions": []})
    }

    #[test]
    fn every_entry_is_whole_and_names_its_source() {
        assert_eq!(mitigations().len(), 2);
        for known in mitigations() {
            assert!(known.source.starts_with("https://techcommunity.microsoft.com/"), "{}", known.cve);
            assert!(!known.rules.is_empty());
            for rule in &known.rules {
                assert_eq!(rule.document["name"], known.rule_name());
                assert!(PRIORITIES.contains(&rule.document["priority"].as_u64().expect("priority")));
                assert_eq!(rule.document["action"], "Block");
                let conditions = rule.document["matchConditions"].as_array().expect("conditions");
                assert!(!conditions.is_empty());
                for condition in conditions {
                    let values = condition["matchValues"].as_array().expect("values");
                    // Azure takes at most ten values for each condition.
                    assert!((1..=10).contains(&values.len()));
                    assert_eq!(condition["matchVariables"], json!([{"variableName": "RequestUri"}]));
                }
            }
        }
    }

    #[test]
    fn a_request_names_only_known_vulnerabilities_and_an_effect() {
        let read = |parameters: Value| wanted(&parameters).map(|(found, effect)| (found.len(), effect));
        assert_eq!(read(json!({"cves": [NET, IIS, NET], "effect": "log"})), Ok((2, Effect::Log)));
        assert_eq!(read(json!({"cves": ["CVE-2020-1"], "effect": "log"})), Err("no_reviewed_rule_for_this_vulnerability"));
        assert_eq!(read(json!({"cves": [], "effect": "log"})), Err("cves_missing_or_invalid"));
        assert_eq!(read(json!({"cves": [NET]})), Err("effect_missing_or_invalid"));
        // A pattern of somebody else has no way in.
        assert_eq!(read(json!({"cves": [{"matchValues": [".*"]}], "effect": "block"})), Err("no_reviewed_rule_for_this_vulnerability"));
    }

    #[test]
    fn the_rule_fits_the_managed_rule_set() {
        for (set, rule) in [(("OWASP", "3.2"), 1), (("Microsoft_DefaultRuleSet", "2.1"), 1), (("OWASP", "3.1"), 2)] {
            let now = state(&policy(set, json!([]))["properties"], &both()).expect("state");
            let next = goal(&now, &both(), Effect::Block).expect("fits").expect("changes");
            assert_eq!(next["CVE2026142748"]["content"], format!("{NET} v6.0 #{rule}"));
            assert_eq!(next["CVE2026105519"]["content"], format!("{IIS} v4.0 #1"));
        }
        let old = state(&policy(("OWASP", "2.2.9"), json!([]))["properties"], &both()).expect("state");
        assert_eq!(goal(&old, &both(), Effect::Log), Err("no_published_rule_for_this_rule_set"));
        assert!(goal(&old, &both()[1..], Effect::Log).is_ok_and(|next| next.is_some()));
    }

    #[test]
    fn a_new_rule_never_stands_behind_one_that_allows() {
        let priorities = |rules: Value| {
            let now = state(&policy(("OWASP", "3.2"), rules)["properties"], &both()).expect("state");
            goal(&now, &both(), Effect::Block).map(|next| {
                let next = next.expect("changes");
                (next["CVE2026142748"]["priority"].as_u64(), next["CVE2026105519"]["priority"].as_u64())
            })
        };
        assert_eq!(priorities(json!([])), Ok((Some(9), Some(10))));
        assert_eq!(priorities(json!([other("a", 9, "Block")])), Ok((Some(100), Some(10))));
        assert_eq!(priorities(json!([other("a", 5, "Allow"), other("b", 4, "Block")])), Ok((Some(3), Some(2))));
        assert_eq!(priorities(json!([other("a", 2, "Allow")])), Err("no_free_priority_before_a_rule_that_allows"));
    }

    #[test]
    fn a_rule_is_added_made_stricter_and_taken_away_again() {
        let mut document = policy(("OWASP", "3.2"), json!([other("mine", 50, "Block")]));
        let before = document.clone();
        let see = |document: &Value| state(&document["properties"], &both()).expect("state");
        let empty = see(&document);
        let logs = goal(&empty, &both(), Effect::Log).expect("fits").expect("changes");
        put(&mut document, &both(), &logs, &empty).expect("written");
        assert_eq!(document["properties"]["customRules"].as_array().map(Vec::len), Some(3));
        let logging = see(&document);
        assert_eq!(logging["CVE2026105519"], logs["CVE2026105519"]);
        assert_eq!(goal(&logging, &both(), Effect::Log), Ok(None));
        assert_eq!(in_words(&logging, &both()), format!("{NET}: a rule that only logs, {IIS}: a rule that only logs"));

        let blocks = goal(&logging, &both(), Effect::Block).expect("fits").expect("changes");
        assert_eq!(put(&mut document.clone(), &both(), &blocks, &empty), Err("the_waf_rules_changed_meanwhile"));
        put(&mut document, &both(), &blocks, &logging).expect("written");
        let blocking = see(&document);
        // Watching only would be weaker.
        assert_eq!(goal(&blocking, &both(), Effect::Log), Ok(None));

        let gone = json!({"CVE2026142748": null, "CVE2026105519": null});
        put(&mut document, &both(), &gone, &blocking).expect("written");
        assert_eq!(document, before);
    }

    #[test]
    fn a_rule_of_somebody_else_with_the_same_name_stays() {
        let now = state(&policy(("OWASP", "3.2"), json!([other("CVE2026105519", 7, "Block")]))["properties"], &both());
        assert_eq!(goal(&now.expect("state"), &both(), Effect::Block), Err("another_rule_has_this_name"));
        let mut off = policy(("OWASP", "3.2"), json!([]));
        off["properties"]["policySettings"]["state"] = json!("Disabled");
        let now = state(&off["properties"], &both()).expect("state");
        assert_eq!(goal(&now, &both(), Effect::Block), Err("the_waf_policy_is_turned_off"));
        assert_eq!(state(&json!({}), &both()), None);
    }

    #[test]
    fn a_managed_rule_that_is_off_is_named() {
        let mut document = policy(("OWASP", "3.2"), json!([]));
        document["properties"]["managedRules"]["managedRuleSets"][1]["ruleGroupOverrides"] = json!([{"rules": [
            {"ruleId": "930100", "state": "Disabled"}, {"ruleId": "930110", "state": "Enabled"}, {"ruleId": "1", "state": "Disabled"},
        ]}]);
        let wanted = &find(IIS).expect("known").managed_rules;
        assert_eq!(managed_rules_off(&document["properties"], wanted), ["930100"]);
    }
}
