// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the inbound rules of an Azure network security group let in together.
//!
//! Azure applies the rules by their priority number, so an allow rule opens nothing that an earlier
//! deny rule already keeps out. Everything that calls a port open asks here, and not one rule alone.

use serde_json::Value;

pub type PortRange = (u16, u16);

/// One rule, as Azure Resource Manager writes it.
pub struct Rule<'a> {
    pub name: &'a str,
    fields: &'a Value,
}

impl<'a> Rule<'a> {
    fn of(rule: &'a Value) -> Self {
        Self {
            name: rule.get("name").and_then(Value::as_str).unwrap_or("").trim(),
            fields: rule.get("properties").filter(|fields| fields.is_object()).unwrap_or(rule),
        }
    }

    #[must_use]
    pub fn text(&self, field: &str) -> &str {
        self.fields.get(field).and_then(Value::as_str).unwrap_or("").trim()
    }

    #[must_use]
    pub fn is(&self, field: &str, value: &str) -> bool {
        self.text(field).eq_ignore_ascii_case(value)
    }

    /// The values of a field that Azure stores alone or as a list under the plural name.
    #[must_use]
    pub fn values(&self, one: &str, many: &str) -> Vec<&str> {
        let listed = self.fields.get(many).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
        std::iter::once(self.text(one)).chain(listed).map(str::trim).filter(|value| !value.is_empty()).collect()
    }

    /// The lowercase ids of the application security groups in a field.
    #[must_use]
    pub fn group_ids(&self, field: &str) -> Vec<String> {
        let groups = self.fields.get(field).and_then(Value::as_array).into_iter().flatten();
        groups.filter_map(|group| group.get("id")?.as_str()).map(str::to_ascii_lowercase).collect()
    }

    #[must_use]
    pub fn priority(&self) -> u64 {
        let raw = self.fields.get("priority");
        raw.and_then(|v| v.as_u64().or_else(|| v.as_str()?.trim().parse().ok())).unwrap_or(u64::MAX)
    }

    #[must_use]
    pub fn is_from_anywhere(&self) -> bool {
        self.values("sourceAddressPrefix", "sourceAddressPrefixes")
            .iter()
            .any(|source| matches!(source.to_ascii_lowercase().as_str(), "*" | "any" | "internet" | "0.0.0.0/0" | "::/0"))
    }

    #[must_use]
    pub fn port_ranges(&self) -> Vec<PortRange> {
        self.values("destinationPortRange", "destinationPortRanges")
            .iter()
            .flat_map(|value| value.split(','))
            .filter_map(|range| match range.trim() {
                "*" => Some((0, u16::MAX)),
                range => {
                    let (from, to) = range.split_once('-').unwrap_or((range, range));
                    Some((from.trim().parse().ok()?, to.trim().parse().ok()?))
                }
            })
            .collect()
    }

    fn applies_to(&self, protocol: &str) -> bool {
        ["", "*", "any", protocol].iter().any(|p| self.is("protocol", p))
    }

    /// Whether this rule comes before `open` and keeps everybody away from the same place. The caller
    /// compares protocols and ports.
    fn shuts_place_of(&self, open: &Rule<'_>) -> bool {
        let place = self.values("destinationAddressPrefix", "destinationAddressPrefixes");
        let groups = self.group_ids("destinationApplicationSecurityGroups");
        let same_place = (place.contains(&"*") && groups.is_empty())
            || (place == open.values("destinationAddressPrefix", "destinationAddressPrefixes")
                && groups == open.group_ids("destinationApplicationSecurityGroups"));
        let every_client = self.values("sourcePortRange", "sourcePortRanges").iter().all(|from| *from == "*");
        // A rule for IPv4 or IPv6 alone still lets the other one in.
        let everybody = self
            .values("sourceAddressPrefix", "sourceAddressPrefixes")
            .iter()
            .any(|s| *s == "*" || s.eq_ignore_ascii_case("internet"));
        self.is("access", "deny") && self.priority() < open.priority() && same_place && every_client && everybody
    }

    /// The ports of `protocol` (`tcp` or `udp`) that this rule leaves open after the rules before it.
    #[must_use]
    pub fn open_ports(&self, rules: &[Rule<'_>], protocol: &str) -> Vec<PortRange> {
        if !self.is("access", "allow") || !self.applies_to(protocol) {
            return Vec::new();
        }
        let shut: Vec<PortRange> = rules
            .iter()
            .filter(|other| other.applies_to(protocol) && other.shuts_place_of(self))
            .flat_map(Rule::port_ranges)
            .collect();
        joined(without(&self.port_ranges(), &shut))
    }

    /// Whether this rule leaves one port open after the rules before it.
    #[must_use]
    pub fn opens(&self, rules: &[Rule<'_>], protocol: &str, port: u16) -> bool {
        self.open_ports(rules, protocol).iter().any(|(from, to)| (*from..=*to).contains(&port))
    }

    /// Whether this rule allows something and the rules before it keep out all of it. `false` when
    /// that cannot be told.
    #[must_use]
    pub fn is_shut(&self, rules: &[Rule<'_>]) -> bool {
        let protocols: Vec<&str> = ["tcp", "udp"].into_iter().filter(|p| self.applies_to(p)).collect();
        self.is("access", "allow")
            && !protocols.is_empty()
            && !self.port_ranges().is_empty()
            && protocols.iter().all(|p| self.open_ports(rules, p).is_empty())
    }
}

/// The inbound rules of a network security group.
#[must_use]
pub fn inbound_rules(rules: &Value) -> Vec<Rule<'_>> {
    rules.as_array().into_iter().flatten().map(Rule::of).filter(|rule| rule.is("direction", "inbound")).collect()
}

/// The rules of a group without the inbound rules that earlier ones keep from opening anything.
#[must_use]
pub fn without_shut_rules(rules: &Value) -> Vec<&Value> {
    let inbound = inbound_rules(rules);
    let is_shut = |rule: &Rule<'_>| rule.is("direction", "inbound") && rule.is_shut(&inbound);
    rules.as_array().into_iter().flatten().filter(|rule| !is_shut(&Rule::of(rule))).collect()
}

/// The same ports in order, with neighbors in one range.
#[must_use]
pub fn joined(mut ranges: Vec<PortRange>) -> Vec<PortRange> {
    ranges.sort_unstable();
    let mut out: Vec<PortRange> = Vec::new();
    for (from, to) in ranges {
        match out.last_mut() {
            Some(last) if u32::from(from) <= u32::from(last.1) + 1 => last.1 = last.1.max(to),
            _ => out.push((from, to)),
        }
    }
    out
}

fn without(ranges: &[PortRange], shut: &[PortRange]) -> Vec<PortRange> {
    let mut left = ranges.to_vec();
    for &(from, to) in shut {
        left = left
            .into_iter()
            .flat_map(|(a, b)| {
                let below = (from > a).then(|| (a, b.min(from.saturating_sub(1))));
                let above = (to < b).then(|| (a.max(to.saturating_add(1)), b));
                [below, above].into_iter().flatten()
            })
            .collect();
    }
    left
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rule(name: &str, priority: u64, access: &str, protocol: &str, source: &str, ports: &str) -> Value {
        json!({ "name": name, "properties": { "priority": priority, "access": access, "direction": "Inbound",
            "protocol": protocol, "sourceAddressPrefix": source, "sourcePortRange": "*",
            "destinationAddressPrefix": "*", "destinationPortRange": ports } })
    }

    fn kept(rules: &[Value]) -> Vec<String> {
        let rules = json!(rules);
        without_shut_rules(&rules).iter().filter_map(|rule| rule["name"].as_str()).map(String::from).collect()
    }

    #[test]
    fn only_a_rule_that_opens_nothing_is_left_out() {
        let rdp = || rule("rdp", 300, "Allow", "Tcp", "*", "3389");
        assert_eq!(kept(&[rdp()]), ["rdp"]);
        assert_eq!(kept(&[rule("no", 200, "Deny", "*", "*", "*"), rdp()]), ["no"]);
        assert_eq!(kept(&[rdp(), rule("no", 200, "Deny", "Tcp", "Internet", "3000-4000")]), ["no"], "the order in the list is not the priority");
        let two = [rule("a", 200, "Deny", "Tcp", "*", "20-22"), rule("b", 210, "Deny", "Tcp", "*", "23-30"), rule("range", 300, "Allow", "Tcp", "*", "22-24")];
        assert_eq!(kept(&two), ["a", "b"], "two rules together shut it");
        for (why, deny) in [
            ("it comes later", rule("no", 400, "Deny", "*", "*", "*")),
            ("other ports", rule("no", 200, "Deny", "*", "*", "22")),
            ("another protocol", rule("no", 200, "Deny", "Udp", "*", "*")),
            ("some addresses", rule("no", 200, "Deny", "*", "10.0.0.0/8", "*")),
            ("IPv6 still gets in", rule("no", 200, "Deny", "*", "0.0.0.0/0", "*")),
        ] {
            assert_eq!(kept(&[deny, rdp()]), ["no", "rdp"], "{why}");
        }
        let mut deny = rule("no", 200, "Deny", "*", "*", "*");
        deny["properties"]["destinationApplicationSecurityGroups"] = json!([{ "id": "/groups/web" }]);
        assert_eq!(kept(&[deny, rdp()]), ["no", "rdp"], "one application group");
        for (field, value) in [("destinationAddressPrefix", "192.0.2.4"), ("sourcePortRange", "1000-2000"), ("direction", "Outbound")] {
            let mut deny = rule("no", 200, "Deny", "*", "*", "*");
            deny["properties"][field] = json!(value);
            assert_eq!(kept(&[deny, rdp()]), ["no", "rdp"], "{field}");
        }
    }

    #[test]
    fn a_rule_that_still_opens_something_stays() {
        let deny = || rule("no", 200, "Deny", "Tcp", "*", "3389");
        assert_eq!(kept(&[deny(), rule("wide", 300, "Allow", "Tcp", "*", "3000-4000")]), ["no", "wide"]);
        assert_eq!(kept(&[deny(), rule("any", 300, "Allow", "*", "*", "3389")]), ["no", "any"], "over UDP");
        assert_eq!(kept(&[deny(), rule("ping", 300, "Allow", "Icmp", "*", "*")]), ["no", "ping"]);
        assert_eq!(kept(&[deny(), rule("odd", 300, "Allow", "Tcp", "*", "?")]), ["no", "odd"], "ports that cannot be read");
    }

    #[test]
    fn one_port_of_a_wide_rule_can_be_shut() {
        let rules = json!([rule("no", 200, "Deny", "Tcp", "*", "22"), rule("all", 300, "Allow", "Tcp", "*", "*")]);
        let inbound = inbound_rules(&rules);
        assert!(!inbound[1].opens(&inbound, "tcp", 22));
        assert!(inbound[1].opens(&inbound, "tcp", 3389));
        assert_eq!(inbound[1].open_ports(&inbound, "tcp"), [(0, 21), (23, u16::MAX)]);
        assert!(inbound[1].open_ports(&inbound, "udp").is_empty());
    }
}
