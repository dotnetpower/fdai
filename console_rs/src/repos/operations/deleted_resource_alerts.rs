// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Open alerts whose Azure resource was deleted.
//!
//! An alert is listed only when two records agree: Azure reported the deletion of exactly this
//! resource, and the current inventory does not hold it. A resource that is only missing from the
//! inventory stays out, because the inventory does not cover every resource type.
//!
//! What a resource holds, such as a command on a VM, goes with the resource. While the VM is there, a
//! removed command does not make its alert old: removing it is what an intruder would do. An alert
//! about a deletion is never listed either, because the missing resource is what it reports.
//!
//! The list changes nothing. Closing is a separate request by a person, and it never closes an alert
//! about an act or an attack, because a deletion does not explain who did it.

use super::observability_closed_loop::{is_alert_id, is_security_alert, read_open_alert};
use super::part2_derive_package_from_code_con::operational_alert_item;
use super::*;

/// Older than this, the inventory may still hold deleted resources or miss new ones.
const INVENTORY_FRESH_HOURS: i64 = 24;
const CLOSE_LIMIT: usize = 200;
/// Stored with a closed alert and shown as the reason it was closed together with others.
const CLOSED_BECAUSE: &str = "대상 리소스가 삭제됨";

/// A row says: key, alert, time of its last change. ARM IDs and neutral IDs name a resource in two
/// ways, so both become `scope-<hash>/resource-group/<group>/...` first.
const DELETED_SQL: &str = "WITH alerts AS ( \
    SELECT key, value, updated_at, lower(COALESCE(NULLIF(value->>'resource', ''), value->>'resource_ref', '')) AS ref \
    FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
      AND lower(COALESCE(NULLIF(value->>'state', ''), 'open')) = 'open'), \
  named AS (SELECT key, value, updated_at, CASE WHEN ref LIKE '/subscriptions/%' \
      THEN 'scope-' || left(encode(sha256(convert_to(split_part(ref, '/', 3), 'UTF8')), 'hex'), 16) || '/' \
        || regexp_replace(ref, '^/subscriptions/[^/]+/resourcegroups/', 'resource-group/') \
      ELSE ref END AS id FROM alerts), \
  placed AS (SELECT *, array_to_string((string_to_array(id, '/'))[1:7], '/') AS host FROM named \
    WHERE COALESCE(value->>'observation', '') !~* 'op=[^];]*/(delete|purge/action)'), \
  here AS (SELECT lower(id) AS id FROM ontology_resource WHERE object_type = 'Resource' AND id IS NOT NULL), \
  deleted AS (SELECT DISTINCT lower(COALESCE(NULLIF(properties->>'target_resource_id', ''), properties->>'target_ref')) AS id \
    FROM ontology_resource WHERE object_type = 'Change' \
      AND 'arm.resourcechange.delete' IN (properties->>'type', properties->>'change_kind') \
      AND COALESCE(NULLIF(properties->>'target_resource_id', ''), properties->>'target_ref') IS NOT NULL) \
  SELECT placed.key, placed.value::text, \
    to_char(placed.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
  FROM placed \
  WHERE (id IN (SELECT id FROM deleted) OR host IN (SELECT id FROM deleted)) \
    AND id NOT IN (SELECT id FROM here) AND host NOT IN (SELECT id FROM here) \
  ORDER BY placed.updated_at DESC, placed.key";

/// Whether the inventory was read lately, when it was read, and how many alerts are open.
const BASIS_SQL: &str = "SELECT COALESCE(extract(epoch FROM now() - max(updated_at))::bigint, -1), \
    COALESCE(to_char(max(updated_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
    (SELECT count(*) FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
       AND lower(COALESCE(NULLIF(value->>'state', ''), 'open')) = 'open') \
  FROM ontology_resource WHERE object_type = 'Resource'";

pub(super) struct DeletedAlerts {
    pub(super) closable: Vec<Value>,
    pub(super) security: Vec<Value>,
    inventory_read_at: String,
    open: i64,
}

pub(super) async fn read_deleted_alerts(db: &DbHandle) -> Result<DeletedAlerts, &'static str> {
    if !db.is_configured() {
        return Err("postgres_unconfigured");
    }
    let (basis, rows) =
        tokio::join!(db.query_single_readonly(BASIS_SQL), db.query_single_readonly(DELETED_SQL));
    let (Ok(basis), Ok(rows)) = (basis, rows) else { return Err("postgres_unreachable") };
    let basis = basis.rows.first().ok_or("inventory_not_read")?;
    let age = cell_i64(basis, 0).unwrap_or(-1);
    if age < 0 {
        return Err("inventory_not_read");
    }
    if age > INVENTORY_FRESH_HOURS * 3600 {
        return Err("inventory_stale");
    }
    let (mut closable, mut security) = (Vec::new(), Vec::new());
    for row in &rows.rows {
        let record = parse_json_cell(row, 1);
        let item = operational_alert_item(&cell_str(row, 0), &record, "open", &cell_str(row, 2));
        let kind = [&record["category"], &record["alert_kind"]]
            .into_iter()
            .filter_map(Value::as_str)
            .find(|kind| !kind.trim().is_empty())
            .unwrap_or("");
        // Without a kind nobody can tell that it is not about an attack.
        if kind.is_empty() || is_security_alert(kind) {
            security.push(item);
        } else {
            closable.push(item);
        }
    }
    Ok(DeletedAlerts {
        closable,
        security,
        inventory_read_at: cell_str(basis, 1),
        open: cell_i64(basis, 2).unwrap_or(0),
    })
}

/// What would be closed and what a person has to look at. Reads only.
pub async fn fetch_deleted_resource_alerts(db: &DbHandle) -> Value {
    match read_deleted_alerts(db).await {
        Ok(found) => json!({
            "measurement_status": "measured",
            "inventory_read_at": found.inventory_read_at,
            "open_count": found.open,
            "closable": found.closable,
            "security": found.security,
            "execution_authority": false,
        }),
        Err(reason) => json!({
            "measurement_status": "not-measured",
            "reason": reason,
            "closable": [],
            "security": [],
            "execution_authority": false,
        }),
    }
}

/// Closes the alerts that a person saw in the list. What is closable is read again here, so an alert
/// that changed since, or that is about an attack, stays open.
pub async fn close_deleted_resource_alerts(
    db: &DbHandle,
    alert_ids: &[&str],
    actor: &str,
) -> (u16, Value) {
    let refuse = |code: u16, status: &str| {
        (code, json!({ "status": status, "closed": false, "execution_authority": false }))
    };
    let ids: std::collections::BTreeSet<&str> = alert_ids.iter().map(|id| id.trim()).collect();
    if ids.is_empty() || ids.len() > CLOSE_LIMIT || !ids.iter().all(|id| is_alert_id(id)) {
        return refuse(400, "invalid_alert_ids");
    }
    if actor.trim().is_empty() {
        return refuse(403, "actor_required");
    }
    if db.is_configured() && !db.mutations_allowed() {
        return refuse(403, "db_writes_disabled");
    }
    let found = match read_deleted_alerts(db).await {
        Ok(found) => found,
        Err(reason) => return refuse(503, reason),
    };
    let closable: std::collections::BTreeSet<&str> =
        found.closable.iter().filter_map(|alert| alert["alert_id"].as_str()).collect();
    let (mut closed, mut kept) = (0, 0);
    let mut stopped = None;
    for id in &ids {
        if !closable.contains(id) {
            kept += 1;
            continue;
        }
        match close_alert(db, id, actor.trim()).await {
            Ok(()) => closed += 1,
            Err((404 | 409, _)) => kept += 1,
            Err(failure) => {
                stopped = Some(failure);
                break;
            }
        }
    }
    let (code, status) = match stopped {
        Some((code, status)) if closed == 0 => (code, status),
        Some((_, status)) => (200, status),
        None => (200, "closed"),
    };
    (
        code,
        json!({
            "status": status,
            "closed": stopped.is_none(),
            "closed_count": closed,
            "kept_count": kept,
            "remaining_count": ids.len() - closed - kept,
            "closed_by": actor.trim(),
            "execution_authority": false,
        }),
    )
}

async fn close_alert(db: &DbHandle, alert_id: &str, actor: &str) -> Result<(), (u16, &'static str)> {
    let mut alert = read_open_alert(db, alert_id).await?;
    let now = fdai_http_runtime::format_utc_rfc3339_now();
    let Some(fields) = alert.as_object_mut() else { return Err((409, "alert_unreadable")) };
    for (name, value) in [
        ("state", "resolved"),
        ("acknowledged_by", actor),
        ("acknowledged_at", now.as_str()),
        ("resolved_at", now.as_str()),
        ("disposition_reason", CLOSED_BECAUSE),
    ] {
        fields.insert(name.to_string(), json!(value));
    }
    db.execute_audited_kv_mutation(
        &format!("runtime:operational-alert:{alert_id}"),
        &alert.to_string(),
        actor,
        "operations.alert.close_deleted_resource",
        &format!("ops-alert-close-deleted:{alert_id}:{now}"),
    )
    .await
    .map(|_| ())
    .map_err(|_| (403, "mutation_denied"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUB: &str = "00000000-0000-0000-0000-000000000001";

    #[tokio::test]
    async fn a_request_that_names_no_alert_or_too_many_is_refused() {
        let db = DbHandle::from_dsn_opt(None, Default::default());
        assert_eq!(fetch_deleted_resource_alerts(&db).await["measurement_status"], "not-measured");
        let many: Vec<String> = (0..=CLOSE_LIMIT).map(|n| format!("a{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        for ids in [vec![], vec!["a1", "bad;sql"], many] {
            assert_eq!(close_deleted_resource_alerts(&db, &ids, "op").await.0, 400);
        }
        assert_eq!(close_deleted_resource_alerts(&db, &["a1"], " ").await.0, 403);
        assert_eq!(close_deleted_resource_alerts(&db, &["a1"], "op").await.0, 503);
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn only_alerts_of_resources_that_azure_reported_as_deleted_are_closed() {
        let scope = crate::repos::overview::subscription_scope_hash(SUB);
        let graph = crate::repos::test_graph::TestGraph::create("deleted_alerts", &[], &[]).await;
        let resource = |name: &str| format!("{scope}/resource-group/rg/providers/microsoft.web/sites/{name}");
        let mut sql = String::from(
            "DROP TABLE IF EXISTS ontology_resource, state_kv; \
             CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
             CREATE TABLE ontology_resource (id text, object_type text, properties jsonb, updated_at timestamptz DEFAULT now());",
        );
        for name in ["here", "back"] {
            sql.push_str(&format!("INSERT INTO ontology_resource VALUES ('{}', 'Resource', '{{}}');", resource(name)));
        }
        for name in ["gone", "back", "here/slots/removed"] {
            sql.push_str(&format!(
                "INSERT INTO ontology_resource VALUES ('c-{name}', 'Change', '{{\"type\": \"arm.resourcechange.delete\", \"target_resource_id\": \"{}\"}}');",
                resource(name)
            ));
        }
        let arm = |name: &str| format!("/subscriptions/{SUB}/resourceGroups/RG/providers/Microsoft.Web/sites/{name}");
        for (id, category, target, observation) in [
            ("inside", "agent_verdict", arm("gone/slots/blue"), "x [actor=a; op=Microsoft.Web/sites/slots/write]"),
            ("removed", "agent_verdict", arm("here/slots/removed"), "a part removed from a site that is still there"),
            ("deletion", "agent_verdict", arm("gone"), "x [actor=a; op=Microsoft.Web/sites/delete; is_delete=true]"),
        ] {
            sql.push_str(&format!(
                "INSERT INTO state_kv VALUES ('runtime:operational-alert:{id}', '{{\"category\": \"{category}\", \"resource\": \"{target}\", \"observation\": \"{observation}\"}}');"
            ));
        }
        for (id, category, target, state) in [
            ("arm", "metric_stress_critical", arm("Gone"), "open"),
            ("neutral", "agent_verdict", resource("gone"), "open"),
            ("attack", "fdai.mon.al-14", arm("gone"), "open"),
            ("nokind", "", arm("gone"), "open"),
            ("handled", "agent_verdict", arm("gone"), "acknowledged"),
            ("back", "agent_verdict", arm("back"), "open"),
            ("here", "agent_verdict", arm("here"), "open"),
            ("unknown", "agent_verdict", arm("never-seen"), "open"),
        ] {
            sql.push_str(&format!(
                "INSERT INTO state_kv VALUES ('runtime:operational-alert:{id}', '{{\"category\": \"{category}\", \"resource\": \"{target}\", \"state\": \"{state}\"}}');"
            ));
        }
        graph.run(&sql).await;
        let db = graph.writable();
        let ids = |list: &Value| -> Vec<String> {
            let mut ids: Vec<String> =
                list.as_array().into_iter().flatten().map(|a| a["alert_id"].as_str().unwrap_or("").to_string()).collect();
            ids.sort();
            ids
        };
        let shown = fetch_deleted_resource_alerts(&db).await;
        let after_reading = fetch_deleted_resource_alerts(&db).await;
        let (code, closed) =
            close_deleted_resource_alerts(&db, &["arm", "attack", "here", "back", "unknown", "nope"], "op").await;
        let left = fetch_deleted_resource_alerts(&db).await;
        let stored = db
            .query_single_readonly(
                "SELECT string_agg(concat_ws(':', substr(key, 27), value->>'state', value->>'acknowledged_by'), ' ' ORDER BY key) FROM state_kv \
                 WHERE key LIKE 'runtime:operational-alert:%'",
            )
            .await
            .map(|result| cell_str(&result.rows[0], 0));
        graph.run("UPDATE ontology_resource SET updated_at = now() - interval '2 days'").await;
        let stale = fetch_deleted_resource_alerts(&db).await;
        let (stale_code, _) = close_deleted_resource_alerts(&db, &["neutral"], "op").await;
        graph.remove().await;

        assert_eq!(ids(&shown["closable"]), ["arm", "inside", "neutral"]);
        assert_eq!(ids(&shown["security"]), ["attack", "nokind"]);
        assert_eq!(ids(&after_reading["closable"]), ["arm", "inside", "neutral"]);
        assert_eq!(shown["open_count"], 10);
        assert_eq!(code, 200);
        assert_eq!((&closed["closed_count"], &closed["kept_count"]), (&json!(1), &json!(5)));
        assert_eq!(ids(&left["closable"]), ["inside", "neutral"]);
        assert_eq!(
            stored.unwrap(),
            "arm:resolved:op attack:open back:open deletion handled:acknowledged here:open inside neutral:open nokind:open removed unknown:open"
        );
        assert_eq!(stale["reason"], "inventory_stale");
        assert_eq!(stale_code, 503);
    }
}
