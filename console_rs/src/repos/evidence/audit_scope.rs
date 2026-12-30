// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! One definition per audit-log figure. The KPI cards, the category and severity filters, the actor
//! list and the paging totals all read the conditions in this file, so a chip and the card next to
//! it cannot count different records.

use super::{check_head_integrity, human_actor_meta};
use crate::db::{cell_i64, cell_str, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use serde_json::{json, Map, Value};

/// Records of a human approval or a policy gate.
pub(super) const APPROVAL_SQL: &str =
    "(action_kind LIKE 'hil.%' OR action_kind LIKE 'risk_gate%' OR action_kind LIKE 'policy.%')";

/// Records of an executed or rolled back change. Approval records never count here as well.
pub(super) const ACTION_SQL: &str =
    "((action_kind LIKE 'action.%' OR action_kind LIKE 'executor.%' \
     OR action_kind LIKE '%rollback%' OR action_kind LIKE '%remediate%') \
     AND action_kind NOT LIKE 'hil.%' AND action_kind NOT LIKE 'risk_gate%' \
     AND action_kind NOT LIKE 'policy.%')";

/// Records written without authority to change anything, whatever their category is.
pub(super) const SHADOW_SQL: &str = "mode = 'shadow'";

/// Number of newest records whose hash chain is recomputed for the integrity status.
pub(super) const INTEGRITY_WINDOW: usize = 25;

const HIGH_SEVERITIES_SQL: &str = "('critical', 'sev1', 'p0', 'high', 'sev2', 'p1')";

/// Condition for a category filter value, or `None` for `all` and unknown values.
pub(super) fn category_sql(category: &str) -> Option<String> {
    match category.trim().to_ascii_lowercase().as_str() {
        "approval" => Some(APPROVAL_SQL.to_string()),
        "action" => Some(ACTION_SQL.to_string()),
        "observe" => Some(format!("(NOT {APPROVAL_SQL} AND NOT {ACTION_SQL})")),
        "shadow" => Some(SHADOW_SQL.to_string()),
        _ => None,
    }
}

/// Category of one record, matching [`category_sql`] for `approval`, `action` and `observe`.
pub(super) fn category_of(action_kind: &str) -> &'static str {
    let ak = action_kind.trim();
    if ak.starts_with("hil.") || ak.starts_with("risk_gate") || ak.starts_with("policy.") {
        "approval"
    } else if ak.starts_with("action.")
        || ak.starts_with("executor.")
        || ak.contains("rollback")
        || ak.contains("remediate")
    {
        "action"
    } else {
        "observe"
    }
}

/// Severity bucket of an `audit_log` row: `critical`, `attention` or `normal`. A record without its
/// own severity takes the one of the incident or approval request it belongs to.
pub(super) fn severity_bucket_sql() -> String {
    format!(
        "(CASE WHEN action_kind LIKE 'hil.timeout%' \
         OR action_kind LIKE 'hil.request.dispatch_unavailable%' \
         OR (action_kind LIKE 'risk_gate%' \
             AND lower(COALESCE(entry->>'decision', entry->>'outcome', '')) IN ('deny', 'block')) \
         OR lower(COALESCE(entry->>'severity', '')) IN {HIGH_SEVERITIES_SQL} \
         OR (COALESCE(entry->>'severity', '') = '' AND correlation_id IN (\
             SELECT p.correlation_id FROM operator_incident_projection p \
             WHERE p.valid_to_seq IS NULL AND p.correlation_id IS NOT NULL \
             AND lower(COALESCE(p.projected_severity, '')) IN {HIGH_SEVERITIES_SQL} \
             UNION ALL \
             SELECT k.value->>'correlation_id' FROM state_kv k \
             WHERE k.key LIKE 'hil_park:%' AND k.value->>'correlation_id' IS NOT NULL \
             AND lower(COALESCE(k.value->>'severity', '')) IN {HIGH_SEVERITIES_SQL})) \
         THEN 'critical' \
         WHEN action_kind LIKE 'hil.requested%' OR action_kind LIKE 'risk_gate%' \
         OR action_kind = 'rca.hypothesis' OR action_kind = 'control_loop.abstain' OR {ACTION_SQL} \
         THEN 'attention' ELSE 'normal' END)"
    )
}

pub(super) fn severity_filter_sql(severity: &str) -> Option<String> {
    let low = severity.trim().to_ascii_lowercase();
    matches!(low.as_str(), "critical" | "attention" | "normal")
        .then(|| format!("{} = {}", severity_bucket_sql(), pg_quote_literal(&low)))
}

/// Distinct writers of the audit log with their record counts, or `None` when the query failed.
pub(super) async fn fetch_actor_counts(db: &DbHandle) -> Option<Vec<(String, i64)>> {
    let res = db
        .query_single_readonly(
            "SELECT COALESCE(actor, ''), count(*) FROM audit_log GROUP BY 1 ORDER BY 2 DESC, 1",
        )
        .await
        .ok()?;
    Some(
        res.rows
            .iter()
            .map(|r| (cell_str(r, 0), cell_i64(r, 1).unwrap_or(0)))
            .collect(),
    )
}

/// Condition selecting every writer shown under one actor label, so the filter returns exactly the
/// records counted for that label. `None` when no writer carries the label.
pub(super) fn actor_filter_sql(actors: &[(String, i64)], wanted: &str) -> Option<String> {
    let wanted = wanted.trim();
    let raw: Vec<String> = actors
        .iter()
        .filter(|(actor, _)| {
            let (label, role, _) = human_actor_meta(actor);
            wanted.eq_ignore_ascii_case(label)
                || wanted == role
                || wanted.eq_ignore_ascii_case(actor.trim())
        })
        .map(|(actor, _)| pg_quote_literal(actor))
        .collect();
    (!raw.is_empty()).then(|| format!("COALESCE(actor, '') IN ({})", raw.join(", ")))
}

/// Actor choices for the filter list, largest first: one entry per label, and one per person, whose
/// account ID in `actor` is the value to filter by.
pub(super) fn actor_options(actors: &[(String, i64)]) -> Value {
    let mut merged: Vec<(&'static str, &'static str, i64, Option<&str>)> = Vec::new();
    for (actor, count) in actors {
        let (label, role, _) = human_actor_meta(actor);
        let person = crate::people_names::is_account(actor).then(|| actor.trim());
        match merged.iter_mut().find(|m| m.0 == label && m.3 == person) {
            Some(m) => m.2 = m.2.saturating_add(*count),
            None => merged.push((label, role, *count, person)),
        }
    }
    merged.sort_by_key(|m| std::cmp::Reverse(m.2));
    Value::Array(
        merged
            .into_iter()
            .map(|(label, role, count, person)| match person {
                Some(id) => json!({ "actor": id, "actor_label": label, "role": role, "count": count }),
                None => json!({ "label": label, "role": role, "count": count }),
            })
            .collect(),
    )
}

/// Counts over the whole audit log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct LedgerTotals {
    pub total: i64,
    pub approval: i64,
    pub action: i64,
    pub shadow: i64,
}

impl LedgerTotals {
    pub(super) fn kpis(self) -> Value {
        json!({
            "total": self.total,
            "approval": self.approval,
            "action": self.action,
            "shadow": self.shadow,
            "observe": self.total.saturating_sub(self.approval).saturating_sub(self.action)
        })
    }
}

pub(super) async fn fetch_ledger_totals(db: &DbHandle) -> Option<LedgerTotals> {
    let sql = format!(
        "SELECT count(*), count(*) FILTER (WHERE {APPROVAL_SQL}), \
         count(*) FILTER (WHERE {ACTION_SQL}), count(*) FILTER (WHERE {SHADOW_SQL}) FROM audit_log"
    );
    let res = db.query_single_readonly(&sql).await.ok()?;
    let row = res.rows.first()?;
    Some(LedgerTotals {
        total: cell_i64(row, 0)?,
        approval: cell_i64(row, 1)?,
        action: cell_i64(row, 2)?,
        shadow: cell_i64(row, 3)?,
    })
}

/// Integrity block for the newest [`INTEGRITY_WINDOW`] records. `checked_window` says how many
/// records were recomputed, because the status covers only those.
pub(super) fn integrity_json(gaps: usize, checked: usize, total: Option<i64>) -> Value {
    let verified = gaps == 0;
    json!({
        "status": if verified { "verified" } else { "tampered" },
        "reason": if verified { Value::Null } else { json!("hash_chain_gap_detected") },
        "current_record_count": total,
        "current_link_gap_count": gaps,
        "checked_window": checked
    })
}

/// Gives an operator-service page the paging fields the console reads. That service names the next
/// page `next_cursor`; without this step the console shows the first page as the whole log.
pub(crate) fn adopt_upstream_audit_paging(payload: &mut Value) {
    let Some(obj) = payload.as_object_mut() else {
        return;
    };
    let next = match obj.get("next_cursor") {
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        Some(v) => v.as_i64(),
        None => None,
    }
    .filter(|v| *v > 0);
    if !obj.contains_key("next_before_seq") {
        obj.insert("next_before_seq".into(), json!(next));
    }
    if !obj.contains_key("has_more") {
        obj.insert("has_more".into(), json!(next.is_some()));
    }
    if !obj.contains_key("total_count") {
        let total = ["integrity/current_record_count", "matching_record_count"]
            .iter()
            .find_map(|path| {
                obj.get("summary")?
                    .pointer(&format!("/{path}"))
                    .and_then(Value::as_i64)
            });
        if let Some(total) = total {
            obj.insert("total_count".into(), json!(total));
        }
    }
}

/// Adds the ledger totals, the actor list and the recomputed integrity to an operator-service page.
/// Values that cannot be read stay absent.
pub(super) async fn add_ledger_overview(db: &DbHandle, payload: &mut Value) {
    let (totals, actors, head) = tokio::join!(
        fetch_ledger_totals(db),
        fetch_actor_counts(db),
        check_head_integrity(db, INTEGRITY_WINDOW),
    );
    let Some(obj) = payload.as_object_mut() else {
        return;
    };
    if let Some(t) = totals {
        obj.insert("total_count".into(), json!(t.total));
    }
    if let Some((gaps, checked, _)) = head {
        obj.insert(
            "audit_integrity".into(),
            integrity_json(gaps, checked, totals.map(|t| t.total)),
        );
    }
    let summary = obj
        .entry("summary")
        .or_insert_with(|| Value::Object(Map::new()));
    if let Some(summary) = summary.as_object_mut() {
        if let Some(t) = totals {
            summary.insert("kpis".into(), t.kpis());
        }
        if let Some(a) = actors {
            summary.insert("actors".into(), actor_options(&a));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_chip_uses_the_same_condition_as_the_mode_filter_and_the_kpi() {
        assert_eq!(category_sql("shadow").as_deref(), Some("mode = 'shadow'"));
        assert_eq!(category_sql("all"), None);
        let observe = category_sql("observe").unwrap_or_default();
        assert!(
            observe.contains("NOT (action_kind LIKE 'hil.%'"),
            "{observe}"
        );
    }

    #[test]
    fn row_category_is_one_of_the_three_disjoint_groups() {
        assert_eq!(category_of("policy.evaluated"), "approval");
        assert_eq!(category_of("hil.approved"), "approval");
        assert_eq!(category_of("risk_gate.unified"), "approval");
        assert_eq!(category_of("action.rolled_back"), "action");
        assert_eq!(category_of("remediate.tag-add"), "action");
        for kind in ["incident.open", "control_loop.abstain", "audit.record"] {
            assert_eq!(category_of(kind), "observe", "{kind}");
        }
    }

    #[test]
    fn actor_options_cover_every_writer_and_filter_by_the_same_label() {
        let actors = vec![
            ("Forseti".to_string(), 440),
            ("fdai.core.measurement".to_string(), 20),
            ("Heimdall".to_string(), 3),
        ];
        let options = actor_options(&actors);
        assert_eq!(options[0]["label"], "Forseti");
        assert_eq!(options[1]["label"], "Heimdall");
        assert_eq!(options[1]["count"], 23);
        let sql = actor_filter_sql(&actors, "Heimdall").unwrap_or_default();
        assert!(sql.contains("'fdai.core.measurement'"), "{sql}");
        assert!(sql.contains("'Heimdall'"), "{sql}");
        assert!(!sql.contains("Forseti"), "{sql}");
        assert_eq!(actor_filter_sql(&actors, "Loki"), None);
    }

    #[test]
    fn each_person_is_a_choice_of_its_own_and_not_the_system_or_an_agent() {
        let id = "11111111-2222-3333-4444-555555555555";
        let actors = vec![
            (id.to_string(), 4),
            ("var.kim@example.com".to_string(), 2),
            ("Var".to_string(), 1),
        ];
        let options = actor_options(&actors);
        assert_eq!(options[0]["actor"], id);
        assert_eq!(options[1]["actor"], "var.kim@example.com");
        assert_eq!(options[2]["label"], "Var");
        assert_eq!(options[2]["count"], 1);
        let sql = actor_filter_sql(&actors, id).unwrap_or_default();
        assert!(sql.ends_with(&format!("IN ('{id}')")), "{sql}");
        let sql = actor_filter_sql(&actors, "Var").unwrap_or_default();
        assert!(!sql.contains("var.kim"), "{sql}");
    }

    #[test]
    fn severity_filter_accepts_only_known_buckets() {
        let sql = severity_filter_sql("critical").unwrap_or_default();
        assert!(sql.ends_with("= 'critical'"), "{sql}");
        assert_eq!(severity_filter_sql("all"), None);
        assert_eq!(severity_filter_sql("x' OR 1=1"), None);
    }

    #[test]
    fn upstream_page_gets_paging_and_the_real_total() {
        let mut page = json!({
            "items": [{"seq": 463}],
            "next_cursor": "439",
            "summary": {
                "matching_record_count": 463,
                "integrity": {"current_record_count": 463}
            }
        });
        adopt_upstream_audit_paging(&mut page);
        assert_eq!(page["next_before_seq"], 439);
        assert_eq!(page["has_more"], true);
        assert_eq!(page["total_count"], 463);

        let mut last = json!({"items": [], "next_cursor": null});
        adopt_upstream_audit_paging(&mut last);
        assert_eq!(last["has_more"], false);
        assert!(last["next_before_seq"].is_null());
        assert!(
            last.get("total_count").is_none(),
            "unknown total stays absent"
        );
    }

    #[test]
    fn integrity_states_how_many_records_were_checked() {
        let v = integrity_json(0, 25, Some(463));
        assert_eq!(v["status"], "verified");
        assert_eq!(v["checked_window"], 25);
        assert_eq!(v["current_record_count"], 463);
        assert_eq!(integrity_json(1, 3, None)["status"], "tampered");
    }
}
