// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What operators decided about recommendations: dispositions and the evaluation settings.
//!
//! A postponed or dismissed finding hides a risk, and an excluded resource group hides all of its
//! findings, so both are stored with an audit record and read again after a restart.

use super::*;
use fdai_adapter_postgres::pg_quote_literal;

pub const DISPOSITIONS_KV_KEY: &str = "settings:advisor:dispositions:v1";
pub const CONFIG_KV_KEY: &str = "settings:advisor:config:v1";
const STORE_UNAVAILABLE: &str = "advisor_state_not_stored";

/// Changes read the stored state first, so two at once must not overwrite each other.
static WRITE_ORDER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

type Dispositions = HashMap<String, DispositionRecord>;

/// The stored value of `key`: `Ok(None)` when nothing was stored yet.
async fn read_stored<T: serde::de::DeserializeOwned>(
    db: &DbHandle,
    key: &str,
    field: &str,
) -> Result<Option<T>, &'static str> {
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(key)
    );
    let result = db.query_readonly(&sql).await.map_err(|error| {
        eprintln!("advisor: {key} could not be read: {error}");
        STORE_UNAVAILABLE
    })?;
    let Some(row) = result.rows.first() else {
        return Ok(None);
    };
    serde_json::from_str::<Value>(&cell_str(row, 0))
        .and_then(|mut value| serde_json::from_value(value[field].take()))
        .map(Some)
        .map_err(|error| {
            eprintln!("advisor: {key} is not valid: {error}");
            STORE_UNAVAILABLE
        })
}

/// Reads the stored decisions into memory. A failed read keeps what this console knew.
pub(super) async fn load_operator_state(db: &DbHandle) {
    let _order = WRITE_ORDER.lock().await;
    let dispositions = read_stored::<Dispositions>(db, DISPOSITIONS_KV_KEY, "items").await;
    let config = read_stored::<AdvisorConfigState>(db, CONFIG_KV_KEY, "config").await;
    let mut state = write_overlay();
    if let Ok(Some(stored)) = dispositions {
        state.dispositions = stored;
    }
    if let Ok(Some(stored)) = config {
        state.config = Some(stored);
    }
}

/// Stores `payload` with its audit record. A console without a database keeps the change in
/// memory and says so; one that may not write its database refuses the change.
async fn store(
    db: &DbHandle,
    key: &str,
    payload: &Value,
    actor: &str,
    action: &str,
) -> Result<bool, &'static str> {
    if !db.is_configured() {
        return Ok(false);
    }
    let digest = fdai_contracts::digest::sha256_hex_raw(payload.to_string().as_bytes());
    let change = format!("{}:{}", now_iso(), &digest[..16]);
    db.execute_audited_kv_mutation(key, &payload.to_string(), actor, action, &change)
        .await
        .map(|_| true)
        .map_err(|error| {
            eprintln!("advisor: {key} was not stored: {error}");
            STORE_UNAVAILABLE
        })
}

pub async fn apply_disposition(
    db: &DbHandle,
    actor: &str,
    rule_id: &str,
    resource_ids: &[String],
    action: &str,
    reason: &str,
    postpone_days: Option<u64>,
) -> Result<Value, &'static str> {
    if rule_id.is_empty() || resource_ids.is_empty() {
        return Err("rule_id and resource_ids are required");
    }
    let next_state = match action {
        "complete" | "manually_completed" => "manually_completed",
        "postpone" | "postponed" => "postponed",
        "dismiss" | "dismissed" => "dismissed",
        "reopen" | "open" => "open",
        "in_remediation" => "in_remediation",
        _ => return Err("unsupported disposition action"),
    };
    if matches!(next_state, "dismissed" | "postponed")
        && reason.trim().chars().count() < MIN_GOVERNANCE_REASON_LEN
    {
        return Err("dismiss or postpone requires a governance reason of at least 8 characters");
    }
    let until = (next_state == "postponed").then(|| {
        let days = postpone_days.unwrap_or(7).clamp(1, 365);
        format_epoch_iso(now_epoch_s() + days * 86_400)
    });
    let ts = now_iso();

    let _order = WRITE_ORDER.lock().await;
    let stored = if db.is_configured() {
        read_stored::<Dispositions>(db, DISPOSITIONS_KV_KEY, "items").await?
    } else {
        None
    };
    let mut dispositions = stored.unwrap_or_else(|| read_overlay().dispositions.clone());
    if next_state != "open"
        && dispositions.len().saturating_add(resource_ids.len()) > MAX_DISPOSITIONS
    {
        return Err("disposition_capacity_exceeded");
    }
    for rid in resource_ids {
        let key = format!("{rule_id}||{rid}");
        if next_state == "open" {
            dispositions.remove(&key);
        } else {
            let record = DispositionRecord {
                customer_state: next_state.to_string(),
                reason: reason.trim().chars().take(500).collect(),
                postponed_until: until.clone(),
                updated_at: ts.clone(),
                updated_by: actor.to_string(),
            };
            dispositions.insert(key, record);
        }
    }
    let payload = json!({
        "schema_version": "fdai.advisor.dispositions.v1",
        "updated_at": ts,
        "items": dispositions,
        "last_change": {
            "rule_id": rule_id,
            "resource_ids": resource_ids,
            "customer_state": next_state,
            "actor": actor,
        },
    });
    let action_kind = format!("advisor.disposition.{next_state}");
    let persisted = store(db, DISPOSITIONS_KV_KEY, &payload, actor, &action_kind).await?;
    write_overlay().dispositions = dispositions;
    Ok(json!({
        "ok": true,
        "persisted": persisted,
        "persistence_mode": persistence_mode(persisted),
        "rule_id": rule_id,
        "updated_count": resource_ids.len(),
        "customer_state": next_state,
        "postponed_until": until,
        "updated_at": ts,
        "audit_note": "관측된 리소스 상태는 바꾸지 않고, 담당자가 정한 처리 상태만 기록했습니다."
    }))
}

#[must_use]
pub fn persistence_mode(persisted: bool) -> &'static str {
    if persisted {
        "postgres-audited"
    } else {
        "session_overlay"
    }
}

/// Returns the stored settings and whether they reached the database.
pub async fn update_config(
    db: &DbHandle,
    actor: &str,
    next: AdvisorConfigState,
) -> Result<(AdvisorConfigState, bool), &'static str> {
    if !matches!(next.low_cpu_threshold_p95, 5 | 10 | 15 | 20) {
        return Err("low_cpu_threshold_p95 must be one of 5, 10, 15, 20");
    }
    if !matches!(next.lookback_days, 7 | 14 | 30 | 60) {
        return Err("lookback_days must be one of 7, 14, 30, 60");
    }
    if !matches!(next.ri_term.as_str(), "P1Y" | "P3Y") {
        return Err("ri_term must be P1Y or P3Y");
    }
    if !matches!(
        next.environment_profile.as_str(),
        "balanced" | "prod_strict" | "dev_cost_first"
    ) {
        return Err("invalid environment_profile");
    }
    if next.excluded_resource_groups.len() > MAX_OVERLAY_ITEMS
        || !next.min_monthly_savings_usd.is_finite()
        || next.min_monthly_savings_usd < 0.0
    {
        return Err("invalid_config_bounds");
    }
    let mut clean = next;
    clean.updated_at = now_iso();
    let _order = WRITE_ORDER.lock().await;
    let payload = json!({ "schema_version": "fdai.advisor.config.v1", "config": clean });
    let persisted = store(db, CONFIG_KV_KEY, &payload, actor, "advisor.config.update").await?;
    write_overlay().config = Some(clean.clone());
    Ok((clean, persisted))
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_decision_and_an_exclusion_survive_a_restart_and_leave_an_audit_record() {
        let graph = TestGraph::create("advisor_state", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, \
                 updated_at timestamptz NOT NULL DEFAULT now());",
            )
            .await;
        let db = graph.writable();
        let rule = "adv.cost.unattached-disks";
        let disks = ["resource:disk-1".to_string()];
        let reason = "kept for the yearly audit";
        let dismissed =
            apply_disposition(&db, "person-1", rule, &disks, "dismiss", reason, None).await;
        let excluded = AdvisorConfigState {
            excluded_resource_groups: vec!["rg-lab".to_string()],
            ..AdvisorConfigState::default()
        };
        let saved = update_config(&db, "person-1", excluded).await;
        // A console that may not write must not say that it kept the decision.
        let refused =
            apply_disposition(&graph.db, "person-2", rule, &disks, "open", "", None).await;

        *write_overlay() = AdvisorRuntimeOverlay::default();
        load_operator_state(&graph.db).await;
        let after_restart = read_overlay().dispositions.clone();
        let config_after_restart = get_config();
        let audit = graph
            .db
            .query_readonly(
                "SELECT value->>'action_kind', value->>'actor' FROM state_kv \
                 WHERE key LIKE 'console-audit:advisor.%' ORDER BY 1",
            )
            .await;
        *write_overlay() = AdvisorRuntimeOverlay::default();
        drop(db);
        graph.remove().await;

        assert_eq!(dismissed.expect("stored")["persisted"], true);
        assert!(saved.expect("stored").1);
        assert_eq!(refused.expect_err("refused"), STORE_UNAVAILABLE);
        let record = &after_restart["adv.cost.unattached-disks||resource:disk-1"];
        assert_eq!((record.customer_state.as_str(), record.reason.as_str()), ("dismissed", reason));
        assert_eq!(record.updated_by, "person-1");
        assert_eq!(config_after_restart.excluded_resource_groups, ["rg-lab"]);
        let audit: Vec<(String, String)> = audit
            .expect("audit rows")
            .rows
            .iter()
            .map(|row| (cell_str(row, 0), cell_str(row, 1)))
            .collect();
        assert_eq!(
            audit,
            [
                ("advisor.config.update".to_string(), "person-1".to_string()),
                ("advisor.disposition.dismissed".to_string(), "person-1".to_string()),
            ]
        );
    }

    #[test]
    fn a_review_plan_claims_no_safeguard_that_does_not_exist() {
        let (checks, blocked) = evaluate_seven_safeguards(1, 0);
        assert!(blocked);
        let ready: Vec<&Value> = checks.iter().filter(|c| c["satisfied"] == true).collect();
        assert_eq!(ready.len(), 1, "only the number of targets is known: {ready:?}");
        assert_eq!(ready[0]["id"], "blast_radius");
    }
}
