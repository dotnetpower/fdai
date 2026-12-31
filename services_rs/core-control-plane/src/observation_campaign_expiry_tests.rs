// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::operational_alert_dispatcher::forget_sent_alert;
use crate::standing_alerts::chat_signals;
use crate::test_database::{with_test_database, TestDatabase};

const NOW: i64 = 1_798_707_600; // 2026-12-31T09:00:00Z
const VAULT: &str = "/subscriptions/sub-a/resourceGroups/rg-a/providers/Microsoft.KeyVault/vaults/kv-a";

fn ending(name: &str, days: i64, life: Option<i64>) -> Ending {
    let ends = NOW + days * DAY;
    Ending { holder: VAULT.into(), what: "secret", name: name.into(), ends, starts: life.map(|life| ends - life * DAY) }
}

fn entry(name: &str, content: &str, days: i64, enabled: bool) -> Value {
    json!({"name": name, "properties": {"contentType": content, "attributes": {"enabled": enabled, "created": NOW - 300 * DAY, "exp": NOW + days * DAY}}})
}

#[test]
fn people_hear_about_it_when_30_days_and_7_days_are_left_and_when_it_ended() {
    let at = |days, life| stage(&ending("a", days, life), NOW);
    assert_eq!([31, 30, 8, 7, 1, 0, -29, -30].map(|days| at(days, Some(365))),
        [None, Some(Stage::First), Some(Stage::First), Some(Stage::Last), Some(Stage::Last), Some(Stage::Ended), Some(Stage::Ended), Some(Stage::Old)]);
    assert_eq!(at(30, None), Some(Stage::First), "without a start");
    // Renewed automatically at a fifth of 90 days, which is 18 days before the end.
    assert_eq!([18, 15, 8, 7].map(|days| at(days, Some(90))), [None, Some(Stage::First), Some(Stage::First), Some(Stage::Last)]);
    assert_eq!([2, 1].map(|days| at(days, Some(7))), [None, Some(Stage::First)]);
}

#[test]
fn a_certificate_in_a_vault_is_one_thing_and_what_is_off_counts_for_nothing() {
    let secrets = [entry("web", "application/x-pkcs12", 5, true), entry("db", "", 5, true), entry("old", "", 5, false),
        json!({"name": "forever", "properties": {"attributes": {"enabled": true}}})];
    let keys = [entry("web", "", 5, true), entry("old", "", 5, true), entry("sign", "", 5, true)];
    let found = of_vault(VAULT, &secrets, &keys);
    assert_eq!(found.iter().map(|one| (one.what, one.name.as_str())).collect::<Vec<_>>(), [("certificate", "web"), ("secret", "db"), ("key", "sign")]);
}

#[test]
fn only_the_newest_certificate_of_a_name_counts_and_azure_renews_its_own() {
    let certificate = |name: &str, group: &str, subject: &str, ends: &str| {
        json!({"id": format!("/subscriptions/sub-a/resourceGroups/{group}/providers/Microsoft.Web/certificates/{name}"),
            "type": "microsoft.web/certificates", "name": name, "resourceGroup": group, "subject": subject, "ends": ends, "starts": ""})
    };
    let host = |name: &str, source: &str| json!({"hostName": name, "certificateSource": source, "certificate": {"expiry": "2027-01-05T00:00:00+00:00"}});
    let rows = [
        certificate("shop-2025", "rg-a", "shop.example.com", "2027-01-02T00:00:00Z"),
        certificate("shop-2026", "rg-a", "Shop.example.com", "2027-12-02T00:00:00.000Z"),
        certificate("shop-other", "rg-b", "shop.example.com", "2027-01-02T00:00:00"),
        certificate("no-date", "rg-b", "x.example.com", ""),
        json!({"id": "/subscriptions/sub-a/resourceGroups/rg-a/providers/Microsoft.ApiManagement/service/apim-a", "type": "microsoft.apimanagement/service",
            "name": "apim-a", "resourceGroup": "rg-a", "ends": "", "hosts": [host("api.example.com", "KeyVault"), host("apim-a.azure-api.net", "BuiltIn")]}),
    ];
    let names = |rows: &[Value]| certificates(rows).into_iter().map(|one| one.name).collect::<Vec<_>>();
    assert_eq!(names(&rows), ["shop-2026", "shop-other", "api.example.com"]);
    assert_eq!(certificates(&rows)[1].ends, certificates(&rows[..1])[0].ends);
    assert_eq!(names(&in_scope(rows.to_vec(), &[String::from("RG-B")])), ["shop-other"]);
}

fn read(endings: Vec<Ending>) -> ExpiryRead {
    ExpiryRead { subscription_id: "sub-a".into(), endings, certificates_complete: true, vaults_complete: true, unread_lists: BTreeSet::new() }
}

async fn cycle(db: &TestDatabase, read: ExpiryRead, day: i64) -> Vec<Sent> {
    let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
    // A restart between the cycles must not repeat a message.
    for one in &read.endings {
        let item = standing_of(&scope_of("sub-a"), one, Stage::First, "");
        forget_sent_alert(&item.event, &item.part);
    }
    let now = NOW + day * DAY;
    apply_expiry(&mut client, &[read], now, &fdai_http_runtime::format_utc_rfc3339(now.unsigned_abs())).await.expect("cycle")
}

async fn states(db: &TestDatabase) -> Vec<String> {
    let sql = "SELECT concat_ws(' ', value->>'vector', value->>'severity', value->>'state') FROM state_kv \
               WHERE key LIKE 'runtime:operational-alert:%' ORDER BY 1";
    db.query(sql).await.into_iter().filter_map(|row| row.into_iter().next()).collect()
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn each_end_is_told_three_times_and_a_renewal_ends_the_alert() {
    with_test_database(|db| async move {
        let secret = || ending("db-password", 30, Some(365));
        let told = |sent: Vec<Sent>| sent.into_iter().map(|one| (one.event.title, one.event.severity.as_str().to_string())).collect::<Vec<_>>();
        assert!(cycle(&db, read(vec![secret()]), -1).await.is_empty());
        assert_eq!(told(cycle(&db, read(vec![secret()]), 0).await), [(String::from("The secret ends soon: db-password"), String::from("medium"))]);
        assert!(cycle(&db, read(vec![secret()]), 10).await.is_empty());
        assert_eq!(told(cycle(&db, read(vec![secret()]), 23).await)[0].1, "high");
        assert!(cycle(&db, read(vec![secret()]), 29).await.is_empty());
        assert_eq!(told(cycle(&db, read(vec![secret()]), 30).await)[0].0, "The secret has ended: db-password");
        assert!(cycle(&db, read(vec![secret()]), 31).await.is_empty());
        // Nobody renewed it, so the alert stays, although nothing new is said.
        assert!(cycle(&db, read(vec![secret()]), 90).await.is_empty());
        assert_eq!(states(&db).await, ["The secret has ended: db-password high open"]);
        // What could not be read proves nothing.
        cycle(&db, ExpiryRead { unread_lists: [(SECRETS, VAULT.to_string())].into(), ..read(vec![]) }, 91).await;
        cycle(&db, ExpiryRead { vaults_complete: false, ..read(vec![]) }, 91).await;
        assert_eq!(states(&db).await, ["The secret has ended: db-password high open"]);
        cycle(&db, ExpiryRead { unread_lists: [(KEYS, VAULT.to_string())].into(), ..read(vec![ending("db-password", 460, Some(365))]) }, 92).await;
        assert_eq!(states(&db).await, ["The secret has ended: db-password high resolved"]);
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn what_ended_long_ago_starts_no_alert_and_several_share_a_message() {
    with_test_database(|db| async move {
        let site = Ending {
            holder: "/subscriptions/sub-a/resourceGroups/rg-web/providers/Microsoft.Web/certificates/shop".into(),
            what: "certificate", name: "shop".into(), ends: NOW - DAY, starts: None,
        };
        let sent = cycle(&db, read(vec![ending("old", -200, None), ending("api-key", 3, None), site]), 0).await;
        assert_eq!(sent.len(), 2);
        let signals = chat_signals(&sent, &BTreeMap::from([(scope_of("sub-a"), String::from("Example"))]), "next");
        assert_eq!(signals.len(), 1);
        assert_eq!(signals[0].body, "Subscription: Example\n- api-key (kv-a): secret, ends 2027-01-03T09:00:00Z\n- shop (rg-web): certificate, ended 2026-12-30T09:00:00Z");
        assert_eq!(sent[1].event.summary, "The certificate shop (rg-web) ended at 2026-12-30T09:00:00Z.");
    })
    .await;
}

/// Reads names and dates only, stores nothing and sends nothing.
/// `FDAI_RUNTIME_LOCAL_AZURE_CLI=1 FDAI_SHIELD_REAL_SUBSCRIPTION=<ids> cargo test ... -- --ignored real_subscription_end_dates --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "reads a real Azure subscription with the credential of this computer"]
async fn real_subscription_end_dates_are_read_completely() {
    // CI runs every ignored test with a database only.
    let Ok(subs) = std::env::var("FDAI_SHIELD_REAL_SUBSCRIPTION") else { return };
    let token = crate::observation_campaign_collectors::acquire_arm_token().await.expect("token");
    let now = fdai_contracts::digest::now_unix_secs_i64();
    for sub in subs.split(',') {
        let read = read_subscription(sub, &[], &token).await.expect("read");
        let told = read.endings.iter().filter(|one| matches!(stage(one, now), Some(stage) if stage != Stage::Old)).count();
        println!("{} end dates, {told} to tell, {} lists not read", read.endings.len(), read.unread_lists.len());
        for one in &read.endings {
            println!("{} {}: {:?}", one.what, one.name, stage(one, now));
        }
        assert!(read.certificates_complete && read.vaults_complete);
    }
}
