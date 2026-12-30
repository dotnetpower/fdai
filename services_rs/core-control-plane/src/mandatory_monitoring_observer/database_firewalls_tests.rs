// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::super::arg_and_kudu::diff_arg_snapshots_to_infra_deltas;
use super::*;
use fdai_http_runtime::serde_json::json;

const GROUP: &str = "/subscriptions/sub-1/resourceGroups/rg/providers";

fn server(kind: &str) -> String {
    format!("{GROUP}/{kind}/one")
}

/// One reading: the answer of each server, or `None` when it did not answer.
fn read_of(servers: &[(&str, Option<Value>)]) -> ArgSecuritySnapshot {
    let mut read = FirewallRead::default();
    for (kind, answer) in servers {
        match answer {
            Some(rules) => read.add(&server(kind), &json!({ "value": rules })),
            None => {
                read.unread.insert(key(&server(kind)));
            }
        }
    }
    let empty = ArgSecuritySnapshot { subscription_id: String::from("sub-1"), firewall_query: GENERATION, ..Default::default() };
    let mut all = BTreeMap::from([(String::from("sub-1"), empty)]);
    read.add_to(&mut all);
    all.remove("sub-1").expect("snapshot")
}

fn rule(kind: &str, name: &str, start: &str, end: &str) -> Value {
    let (from, to) = if kind.ends_with("/redis") || kind.ends_with("/Redis") { ("startIP", "endIP") } else { ("startIpAddress", "endIpAddress") };
    json!({ "id": format!("{}/firewallRules/{name}", server(kind)), "name": name, "properties": { from: start, to: end } })
}

fn every(kind: &str) -> Value {
    json!([rule(kind, "all", "0.0.0.0", "255.255.255.255")])
}

fn told(before: &ArgSecuritySnapshot, now: &ArgSecuritySnapshot) -> Vec<String> {
    diff_arg_snapshots_to_infra_deltas(before, now, &BTreeMap::new(), 1).into_iter().map(|d| d.resource_id).collect()
}

#[test]
fn every_kind_of_database_that_opens_is_told_once() {
    for kind in ["Microsoft.Sql/servers", "Microsoft.DBforPostgreSQL/flexibleServers", "Microsoft.DBforMySQL/flexibleServers", "Microsoft.Cache/Redis"] {
        let closed = read_of(&[(kind, Some(json!([rule(kind, "office", "203.0.113.4", "203.0.113.4")])))]);
        assert!(closed.sql_open_firewall_rules.is_empty(), "{kind}");
        let open = read_of(&[(kind, Some(every(kind)))]);
        assert_eq!(told(&closed, &open), [format!("{}/firewallRules/all", server(kind))], "{kind}");
        assert!(told(&open, &open).is_empty() && told(&open, &closed).is_empty());
        assert!(ARG_DATABASE_SERVERS_KQL.contains(&kind.to_ascii_lowercase()));
        assert!(KINDS.iter().any(|(name, _)| name.eq_ignore_ascii_case(kind)));
    }
}

#[test]
fn a_cache_without_a_rule_is_open_and_a_database_is_not() {
    let redis = "Microsoft.Cache/Redis";
    let limited = read_of(&[(redis, Some(json!([rule(redis, "office", "203.0.113.4", "203.0.113.4")])))]);
    let without = read_of(&[(redis, Some(json!([])))]);
    assert_eq!(told(&limited, &without), [server(redis)], "the last rule is gone");
    assert!(read_of(&[("Microsoft.Sql/servers", Some(json!([])))]).sql_open_firewall_rules.is_empty());
}

#[test]
fn a_server_that_does_not_answer_is_neither_closed_nor_opened_again() {
    let sql = "Microsoft.Sql/servers";
    let open = read_of(&[(sql, Some(every(sql)))]);
    let mut silent = read_of(&[(sql, None)]);
    keep_known(&open, &mut silent);
    assert_eq!(silent.sql_open_firewall_rules, open.sql_open_firewall_rules);
    assert!(told(&open, &silent).is_empty() && told(&silent, &open).is_empty());

    // It opened while it did not answer.
    let closed = read_of(&[(sql, Some(json!([])))]);
    let mut silent = read_of(&[(sql, None)]);
    keep_known(&closed, &mut silent);
    assert_eq!(told(&silent, &open).len(), 1);

    // It never answered before, so nobody knows since when it is open.
    let mut never = read_of(&[(sql, None)]);
    keep_known(&read_of(&[(sql, None)]), &mut never);
    assert!(told(&never, &open).is_empty());
    assert_eq!(already_open(Some(&never), &open, 1).len(), 1);
}

#[test]
fn what_was_open_before_the_first_reading_is_told_once() {
    let sql = "Microsoft.Sql/servers";
    let open = read_of(&[(sql, Some(every(sql)))]);
    let found = already_open(None, &open, 7);
    assert!(matches!(&found[..], [one] if matches!(one.kind, InfraDriftKind::DatabaseAlreadyOpen { .. })));
    assert!(already_open(Some(&open), &open, 7).is_empty());
    // A state that an earlier version saved does not know these databases.
    let earlier = ArgSecuritySnapshot { subscription_id: String::from("sub-1"), ..Default::default() };
    assert_eq!((told(&earlier, &open).len(), already_open(Some(&earlier), &open, 7).len()), (0, 1));
    // Azure services alone are common, so only adding them is news.
    let azure = read_of(&[(sql, Some(json!([rule(sql, "azure", "0.0.0.0", "0.0.0.0")])))]);
    assert!(already_open(None, &azure, 7).is_empty());
    assert_eq!(told(&read_of(&[(sql, Some(json!([])))]), &azure).len(), 1);
}
