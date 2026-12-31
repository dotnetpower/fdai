// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

#![allow(clippy::expect_used)]

use super::super::activity_alerts::plan;
use super::super::activity_window::Window;
use super::super::{parse_activity_log_events, ActivityLogOutcome};
use super::*;
use crate::mandatory_monitoring_observer::collectors::format_iso_utc;
use crate::operational_alert_dispatcher::alert_mutes::ActiveMutes;
use crate::test_database::{with_test_database, TestDatabase};
use fdai_domain_core::other_installation::CONFIRMED_SECS;

const SUB: &str = "00000000-0000-0000-0000-0000000000bb";
const WHO: &str = "00000000-0000-0000-0000-0000000000a7";
const ELSE: &str = "00000000-0000-0000-0000-0000000000e7";
const APP: &str = "00000000-0000-0000-0000-0000000000c7";
const PULL: &str = "7f951dda-4ed3-4680-a7ca-43fe172d538d";
const SECRETS: &str = "4633458b-17de-408a-b874-0445c86b69e6";
const READER: &str = "acdd72a7-3385-48ef-bd42-f606fba81ae7";
const OWNER: &str = "8e3af657-a8ff-443c-a75c-2fe8c4bcb635";
const RG: &str = "/resourceGroups/rg-two";
const REGISTRY: &str = "/resourceGroups/rg-two/providers/Microsoft.ContainerRegistry/registries/acrtwo";
const SECRET: &str = "/resourceGroups/rg-two/providers/Microsoft.KeyVault/vaults/kv-two/secrets/one";
const MINUTE: i64 = 60_000;
const GROUP_WRITE: &str = "Microsoft.Resources/subscriptions/resourceGroups/write";
const IDENTITY: &str = "Microsoft.ManagedIdentity/userAssignedIdentities";

/// The installation began a quarter of an hour ago.
fn start() -> i64 {
    now_ms() / 1_000 * 1_000 - 15 * MINUTE
}

/// One record: `second` counts from the start.
fn record(operation: &str, place: &str, by: &str, second: i64, status: &str, more: Value) -> Value {
    let mut item = json!({
        "eventDataId": format!("{operation}{place}{by}{second}{status}"), "correlationId": format!("{operation}{place}{by}"),
        "operationName": { "value": operation }, "status": { "value": status }, "level": "Informational",
        "caller": format!("{}@example.com", if by == WHO { "installer" } else { "other" }),
        "claims": { "http://schemas.microsoft.com/identity/claims/objectidentifier": by },
        "eventTimestamp": format_iso_utc(start() + second * 1_000),
        "resourceType": { "value": operation.rsplit_once('/').map_or("", |(kind, _)| kind) },
        "resourceId": format!("/subscriptions/{SUB}{place}"),
    });
    for (key, value) in more.as_object().into_iter().flatten() {
        item[key] = value.clone();
    }
    item
}

fn created(operation: &str, place: &str, by: &str, second: i64) -> Value {
    record(operation, place, by, second, "Succeeded", json!({ "subStatus": { "value": "Created" } }))
}

fn both(operation: &str, place: &str, by: &str, second: i64) -> Vec<Value> {
    vec![record(operation, place, by, second, "Started", json!({})), record(operation, place, by, second + 5, "Succeeded", json!({}))]
}

fn grant(id: usize, role: &str, place: &str, by: &str, kind: &str) -> Vec<Value> {
    let place = format!("{place}/providers/Microsoft.Authorization/roleAssignments/00000000-0000-0000-0000-{id:012}");
    let request = json!({ "properties": { "principalId": APP, "principalType": kind,
        "roleDefinitionId": format!("/subscriptions/{SUB}/providers/Microsoft.Authorization/roleDefinitions/{role}") } });
    let mut records = both("Microsoft.Authorization/roleAssignments/write", &place, by, 300 + id as i64 * 10);
    records[0]["properties"] = json!({ "requestbody": request.to_string() });
    records
}

/// The new group and the three identities, as the installer makes them.
fn beginning(by: &str) -> Vec<Value> {
    let names = ["id-fdai-console-krc", "id-fdai-operator-api-krc", "id-fdai-core-observer-krc"];
    let identities = names.iter().zip(100..).map(|(name, at)| created(&format!("{IDENTITY}/write"), &format!("{RG}/providers/{IDENTITY}/{name}"), by, at));
    std::iter::once(created(GROUP_WRITE, RG, by, 0)).chain(identities).collect()
}

fn read(records: &[Value]) -> ActivityLogOutcome {
    let mut events = parse_activity_log_events(&json!({ "value": records }), SUB, false);
    events.sort_by_cached_key(|event| parse_iso8601_utc_ms(&event.timestamp));
    let mut read = ActivityLogOutcome {
        subscription_id: SUB.into(),
        status: "healthy".into(),
        coverage: "ready".into(),
        freshness: "fresh".into(),
        duration_ms: 1,
        events,
        error: None,
        windows: Default::default(),
    };
    read.windows.by_scope.insert(scope_of(SUB), Window::default());
    read
}

/// How many acts share the alert, and how many have a critical one of their own.
fn told(records: &[Value]) -> (usize, usize) {
    let mut read = read(records);
    let mut known = BTreeMap::new();
    learn(&mut known, &mut read.events.iter().filter_map(|event| event.setup.as_deref()).collect::<Vec<_>>());
    mark(&known.into_values().collect::<Vec<_>>(), &mut read.events);
    let alerts = plan(&read, &ActiveMutes::default());
    (alerts.installed.len(), alerts.threats.len())
}

fn with(extra: Vec<Value>) -> (usize, usize) {
    told(&[beginning(WHO), extra].concat())
}

#[test]
fn only_known_roles_in_the_own_new_group_share_the_alert() {
    let app = "ServicePrincipal";
    assert_eq!(with([grant(1, PULL, REGISTRY, WHO, app), grant(2, SECRETS, SECRET, WHO, app)].concat()), (2, 0));
    for (what, records) in [
        ("another role", grant(1, OWNER, RG, WHO, app)),
        ("the whole subscription", grant(1, READER, "", WHO, app)),
        ("another group", grant(1, SECRETS, "/resourceGroups/rg-shop/providers/Microsoft.KeyVault/vaults/kv-shop/secrets/one", WHO, app)),
        ("a group with a longer name", grant(1, PULL, &REGISTRY.replace("rg-two", "rg-two-shop"), WHO, app)),
        ("another account", grant(1, PULL, REGISTRY, ELSE, app)),
        ("a person", grant(1, PULL, REGISTRY, WHO, "User")),
        ("a known role in the wrong place", grant(1, SECRETS, REGISTRY, WHO, app)),
    ] {
        assert_eq!(with(records), (0, 1), "{what}");
    }
}

#[test]
fn without_a_new_group_and_the_identities_of_fdai_every_role_stays_critical() {
    let role = grant(1, PULL, REGISTRY, WHO, "ServicePrincipal");
    let good = beginning(WHO);
    let told_after = |begin: Vec<Value>| told(&[begin, role.clone()].concat());
    assert_eq!(told_after(good.clone()), (1, 0));
    assert_eq!(told_after(good[1..].to_vec()), (0, 1), "the group was there before");
    assert_eq!(told_after(good[..3].to_vec()), (0, 1), "an identity is missing");
    let mut again = good.clone();
    again[0]["subStatus"]["value"] = json!("OK");
    assert_eq!(told_after(again), (0, 1), "the group was only changed");
    let mut early = good.clone();
    early[0] = created(GROUP_WRITE, RG, WHO, -4 * 60 * 60);
    assert_eq!(told_after(early), (0, 1), "the group is hours old");
    let mut two = good.clone();
    two[2] = created(&format!("{IDENTITY}/write"), &format!("{RG}/providers/{IDENTITY}/id-fdai-core-krc"), ELSE, 101);
    assert_eq!(told_after(two), (0, 1), "two accounts");

    let moved = both(MOVE, "/resourceGroups/rg-shop", ELSE, 200);
    assert_eq!(told_after([good.clone(), moved].concat()), (0, 1), "something older may be in it");
    let gone = both("Microsoft.Resources/subscriptions/resourceGroups/delete", RG, WHO, 200);
    assert_eq!(told_after([good.clone(), gone].concat()), (0, 1), "the group is gone");
    let taken = created(GROUP_WRITE, RG, ELSE, 250);
    assert_eq!(told_after([good, vec![taken]].concat()), (0, 1), "somebody else made it again");
}

#[test]
fn of_a_network_connection_only_the_end_in_the_group_shares_the_alert() {
    let peering = |group: &str| format!("/resourceGroups/{group}/providers/Microsoft.Network/virtualNetworks/vnet/virtualNetworkPeerings/p");
    let operation = "Microsoft.Network/virtualNetworks/virtualNetworkPeerings/write";
    let ends = [both(operation, &peering("rg-two"), WHO, 200), both(operation, &peering("rg-hub"), WHO, 210)].concat();
    assert_eq!(with(ends), (1, 1));
    let model = format!("{RG}/providers/Microsoft.CognitiveServices/accounts/oai/deployments/one");
    let deploy = "Microsoft.CognitiveServices/accounts/deployments/write";
    assert_eq!(with(both(deploy, &model, WHO, 200)), (1, 0));
    assert_eq!(with(both(deploy, &model, ELSE, 200)), (0, 1));
}

#[test]
fn the_resources_and_app_settings_of_the_installation_share_the_alert() {
    let marked = |operation: &str, place: &str, by: &str, second: i64| {
        let mut read = read(&[beginning(WHO), both(operation, place, by, second)].concat());
        let mut known = BTreeMap::new();
        learn(&mut known, &mut read.events.iter().filter_map(|event| event.setup.as_deref()).collect::<Vec<_>>());
        mark(&known.into_values().collect::<Vec<_>>(), &mut read.events);
        read.events.iter().any(|event| event.install.as_ref().is_some_and(|record| record.other.is_some()))
    };
    for (kind, verb) in [
        ("Microsoft.KeyVault/vaults", "write"),
        ("Microsoft.Storage/storageAccounts", "write"),
        ("Microsoft.Network/networkSecurityGroups", "write"),
        ("Microsoft.DBforPostgreSQL/flexibleServers", "write"),
        ("Microsoft.App/containerApps", "listSecrets/action"),
    ] {
        let (operation, place) = (format!("{kind}/{verb}"), format!("{RG}/providers/{kind}/one"));
        assert!(marked(&operation, &place, WHO, 200), "{kind}");
        assert!(!marked(&operation, &place, ELSE, 200), "{kind}: another account");
        assert!(!marked(&operation, &place.replace("rg-two", "rg-shop"), WHO, 200), "{kind}: another group");
        assert!(!marked(&operation, &place, WHO, 4 * 60 * 60), "{kind}: hours later");
    }
}

async fn cycle(db: &TestDatabase, records: &[Value]) -> (usize, usize) {
    let mut read = read(records);
    recognize(&db.dsn, &mut read.events).await;
    let alerts = plan(&read, &ActiveMutes::default());
    let mut client = PgWireClient::connect(&db.cfg).await.expect("connection");
    let mut left = Left::default();
    super::record(&mut client, &read.events, &alerts.installed, &mut left).await;
    assert!(left.unrecorded.is_empty());
    (alerts.installed.len(), alerts.threats.len())
}

async fn alerts(db: &TestDatabase) -> String {
    db.scalar(&format!(
        "SELECT coalesce(string_agg(concat_ws(' ', lower(value->>'severity'), value->>'state', substring(value->>'observation' from 'confirmed=.*')), ' + ' ORDER BY value->>'detected_at'), '') \
         FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND value->>'category' = '{ALERT_KIND}'"
    ))
    .await
}

async fn confirmed(db: &TestDatabase, ended: Value) {
    let group = format!("/subscriptions/{SUB}/resourcegroups/rg-two");
    let from = now_ms() / 1_000 - 5;
    let row = json!({ "by": WHO, "group": group, "from": from, "until": from + CONFIRMED_SECS, "ended_at": ended });
    db.query(&format!(
        "INSERT INTO state_kv (key, value) VALUES ('{CONFIRMED_KEY_PREFIX}{}', '{row}'::jsonb) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value",
        installation_id(WHO, &group)
    ))
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn one_critical_alert_grows_until_an_owner_confirms_and_is_critical_again_after_that_ends() {
    with_test_database(|db| async move {
        let app = "ServicePrincipal";
        assert_eq!(cycle(&db, &beginning(WHO)).await, (0, 0));
        // The next reads no longer have the beginning.
        assert_eq!(cycle(&db, &grant(1, PULL, REGISTRY, WHO, app)).await, (1, 0));
        assert_eq!(alerts(&db).await, "critical open confirmed=no; roles=AcrPull:1; acts=]");
        let more = [grant(1, PULL, REGISTRY, WHO, app), grant(2, SECRETS, SECRET, WHO, app), grant(3, READER, "", WHO, app)].concat();
        assert_eq!(cycle(&db, &more).await, (2, 1), "the role on the subscription is told by itself");
        assert_eq!(alerts(&db).await, "critical open confirmed=no; roles=AcrPull:1,Key Vault Secrets User:1; acts=]");

        db.query("UPDATE state_kv SET value = value || '{\"state\": \"acknowledged\"}' WHERE key LIKE 'runtime:operational-alert:%'").await;
        cycle(&db, &grant(1, PULL, REGISTRY, WHO, app)).await;
        assert!(alerts(&db).await.starts_with("critical acknowledged"), "nothing new");
        cycle(&db, &grant(4, PULL, REGISTRY, WHO, app)).await;
        assert!(alerts(&db).await.starts_with("critical open"), "a check is no confirmation");

        confirmed(&db, Value::Null).await;
        cycle(&db, &grant(5, PULL, REGISTRY, WHO, app)).await;
        assert_eq!(alerts(&db).await, "low open confirmed=yes; roles=AcrPull:3,Key Vault Secrets User:1; acts=]");
        assert_eq!(cycle(&db, &grant(6, OWNER, RG, WHO, app)).await, (0, 1), "a confirmation covers no other role");

        confirmed(&db, json!(now_ms() / 1_000)).await;
        cycle(&db, &grant(7, PULL, REGISTRY, WHO, app)).await;
        assert!(alerts(&db).await.starts_with("critical open confirmed=no; roles=AcrPull:4"));
    })
    .await;
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
async fn a_new_group_that_never_becomes_an_installation_is_forgotten() {
    with_test_database(|db| async move {
        cycle(&db, &[created(GROUP_WRITE, "/resourceGroups/rg-shop", ELSE, -7 * 60 * 60)]).await;
        cycle(&db, &[created(GROUP_WRITE, "/resourceGroups/rg-new", ELSE, 0)]).await;
        let groups = format!("SELECT string_agg(split_part(value->>'group', '/', 5), ' ') FROM state_kv WHERE key LIKE '{INSTALLATION_KEY_PREFIX}%'");
        assert_eq!(db.scalar(&groups).await, "rg-new");
    })
    .await;
}
