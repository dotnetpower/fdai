// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used, clippy::panic)]

use super::super::cycle_lock::pg_tests::{query, with_temp_database};
use super::super::tests::TestResult;
use super::*;

const NOW: &str = "2026-12-30T10:05:00Z";

fn nsg_id(name: &str) -> String {
    format!("/subscriptions/s-1/resourceGroups/rg/providers/Microsoft.Network/networkSecurityGroups/{name}")
}

fn nsg(name: &str, rules: &[(&str, &str, &str)]) -> Value {
    let rules: Vec<Value> = rules
        .iter()
        .enumerate()
        .map(|(at, (rule, source, port))| {
            json!({ "name": rule, "properties": { "direction": "Inbound", "access": "Allow", "priority": 100 + at, "protocol": "Tcp",
                "sourceAddressPrefix": source, "destinationAddressPrefix": "*", "destinationPortRange": port } })
        })
        .collect();
    json!({ "id": nsg_id(name), "type": "microsoft.network/networksecuritygroups", "name": name, "properties": { "securityRules": rules } })
}

fn change(name: &str, kind: &str) -> Value {
    json!({ "targetResourceId": nsg_id(name), "changeType": kind, "changeTime": "2026-12-30T10:03:20Z", "changedBy": "someone", "changes": {} })
}

fn scopes() -> BTreeSet<String> {
    [scope_prefix_for_subscription("s-1")].into()
}

/// One read after another, with what was open before.
#[derive(Default)]
struct Reads(BTreeMap<String, Known>);

impl Reads {
    fn next(&mut self, rows: &[Value], changes: &[Value], is_complete: bool) -> Vec<NewExposure> {
        let (told, now) = compare(rows, &self.0, &newest_changes(changes.iter()), &scopes(), is_complete);
        self.0 = now;
        told
    }

    fn names(&mut self, rows: &[Value], changes: &[Value]) -> Vec<String> {
        self.next(rows, changes, true).iter().map(|told| told.id.rsplit('/').next().unwrap_or("").to_string()).collect()
    }
}

#[test]
fn a_new_group_is_told_when_it_is_open_and_not_when_it_is_shut() {
    let mut reads = Reads::default();
    assert!(reads.names(&[], &[]).is_empty());
    let created = [change("shut", "Create"), change("open", "Create")];
    assert_eq!(reads.names(&[nsg("shut", &[]), nsg("open", &[("ssh", "*", "22")])], &created), ["open"]);
    assert!(reads.names(&[nsg("shut", &[]), nsg("open", &[("ssh", "*", "22")])], &created).is_empty(), "told once");
}

#[test]
fn a_rule_that_is_added_later_is_told_and_an_old_one_is_not_told_again() {
    let mut reads = Reads::default();
    reads.names(&[nsg("a", &[("web", "*", "443")])], &[]);
    let with_private = nsg("a", &[("web", "*", "443"), ("office", "10.0.0.0/8", "22")]);
    assert!(reads.names(&[with_private], &[change("a", "Update")]).is_empty(), "the new rule is private");
    let told = reads.next(&[nsg("a", &[("web", "*", "443"), ("ssh", "*", "22")])], &[change("a", "Update")], true);
    assert_eq!(told[0].openings.iter().map(|way| way.key.as_str()).collect::<Vec<_>>(), ["rule ssh|TCP 22"]);
    // It closes and opens again.
    assert!(reads.names(&[nsg("a", &[])], &[]).is_empty());
    assert_eq!(reads.names(&[nsg("a", &[("ssh", "*", "22")])], &[]), ["a"]);
}

#[test]
fn a_resource_that_cannot_be_judged_waits_for_the_next_read() {
    let mut reads = Reads::default();
    reads.names(&[], &[]);
    let created = [change("a", "Create")];
    assert!(reads.names(&[], &created).is_empty(), "Azure lists the change before the resource");
    let empty = json!({ "id": nsg_id("a"), "type": "microsoft.network/networksecuritygroups", "properties": { "provisioningState": "Updating" } });
    assert!(reads.names(&[empty.clone()], &created).is_empty());
    assert_eq!(reads.names(&[nsg("a", &[("ssh", "*", "22")])], &[]), ["a"], "told even without the change");
    // An unreadable answer in between is no end and no new start.
    assert!(reads.names(&[empty], &[]).is_empty());
    assert!(reads.names(&[nsg("a", &[("ssh", "*", "22")])], &[]).is_empty());
}

#[test]
fn the_first_read_only_notes_what_is_open_except_what_changed_now() {
    let mut reads = Reads::default();
    let rows = [nsg("old", &[("ssh", "*", "22")]), nsg("new", &[("ssh", "*", "22")])];
    assert_eq!(reads.names(&rows, &[change("new", "Create")]), ["new"]);
    assert!(reads.names(&rows, &[]).is_empty());
}

#[test]
fn a_read_with_gaps_forgets_nothing() {
    let mut reads = Reads::default();
    let rows = [nsg("a", &[("ssh", "*", "22")])];
    reads.next(&rows, &[], true);
    reads.next(&[], &[], false);
    assert!(reads.next(&rows, &[], true).is_empty());
    reads.next(&[], &[], true);
    assert_eq!(reads.next(&rows, &[], true).len(), 1, "deleted and made again");
}

#[test]
fn an_address_on_an_open_card_is_told_unless_its_rule_was_told_at_once() {
    let net = "/subscriptions/s-1/resourceGroups/rg/providers/Microsoft.Network";
    let place = format!("{net}/networkInterfaces/nic/ipConfigurations/main");
    let card = json!({ "id": format!("{net}/networkInterfaces/nic"), "name": "nic", "type": "microsoft.network/networkinterfaces", "properties": {
        "networkSecurityGroup": { "id": nsg_id("a") }, "ipConfigurations": [{ "id": place,
            "properties": { "privateIPAddress": "10.0.0.4", "subnet": { "id": format!("{net}/virtualNetworks/net/subnets/s") } } }] } });
    let network = json!({ "id": format!("{net}/virtualNetworks/net"), "type": "microsoft.network/virtualnetworks",
        "properties": { "subnets": [{ "id": format!("{net}/virtualNetworks/net/subnets/s"), "properties": {} }] } });
    let address = json!({ "id": format!("{net}/publicIPAddresses/ip"), "type": "microsoft.network/publicipaddresses", "sku": { "name": "Standard" },
        "properties": { "ipAddress": "203.0.113.9", "ipConfiguration": { "id": place } } });
    let open = nsg("a", &[("ssh", "*", "22")]);

    let mut later = Reads::default();
    later.names(&[card.clone(), network.clone(), open.clone()], &[]);
    assert_eq!(later.names(&[card.clone(), network.clone(), open.clone(), address.clone()], &[]), ["ip"]);
    let mut at_once = Reads::default();
    at_once.names(&[], &[]);
    assert_eq!(at_once.names(&[card, network, open, address], &[]), ["a"]);
}

#[test]
fn the_alert_names_the_rule_the_confirmed_ports_the_time_and_the_account() {
    let mut reads = Reads::default();
    reads.names(&[], &[]);
    let told = reads.next(&[nsg("a", &[("app", "*", "22443"), ("ssh", "*", "20-25")])], &[change("a", "Create")], true);
    let alert = alert(&told[0], NOW).expect("alert");
    let (title, body) = alert.korean.expect("korean");
    assert_eq!(title, "공개로 노출됨: a");
    assert_eq!(
        body,
        "인바운드 규칙 app: 인터넷에서 TCP 22443에 접근할 수 있습니다 | 인바운드 규칙 ssh: 인터넷에서 TCP 20-25에 접근할 수 있습니다 \
         | 변경 시각(UTC): 2026-12-30 10:03 | 실행 계정: someone"
    );
    assert_eq!(alert.title, "Open to the internet: a");
    assert!(alert.body.starts_with("Inbound rule app lets the internet reach TCP 22443 | "), "{}", alert.body);
    assert!(!format!("{} {body}", alert.body).contains("3389"));
    assert_eq!(alert.recommended_action, "remediate.restrict-network-access");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn what_is_open_is_remembered_after_a_restart() {
    with_temp_database(|db| async move {
        let round = |rows: Vec<Value>, changes: Vec<Value>| {
            let config = db.config.clone();
            async move { tell_new_exposures(&config, &rows, changes.iter(), &scopes(), true, NOW).await }
        };
        let open = || vec![nsg("a", &[("ssh", "*", "22")])];
        assert_eq!(round(vec![], vec![]).await?, 0);
        assert_eq!(round(open(), vec![change("a", "Create")]).await?, 1);
        assert_eq!(round(open(), vec![change("a", "Create")]).await?, 0);
        let stored = query(&db.config, "SELECT value::text FROM state_kv WHERE key LIKE 'runtime:azure-inventory:exposure:%'").await;
        assert!(stored.len() == 1 && stored[0][0].contains("rule ssh|TCP 22"), "{stored:?}");
        assert_eq!(round(vec![nsg("a", &[])], vec![]).await?, 0);
        assert_eq!(round(open(), vec![]).await?, 1, "open again");
        TestResult::Ok(())
    })
    .await;
}
