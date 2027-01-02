// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What FDAI can do in each subscription, and which of its rights to change something nobody used for 90 days.
//!
//! Both come from records: the role assignments of the inventory and the changes of the Activity Log. Azure
//! keeps no record of a read, so a right to read is never called unused.

use super::access::{revoke_row, Access, Held, CHANGERS};
use crate::db::{cell_str, DbHandle};
use crate::domains::settings::part8_deployment_identities::LiveRbacSnapshot;
use crate::domains::settings::part8b_vault_secrets::covers;
use crate::repos::change_history;
use fdai_http_runtime::pg_adapter::pg_quote_literal;
use serde_json::{json, Map, Value};

const DAYS: i64 = change_history::KEEPS_DAYS;
/// Candidates of one query.
const MAX_HELD: usize = 200;

/// The identities with which FDAI reads what it watches.
const READERS: [&str; 4] = ["installed-core", "inventory-observer", "arg-uami-pool", "rca-reader"];
/// Roles that read everything of a subscription.
const READS: [&str; 5] = ["Reader", "Monitoring Reader", "Contributor", "Owner", "FDAI Reader v1"];
/// What the table shows, with the roles that are enough in addition to [`READS`].
const ABILITIES: [(&str, &[&str]); 3] = [
    ("read", &[]),
    ("logs", &["Log Analytics Reader", "Log Analytics Contributor", "Monitoring Contributor"]),
    ("cost", &["Cost Management Reader", "Cost Management Contributor"]),
];
/// A missing role of the design and the ability that suffers from it.
const SUFFERS: [(&str, &str); 4] =
    [("Reader", "read"), ("Monitoring Reader", "read"), ("Log Analytics Reader", "logs"), ("Cost Management Reader", "cost")];

/// Roles that change something through Azure Resource Manager, with the operations that show their use. An empty
/// list means every operation. Other roles leave no such record, so nothing is said about them.
const LEAVES_A_RECORD: [(&str, &[&str]); 13] = [
    ("Contributor", &[]),
    ("Owner", &[]),
    ("FDAI Operator v1", &[]),
    ("Tag Contributor", &["microsoft.resources/tags"]),
    ("Disk Snapshot Contributor", &["microsoft.compute/snapshots", "microsoft.compute/disks"]),
    ("Virtual Machine Contributor", &["microsoft.compute/", "microsoft.network/networkinterfaces", "microsoft.recoveryservices/"]),
    ("Network Contributor", &["microsoft.network/"]),
    ("Storage Account Contributor", &["microsoft.storage/"]),
    ("Key Vault Contributor", &["microsoft.keyvault/"]),
    ("Website Contributor", &["microsoft.web/", "microsoft.certificateregistration/"]),
    ("SQL DB Contributor", &["microsoft.sql/"]),
    ("Log Analytics Contributor", &["microsoft.operationalinsights/", "microsoft.insights/", "microsoft.operationsmanagement/"]),
    ("Container Apps Contributor", &["microsoft.app/"]),
];

fn rows<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn is_one_of(name: &str, all: &[&str]) -> bool {
    all.iter().any(|one| one.eq_ignore_ascii_case(name))
}

/// The identities that this installation uses. Without a known place every installation counts.
fn own<'a>(design: &'a Value, place: Option<&'a str>) -> impl Iterator<Item = &'a Value> + 'a {
    rows(design, "identities").iter().filter(move |entry| {
        let group = entry["id"].as_str().and_then(|id| id.split_once('@')).map(|(_, group)| group);
        place.is_none() || group.is_none() || group.zip(place).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
    })
}

/// Whether the scope reaches the whole subscription. FDAI watches what its management group holds.
fn whole(scope: &str, subscription: &str) -> bool {
    scope.trim_matches('/').is_empty() || scope.to_ascii_lowercase().starts_with("/providers/microsoft.management/managementgroups/") || covers(scope, subscription)
}

/// `yes`, `part` or `no` for each of the four abilities in each subscription, with the missing permissions behind
/// it. `Null` when it is not known: without an inventory, or when the person of this computer is the one who reads.
pub(super) fn by_subscription(design: &Value, own_installation: &Value, plan: &Access, names: &Value) -> Value {
    if design.is_null() || own_installation["sign_in"] == "azure_cli" {
        return Value::Null;
    }
    let place = own_installation["place"].as_str();
    let held = |of: &[&str]| -> Vec<(String, String)> {
        own(design, place)
            .filter(|entry| entry["entry_id"].as_str().is_some_and(|id| of.contains(&id)))
            .flat_map(|entry| rows(entry, "observed_instances"))
            .flat_map(|instance| rows(instance, "roles"))
            .filter_map(|role| Some((role["role_name"].as_str()?.to_string(), role["scope"].as_str()?.to_string())))
            .collect()
    };
    let (reading, changing) = (held(&READERS), held(&CHANGERS));
    let state = |held: &[(String, String)], enough: &dyn Fn(&str) -> bool, subscription: &str| {
        let mut found = "no";
        for (_, scope) in held.iter().filter(|(role, _)| enough(role)) {
            if whole(scope, subscription) {
                return "yes";
            }
            if covers(subscription, scope) {
                found = "part";
            }
        }
        found
    };
    let list: Vec<Value> = rows(names, "subscriptions")
        .iter()
        .filter_map(|one| {
            let id = one["id"].as_str().filter(|id| crate::account_profile::is_uuid(id))?;
            let subscription = format!("/subscriptions/{id}");
            let mut row = json!({ "id": id, "name": one["name"] });
            for (ability, more) in ABILITIES {
                let mut found = state(&reading, &|role| is_one_of(role, &READS) || is_one_of(role, more), &subscription);
                let missing: Vec<&Value> = plan
                    .grants
                    .iter()
                    .filter(|g| g["reason"] != "taken" && g["component"].as_str().is_some_and(|c| c.ends_with("core")))
                    .filter(|g| SUFFERS.iter().any(|(role, of)| *of == ability && g["role"].as_str().is_some_and(|r| r.eq_ignore_ascii_case(role))))
                    .filter(|g| g["scope"].as_str().is_some_and(|scope| whole(scope, &subscription) || covers(&subscription, scope)))
                    .map(|g| &g["key"])
                    .collect();
                if found == "yes" && !missing.is_empty() {
                    found = "part";
                }
                row[ability] = json!({ "state": found, "missing": missing });
            }
            let may_change = |role: &str| LEAVES_A_RECORD.iter().any(|(known, _)| known.eq_ignore_ascii_case(role)) || role.starts_with("FDAI ") && role.contains("Operator");
            row["change"] = json!({ "state": state(&changing, &may_change, &subscription), "missing": [] });
            Some(row)
        })
        .collect();
    json!(list)
}

/// A right to change something that an identity of FDAI holds for longer than the record reaches back.
struct Change<'a> {
    held: Held<'a>,
    accounts: Vec<&'a str>,
    /// Where the record names the same place.
    place: String,
    subscription: String,
    operations: &'static [&'static str],
}

fn changes<'a>(snapshot: &'a LiveRbacSnapshot, design: &'a Value, plan: &Access, steps: &Map<String, Value>, now_ms: i64) -> Vec<Change<'a>> {
    let mut found = Vec::new();
    for entry in rows(design, "identities") {
        let changer = entry["entry_id"].as_str().is_some_and(|id| CHANGERS.contains(&id));
        for instance in rows(entry, "observed_instances") {
            let (Some(principal), Some(name)) = (instance["principal_id"].as_str(), instance["name"].as_str()) else { continue };
            for a in snapshot.role_assignments.iter().filter(|a| a.principal_id.eq_ignore_ascii_case(principal)) {
                let Some((_, operations)) = LEAVES_A_RECORD.iter().find(|(role, _)| role.eq_ignore_ascii_case(&a.role_name)) else { continue };
                let listed = plan.revokes.iter().any(|r| r["parts"][0]["path"].as_str().is_some_and(|path| path.ends_with(&a.name)) && !a.name.is_empty());
                let taken = steps.values().any(|s| {
                    s["state"] == "revoked" && s["principal"].as_str().is_some_and(|p| p.eq_ignore_ascii_case(principal)) && s["scope"].as_str().is_some_and(|scope| scope.eq_ignore_ascii_case(&a.scope))
                });
                let old = fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs(&a.created_on).is_some_and(|given| given * 1_000 < now_ms - DAYS * change_history::DAY_MS);
                // The update agent and the installer need their rights for the next update, however long ago the last one was.
                if !(changer || listed) || taken || !old {
                    continue;
                }
                let Some((subscription, place)) = recorded_place(&a.scope) else { continue };
                let accounts = [Some(principal), instance["client_id"].as_str()].into_iter().flatten().filter(|id| crate::account_profile::is_uuid(id)).collect();
                found.push(Change { held: Held { entry, name, assignment: a }, accounts, place, subscription, operations });
            }
        }
    }
    found.truncate(MAX_HELD);
    found
}

/// The subscription of a scope, and the scope as the record writes it, which hides the subscription.
fn recorded_place(scope: &str) -> Option<(String, String)> {
    let lower = scope.trim_end_matches('/').to_ascii_lowercase();
    let rest = lower.strip_prefix("/subscriptions/")?;
    let (id, rest) = rest.split_once('/').unwrap_or((rest, ""));
    let hash = crate::repos::overview::subscription_scope_hash(id);
    let rest = rest.strip_prefix("resourcegroups/").map(|rest| format!("/resource-group/{rest}")).unwrap_or_default();
    crate::account_profile::is_uuid(id).then(|| (id.to_string(), format!("{hash}{rest}")))
}

/// The numbers of the candidates that somebody used.
fn used_sql(all: &[Change<'_>]) -> String {
    let rows: Vec<String> = all
        .iter()
        .enumerate()
        .map(|(n, one)| {
            let list = |texts: &[&str]| format!("ARRAY[{}]::text[]", texts.iter().map(|text| pg_quote_literal(&text.to_ascii_lowercase())).collect::<Vec<_>>().join(", "));
            format!("({n}, {}, {}, {})", list(&one.accounts), pg_quote_literal(&one.place), list(one.operations))
        })
        .collect();
    format!(
        "WITH held (n, accounts, place, operations) AS (VALUES {}), \
         done AS (SELECT DISTINCT lower(properties->>'caller') AS caller, lower(subject_ref) AS target, lower(operation) AS operation \
                    FROM inventory_observation_journal \
                   WHERE source_identity = 'fdai.delivery.azure_log_observer' AND subject_kind = 'object' \
                     AND effective_at >= NOW() - INTERVAL '{DAYS} days' \
                     AND lower(properties->>'caller') IN (SELECT unnest(accounts) FROM held)) \
         SELECT n FROM held WHERE EXISTS (SELECT 1 FROM done WHERE done.caller = ANY (held.accounts) \
            AND (done.target = held.place OR starts_with(done.target, held.place || '/')) \
            AND (cardinality(held.operations) = 0 OR EXISTS (SELECT 1 FROM unnest(held.operations) AS o(begin) WHERE starts_with(done.operation, o.begin))))",
        rows.join(", ")
    )
}

/// Marks the rights to change something that nobody used for 90 days, and adds the ones that the plan does not
/// list yet. Returns whether the record of the changes reaches back far enough, `None` when no such right is that old.
pub(super) async fn mark_unused(db: &DbHandle, snapshot: &LiveRbacSnapshot, design: &Value, steps: &Map<String, Value>, plan: &mut Access) -> Option<bool> {
    let now_ms = i64::try_from(super::now_ms()).unwrap_or_default();
    let mut all = changes(snapshot, design, plan, steps, now_ms);
    if all.is_empty() {
        return None;
    }
    let known = change_history::subscriptions_known_for(db, now_ms).await;
    let before = all.len();
    all.retain(|one| known.contains(&crate::repos::overview::subscription_scope_hash(&one.subscription)));
    let complete = all.len() == before;
    if all.is_empty() {
        return Some(false);
    }
    // A failed read must never look as if nobody had used the right.
    let Ok(found) = db.query_readonly(&used_sql(&all)).await else { return Some(false) };
    let used: Vec<usize> = found.rows.iter().filter_map(|row| cell_str(row, 0).parse().ok()).collect();
    for (_, one) in all.iter().enumerate().filter(|(n, _)| !used.contains(n)) {
        add(plan, one);
    }
    Some(complete)
}

fn add(plan: &mut Access, one: &Change<'_>) {
    let (ko, en) = ("90일 동안 이 권한으로 바꾼 것이 없습니다.", "Nothing was changed with this permission for 90 days.");
    let effect = json!({
        "ko": format!("{ko} 회수하면 이 범위의 변경은 승인해도 실행되지 않고, 필요할 때 그 리소스에만 다시 요청합니다."),
        "en": format!("{en} Without it an approved change here is not carried out, and FDAI asks again for the one resource when it needs to.")
    });
    let Some(mut row) = revoke_row(&one.held, "unused", false, effect) else { return };
    row["unused_days"] = json!(DAYS);
    match plan.revokes.iter_mut().find(|r| r["key"] == row["key"]) {
        Some(listed) => {
            listed["unused_days"] = json!(DAYS);
            for (lang, text) in [("ko", ko), ("en", en)] {
                listed["effect"][lang] = json!(format!("{text} {}", listed["effect"][lang].as_str().unwrap_or_default()));
            }
        }
        None => plan.revokes.push(row),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domains::settings::part8_deployment_identities::ObservedRoleAssignment;
    use crate::repos::test_graph::TestGraph;

    const ONE: &str = "00000000-0000-0000-0000-000000000001";
    const TWO: &str = "00000000-0000-0000-0000-000000000002";
    const THREE: &str = "00000000-0000-0000-0000-000000000003";
    const RUNNER: &str = "00000000-0000-0000-0000-0000000000e1";

    fn scope(id: &str, rest: &str) -> String {
        format!("/subscriptions/{id}{rest}")
    }

    #[test]
    fn each_subscription_says_what_works() {
        let role = |name: &str, scope: String| json!({ "role_name": name, "scope": scope });
        let entry = |id: &str, place: &str, roles: Value| json!({ "id": format!("{id}@{place}"), "entry_id": id, "observed_instances": [{ "roles": roles }] });
        let design = json!({ "identities": [
            entry("installed-core", "/rg-a", json!([
                role("Reader", scope(ONE, "")), role("Cost Management Reader", scope(TWO, "")), role("Log Analytics Reader", scope(TWO, "/resourceGroups/rg-log"))
            ])),
            entry("core-executor", "/rg-a", json!([role("FDAI VM Task Runner", scope(ONE, "")), role("Tag Contributor", scope(ONE, "/resourceGroups/rg-x/providers/a/b/c"))])),
            // The identities of another installation say nothing about this one.
            entry("installed-core", "/rg-b", json!([role("Reader", scope(THREE, ""))])),
        ] });
        let names = json!({ "subscriptions": [{ "id": ONE, "name": "one" }, { "id": TWO, "name": "two" }, { "id": THREE, "name": "three" }, { "id": "x" }] });
        let own = json!({ "sign_in": "managed_identity", "place": "/RG-A" });
        let mut plan = Access::default();
        let gap = |key: &str, role: &str, reason: &str, at: &str| json!({ "key": key, "role": role, "reason": reason, "component": "installed-core", "scope": scope(at, "") });
        plan.grants = vec![gap("k1", "Log Analytics Reader", "design", ONE), gap("k2", "Cost Management Reader", "taken", ONE), gap("k3", "Reader", "design", TWO)];
        let found = by_subscription(&design, &own, &plan, &names);
        let words = |row: &Value| ["read", "logs", "cost", "change"].map(|key| row[key]["state"].as_str().unwrap().to_string()).join(" ");
        let all: Vec<String> = found.as_array().unwrap().iter().map(words).collect();
        assert_eq!(all, ["yes part yes part", "no part yes no", "no no no no"]);
        assert_eq!((&found[0]["logs"]["missing"], &found[1]["read"]["missing"]), (&json!(["k1"]), &json!(["k3"])));

        // A management group holds what FDAI watches. On a computer the person reads, and without an inventory nothing is known.
        let group = json!({ "identities": [entry("installed-core", "/rg-a", json!([role("Reader", String::from("/providers/Microsoft.Management/managementGroups/root"))]))] });
        assert_eq!(words(&by_subscription(&group, &own, &Access::default(), &names)[2]), "yes yes yes no");
        assert!(by_subscription(&design, &json!({ "sign_in": "azure_cli" }), &plan, &names).is_null());
        assert!(by_subscription(&Value::Null, &own, &plan, &names).is_null());
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn only_a_right_that_nobody_used_for_90_days_is_offered() {
        let graph = TestGraph::create("unused_rights", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now()); \
                 CREATE TABLE inventory_observation_journal (source_identity text, subject_kind text, subject_ref text, operation text, properties jsonb, effective_at timestamptz)",
            )
            .await;
        let given = |n: u8, role: &str, scope: String, created_on: &str| ObservedRoleAssignment {
            principal_id: RUNNER.into(),
            role_name: role.into(),
            role_definition_id: format!("/x/00000000-0000-0000-0000-0000000002{n:02}"),
            scope,
            name: format!("00000000-0000-0000-0000-0000000001{n:02}"),
            created_on: created_on.into(),
            ..Default::default()
        };
        let old = "2020-01-01T00:00:00Z";
        let snapshot = LiveRbacSnapshot {
            role_assignments: vec![
                given(1, "Tag Contributor", scope(ONE, "/resourceGroups/RG-a"), old),
                given(2, "Virtual Machine Contributor", scope(ONE, "/resourceGroups/rg-a"), old),
                given(3, "Network Contributor", scope(ONE, "/resourceGroups/rg"), old),
                // Too new, no record in Azure, another subscription without a complete record.
                given(4, "Storage Account Contributor", scope(ONE, ""), "2999-01-01T00:00:00Z"),
                given(5, "Reader", scope(ONE, ""), old),
                given(6, "SQL DB Contributor", scope(TWO, ""), old),
            ],
            ..Default::default()
        };
        let instance = json!({ "name": "id-runner", "principal_id": RUNNER, "client_id": "00000000-0000-0000-0000-0000000000e2" });
        let of = |entry: &str| json!({ "identities": [{ "entry_id": entry, "observed_instances": [instance] }] });
        let design = of("core-executor");
        let offered = async |design: &Value, steps: &Value, mut plan: Access| {
            let known = mark_unused(&graph.db, &snapshot, design, steps.as_object().unwrap(), &mut plan).await;
            let roles: Vec<String> = plan.revokes.iter().filter(|r| r["unused_days"] == 90).map(|r| r["role"].as_str().unwrap().to_string()).collect();
            (known, roles)
        };
        let nothing = json!({});
        // Nothing is known about the past yet, so nothing is called unused.
        assert_eq!(offered(&design, &nothing, Access::default()).await, (Some(false), vec![]));

        let now = i64::try_from(super::super::now_ms()).unwrap();
        let one = crate::repos::overview::subscription_scope_hash(ONE);
        let spans = json!({ one.clone(): [[now - 91 * change_history::DAY_MS, now, "filled"]] });
        graph.run(&format!("INSERT INTO state_kv (key, value) VALUES ('runtime:change-history:filled:v1', '{spans}'::jsonb)")).await;
        let done = |target: &str, operation: &str, caller: &str, days: u8| {
            format!("INSERT INTO inventory_observation_journal VALUES ('fdai.delivery.azure_log_observer', 'object', '{one}/resource-group/{target}', '{operation}', '{{\"caller\": \"{caller}\"}}', NOW() - INTERVAL '{days} days')")
        };
        // The client ID counts as well. A longer name of a resource group is another place, and so is an older time.
        graph.run(&done("rg-a/providers/microsoft.compute/virtualmachines/v", "Microsoft.Compute/virtualMachines/restart/action", "00000000-0000-0000-0000-0000000000E2", 80)).await;
        graph.run(&done("rg-a/providers/microsoft.network/virtualnetworks/n", "Microsoft.Network/virtualNetworks/write", RUNNER, 3)).await;
        graph.run(&done("rg-a", "Microsoft.Resources/tags/write", RUNNER, 95)).await;
        assert_eq!(offered(&design, &nothing, Access::default()).await, (Some(false), vec!["Tag Contributor".into(), "Network Contributor".into()]));

        // What somebody took back is gone. An update agent keeps what it needs, unless the plan offers it already.
        let taken = json!({ "x": { "state": "revoked", "principal": RUNNER, "scope": scope(ONE, "/resourceGroups/RG-a") } });
        assert_eq!(offered(&design, &taken, Access::default()).await.1, ["Network Contributor"]);
        assert_eq!(offered(&of("installed-agent"), &nothing, Access::default()).await, (None, vec![]));
        let mut plan = Access::default();
        let held = Held { entry: &design["identities"][0], name: "id-runner", assignment: &snapshot.role_assignments[0] };
        plan.revokes.extend(revoke_row(&held, "extra", false, json!({ "ko": "설계에 없음", "en": "Not in the design" })));
        mark_unused(&graph.db, &snapshot, &of("installed-agent"), &Map::new(), &mut plan).await;
        assert_eq!(plan.revokes.len(), 1, "one line for one right");
        assert_eq!((plan.revokes[0]["reason"].as_str(), plan.revokes[0]["effect"]["en"].as_str()), (Some("extra"), Some("Nothing was changed with this permission for 90 days. Not in the design")));
        graph.remove().await;
    }
}
