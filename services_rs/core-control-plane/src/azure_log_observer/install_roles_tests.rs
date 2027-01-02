// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::super::activity_alerts::plan;
use super::super::activity_window::{scope_of, Window};
use super::super::{parse_activity_log_events, ActivityLogOutcome};
use super::*;
use crate::operational_alert_dispatcher::alert_mutes::ActiveMutes;
use fdai_http_runtime::serde_json::json;

pub(in crate::azure_log_observer) const SUB: &str = "00000000-0000-0000-0000-0000000000aa";
pub(in crate::azure_log_observer) const INSTALLER: &str = "00000000-0000-0000-0000-0000000000a1";
pub(in crate::azure_log_observer) const AGENT_ID: &str = "00000000-0000-0000-0000-0000000000c4";
const CONSOLE: &str = "00000000-0000-0000-0000-0000000000c1";
pub(in crate::azure_log_observer) const CORE: &str = "00000000-0000-0000-0000-0000000000c2";
pub(in crate::azure_log_observer) const STRANGER: &str = "00000000-0000-0000-0000-0000000000e1";
const PULL: &str = "7f951dda-4ed3-4680-a7ca-43fe172d538d";
pub(in crate::azure_log_observer) const READER: &str = "acdd72a7-3385-48ef-bd42-f606fba81ae7";
const OWNER: &str = "8e3af657-a8ff-443c-a75c-2fe8c4bcb635";
const REGISTRY: &str = "/resourceGroups/rg-fdai/providers/Microsoft.ContainerRegistry/registries/acrfdai";

/// One role assignment, as the Activity Log records it.
#[derive(Clone)]
pub(in crate::azure_log_observer) struct Grant {
    id: usize,
    by: &'static str,
    account: &'static str,
    role: &'static str,
    /// Below the subscription.
    place: String,
    /// After ten o'clock. The database was set up in minute 20.
    pub(in crate::azure_log_observer) minute: usize,
    /// Replaces the request.
    request: Option<String>,
    correlation: String,
}

pub(in crate::azure_log_observer) fn grant(id: usize, account: &'static str, role: &'static str, place: &str) -> Grant {
    Grant { id, by: INSTALLER, account, role, place: place.into(), minute: 10, request: None, correlation: format!("c{id}") }
}

impl Grant {
    pub(in crate::azure_log_observer) fn records(&self) -> Vec<Value> {
        let request = self.request.clone().unwrap_or_else(|| {
            json!({ "properties": { "principalId": self.account, "principalType": "ServicePrincipal",
                "roleDefinitionId": format!("/subscriptions/{SUB}/providers/Microsoft.Authorization/roleDefinitions/{}", self.role) } })
            .to_string()
        });
        vec![self.record("write", "Started", 1, json!({ "requestbody": request })), self.record("write", "Succeeded", 3, json!({}))]
    }

    fn record(&self, verb: &str, status: &str, second: usize, properties: Value) -> Value {
        json!({
            "eventDataId": format!("e{}-{verb}-{status}-{}-{second}", self.id, self.minute), "correlationId": self.correlation,
            "operationName": { "value": format!("Microsoft.Authorization/roleAssignments/{verb}") },
            "status": { "value": status }, "level": "Informational", "caller": "installer@example.com",
            "claims": { "http://schemas.microsoft.com/identity/claims/objectidentifier": self.by },
            "eventTimestamp": format!("2026-12-30T{:02}:{:02}:{second:02}Z", 10 + self.minute / 60, self.minute % 60),
            "resourceType": { "value": "Microsoft.Authorization/roleAssignments" },
            "resourceId": format!("/subscriptions/{SUB}{}/providers/Microsoft.Authorization/roleAssignments/00000000-0000-0000-0000-{:012}", self.place, self.id),
            "properties": properties
        })
    }
}

fn accounts() -> String {
    format!("installer={INSTALLER},console={CONSOLE},core={CORE},agent={AGENT_ID}")
}

pub(in crate::azure_log_observer) fn installation() -> Installation {
    let since = parse_iso8601_utc_ms("2026-12-30T10:20:00Z").unwrap_or_default();
    Installation::read(&accounts(), SUB, "rg-fdai", since).unwrap_or_else(|| Installation {
        installer: String::new(),
        accounts: BTreeMap::new(),
        group: String::new(),
        database_since_ms: 0,
        declared: Vec::new(),
        core_app: None,
        license_accepted_ms: None,
    })
}

pub(in crate::azure_log_observer) fn licensed(core_app: &str, accepted_ms: Option<i64>) -> Installation {
    Installation { core_app: Some(core_app.to_string()), license_accepted_ms: accepted_ms, ..installation() }
}

fn read(records: &[Value]) -> ActivityLogOutcome {
    let mut events = parse_activity_log_events(&json!({ "value": records }), SUB, false);
    events.sort_by_cached_key(|event| parse_iso8601_utc_ms(&event.timestamp));
    installation().mark(&mut events);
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

/// How many assignments became part of the low alert, and how many are told as critical.
fn told(records: &[Value]) -> (usize, usize) {
    let alerts = plan(&read(records), &ActiveMutes::default());
    (alerts.installed.len(), alerts.threats.len())
}

#[test]
fn the_roles_of_the_installation_become_one_alert_and_any_other_role_stays_critical() {
    let own = [grant(1, CONSOLE, PULL, REGISTRY), grant(2, CORE, PULL, REGISTRY), grant(3, CORE, READER, "")];
    let mut records: Vec<Value> = own.iter().flat_map(Grant::records).collect();
    assert_eq!(told(&records), (3, 0));
    records.extend(grant(4, STRANGER, READER, "").records());
    assert_eq!(told(&records), (3, 1));
}

#[test]
fn whatever_differs_from_the_installation_stays_critical() {
    let good = grant(1, CORE, READER, "");
    assert_eq!(told(&good.records()), (1, 0));
    let with = |change: &dyn Fn(&mut Grant)| {
        let mut bad = good.clone();
        change(&mut bad);
        bad
    };
    let elsewhere = REGISTRY.replace("rg-fdai", "rg-shop");
    let own_id = format!("/subscriptions/{SUB}/providers/Microsoft.Authorization/roleDefinitions/{READER}");
    let plain = format!(r#"{{"properties":{{"principalId":"{CORE}","roleDefinitionId":"{own_id}"}}}}"#);
    assert_eq!(told(&with(&|g| g.request = Some(plain.clone())).records()), (1, 0), "the form of these requests is accepted");
    let cases: Vec<(&str, Grant)> = vec![
        ("another person", with(&|g| g.by = STRANGER)),
        ("no person", with(&|g| g.by = "")),
        ("another account", with(&|g| g.account = STRANGER)),
        ("the installer gives itself a role", with(&|g| g.account = INSTALLER)),
        ("a stronger role", with(&|g| g.role = OWNER)),
        ("a role of another part of FDAI", with(&|g| g.account = CONSOLE)),
        ("the management group", with(&|g| g.place = "/../managementGroups/mg".into())),
        ("a registry of somebody else", with(&|g| (g.role, g.place) = (PULL, elsewhere.clone()))),
        ("the whole group instead of the registry", with(&|g| (g.role, g.place) = (PULL, "/resourceGroups/rg-fdai".into()))),
        ("a group with a similar name", with(&|g| (g.role, g.place) = (PULL, REGISTRY.replace("rg-fdai", "rg-fdai2")))),
        ("long after the installation", with(&|g| g.minute = 81)),
        ("no request", with(&|g| g.request = Some(String::new()))),
        ("a condition", with(&|g| g.request = Some(plain.replace("}}", r#","condition":"x"}}"#)))),
        ("the account twice", with(&|g| g.request = Some(plain.replace("{\"principalId\"", &format!("{{\"principalId\":\"{STRANGER}\",\"principalId\""))))),
        ("the account in two spellings", with(&|g| g.request = Some(plain.replace("{\"principalId\"", &format!("{{\"PrincipalId\":\"{STRANGER}\",\"principalId\""))))),
        ("an escaped key", with(&|g| g.request = Some(plain.replace("{\"principalId\"", &format!("{{\"principal\\u0049d\":\"{STRANGER}\",\"principalId\""))))),
        ("an unknown place of the role", with(&|g| g.request = Some(plain.replace(&own_id, &format!("/x/{own_id}"))))),
    ];
    for (what, bad) in cases {
        assert_eq!(told(&bad.records()), (0, 1), "{what}");
    }
}

#[test]
fn an_assignment_that_was_made_twice_or_deleted_proves_nothing() {
    let good = grant(1, CORE, READER, "");
    let evil = Grant { account: STRANGER, minute: 11, ..good.clone() };
    let gone = good.record("delete", "Succeeded", 30, json!({}));

    // Under one ID and one correlation: first the stranger, then a deletion, then what FDAI needs.
    let swapped: Vec<Value> = evil.records().into_iter().chain([gone.clone()]).chain(good.records()).collect();
    let alerts = plan(&read(&swapped), &ActiveMutes::default());
    assert!(alerts.installed.is_empty() && !alerts.threats.is_empty());
    let deleted: Vec<Value> = good.records().into_iter().chain([gone]).collect();
    assert!(plan(&read(&deleted), &ActiveMutes::default()).installed.is_empty());

    // Only the two ends, or an end without its own start.
    let ends = [good.record("write", "Succeeded", 3, json!({})), evil.record("write", "Succeeded", 3, json!({}))];
    assert_eq!(told(&ends).0, 0);
    let late_end = [good.records()[0].clone(), evil.record("write", "Succeeded", 30, json!({}))];
    assert_eq!(told(&late_end).0, 0);
}

#[test]
fn a_confirmed_role_is_told_once_and_never_covers_a_later_act() {
    let good = grant(1, CORE, READER, "");
    let mut first = read(&good.records());
    let raised = plan(&first, &ActiveMutes::default()).raised;
    let known: BTreeMap<String, i64> = raised.iter().map(|one| (one.key.clone(), one.at_ms)).collect();
    let remember = |read: &mut ActivityLogOutcome| {
        read.windows.by_scope.insert(scope_of(SUB), Window { alerted: known.clone(), ..Window::default() });
    };
    remember(&mut first);
    assert!(plan(&first, &ActiveMutes::default()).raised.is_empty());

    // The start is no longer part of the next read.
    let mut next = read(&good.records()[1..]);
    remember(&mut next);
    assert!(plan(&next, &ActiveMutes::default()).raised.is_empty());

    // The same correlation and assignment ID, but another act.
    let mut later = read(&Grant { account: STRANGER, minute: 40, ..good }.records());
    remember(&mut later);
    assert_eq!(plan(&later, &ActiveMutes::default()).threats.len(), 1);
}

#[test]
fn no_role_in_the_list_can_give_roles_or_reaches_beyond_reading_outside_the_own_group() {
    // Owner, User Access Administrator, Role Based Access Control Administrator, Contributor.
    let strong = [OWNER, "18d7d88d-d35e-4fb5-a5c3-7773c20a72d9", "f58310d9-a9f6-439a-9e8d-f62e7b41a168", "b24988ac-6180-42a0-ab88-20f7382dd24c"];
    for (id, name, _, place) in ROLES {
        assert!(is_object_id(id) && !strong.contains(id), "{name}");
        assert!(*place != Place::Watched || name.ends_with("Reader"), "{name}");
    }
}

#[test]
fn an_incomplete_setting_is_not_used() {
    let read = |text: &str, sub: &str, group: &str| Installation::read(text, sub, group, 0).is_some();
    assert!(read(&accounts(), SUB, "rg-fdai"));
    for (text, sub, group) in [
        ("", SUB, "rg-fdai"),
        (&accounts(), "", "rg-fdai"),
        (&accounts(), SUB, ""),
        (&accounts(), SUB, "rg/x"),
        (&format!("console={CONSOLE}"), SUB, "rg-fdai"),
        (&format!("installer={INSTALLER}"), SUB, "rg-fdai"),
        (&format!("installer={INSTALLER},friend={CONSOLE}"), SUB, "rg-fdai"),
        (&format!("installer={INSTALLER},console=x"), SUB, "rg-fdai"),
        (&format!("installer={INSTALLER},console={INSTALLER}"), SUB, "rg-fdai"),
    ] {
        assert!(!read(text, sub, group), "{text}");
    }
}

#[tokio::test]
#[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
#[allow(clippy::expect_used)]
async fn one_low_alert_is_stored_and_the_start_of_the_database_is_read() {
    crate::test_database::with_test_database(|db| async move {
        let mut client = PgWireClient::connect(&db.cfg).await.expect("connection");
        db.query("DROP TABLE IF EXISTS public.fdai_schema_migrations").await;
        assert_eq!(database_since(&mut client).await, None);
        db.query("CREATE TABLE public.fdai_schema_migrations (name text PRIMARY KEY, applied_at timestamptz NOT NULL)").await;
        assert_eq!(database_since(&mut client).await, None, "no step is no time");
        db.query("INSERT INTO public.fdai_schema_migrations VALUES ('a', '2026-12-30T10:20:00Z'), ('b', '2026-12-31T10:20:00Z')").await;
        assert_eq!(database_since(&mut client).await, parse_iso8601_utc_ms("2026-12-30T10:20:00Z"));

        db.query("DROP TABLE IF EXISTS licensing_accepted_carrier").await;
        assert_eq!(license_accepted(&mut client).await, None, "an older database");
        db.query(include_str!("../../../../migrations/0009_licensing_accepted_carrier.sql").split("REVOKE").next().unwrap_or_default()).await;
        assert_eq!(license_accepted(&mut client).await, None, "no license yet");
        db.query("INSERT INTO licensing_accepted_carrier (installation_binding, deployment_binding, carrier, carrier_digest, accepted_at)
            VALUES (repeat('a', 64), repeat('b', 64), 'x', encode(sha256('x'), 'hex'), '2026-12-31T10:20:00Z')").await;
        assert_eq!(license_accepted(&mut client).await, parse_iso8601_utc_ms("2026-12-31T10:20:00Z"));

        let own = [grant(1, CONSOLE, PULL, REGISTRY), grant(2, CORE, PULL, REGISTRY), grant(3, CORE, READER, "")];
        let read = read(&own.iter().flat_map(Grant::records).collect::<Vec<_>>());
        let alerts = plan(&read, &ActiveMutes::default());
        let mut left = Left::default();
        record(&mut client, &read.events, &alerts.installed, &mut left).await;
        assert!(left.unrecorded.is_empty());
        let found = db
            .scalar("SELECT string_agg(concat_ws('|', value->>'category', lower(value->>'severity'), value->>'state', substring(value->>'observation' from '\\[roles.*')), ' ') \
                     FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'")
            .await;
        assert_eq!(found, "fdai_installation_roles|low|open|[roles_given=3; roles=AcrPull:2,Reader:1]");
    })
    .await;
}
