// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Closes one port that rules of a network security group open to the internet.
//!
//! Only the sources or the ports of the rules that open it change. Every other rule, and every
//! other field, stays as it is.

use serde_json::{json, Map, Value};

/// The source names that the policies under `policies/network` treat as the whole internet.
const INTERNET: &[&str] = &["*", "internet", "any", "0.0.0.0/0", "::/0"];
/// Azure lets the machines of a private network reach each other by default, and the rule that
/// this source replaces also let them in. The narrower rule therefore opens nothing new.
const PRIVATE: &str = "VirtualNetwork";

/// The fields of a rule that this change may write: the name for one value, and for a list.
const SOURCE: (&str, &str) = ("sourceAddressPrefix", "sourceAddressPrefixes");
const PORTS: (&str, &str) = ("destinationPortRange", "destinationPortRanges");

fn list(fields: &Value, (one, many): (&str, &str)) -> Vec<String> {
    let mut known: Vec<String> = [&fields[one]]
        .into_iter()
        .chain(fields[many].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
        .collect();
    // Azure may answer with another order, which has no meaning.
    known.sort();
    known.dedup();
    known
}

fn set(fields: &mut Map<String, Value>, (one, many): (&str, &str), values: &[String]) {
    match values {
        [] => {}
        [value] => {
            fields.insert(one.to_string(), json!(value));
        }
        values => {
            fields.insert(many.to_string(), json!(values));
        }
    }
}

fn is_internet(prefix: &str) -> bool {
    INTERNET.contains(&prefix.to_ascii_lowercase().as_str())
}

fn bounds(ports: &str) -> Option<(u16, u16)> {
    if ports == "*" {
        return Some((0, u16::MAX));
    }
    let (first, last) = ports.split_once('-').unwrap_or((ports, ports));
    Some((first.trim().parse().ok()?, last.trim().parse().ok()?))
}

fn covers(ports: &str, port: u16) -> bool {
    bounds(ports).is_some_and(|(first, last)| (first..=last).contains(&port))
}

/// The same ports without this one.
fn without(ports: &str, port: u16) -> Vec<String> {
    let Some((first, last)) = bounds(ports).filter(|_| covers(ports, port)) else {
        return vec![ports.to_string()];
    };
    let span = |first: u16, last: u16| {
        if first == last { first.to_string() } else { format!("{first}-{last}") }
    };
    let below = (first < port).then(|| span(first, port - 1));
    let above = (last > port).then(|| span(port + 1, last));
    below.into_iter().chain(above).collect()
}

/// Whether the fields of a rule let the internet reach this port over TCP.
#[must_use]
pub fn opens_to_the_internet(fields: &Value, port: u16) -> bool {
    let is = |name: &str, wanted: &[&str]| {
        let text = fields[name].as_str().unwrap_or("").to_ascii_lowercase();
        wanted.contains(&text.as_str())
    };
    is("direction", &["inbound"])
        && is("access", &["allow"])
        && is("protocol", &["tcp", "*"])
        && list(fields, SOURCE).iter().any(|source| is_internet(source))
        && list(fields, PORTS).iter().any(|ports| covers(ports, port))
}

/// The sources and ports of each inbound rule that allows TCP and either is open to the internet
/// or covers the port. A rule that this change made safe is still one of them.
#[must_use]
pub fn rules(security_rules: &Value, port: u16) -> Option<Value> {
    let mut known = Map::new();
    for rule in security_rules.as_array()? {
        let fields = &rule["properties"];
        let is = |name: &str, wanted: &[&str]| {
            let text = fields[name].as_str().unwrap_or("").to_ascii_lowercase();
            wanted.contains(&text.as_str())
        };
        if !is("direction", &["inbound"]) || !is("access", &["allow"]) || !is("protocol", &["tcp", "*"]) {
            continue;
        }
        let (sources, ports) = (list(fields, SOURCE), list(fields, PORTS));
        let open = sources.iter().any(|source| is_internet(source));
        if let (Some(name), true) = (
            rule["name"].as_str(),
            open || ports.iter().any(|ports| covers(ports, port)),
        ) {
            let mut kept = Map::new();
            set(&mut kept, SOURCE, &sources);
            set(&mut kept, PORTS, &ports);
            known.insert(name.to_string(), Value::Object(kept));
        }
    }
    Some(Value::Object(known))
}

/// The new sources and ports of every rule that opens the port, or `None` when no rule does.
///
/// A rule that an earlier rule already blocks changes too, because it would open the port as soon
/// as the earlier one is gone.
///
/// # Errors
/// Returns a stable code when only a second rule could keep what a rule also allows.
pub fn closed(rules: &Value, port: u16) -> Result<Option<Value>, &'static str> {
    let mut changed = Map::new();
    for (name, fields) in rules.as_object().into_iter().flatten() {
        let (sources, ports) = (list(fields, SOURCE), list(fields, PORTS));
        let others: Vec<String> =
            sources.iter().filter(|source| !is_internet(source)).cloned().collect();
        if others.len() == sources.len() || !ports.iter().any(|ports| covers(ports, port)) {
            continue;
        }
        let mut other_ports: Vec<String> =
            ports.iter().flat_map(|ports| without(ports, port)).collect();
        other_ports.sort();
        other_ports.dedup();
        let mut kept = Map::new();
        if other_ports.is_empty() {
            let only = if others.is_empty() { vec![PRIVATE.to_string()] } else { others };
            set(&mut kept, SOURCE, &only);
            set(&mut kept, PORTS, &ports);
        } else if others.is_empty() {
            set(&mut kept, SOURCE, &sources);
            set(&mut kept, PORTS, &other_ports);
        } else {
            return Err("a_rule_mixes_the_internet_with_other_sources_and_ports");
        }
        changed.insert(name.clone(), Value::Object(kept));
    }
    Ok((!changed.is_empty()).then_some(Value::Object(changed)))
}

/// Writes the sources and ports of the named rules into a whole network security group.
///
/// # Errors
/// Returns a stable code when one of these rules no longer looks like `now`.
pub fn put(
    group: &mut Value,
    port: u16,
    value: &Value,
    now: &Value,
) -> Result<(), &'static str> {
    let security_rules = &mut group["properties"]["securityRules"];
    let current = rules(security_rules, port).unwrap_or(Value::Null);
    for (name, wanted) in value.as_object().into_iter().flatten() {
        if current[name].is_null() || current[name] != now[name] {
            return Err("the_security_rules_changed_meanwhile");
        }
        let fields = security_rules
            .as_array_mut()
            .into_iter()
            .flatten()
            .find(|rule| rule["name"] == *name)
            .and_then(|rule| rule["properties"].as_object_mut())
            .ok_or("the_security_rules_changed_meanwhile")?;
        for (one, many) in [SOURCE, PORTS] {
            match wanted.get(one) {
                Some(value) => fields.insert(one.to_string(), value.clone()),
                None => fields.remove(one),
            };
            if let Some(values) = wanted.get(many) {
                fields.insert(many.to_string(), values.clone());
            } else if let Some(values) = fields.get_mut(many) {
                *values = json!([]);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn rule(name: &str, source: Value, ports: Value) -> Value {
        let mut fields = json!({
            "direction": "Inbound", "access": "Allow", "protocol": "Tcp", "priority": 100,
            "sourceAddressPrefixes": [], "destinationPortRanges": [],
        });
        let source = (if source.is_array() { SOURCE.1 } else { SOURCE.0 }, source);
        let ports = (if ports.is_array() { PORTS.1 } else { PORTS.0 }, ports);
        for (field, value) in [source, ports] {
            fields[field] = value;
        }
        json!({"name": name, "properties": fields})
    }

    fn after(rule: Value) -> Result<Option<Value>, &'static str> {
        let name = rule["name"].clone();
        let known = rules(&json!([rule]), 22).expect("rules");
        closed(&known, 22).map(|changed| changed.map(|all| all[name.as_str().expect("name")].clone()))
    }

    #[test]
    fn a_rule_for_only_this_port_keeps_its_port_and_loses_the_internet() {
        assert_eq!(
            after(rule("ssh", json!("*"), json!("22"))),
            Ok(Some(json!({"sourceAddressPrefix": PRIVATE, "destinationPortRange": "22"})))
        );
        let mixed = rule("ssh", json!(["Internet", "10.1.0.0/16", "10.0.0.0/16"]), json!(["22"]));
        assert_eq!(
            after(mixed),
            Ok(Some(json!({
                "sourceAddressPrefixes": ["10.0.0.0/16", "10.1.0.0/16"], "destinationPortRange": "22",
            })))
        );
    }

    #[test]
    fn a_wider_rule_keeps_its_other_ports_open() {
        for (ports, kept) in [
            (json!("*"), json!(["0-21", "23-65535"])),
            (json!("20-22"), json!("20-21")),
            (json!(["22", "443", "21-23"]), json!(["21", "23", "443"])),
        ] {
            let field = if kept.is_array() { PORTS.1 } else { PORTS.0 };
            let mut wanted = json!({"sourceAddressPrefix": "0.0.0.0/0"});
            wanted[field] = kept;
            assert_eq!(after(rule("web", json!("0.0.0.0/0"), ports)), Ok(Some(wanted)));
        }
        let mixed = rule("web", json!(["::/0", "203.0.113.0/24"]), json!(["22", "443"]));
        assert!(after(mixed).is_err(), "one rule cannot keep both");
    }

    #[test]
    fn rules_that_do_not_open_the_port_stay() {
        assert_eq!(after(rule("web", json!("*"), json!("443"))), Ok(None));
        assert_eq!(after(rule("ssh", json!("10.0.0.0/8"), json!("22"))), Ok(None));
        for (field, value) in [("direction", "Outbound"), ("access", "Deny"), ("protocol", "Udp")] {
            let mut other = rule("other", json!("*"), json!("22"));
            other["properties"][field] = json!(value);
            assert_eq!(rules(&json!([other]), 22), Some(json!({})));
        }
        // The source is an application security group, so Azure sends no prefix.
        assert_eq!(after(rule("group", Value::Null, json!("22"))), Ok(None));
        assert_eq!(closed(&rules(&json!([]), 22).expect("rules"), 22), Ok(None));
        assert_eq!(rules(&Value::Null, 22), None);
    }

    #[test]
    fn a_whole_group_changes_only_in_the_named_rules_and_comes_back_exactly() {
        let group = json!({"properties": {"securityRules": [
            rule("ssh", json!("Internet"), json!("22")),
            rule("all", json!("*"), json!("*")),
            rule("web", json!("*"), json!("443")),
        ], "flushConnection": false}});
        let read = |group: &Value| rules(&group["properties"]["securityRules"], 22).expect("rules");
        let before = read(&group);
        let goal = closed(&before, 22).expect("goal").expect("change");
        assert_eq!(goal.as_object().map(Map::len), Some(2));
        let mut changed = group.clone();
        put(&mut changed, 22, &goal, &before).expect("written");
        assert_eq!(closed(&read(&changed), 22), Ok(None), "the port is closed");
        assert_eq!(changed["properties"]["securityRules"][2], group["properties"]["securityRules"][2]);
        let mut newer = changed.clone();
        newer["properties"]["securityRules"][0]["properties"]["destinationPortRange"] = json!("2222");
        assert!(put(&mut newer, 22, &before, &read(&changed)).is_err(), "somebody changed it");
        let now = read(&changed);
        put(&mut changed, 22, &before, &now).expect("restored");
        assert_eq!(changed, group);
    }
}
