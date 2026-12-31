// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::operational_alert_dispatcher::forget_sent_alert;
use crate::test_database::{with_test_database, TestDatabase};
use fdai_http_runtime::serde_json::json;

const NETWORK: &str = "/subscriptions/sub-a/resourceGroups/rg-a/providers/Microsoft.Network/virtualNetworks/vnet-a";

fn subnet(used: f64) -> Use {
    Use { holder: NETWORK.into(), what: SUBNET, name: "snet-a".into(), place: "vnet-a".into(), measure: Measure::Share { used, limit: 100.0 } }
}

#[test]
fn only_what_can_really_run_out_is_measured() {
    let row = |name: &str, used: f64, limit: f64| json!({"id": format!("{NETWORK}/subnets/{name}"), "currentValue": used, "limit": limit, "name": {"localizedValue": name}});
    let rows = [row("snet-a", 50.0, 59.0), row("tiny", 3.0, 3.0), row("huge", 60_000.0, 65_531.0), row("GatewaySubnet", 27.0, 27.0), row("AzureBastionSubnet", 59.0, 59.0), row("other", -1.0, -1.0)];
    let names = |found: Vec<Use>| found.into_iter().map(|one| one.name).collect::<Vec<_>>();
    assert_eq!(names(usages(&rows, NETWORK, SUBNET)), ["snet-a"]);
    // One network watcher for each region is all that Azure allows.
    let quotas = [row("Network Watchers", 1.0, 1.0), row("Total Regional vCPUs", 9.0, 10.0), row("Not offered", 0.0, 0.0)];
    assert_eq!(names(usages(&quotas, "/subscriptions/sub-a/providers/Microsoft.Compute/locations/koreacentral", QUOTA)), ["Total Regional vCPUs"]);
}

#[test]
fn a_value_around_a_limit_does_not_begin_an_alert_again() {
    let at = |used, before| severity(&subnet(used), before).map(AlertSeverity::as_str);
    assert_eq!([84.0, 85.0, 95.0].map(|used| at(used, None)), [None, Some("medium"), Some("high")]);
    assert_eq!([74.0, 75.0, 94.0, 95.0].map(|used| at(used, Some("medium"))), [None, Some("medium"), Some("medium"), Some("high")]);
    assert_eq!([89.0, 90.0].map(|used| at(used, Some("high"))), [Some("medium"), Some("high")]);
    let quota = Use { what: QUOTA, ..subnet(100.0) };
    assert_eq!(severity(&quota, None).map(AlertSeverity::as_str), Some("medium"));
    let failed = |count| Use { measure: Measure::Failed(count), ..subnet(0.0) };
    assert_eq!([(49.0, None), (50.0, None), (10.0, Some("high")), (9.0, Some("high"))].map(|(count, before)| severity(&failed(count), before).is_some()),
        [false, true, true, false]);
}

#[test]
fn a_model_near_its_limit_is_told_and_a_refusing_one_is_worse_when_fdai_uses_it() {
    let at = |what, measure, before| severity(&Use { what, measure, ..subnet(0.0) }, before).map(AlertSeverity::as_str);
    let rate = |used| Measure::Rate { used, limit: 100.0, unit: "tokens" };
    assert_eq!([(MODEL, 84.0), (MODEL, 99.0), (OWN_MODEL, 86.0), (OWN_MODEL, 99.0)].map(|(what, used)| at(what, rate(used), None)),
        [None, Some("medium"), Some("medium"), Some("high")]);
    let refused = |count, of| Measure::Refused { count, of };
    // A few of very many are repeated by the clients.
    assert_eq!([(0.0, 0.0), (19.0, 19.0), (30.0, 9_000.0), (30.0, 1_000.0), (300.0, 1_000.0)].map(|(count, of)| at(MODEL, refused(count, of), None)),
        [None, None, None, Some("medium"), Some("high")]);
    assert_eq!(at(OWN_MODEL, refused(30.0, 1_000.0), None), Some("high"));
    assert_eq!([(6.0, 1_000.0), (4.0, 10.0)].map(|(count, of)| at(MODEL, refused(count, of), Some("medium"))), [Some("medium"), None]);
    let told = standing_of("s", &Use { what: OWN_MODEL, name: "chat".into(), place: "ai-a".into(), measure: rate(90.4), ..subnet(0.0) }, AlertSeverity::High, "");
    assert_eq!(told.event.summary, "chat (ai-a): AI model of FDAI, 91 of 100 tokens a minute used (90%).");
    let told = standing_of("s", &Use { what: MODEL, name: "chat".into(), place: "ai-a".into(), measure: refused(30.0, 100.0), ..subnet(0.0) }, AlertSeverity::High, "");
    assert_eq!((told.event.title.as_str(), told.line.as_str()), ("Requests are refused: chat", "chat (ai-a): AI model, 30 of 100 refused in an hour"));
}

#[test]
fn the_model_account_of_fdai_is_read_even_outside_the_chosen_groups() {
    let row = |id: &str, group: &str| json!({"id": id, "resourceGroup": group, "host": id});
    let rows = || vec![row("a", "rg-a"), row("b", "rg-b"), row("own", "rg-c")];
    let ids = |own| accounts(rows(), &["rg-a".to_string()], own).into_iter().map(|(row, is_own)| (text(&row, "id"), is_own)).collect::<Vec<_>>();
    assert_eq!(ids(Some("own")), [("own".to_string(), true), ("a".to_string(), false)]);
    assert_eq!(ids(None), [("a".to_string(), false)]);
}

#[test]
fn ports_are_compared_for_each_instance_at_the_same_time() {
    let series = |metric: &str, instance: &str, values: [Value; 2]| json!({"name": {"value": metric}, "timeseries": [{
        "metadatavalues": [{"name": {"value": "BackendIPAddress"}, "value": instance}, {"name": {"value": "ProtocolType"}, "value": "TCP"}],
        "data": [{"timeStamp": "a", "average": values[0]}, {"timeStamp": "b", "average": values[1]}, {"timeStamp": "c"}]}]});
    let answer = json!({"value": [
        series("AllocatedSnatPorts", "10.0.0.4", [json!(1024), json!(64)]), series("AllocatedSnatPorts", "10.0.0.5", [json!(1024), json!(1024)]),
        series("UsedSnatPorts", "10.0.0.4", [json!(60), json!(61)]), series("UsedSnatPorts", "10.0.0.5", [json!(200), json!(100)]),
    ]});
    assert_eq!(port_share(&answer), Some(Measure::Share { used: 61.0, limit: 64.0 }));
    assert_eq!(port_share(&json!({"value": [{"name": {"value": "UsedSnatPorts"}, "timeseries": []}]})), None);
    assert_eq!(measured(Measure::Share { used: 63.8, limit: 64.0 }), "64 of 64 used (99%)");
}

fn read(uses: Vec<Use>, is_read: bool) -> CapacityRead {
    let list = evidence(&scope_of("sub-a"), SUBNET, NETWORK);
    let read = if is_read { BTreeSet::from([list.clone()]) } else { BTreeSet::new() };
    CapacityRead { subscription_id: "sub-a".into(), uses, known: [list].into(), read, complete: [SUBNET].into() }
}

async fn cycle(db: &TestDatabase, read: CapacityRead) -> Vec<(String, String)> {
    let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
    // A restart between the cycles must not repeat a message.
    let item = standing_of(&scope_of("sub-a"), &subnet(0.0), AlertSeverity::Medium, "");
    forget_sent_alert(&item.event, &item.part);
    let sent = apply_capacity(&mut client, &[read], "2026-12-31T09:00:00Z").await.expect("cycle");
    sent.into_iter().map(|one| (one.event.summary, one.event.severity.as_str().to_string())).collect()
}

async fn states(db: &TestDatabase) -> Vec<Vec<String>> {
    db.query("SELECT value->>'vector', value->>'severity', value->>'state' FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'").await
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_full_subnet_is_told_when_it_begins_and_gets_worse_and_ends_by_itself() {
    with_test_database(|db| async move {
        let told = |text: &str, severity: &str| vec![(text.to_string(), severity.to_string())];
        assert!(cycle(&db, read(vec![subnet(80.0)], true)).await.is_empty());
        assert_eq!(cycle(&db, read(vec![subnet(86.0)], true)).await, told("snet-a (vnet-a): subnet, 86 of 100 used (86%).", "medium"));
        for used in [80.0, 88.0] {
            assert!(cycle(&db, read(vec![subnet(used)], true)).await.is_empty());
        }
        assert_eq!(cycle(&db, read(vec![subnet(97.0)], true)).await, told("snet-a (vnet-a): subnet, 97 of 100 used (97%).", "high"));
        for used in [93.0, 96.0] {
            assert!(cycle(&db, read(vec![subnet(used)], true)).await.is_empty());
        }
        // What could not be read proves nothing.
        cycle(&db, read(vec![], false)).await;
        assert_eq!(states(&db).await, [["Almost used up: snet-a", "high", "open"]]);
        cycle(&db, read(vec![subnet(40.0)], true)).await;
        assert_eq!(states(&db).await[0][2], "resolved");
        // The network was deleted.
        assert_eq!(cycle(&db, read(vec![subnet(90.0)], true)).await.len(), 1);
        cycle(&db, CapacityRead { known: BTreeSet::new(), ..read(vec![], false) }).await;
        assert_eq!(states(&db).await[0][2], "resolved");
    })
    .await;
}

/// Reads numbers only, stores nothing and sends nothing.
/// `FDAI_RUNTIME_LOCAL_AZURE_CLI=1 FDAI_SHIELD_REAL_SUBSCRIPTION=<ids> cargo test ... -- --ignored real_subscription_capacity --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "reads a real Azure subscription with the credential of this computer"]
async fn real_subscription_capacity_is_read_completely() {
    // CI runs every ignored test with a database only.
    let Ok(subs) = std::env::var("FDAI_SHIELD_REAL_SUBSCRIPTION") else { return };
    let token = crate::observation_campaign_collectors::acquire_arm_token().await.expect("token");
    for sub in subs.split(',') {
        let read = read_subscription(sub, &[], &[QUOTA, SUBNET, PORTS, APPS, MODELS], &token).await.expect("read");
        println!("{} lists, {} read, complete: {:?}", read.known.len(), read.read.len(), read.complete);
        for one in &read.uses {
            let used = !matches!(one.measure, Measure::Share { used, .. } if used == 0.0) || one.what != QUOTA;
            if used {
                println!("{:?} {} {} ({}): {}", severity(one, None).map(AlertSeverity::as_str), one.what, one.name, one.place, measured(one.measure));
            }
        }
        assert_eq!(read.known, read.read);
        assert_eq!(read.complete.len(), 5);
    }
}
