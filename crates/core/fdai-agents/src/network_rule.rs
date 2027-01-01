// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Adds, replaces or deletes one rule of a network security group. A person names the rule.
//!
//! The whole rule is kept before the change, so an undo brings back every field of it.

use crate::open_port::opens_to_the_internet;
use serde_json::{json, Map, Value};

pub const UPSERT: &str = "ops.upsert-network-rule";
pub const DELETE: &str = "ops.delete-network-rule";
pub const NAME: &str = "rule_name";
pub const RULE: &str = "rule";
/// Remote access from the internet to these ports is what FDAI itself reports as a problem.
const REMOTE_ACCESS: &[u16] = &[22, 3389];

const INVALID: &str = "rule_missing_or_invalid";
/// The name of a field in the order, and in Azure.
const FIELDS: &[(&str, &str)] = &[
    ("access", "access"),
    ("direction", "direction"),
    ("protocol", "protocol"),
    ("source_address_prefix", "sourceAddressPrefix"),
    ("source_port_range", "sourcePortRange"),
    ("destination_address_prefix", "destinationAddressPrefix"),
    ("destination_port_range", "destinationPortRange"),
];

/// # Errors
/// Returns a stable code when Azure could not have a rule with this name.
pub fn name(parameters: &Value) -> Result<String, &'static str> {
    let name = parameters[NAME].as_str().unwrap_or("").trim();
    let fits = name.len() <= 80
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c));
    if fits { Ok(name.to_string()) } else { Err("rule_name_missing_or_invalid") }
}

fn is_range(text: &str) -> bool {
    let number = |text: &str| text.parse::<u16>().ok();
    text == "*" || match text.split_once('-') {
        Some((first, last)) => matches!((number(first), number(last)), (Some(first), Some(last)) if first <= last),
        None => number(text).is_some(),
    }
}

fn is_place(text: &str) -> bool {
    !text.is_empty() && text.len() <= 64 && text.chars().all(|c| c.is_ascii_alphanumeric() || "*.:/_-".contains(c))
}

/// The fields of the rule that a person asked for, as Azure names them.
///
/// # Errors
/// Returns a stable code for a field that is missing, unknown or not allowed.
pub fn wanted(parameters: &Value) -> Result<Value, &'static str> {
    let asked = parameters[RULE].as_object().ok_or(INVALID)?;
    let text = |name: &str| asked.get(name).and_then(Value::as_str).map(str::trim).unwrap_or("");
    let one_of = |name: &str, all: &[&str]| all.contains(&text(name));
    let priority = asked.get("priority").and_then(Value::as_u64).filter(|it| (100..=4096).contains(it)).ok_or(INVALID)?;
    let known = |field: &String| field == "priority" || FIELDS.iter().any(|(name, _)| name == field);
    let fits = asked.keys().all(known)
        && one_of("access", &["Allow", "Deny"])
        && one_of("direction", &["Inbound", "Outbound"])
        && one_of("protocol", &["Tcp", "Udp", "Icmp", "*"])
        && ["source_port_range", "destination_port_range"].iter().all(|name| is_range(text(name)))
        && ["source_address_prefix", "destination_address_prefix"].iter().all(|name| is_place(text(name)));
    if !fits {
        return Err(INVALID);
    }
    let mut rule: Map<String, Value> = FIELDS.iter().map(|(name, azure)| ((*azure).to_string(), json!(text(name)))).collect();
    rule.insert(String::from("priority"), json!(priority));
    let rule = Value::Object(rule);
    if REMOTE_ACCESS.iter().any(|port| opens_to_the_internet(&rule, *port)) {
        return Err("the_rule_would_open_remote_access_to_the_internet");
    }
    Ok(rule)
}

/// The fields of a rule without what is empty or what only Azure writes. A list has no order.
fn plain(fields: &Value) -> Value {
    let mut kept = Map::new();
    for (name, value) in fields.as_object().into_iter().flatten() {
        let mut value = value.clone();
        if let Some(list) = value.as_array_mut() {
            list.sort_by_key(Value::to_string);
        }
        let empty = value.is_null() || value == "" || value.as_array().is_some_and(Vec::is_empty);
        if !empty && name != "provisioningState" {
            kept.insert(name.clone(), value);
        }
    }
    Value::Object(kept)
}

fn named<'a>(rules: &'a [Value], name: &str) -> Option<&'a Value> {
    rules.iter().find(|rule| rule["name"].as_str().is_some_and(|known| known.eq_ignore_ascii_case(name)))
}

/// The rule as it is, and another rule that already has the wanted place in the order.
#[must_use]
pub fn state(security_rules: &Value, name: &str, wanted: Option<&Value>) -> Option<Value> {
    let rules = security_rules.as_array()?;
    let same = |rule: &Value, field: &str| {
        let fields = (&rule["properties"][field], wanted.map_or(&Value::Null, |wanted| &wanted[field]));
        match (fields.0.as_str(), fields.1.as_str()) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            _ => fields.0 == fields.1,
        }
    };
    let rival = wanted.and_then(|_| {
        rules.iter().find(|rule| {
            !rule["name"].as_str().is_some_and(|known| known.eq_ignore_ascii_case(name)) && same(rule, "priority") && same(rule, "direction")
        })
    });
    Some(json!({
        "rule": named(rules, name).map(|rule| plain(&rule["properties"])),
        "same_priority": rival.map(|rule| rule["name"].clone()),
    }))
}

/// # Errors
/// Returns a stable code when Azure would refuse the rule.
pub fn goal(current: &Value, wanted: Option<&Value>) -> Result<Option<Value>, &'static str> {
    let Some(wanted) = wanted else {
        return Ok((!current["rule"].is_null()).then(|| json!({"rule": null})));
    };
    if !current["same_priority"].is_null() {
        return Err("another_rule_has_this_priority");
    }
    let wanted = plain(wanted);
    Ok((current["rule"] != wanted).then(|| json!({"rule": wanted})))
}

#[must_use]
pub fn restored(before: &Value) -> Value {
    json!({"rule": before["rule"]})
}

/// Writes the rule into the whole group.
///
/// # Errors
/// Returns a stable code when the rule is no longer like `now`.
pub fn put(group: &mut Value, name: &str, value: &Value, now: &Value) -> Result<(), &'static str> {
    const CHANGED: &str = "the_security_rules_changed_meanwhile";
    let rules = group["properties"]["securityRules"].as_array_mut().ok_or(CHANGED)?;
    let current = named(rules, name).map(|rule| plain(&rule["properties"]));
    if json!(current) != now["rule"] {
        return Err(CHANGED);
    }
    rules.retain(|rule| !rule["name"].as_str().is_some_and(|known| known.eq_ignore_ascii_case(name)));
    if !value["rule"].is_null() {
        rules.push(json!({"name": name, "properties": value["rule"]}));
    }
    Ok(())
}

#[must_use]
pub fn in_words(value: &Value) -> String {
    let rule = &value["rule"];
    if rule.is_null() {
        return String::from("no such rule");
    }
    let field = |one: &str, many: &str| {
        let list = rule[many].as_array().into_iter().flatten().filter_map(Value::as_str);
        let all: Vec<&str> = rule[one].as_str().into_iter().chain(list).collect();
        all.join(", ")
    };
    format!(
        "{} {} {}, source {}, destination {}, port {}, priority {}",
        rule["access"].as_str().unwrap_or("?"), rule["direction"].as_str().unwrap_or("?"), rule["protocol"].as_str().unwrap_or("?"),
        field("sourceAddressPrefix", "sourceAddressPrefixes"), field("destinationAddressPrefix", "destinationAddressPrefixes"),
        field("destinationPortRange", "destinationPortRanges"), rule["priority"],
    )
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn order(change: impl Fn(&mut Value)) -> Value {
        let mut order = json!({NAME: "web", RULE: {"access": "Allow", "direction": "Inbound", "protocol": "Tcp", "priority": 200,
            "source_address_prefix": "Internet", "source_port_range": "*",
            "destination_address_prefix": "10.0.0.0/24", "destination_port_range": "443"}});
        change(&mut order);
        order
    }

    #[test]
    fn only_a_complete_and_harmless_rule_is_accepted() {
        assert!(wanted(&order(|_| {})).is_ok());
        let refused = |change: fn(&mut Value)| wanted(&order(change)).expect_err("refused");
        assert_eq!(refused(|o| o[RULE]["priority"] = json!(99)), INVALID);
        assert_eq!(refused(|o| o[RULE]["destination_port_range"] = json!("9-3")), INVALID);
        assert_eq!(refused(|o| o[RULE]["source_address_prefix"] = json!("a b")), INVALID);
        assert_eq!(refused(|o| o[RULE]["more"] = json!(1)), INVALID);
        let open = "the_rule_would_open_remote_access_to_the_internet";
        assert_eq!(refused(|o| o[RULE]["destination_port_range"] = json!("20-30")), open);
        assert_eq!(refused(|o| { o[RULE]["source_address_prefix"] = json!("*"); o[RULE]["destination_port_range"] = json!("*"); }), open);
        assert!(name(&json!({NAME: "-x"})).is_err() && name(&json!({NAME: "a/b"})).is_err() && name(&json!({})).is_err());
    }

    #[test]
    fn a_rule_comes_and_goes_and_returns_with_all_its_fields() {
        let old = json!({"name": "Web", "etag": "1", "properties": {"access": "Deny", "direction": "Inbound", "priority": 200,
            "provisioningState": "Succeeded", "sourceAddressPrefixes": ["b", "a"], "destinationPortRange": "443",
            "sourceApplicationSecurityGroups": [{"id": "g"}], "destinationPortRanges": []}});
        let other = json!({"name": "other", "properties": {"priority": 300, "direction": "Inbound"}});
        let mut group = json!({"properties": {"securityRules": [old, other.clone()]}});
        let rule = wanted(&order(|_| {})).expect("rule");
        let seen = |group: &Value| state(&group["properties"]["securityRules"], "web", Some(&rule)).expect("state");
        let before = seen(&group);
        assert_eq!(before["rule"]["sourceAddressPrefixes"], json!(["a", "b"]));
        let goal_value = goal(&before, Some(&rule)).expect("goal").expect("a change");
        put(&mut group, "web", &goal_value, &before).expect("written");
        assert_eq!(seen(&group)["rule"], goal_value["rule"]);
        assert_eq!(goal(&seen(&group), Some(&rule)), Ok(None));
        let after = seen(&group);
        put(&mut group, "web", &restored(&before), &after).expect("undone");
        assert_eq!(seen(&group)["rule"], before["rule"]);
        assert_eq!(group["properties"]["securityRules"][0], other, "nobody touched the other rule");
        assert!(put(&mut group, "web", &json!({"rule": null}), &after).is_err(), "somebody changed it meanwhile");
        let gone = goal(&seen(&group), None).expect("goal").expect("a change");
        let now = seen(&group);
        put(&mut group, "web", &gone, &now).expect("deleted");
        assert_eq!(goal(&seen(&group), None), Ok(None));
    }

    #[test]
    fn two_rules_never_share_a_priority() {
        let rules = json!([{"name": "other", "properties": {"priority": 200, "direction": "inbound"}}]);
        let rule = wanted(&order(|_| {})).expect("rule");
        let now = state(&rules, "web", Some(&rule)).expect("state");
        assert_eq!(goal(&now, Some(&rule)), Err("another_rule_has_this_priority"));
    }
}
