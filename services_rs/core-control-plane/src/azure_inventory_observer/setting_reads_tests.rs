// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use fdai_http_runtime::axum;
use std::sync::atomic::AtomicUsize;

const SUB: &str = "/subscriptions/sub-1";
const GROUP: &str = "/subscriptions/sub-1/resourceGroups/rg-1/providers";

/// Loopback Azure that answers by path and counts the calls it gets.
async fn azure(
    reply: impl Fn(&str, &str) -> Option<Value> + Clone + Send + Sync + 'static,
) -> (String, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("address"));
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&calls);
    let app = axum::Router::new().fallback(move |uri: axum::http::Uri, body: String| {
        counter.fetch_add(1, Ordering::SeqCst);
        let answer = reply(uri.path(), &body);
        async move {
            match answer {
                Some(answer) => (StatusCode::OK, answer.to_string()).into_response(),
                None => (StatusCode::NOT_FOUND, "{}").into_response(),
            }
        }
    });
    tokio::spawn(async move { axum::serve(listener, app).await });
    (base, calls)
}

fn row(id: &str, resource_type: &str) -> Value {
    json!({ "id": id, "type": resource_type, "properties": { "kept": 1 } })
}

async fn read(cache: &SettingReadCache, base: &str, rows: &mut [Value]) {
    read_changed(cache, base, &[], rows).await;
}

async fn read_changed(cache: &SettingReadCache, base: &str, changed: &[&str], rows: &mut [Value]) {
    let changed = changed.iter().map(|id| to_neutral_id(id)).collect();
    let subscriptions = [String::from("sub-1")];
    add_observed_settings(cache, base, "t", true, &subscriptions, &changed, &StoredSettings::new(), rows).await;
}

fn observed(row: &Value) -> &Value {
    &row["properties"][OBSERVED_SETTINGS_KEY]
}

#[tokio::test]
async fn settings_are_added_once_azure_answered_and_kept_until_they_are_due() {
    let (base, calls) = azure(|path, body| {
        let enabled = json!({ "properties": { "state": "Enabled" } });
        let disabled = json!({ "properties": { "state": "Disabled" } });
        Some(match path {
            p if p.ends_with("/st1/blobServices/default/providers/Microsoft.Insights/diagnosticSettings") => json!({ "value": [
                { "name": "to-law", "properties": { "workspaceId": "/w", "logs": [{ "enabled": true }] } },
                { "name": "off", "properties": { "workspaceId": "/w", "logs": [{ "enabled": false }] } },
                { "name": "metrics-only", "properties": { "workspaceId": "/w", "metrics": [{ "enabled": true }] } },
                { "name": "to-storage", "properties": { "storageAccountId": "/s", "logs": [{ "enabled": true }] } },
            ] }),
            p if p.ends_with("diagnosticSettings") => json!({ "value": [] }),
            p if p.ends_with("/st1/blobServices/default") => json!({ "properties": {
                "deleteRetentionPolicy": { "enabled": true, "days": 7 } } }),
            p if p.ends_with("/configurations/require_secure_transport") => {
                json!({ "properties": { "value": "OFF" } })
            }
            p if p.ends_with("/transparentDataEncryption/current") => enabled,
            p if p.ends_with("/databases/db1/auditingSettings/default") => disabled,
            p if p.ends_with("/servers/sql1/auditingSettings/default") => enabled,
            p if p.contains("Microsoft.ResourceGraph") && body.contains("RecoveryServicesResources") => {
                json!({ "data": [
                    { "id": "b1", "source": format!("{GROUP}/microsoft.compute/virtualmachines/vm1").to_lowercase(), "state": "Protected" },
                    { "id": "b2", "source": format!("{GROUP}/microsoft.compute/disks/stopped").to_lowercase(), "state": "ProtectionStopped" },
                ] })
            }
            p if p.contains("Microsoft.ResourceGraph") => json!({ "data": [
                { "id": format!("{GROUP}/Microsoft.Compute/disks/os1"), "managedBy": format!("{GROUP}/Microsoft.Compute/virtualMachines/vm1") },
                { "id": format!("{GROUP}/Microsoft.Compute/disks/stopped"), "managedBy": "" },
                { "id": format!("{GROUP}/Microsoft.Compute/disks/node"), "managedBy": format!("{GROUP}/Microsoft.Compute/virtualMachineScaleSets/np/virtualMachines/0") },
            ] }),
            // The vault listing and everything else fail.
            _ => return None,
        })
    })
    .await;
    let mut rows = vec![
        row(&format!("{GROUP}/Microsoft.Storage/storageAccounts/st1"), "microsoft.storage/storageaccounts"),
        row(&format!("{GROUP}/Microsoft.DBforPostgreSQL/flexibleServers/pg1"), "microsoft.dbforpostgresql/flexibleservers"),
        row(&format!("{GROUP}/Microsoft.Sql/servers/sql1/databases/db1"), "microsoft.sql/servers/databases"),
        row(&format!("{GROUP}/Microsoft.Sql/servers/sql1/databases/master"), "microsoft.sql/servers/databases"),
        row(&format!("{GROUP}/Microsoft.KeyVault/vaults/kv1"), "microsoft.keyvault/vaults"),
        row(&format!("{GROUP}/Microsoft.Compute/disks/os1"), "microsoft.compute/disks"),
        row(&format!("{GROUP}/Microsoft.Compute/disks/stopped"), "microsoft.compute/disks"),
        row(&format!("{GROUP}/Microsoft.Compute/disks/node"), "microsoft.compute/disks"),
        row(&format!("{GROUP}/Microsoft.Compute/virtualMachines/vm1"), "microsoft.compute/virtualmachines"),
        row(&format!("{GROUP}/Microsoft.Compute/virtualMachines/vm2"), "microsoft.compute/virtualmachines"),
        row(SUB, "microsoft.resources/subscriptions"),
    ];
    let collected = rows.clone();
    let cache = SettingReadCache::default();
    read(&cache, &base, &mut rows).await;

    let expected = [
        json!({ "diagnostic_settings": [{ "name": "to-law", "workspace": "w" }], "blob_soft_delete_enabled": true, "blob_soft_delete_days": 7, "blob_versioning_enabled": false }),
        json!({ "diagnostic_settings": [], "ssl_enforcement": "disabled" }),
        json!({ "diagnostic_settings": [], "tde_enabled": true, "audit_enabled": true }),
        Value::Null,
        // The secrets were not listed, so their age stays unknown.
        json!({ "diagnostic_settings": [] }),
        json!({ "snapshot_policy_present": true }),
        json!({ "snapshot_policy_present": false }),
        Value::Null,
        json!({ "backup_enabled": true }),
        json!({ "backup_enabled": false }),
        Value::Null,
    ];
    for (row, expected) in rows.iter().zip(&expected) {
        assert_eq!(observed(row), expected, "{}", row["id"]);
        assert_eq!(row["properties"]["kept"], 1);
    }

    // The next cycle reads no setting again: only the two backup queries repeat.
    let before = calls.load(Ordering::SeqCst);
    let mut again = collected;
    read(&cache, &base, &mut again).await;
    assert_eq!(calls.load(Ordering::SeqCst) - before, 2);
    assert_eq!(again, rows);
}

#[tokio::test]
async fn a_changed_resource_is_read_at_once_and_its_old_answer_is_not_kept() {
    let step = Arc::new(AtomicUsize::new(0));
    let now = Arc::clone(&step);
    let (base, _) = azure(move |path, _| {
        let enabled = json!({ "properties": { "deleteRetentionPolicy": { "enabled": now.load(Ordering::SeqCst) == 1 } } });
        (now.load(Ordering::SeqCst) < 2 && path.ends_with("/blobServices/default")).then_some(enabled)
    })
    .await;
    let id = format!("{GROUP}/Microsoft.Storage/storageAccounts/st1");
    let rows = [row(&id, "microsoft.storage/storageaccounts")];
    let cache = SettingReadCache::default();
    // The step of Azure, whether the resource was changed, and what the inventory then shows.
    for (azure, changed, shown) in [
        (0, false, json!(false)),
        (1, false, json!(false)),
        (1, true, json!(true)),
        (2, false, json!(true)),
        (2, true, Value::Null),
    ] {
        step.store(azure, Ordering::SeqCst);
        let mut rows = rows.clone();
        let changed: &[&str] = if changed { &[&id] } else { &[] };
        read_changed(&cache, &base, changed, &mut rows).await;
        assert_eq!(observed(&rows[0])["blob_soft_delete_enabled"], shown, "step {azure}");
    }
}

#[tokio::test]
async fn a_person_who_asks_gets_a_new_read_and_learns_when_azure_gave_none() {
    let step = Arc::new(AtomicUsize::new(0));
    let now = Arc::clone(&step);
    let (base, _) = azure(move |path, _| {
        let step = now.load(Ordering::SeqCst);
        let answer = json!({ "value": [], "properties": { "deleteRetentionPolicy": { "enabled": step == 1 } } });
        (step < 2 && !path.contains("Microsoft.ResourceGraph")).then_some(answer)
    })
    .await;
    let id = format!("{GROUP}/Microsoft.Storage/storageAccounts/st1");
    let other = format!("{GROUP}/Microsoft.Storage/storageAccounts/st2");
    let rows = [row(&id, "microsoft.storage/storageaccounts"), row(&other, "microsoft.storage/storageaccounts")];
    let cache = SettingReadCache::default();
    read(&cache, &base, &mut rows.clone()).await;
    let asked = std::collections::HashSet::from([to_neutral_id(&id)]);
    // After the fix in Azure only the resource somebody asked about changes. A failed read keeps the
    // older value and is reported.
    for (azure, shown, older) in [(1, true, 0), (2, true, 1)] {
        step.store(azure, Ordering::SeqCst);
        let since = Instant::now();
        cache.expire(&asked);
        assert!(cache.not_tried(&asked) > 0);
        let mut rows = rows.clone();
        read(&cache, &base, &mut rows).await;
        assert_eq!(observed(&rows[0])["blob_soft_delete_enabled"], shown, "step {azure}");
        assert_eq!(observed(&rows[1])["blob_soft_delete_enabled"], false, "step {azure}");
        assert_eq!((cache.not_tried(&asked), cache.older_than(&asked, since)), (0, older), "step {azure}");
    }
}

#[tokio::test]
async fn an_incomplete_listing_never_becomes_evidence() {
    let (base, _) = azure(|path, _| {
        // Azure answers the disk queries but cuts the list of backups.
        path.contains("Microsoft.ResourceGraph")
            .then(|| json!({ "data": [], "resultTruncated": "true" }))
            .or_else(|| Some(json!({ "value": "not a list", "properties": "not an object" })))
    })
    .await;
    let mut rows = vec![
        row(&format!("{GROUP}/Microsoft.Storage/storageAccounts/st1"), "microsoft.storage/storageaccounts"),
        row(&format!("{GROUP}/Microsoft.KeyVault/vaults/kv1"), "microsoft.keyvault/vaults"),
        row(&format!("{GROUP}/Microsoft.Sql/servers/sql1/databases/db1"), "microsoft.sql/servers/databases"),
        row(&format!("{GROUP}/Microsoft.Compute/disks/os1"), "microsoft.compute/disks"),
        row(&format!("{GROUP}/Microsoft.Compute/virtualMachines/vm1"), "microsoft.compute/virtualmachines"),
        row(SUB, "microsoft.resources/subscriptions"),
        json!({ "id": "https://elsewhere.invalid/", "type": "microsoft.keyvault/vaults" }),
    ];
    let collected = rows.clone();
    read(&SettingReadCache::default(), &base, &mut rows).await;
    assert_eq!(rows, collected);
}

#[test]
fn a_failed_refresh_keeps_the_last_answer() {
    let cache = SettingReadCache::default();
    let key = (String::from("/id"), SettingRead::SecretAge);
    assert!(cache.is_due(&key));
    let answer = json!({ "age_days": 3 }).as_object().cloned();
    cache.record(key.clone(), answer.clone(), false);
    cache.record(key.clone(), None, false);
    assert_eq!(cache.settings(&key), answer);
    assert!(!cache.is_due(&key));
}

#[test]
fn secret_age_counts_the_oldest_enabled_secret() {
    let day = |n: i64| n * 86_400;
    let secret = |created: i64, enabled: bool| {
        json!({ "properties": { "attributes": { "created": created, "enabled": enabled } } })
    };
    let age = |rows: &[Value]| secret_age(rows, MILLIS_PER_DAY * 100).map(|answer| json!({ "age_days": answer["age_days"] }));
    assert_eq!(age(&[]), Some(json!({ "age_days": 0 })));
    assert_eq!(
        age(&[secret(day(95), true), secret(day(5), true), secret(day(1), false)]),
        Some(json!({ "age_days": 95 }))
    );
    // A secret without a creation time could be the oldest one.
    assert_eq!(age(&[secret(day(95), true), json!({ "properties": {} })]), None);
}

#[test]
fn the_next_end_dates_are_kept_and_no_name_of_a_secret() {
    let secret = |name: &str, end: Value, enabled: bool| {
        json!({ "name": name, "properties": { "attributes": { "created": 86_400, "enabled": enabled, "exp": end } } })
    };
    let mut rows: Vec<Value> = (1..=KEPT_ENDS as i64 + 2).rev().map(|n| secret(&format!("hidden-{n:02}"), json!(n * 86_400), true)).collect();
    rows.extend([secret("hidden-forever", Value::Null, true), secret("hidden-off", json!(86_400), false)]);
    let answer = secret_age(&rows, MILLIS_PER_DAY * 100).expect("answer");
    assert_eq!(answer["expiry_next"][0], "1970-01-02");
    assert_eq!(answer["expiry_next"].as_array().map(Vec::len), Some(KEPT_ENDS));
    assert_eq!((&answer["expiry_later_count"], &answer["expiry_never_count"]), (&json!(2), &json!(1)));
    assert!(!answer.to_string().contains("hidden"), "{answer}");
}

#[tokio::test]
async fn a_machine_has_no_backup_only_when_every_subscription_was_returned() {
    let covered = format!("{GROUP}/microsoft.compute/virtualmachines/vm1").to_lowercase();
    let (base, _) = azure(move |path, body| {
        path.contains("Microsoft.ResourceGraph").then(|| {
            let rows = if body.contains("RecoveryServicesResources") { json!([{ "id": "b1", "source": covered, "state": "Protected" }]) } else { json!([]) };
            json!({ "data": rows })
        })
    })
    .await;
    let machine = |name: &str| row(&format!("{GROUP}/Microsoft.Compute/virtualMachines/{name}"), "microsoft.compute/virtualmachines");
    for (returned, expected) in [(false, Value::Null), (true, json!({ "backup_enabled": false }))] {
        let mut rows = vec![machine("vm1"), machine("vm2")];
        if returned {
            rows.push(row(SUB, "microsoft.resources/subscriptions"));
        }
        read(&SettingReadCache::default(), &base, &mut rows).await;
        assert_eq!(observed(&rows[0]), &json!({ "backup_enabled": true }));
        assert_eq!(observed(&rows[1]), &expected);
    }
}

#[test]
fn blob_versioning_stays_unknown_where_it_cannot_be_turned_on() {
    let answer = json!({ "properties": {} });
    assert_eq!(
        blob_protection(&answer, true),
        Some(json!({ "blob_soft_delete_enabled": false }))
    );
    assert_eq!(blob_protection(&json!({ "error": {} }), false), None);
}

#[test]
fn role_grants_keep_no_personal_data() {
    let grant = |kind: &str, assignment: &str, end: Value, principal: Value| {
        json!({ "properties": {
            "principalType": kind, "assignmentType": assignment, "endDateTime": end,
            "expandedProperties": {
                "principal": principal, "roleDefinition": { "displayName": "Owner" } } } })
    };
    let person = |name: &str| json!({ "userPrincipalName": name, "displayName": "Private Person" });
    let grants = role_grants(&[
        grant("User", "Assigned", Value::Null, person("a@example.com")),
        grant("User", "Activated", Value::Null, person("b_example.org#EXT#@example.com")),
        grant("User", "Assigned", json!("2027-01-01T00:00:00Z"), json!({})),
        grant("Group", "Assigned", Value::Null, json!({})),
        grant("ServicePrincipal", "Assigned", Value::Null, json!({})),
    ])
    .expect("grants");
    let one = |holder: &str, standing: bool| {
        json!({ "role_name": "Owner", "principal_type": holder, "standing": standing })
    };
    assert_eq!(
        grants["role_assignments"],
        json!([one("User", true), one("Guest", false), one("UnknownUser", false), one("Group", true)])
    );
    assert!(role_grants(&[json!({ "properties": { "principalType": "User" } })]).is_none());
}

#[tokio::test]
async fn assignments_of_one_role_share_one_read_of_its_permissions() {
    let (base, calls) = azure(|path, _| {
        path.ends_with("/pull").then(|| {
            json!({ "properties": { "roleName": "AcrPull", "permissions": [
                { "actions": ["registries/pull/read"], "notActions": ["registries/push/write"], "dataActions": [] } ] } })
        })
    })
    .await;
    let assignment = |id: &str, role: &str| {
        json!({ "id": id, "type": "microsoft.authorization/roleassignments", "properties": {
            "roleDefinitionId": format!("/providers/Microsoft.Authorization/RoleDefinitions/{role}") } })
    };
    let mut rows = vec![assignment("/a", "pull"), assignment("/b", "pull"), assignment("/c", "gone")];
    read(&SettingReadCache::default(), &base, &mut rows).await;
    let expected = json!({
        "role_name": "AcrPull",
        "role_actions": ["registries/pull/read"],
        "role_not_actions": ["registries/push/write"],
        "role_data_actions": [],
        "role_not_data_actions": [],
    });
    assert_eq!(observed(&rows[0]), &expected);
    assert_eq!(observed(&rows[1]), &expected);
    assert!(observed(&rows[2]).is_null());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn storage_logs_are_read_where_azure_configures_them() {
    let source = |kind: &str| {
        log_source(&json!({ "type": "Microsoft.Storage/storageAccounts", "kind": kind }))
    };
    assert_eq!(source("StorageV2"), "/blobServices/default");
    assert_eq!(source("FileStorage"), "/fileServices/default");
    assert_eq!(log_source(&json!({ "type": "microsoft.keyvault/vaults", "kind": "" })), "");
}

#[tokio::test]
async fn a_new_process_keeps_the_stored_settings_until_azure_answers() {
    let step = Arc::new(AtomicUsize::new(0));
    let now = Arc::clone(&step);
    let (base, _) = azure(move |path, _| {
        if now.load(Ordering::SeqCst) == 0 {
            return None;
        }
        Some(if path.contains("Microsoft.ResourceGraph") {
            json!({ "data": [] })
        } else {
            json!({ "properties": { "deleteRetentionPolicy": { "enabled": false } }, "value": [] })
        })
    })
    .await;
    let account = format!("{GROUP}/Microsoft.Storage/storageAccounts/st1");
    let disk = format!("{GROUP}/Microsoft.Compute/disks/os1");
    let rows = [row(&account, "microsoft.storage/storageaccounts"), row(&disk, "microsoft.compute/disks")];
    let stored = StoredSettings::from([
        (to_neutral_id(&account), Map::from_iter([(String::from("blob_soft_delete_enabled"), json!(true))])),
        (to_neutral_id(&disk), Map::from_iter([(String::from("snapshot_policy_present"), json!(true))])),
    ]);
    let cache = SettingReadCache::default();
    let changed = std::collections::HashSet::new();
    let subscriptions = [String::from("sub-1")];
    // Azure does not answer: the inventory keeps showing what it showed before the restart.
    let mut first = rows.to_vec();
    add_observed_settings(&cache, &base, "t", true, &subscriptions, &changed, &stored, &mut first).await;
    assert_eq!(observed(&first[0]), &json!({ "blob_soft_delete_enabled": true }));
    assert_eq!(observed(&first[1]), &json!({ "snapshot_policy_present": true }));
    // Azure answers: its answer replaces the stored one, also when it knows nothing about the disk.
    step.store(1, Ordering::SeqCst);
    let changed = [to_neutral_id(&account)].into();
    let mut second = rows.to_vec();
    add_observed_settings(&cache, &base, "t", true, &subscriptions, &changed, &stored, &mut second).await;
    assert_eq!(observed(&second[0])["blob_soft_delete_enabled"], json!(false));
    assert_eq!(observed(&second[1]), &Value::Null);
}

#[tokio::test]
async fn front_door_origins_are_kept_only_when_every_group_was_read() {
    let read_hosts = |broken: bool| async move {
        let (base, _) = azure(move |path, _| {
            let origin = |host: &str, state: &str| json!({ "properties": { "hostName": host, "enabledState": state } });
            Some(match path {
                p if p.ends_with("/afd1/originGroups") => json!({ "value": [{ "name": "g1" }, { "name": "g2" }] }),
                p if p.ends_with("/g1/origins") => json!({ "value": [origin("App1.example.io", "Enabled"), origin("old.example.io", "Disabled")] }),
                p if p.ends_with("/g2/origins") && !broken => json!({ "value": [origin("app2.example.io", "Enabled")] }),
                _ => return None,
            })
        })
        .await;
        let mut door = row(&format!("{GROUP}/Microsoft.Cdn/profiles/afd1"), "microsoft.cdn/profiles");
        door["sku"] = json!({ "name": "Premium_AzureFrontDoor" });
        let mut classic = row(&format!("{GROUP}/Microsoft.Cdn/profiles/cdn1"), "microsoft.cdn/profiles");
        classic["sku"] = json!({ "name": "Standard_Microsoft" });
        let mut rows = vec![door, classic];
        read(&SettingReadCache::default(), &base, &mut rows).await;
        assert_eq!(observed(&rows[1]), &Value::Null);
        observed(&rows[0]).clone()
    };
    assert_eq!(read_hosts(false).await, json!({ "origin_hosts": ["app1.example.io", "app2.example.io"] }));
    assert_eq!(read_hosts(true).await, Value::Null);
}
