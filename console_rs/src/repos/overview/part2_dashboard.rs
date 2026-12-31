// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_dashboard` split from `overview`.

#[allow(unused_imports)]
use super::*;

/// Status shown for one resource. Types that never report a state count as collected, but nothing
/// was measured about their health, so they are not labelled healthy.
pub(crate) fn resource_status_display(
    object_type: &str,
    resource_type: &str,
    prov_state: &str,
    late: bool,
) -> (&'static str, &'static str, &'static str) {
    let shown = classify_resource_status(object_type, resource_type, prov_state);
    // An old state is no proof that the resource is still in it. A problem stays visible.
    if late && matches!(shown.0, "live" | "stopped" | "moving") {
        return ("delayed", "수집 지연", "tone-neutral");
    }
    if shown.0 == "live" && prov_state.trim().is_empty() {
        return ("stateless", "수집됨 (상태 미제공)", "tone-neutral");
    }
    shown
}

/// What the last deployment left behind, as the screen reads it.
pub(super) fn provisioning_display(status: &str, prov_state: &str) -> String {
    match prov_state.trim().to_ascii_lowercase().as_str() {
        "" if status == "stateless" => "상태 미제공 유형".to_string(),
        "" => "미수집".to_string(),
        "succeeded" => "정상 완료".to_string(),
        "running" | "active" | "enabled" | "ready" => "실행 중".to_string(),
        // Azure sets this after any failed operation, a deletion too, and does not say which.
        "failed" => "마지막 작업 실패".to_string(),
        "degraded" | "unhealthy" => "상태 저하".to_string(),
        // The screen says that it is still going on.
        "stopping" | "deallocating" => prov_state.trim().to_ascii_lowercase(),
        s if is_stopped_state(s) => "중지됨".to_string(),
        "noncompliant" | "violated" | "exposed" | "quarantined" | "alert" => "보안 점검 필요".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod status_display_tests {
    use super::resource_status_display;

    #[test]
    fn a_type_without_a_state_is_collected_but_not_called_healthy() {
        let role = resource_status_display("Resource", "authorization.role-assignment", "", false);
        assert_eq!(role, ("stateless", "수집됨 (상태 미제공)", "tone-neutral"));
        let vm = resource_status_display("Resource", "compute.vm", "PowerState/running", false);
        assert_eq!(vm.1, "정상 관측");
        let unknown = resource_status_display("Resource", "compute.vm", "", false);
        assert_eq!(unknown.0, "neutral");
        let key = |rtype: &str, state: &str, late: bool| resource_status_display("Resource", rtype, state, late).0;
        assert_eq!(key("compute.vm", "Succeeded", false), "neutral", "a finished deployment is not a running machine");
        assert_eq!(key("compute.disk", "Succeeded", false), "live");
        assert_eq!(key("compute.vm", "PowerState/starting", false), "moving");
        assert_eq!(key("compute.vm", "PowerState/running", true), "delayed", "an old state is not called normal");
        assert_eq!(key("compute.vm", "PowerState/deallocated", true), "delayed");
        assert_eq!(key("compute.vm", "Failed", true), "sre", "a problem stays visible");
    }
}

pub async fn fetch_dashboard(db: &DbHandle, subscription: &str, window: &str) -> Value {
    let sub_clean = subscription.trim();
    let is_sub_filtered = !sub_clean.is_empty() && !sub_clean.eq_ignore_ascii_case("all");
    let sub_scope_hash = if is_sub_filtered {
        subscription_scope_hash(sub_clean)
    } else {
        String::new()
    };
    let res_where = if is_sub_filtered {
        format!("WHERE {}", resource_scope_match_sql(sub_clean))
    } else {
        String::new()
    };

    let eff_state = effective_resource_state_sql();
    let status = state_reads::status_key_sql();
    let counted = resource_kinds::COUNTED_SQL;
    let res_stats_sql = format!(
        "SELECT (SELECT count(*) FROM ontology_resource {res_where}), \
         count(*) FILTER (WHERE {counted}), \
         count(*) FILTER (WHERE object_type = 'Rule'), \
         count(*) FILTER (WHERE {counted} AND {status} IN ('live', 'stateless')), \
         count(*) FILTER (WHERE {counted} AND {status} = 'sre'), \
         count(*) FILTER (WHERE {counted} AND {status} = 'neutral'), \
         count(*) FILTER (WHERE {counted} AND {status} = 'stopped'), \
         count(*) FILTER (WHERE {counted} AND {status} = 'stateless'), \
         count(*) FILTER (WHERE {counted} AND {status} = 'delayed'), \
         count(*) FILTER (WHERE {counted} AND {status} = 'moving') \
         FROM ontology_resource {}",
        // Change records are almost all of the rows of a large environment, and none is counted here.
        if res_where.is_empty() {
            String::from("WHERE object_type IN ('Resource', 'Rule')")
        } else {
            format!("{res_where} AND object_type IN ('Resource', 'Rule')")
        }
    );
    let failed_where = if res_where.is_empty() {
        format!(
            "WHERE {counted} AND {eff_state} IN ('failed', 'degraded', 'unhealthy')"
        )
    } else {
        format!("{res_where} AND {counted} AND {eff_state} IN ('failed', 'degraded', 'unhealthy')")
    };
    let failed_samples_sql = format!(
        "SELECT id, \
         COALESCE(properties->>'name', properties->>'title', id), \
         COALESCE(properties->>'type', object_type), \
         COALESCE(NULLIF(properties->'properties'->>'resourceGroup', ''), NULLIF(properties->>'resource_group', ''), ''), \
         {eff_state} \
         FROM ontology_resource {failed_where} \
         ORDER BY updated_at DESC, id ASC LIMIT 6"
    );
    let stopped_where = if res_where.is_empty() {
        format!("WHERE {counted} AND {status} = 'stopped'")
    } else {
        format!("{res_where} AND {counted} AND {status} = 'stopped'")
    };
    let stopped_samples_sql = format!(
        "SELECT id, \
         COALESCE(properties->>'name', properties->>'title', id), \
         COALESCE(properties->>'type', object_type), \
         COALESCE(NULLIF(properties->'properties'->>'resourceGroup', ''), NULLIF(properties->>'resource_group', ''), ''), \
         {eff_state} \
         FROM ontology_resource {stopped_where} \
         ORDER BY updated_at DESC, id ASC LIMIT 5"
    );
    let finding_sub_pred = if is_sub_filtered {
        format!("AND {}", resource_ref_scope_sql("resource_ref", sub_clean))
    } else {
        String::new()
    };
    let top_findings_sql = format!(
        "WITH ranked AS ( \
           SELECT rule_id, severity, resource_ref, detected_at, \
                  row_number() OVER (PARTITION BY rule_id, severity ORDER BY detected_at DESC) AS rn \
           FROM ontology_finding WHERE state = 'open' {finding_sub_pred} \
         ), \
         agg AS ( \
           SELECT rule_id, severity, count(*) AS cnt \
           FROM ontology_finding WHERE state = 'open' {finding_sub_pred} \
           GROUP BY rule_id, severity \
         ), \
         samples AS ( \
           SELECT rule_id, severity, \
                  string_agg(resource_ref, ',' ORDER BY detected_at DESC) AS refs \
           FROM ranked WHERE rn <= 3 AND resource_ref <> '' \
           GROUP BY rule_id, severity \
         ) \
         SELECT a.rule_id, a.severity, a.cnt, COALESCE(s.refs, '') \
         FROM agg a LEFT JOIN samples s ON a.rule_id = s.rule_id AND a.severity = s.severity \
         ORDER BY CASE LOWER(a.severity) WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 ELSE 3 END, a.cnt DESC, a.rule_id ASC \
         LIMIT 5"
    );
    let q_win_iv = pg_quote_literal(dashboard_window_interval_sql(window));
    let win_bucket_secs: i64 = match window {
        "1m" => 10,
        "24h" => 14400,
        "7d" => 86400,
        "30d" => 259200,
        "1h" => 600,
        _ => 180,
    };
    // The step follows the recorded span, so a short record keeps its detail and the whole window is
    // still returned. Steps start on Korean time so a day bucket is a calendar day for the reader.
    let step_sql = dashboard_bucket_step_sql(win_bucket_secs);
    let buckets_sql = format!(
        "WITH anchor AS (SELECT COALESCE(max(created_at), NOW()) AS ts FROM audit_log), \
         win_rows AS ( \
           SELECT a.created_at, a.action_kind, EXTRACT(EPOCH FROM a.created_at)::bigint + 32400 AS ep \
           FROM audit_log a, anchor \
           WHERE a.created_at >= anchor.ts - CAST({q_win_iv} AS interval) \
         ), \
         span AS (SELECT COALESCE(max(ep) - min(ep), 0) AS span_s FROM win_rows), \
         step AS (SELECT ({step_sql})::bigint AS step_s FROM span), \
         binned AS ( \
           SELECT (ep / step_s) * step_s AS bkt_ep, action_kind, created_at FROM win_rows, step \
         ), \
         series AS ( \
           SELECT generate_series(min(bkt_ep), max(bkt_ep), (SELECT step_s FROM step)) AS bkt_ep FROM binned \
         ) \
         SELECT to_char(to_timestamp(series.bkt_ep) AT TIME ZONE 'UTC', \
           CASE WHEN (SELECT step_s FROM step) >= 86400 THEN 'MM/DD' \
                WHEN (SELECT step_s FROM step) >= 60 THEN 'MM/DD HH24:MI' ELSE 'HH24:MI:SS' END) AS bkt, \
         count(created_at), \
         count(*) FILTER (WHERE action_kind IN ('control_loop.compliant', 'audit.record', 'runtime.operational-state-recorded', 'measurement.control_loop.v1')), \
         count(*) FILTER (WHERE action_kind IN ('rca.hypothesis', 'control_loop.abstain', 'control_loop.t0_evaluate', 'control_loop.t1_evaluate', 'control_loop.t2_evaluate', 'analyzer.finding.detected') OR action_kind LIKE 'observation-campaign.%' OR action_kind LIKE 'observation_campaign.%'), \
         count(*) FILTER (WHERE action_kind IN ('risk_gate.unified', 'mimir.rule-source.observed') OR action_kind ILIKE '%escape%' OR action_kind ILIKE '%policy_violation%' OR action_kind ILIKE '%security%'), \
         count(*) FILTER (WHERE action_kind LIKE 'hil.%'), \
         to_char(to_timestamp(series.bkt_ep - 32400) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         (SELECT step_s FROM step) \
         FROM series LEFT JOIN binned USING (bkt_ep) GROUP BY series.bkt_ep ORDER BY series.bkt_ep DESC LIMIT 32"
    );
    // Return all real events matching the selected window (capped safely at 2000 for WebGL 60fps rendering)
    let scatter_sql = format!(
        "WITH anchor AS ( \
           SELECT GREATEST( \
             COALESCE((SELECT max(created_at) FROM audit_log), TIMESTAMPTZ 'epoch'), \
             COALESCE((SELECT max(observed_at) FROM inventory_observation_journal), TIMESTAMPTZ 'epoch') \
           ) AS ts \
         ) \
         SELECT a.seq, COALESCE(a.actor, 'fdai'), COALESCE(a.action_kind, 'audit.record'), \
         COALESCE(a.mode, 'shadow'), \
         COALESCE(a.entry->'payload'->>'resource_id', a.entry->>'resource_id', a.entry->>'target', ''), \
         COALESCE(a.entry->>'tier', a.entry->>'rca_tier', ''), \
         EXTRACT(EPOCH FROM a.created_at)::double precision, \
         to_char(a.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         EXTRACT(EPOCH FROM anchor.ts)::double precision, \
         COALESCE(a.entry->>'approval_id', a.entry->>'request_id', ''), \
         COALESCE(a.correlation_id, ''), \
         COALESCE(a.entry->>'rule_id', ''), \
         COALESCE(a.entry->>'action_type', ''), \
         COALESCE(a.entry->>'severity', ''), \
         COALESCE(a.entry->>'rca_cause', a.entry->>'reason', a.entry->>'t1_reason', ''), \
         COALESCE(a.entry->>'decision', a.entry->>'outcome', ''), \
         COALESCE(a.entry->>'idempotency_key', ''), \
         COALESCE(a.entry->>'resource_type', ''), \
         CASE WHEN COALESCE(a.entry->>'risk_score', '') ~ '^[0-9]+$' THEN (a.entry->>'risk_score')::bigint ELSE NULL END \
         FROM audit_log a, anchor \
         WHERE a.created_at >= anchor.ts - CAST({q_win_iv} AS interval) \
         ORDER BY a.created_at DESC, a.seq DESC LIMIT 2000"
    );
    let journal_sql = format!(
        "WITH anchor AS ( \
           SELECT GREATEST( \
             COALESCE((SELECT max(created_at) FROM audit_log), TIMESTAMPTZ 'epoch'), \
             COALESCE((SELECT max(observed_at) FROM inventory_observation_journal), TIMESTAMPTZ 'epoch') \
           ) AS ts \
         ) \
         SELECT j.watermark, COALESCE(j.subject_ref, ''), \
         COALESCE(j.mutation_kind, 'observed'), COALESCE(j.source_identity, 'inventory'), \
         EXTRACT(EPOCH FROM j.observed_at)::double precision, \
         to_char(j.observed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         COALESCE(j.subject_type, ''), \
         EXTRACT(EPOCH FROM anchor.ts)::double precision \
         FROM inventory_observation_journal j, anchor \
         WHERE j.observed_at >= anchor.ts - CAST({q_win_iv} AS interval) \
         ORDER BY j.observed_at DESC, j.watermark DESC LIMIT 300"
    );
    let hil_park_sql = "SELECT COALESCE(value->>'approval_id', REPLACE(key, 'hil_park:', '')), \
         COALESCE(value->>'correlation_id', ''), \
         COALESCE(value->>'target_resource_ref', ''), \
         COALESCE(value->>'rule_id', ''), \
         COALESCE(value->>'action_type', ''), \
         COALESCE(value->>'severity', ''), \
         COALESCE(value->>'status', ''), \
         COALESCE(value->'approval_context'->>'expires_at', value->>'expires_at', ''), \
         COALESCE(value->>'idempotency_key', '') \
         FROM state_kv WHERE key LIKE 'hil_park:%' ORDER BY updated_at DESC LIMIT 120";

    let audit_summary_sql = "SELECT count(*), \
         count(*) FILTER (WHERE mode = 'shadow'), \
         count(*) FILTER (WHERE mode = 'enforce'), \
         COALESCE(min(seq), 0), COALESCE(max(seq), 0), \
         max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), \
         count(*) FILTER (WHERE action_kind = 'hil.requested'), \
         count(*) FILTER (WHERE action_kind = 'hil.timeout'), \
         count(*) FILTER (WHERE LOWER(COALESCE(entry->>'tier', '')) = 't0'), \
         GREATEST(count(*) FILTER (WHERE LOWER(COALESCE(entry->>'tier', '')) = 't1'), COALESCE((SELECT count(*) FILTER (WHERE UPPER(tier) = 'T1') FROM llm_invocation), 0)), \
         GREATEST(count(*) FILTER (WHERE LOWER(COALESCE(entry->>'tier', '')) = 't2'), COALESCE((SELECT count(*) FILTER (WHERE UPPER(tier) = 'T2') FROM llm_invocation), 0)), \
         count(*) FILTER (WHERE action_kind = 'control_loop.compliant'), \
         count(*) FILTER (WHERE action_kind = 'control_loop.abstain'), \
         count(*) FILTER (WHERE action_kind = 'risk_gate.unified'), \
         count(*) FILTER (WHERE action_kind ILIKE '%escape%' OR action_kind ILIKE '%policy_violation%') \
         FROM audit_log";
    let actions_sql = "SELECT action_kind, count(*) FROM audit_log GROUP BY action_kind ORDER BY count(*) DESC LIMIT 10";
    let incident_scope = if is_sub_filtered {
        format!(" AND {}", incident_scope_sql(sub_clean))
    } else {
        String::new()
    };
    let incidents_sql = format!(
        "SELECT correlation_id, COALESCE({INCIDENT_STATE_SQL}, 'unknown'), COALESCE(projected_vertical, 'unattributed'), COALESCE(projected_severity, 'medium'), COALESCE(group_history_count, 0), COALESCE(canonical_opened_at, ''), COALESCE(canonical_incident_number, ''), COALESCE((history->0->'entry')::text, '') FROM operator_incident_projection WHERE {CURRENT_INCIDENT_PREDICATE_SQL}{incident_scope} ORDER BY last_seq DESC LIMIT 20"
    );
    // Counted over every row, not over the 20 most recent ones listed above.
    let incident_counts_sql = format!(
        "SELECT count(*), \
         count(*) FILTER (WHERE {INCIDENT_STATE_SQL} NOT IN ('resolved', 'closed')), \
         count(*) FILTER (WHERE LOWER(projected_vertical) = 'resilience'), \
         count(*) FILTER (WHERE LOWER(projected_vertical) IN ('change_safety', 'change-safety')), \
         count(*) FILTER (WHERE LOWER(projected_vertical) IN ('cost_governance', 'cost-governance')) \
         FROM operator_incident_projection WHERE {CURRENT_INCIDENT_PREDICATE_SQL}{incident_scope}"
    );
    let control_loop_sql = "SELECT COALESCE(value->>'gate_route', 'unknown'), count(*) FROM state_kv WHERE key LIKE 'measurement:control-loop:%' GROUP BY 1 ORDER BY count(*) DESC LIMIT 16";
    let baseline_cov_sql = if is_sub_filtered {
        // Same measure as the unscoped figure (results of the latest evaluation), limited to the
        // resources in scope. No evaluated resource in scope means no row, so "not measured".
        let scope_match = resource_scope_match_sql(sub_clean);
        format!(
            "SELECT count(*) FILTER (WHERE value->>'outcome' = 'violated'), count(*) FILTER (WHERE value->>'outcome' = 'compliant'), count(*) FILTER (WHERE value->>'outcome' = 'abstained'), COALESCE(max(value->>'evaluated_at'), '') FROM state_kv WHERE key LIKE 'baseline-evaluation:outcomes:%' AND regexp_replace(COALESCE(value->>'resource_ref', ''), '^resource:', '') IN (SELECT id FROM ontology_resource WHERE object_type = 'Resource' AND {scope_match}) HAVING count(*) > 0"
        )
    } else {
        "SELECT violated, compliant, abstained, completed_at FROM (SELECT COALESCE((value->>'violated_count')::bigint, 0) AS violated, COALESCE((value->>'compliant_count')::bigint, 0) AS compliant, COALESCE((value->>'abstained_count')::bigint, 0) AS abstained, COALESCE(value->>'completed_at', '') AS completed_at, 0 AS prio, updated_at AS ts FROM state_kv WHERE key = 'baseline-evaluation:latest' OR key LIKE 'baseline-evaluation:coverage:%' UNION ALL SELECT count(*) FILTER (WHERE state = 'open') AS violated, NULL::bigint AS compliant, NULL::bigint AS abstained, COALESCE(to_char(max(detected_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') AS completed_at, 1 AS prio, COALESCE(max(detected_at), NOW()) AS ts FROM ontology_finding HAVING count(*) > 0) sub ORDER BY prio ASC, ts DESC LIMIT 1".to_string()
    };
    let findings_sql = "SELECT COALESCE(value->>'signal', 'signal'), COALESCE(value->>'assessed_by', 'analyzer'), COALESCE(value->>'resource_ref', key), COALESCE(value->>'publication', 'recorded'), COALESCE(value->>'recorded_at', to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-receipt:%' ORDER BY updated_at DESC LIMIT 8";
    // The selector always lists every group, so another group can be picked while one is active.
    let subs_sql = resource_group_counts_sql(&format!("WHERE {counted}"), 50);
    let scoped_groups_sql = if is_sub_filtered {
        resource_group_counts_sql(&format!("{res_where} AND {counted}"), 50)
    } else {
        subs_sql.clone()
    };
    let rules_dom_sql = "SELECT COALESCE(value->>'rule_ref', ''), count(*), count(*) FILTER (WHERE value->>'outcome' = 'compliant'), count(*) FILTER (WHERE value->>'outcome' = 'violated'), count(*) FILTER (WHERE value->>'outcome' = 'abstained') FROM state_kv WHERE key LIKE 'baseline-evaluation:outcomes:%' GROUP BY 1 ORDER BY count(*) DESC LIMIT 200";
    let cost_runs_sql = "SELECT count(*) FROM cost_governance_analytics_run_receipt";
    let cl_dom_sql = "SELECT COALESCE(value->>'resource_type', ''), count(*), count(*) FILTER (WHERE value->>'gate_route' = 'compliant'), count(*) FILTER (WHERE value->>'gate_route' = 'hil'), count(*) FILTER (WHERE value->>'gate_route' = 'abstain') FROM state_kv WHERE key LIKE 'measurement:control-loop:%' GROUP BY 1 ORDER BY count(*) DESC LIMIT 100";
    let links_sql = if is_sub_filtered {
        let q_scope_like = quote_like_contains(&sub_scope_hash);
        let q_like = quote_like_contains(sub_clean);
        format!(
            "SELECT count(*) FROM ontology_link WHERE from_id ILIKE {q_scope_like} ESCAPE '\\' OR to_id ILIKE {q_scope_like} ESCAPE '\\' OR from_id ILIKE {q_like} ESCAPE '\\' OR to_id ILIKE {q_like} ESCAPE '\\'"
        )
    } else {
        "SELECT count(*) FROM ontology_link".to_string()
    };
    let finding_sev_sql = format!(
        "SELECT count(*) FILTER (WHERE LOWER(severity) IN ('critical', 'high')), count(*) FILTER (WHERE LOWER(severity) = 'medium'), count(*) FILTER (WHERE LOWER(severity) NOT IN ('critical', 'high', 'medium')) FROM ontology_finding WHERE state = 'open' {finding_sub_pred}"
    );

    let finding_rows_sql = observation_classes::findings_sql(&finding_sub_pred);
    let sign_scope = if is_sub_filtered {
        let q_like = quote_like_contains(sub_clean);
        let q_scope_like = quote_like_contains(&sub_scope_hash);
        format!("AND (value::text ILIKE {q_like} ESCAPE '\\' OR value::text ILIKE {q_scope_like} ESCAPE '\\')")
    } else {
        String::new()
    };
    let sign_rows_sql = observation_classes::signs_sql(&sign_scope);

    let audit_queries = [audit_summary_sql, &buckets_sql, actions_sql];
    let resource_queries = [
        res_stats_sql.as_str(),
        failed_samples_sql.as_str(),
        stopped_samples_sql.as_str(),
        subs_sql.as_str(),
        links_sql.as_str(),
        top_findings_sql.as_str(),
        finding_sev_sql.as_str(),
        scoped_groups_sql.as_str(),
    ];
    let incident_queries = [
        incidents_sql.as_str(),
        control_loop_sql,
        baseline_cov_sql.as_str(),
        findings_sql,
        incident_counts_sql.as_str(),
    ];
    let observation_queries = [finding_rows_sql.as_str(), sign_rows_sql.as_str()];
    let control_queries = [rules_dom_sql, cost_runs_sql, cl_dom_sql];
    let journal_queries = [journal_sql.as_str(), hil_park_sql, HIL_PARK_PENDING_COUNT_SQL];
    let (
        audit_batch,
        resource_batch,
        incident_batch,
        control_batch,
        scatter_res,
        journal_batch,
        code_issue_counts,
        observation_batch,
    ) = tokio::join!(
        db.query_many_readonly(&audit_queries),
        db.query_many_readonly(&resource_queries),
        db.query_many_readonly(&incident_queries),
        db.query_many_readonly(&control_queries),
        db.query_single_readonly(&scatter_sql),
        db.query_many_readonly(&journal_queries),
        crate::repos::operations::fetch_code_issue_counts(db),
        db.query_many_readonly(&observation_queries),
    );
    let audit_batch = audit_batch.unwrap_or_default();
    let resource_batch = resource_batch.unwrap_or_default();
    let incident_batch = incident_batch.unwrap_or_default();
    let control_batch = control_batch.unwrap_or_default();
    let journal_batch = journal_batch.unwrap_or_default();
    let audit_res = audit_batch.first().cloned().ok_or("audit_summary_missing");
    let buckets_res = audit_batch.get(1).cloned().ok_or("audit_buckets_missing");
    let actions_res = audit_batch.get(2).cloned().ok_or("audit_actions_missing");
    let res_stats = resource_batch
        .first()
        .cloned()
        .ok_or("resource_stats_missing");
    let failed_samples_res = resource_batch
        .get(1)
        .cloned()
        .ok_or("failed_samples_missing");
    let stopped_samples_res = resource_batch
        .get(2)
        .cloned()
        .ok_or("stopped_samples_missing");
    let subs_res = resource_batch
        .get(3)
        .cloned()
        .ok_or("subscription_samples_missing");
    let links_res = resource_batch.get(4).cloned().ok_or("link_count_missing");
    let top_findings_res = resource_batch.get(5).cloned().ok_or("top_findings_missing");
    let finding_sev_res = resource_batch
        .get(6)
        .cloned()
        .ok_or("finding_severity_missing");
    let scoped_groups_res = resource_batch
        .get(7)
        .cloned()
        .ok_or("scoped_groups_missing");
    let incidents_res = incident_batch.first().cloned().ok_or("incidents_missing");
    let control_loop_res = incident_batch.get(1).cloned().ok_or("control_loop_missing");
    let baseline_cov_res = incident_batch
        .get(2)
        .cloned()
        .ok_or("baseline_coverage_missing");
    let findings_res = incident_batch.get(3).cloned().ok_or("findings_missing");
    let incident_counts = incident_batch
        .get(4)
        .and_then(|res| res.rows.first().cloned())
        .unwrap_or_default();
    let rules_dom_res = control_batch.first().cloned().ok_or("rule_domains_missing");
    let cost_runs_res = control_batch.get(1).cloned().ok_or("cost_runs_missing");
    let cl_dom_res = control_batch
        .get(2)
        .cloned()
        .ok_or("control_domains_missing");
    let journal_res = journal_batch.first().cloned().ok_or("journal_missing");
    let hil_park_res = journal_batch.get(1).cloned().ok_or("hil_park_missing");
    let hil_park_pending = journal_batch
        .get(2)
        .and_then(|res| res.rows.first())
        .and_then(|row| cell_i64(row, 0));

    let (Ok(a), Ok(r)) = (audit_res, res_stats) else {
        return db.not_measured(
            "overview",
            "/api/v1/overview/dashboard",
            "postgres_unreachable",
        );
    };

    let ar = a.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let rr = r.rows.first().map(Vec::as_slice).unwrap_or(&[]);

    let event_count = cell_i64(ar, 0).unwrap_or(0);
    let shadow_count = cell_i64(ar, 1).unwrap_or(0);
    let enforce_count = cell_i64(ar, 2).unwrap_or(0);
    let min_seq = cell_i64(ar, 3).unwrap_or(0);
    let max_seq = cell_i64(ar, 4).unwrap_or(0);
    let latest_at = cell_str(ar, 5);
    let hil_requested = cell_i64(ar, 6).unwrap_or(0);
    let hil_timeout = cell_i64(ar, 7).unwrap_or(0);
    // Same definition as the live pulse; the audit-delta estimate is only a fallback when the
    // approval queue itself could not be read.
    let hil_pending = hil_park_pending.unwrap_or_else(|| (hil_requested - hil_timeout).max(0));
    let t0_count = cell_i64(ar, 8).unwrap_or(0);
    let t1_count = cell_i64(ar, 9).unwrap_or(0);
    let t2_count = cell_i64(ar, 10).unwrap_or(0);
    let compliant_audit = cell_i64(ar, 11).unwrap_or(0);
    let abstain_audit = cell_i64(ar, 12).unwrap_or(0);
    let risk_gate_audit = cell_i64(ar, 13).unwrap_or(0);
    let policy_escape_count = cell_i64(ar, 14).unwrap_or(0);

    let observed_resources = cell_i64(rr, 0).unwrap_or(0);
    let azure_resources = cell_i64(rr, 1).unwrap_or(0);
    let active_rules_count = cell_i64(rr, 2).unwrap_or(0);
    let succeeded_resources = cell_i64(rr, 3).unwrap_or(0);
    let failed_resources = cell_i64(rr, 4).unwrap_or(0);
    let unobserved_resources = cell_i64(rr, 5).unwrap_or(0);
    let stopped_resources = cell_i64(rr, 6).unwrap_or(0);
    let stateless_resources = cell_i64(rr, 7).unwrap_or(0);
    let delayed_resources = cell_i64(rr, 8).unwrap_or(0);
    let moving_resources = cell_i64(rr, 9).unwrap_or(0);
    let coverage_pct = if azure_resources > 0 {
        pct_rounded(
            (azure_resources - unobserved_resources).max(0),
            azure_resources,
        )
    } else {
        None
    };

    let mut failed_resource_samples: Vec<Value> = Vec::new();
    if let Ok(fq) = failed_samples_res {
        for row in &fq.rows {
            let id = cell_str(row, 0);
            let name = cell_str(row, 1);
            let rtype = cell_str(row, 2);
            let rg_raw = cell_str(row, 3);
            let rg = if rg_raw.is_empty() {
                extract_rg_from_arm_id(&id).unwrap_or_default()
            } else {
                rg_raw
            };
            let prov_state = cell_str(row, 4);
            failed_resource_samples.push(json!({
                "id": id,
                "name": name,
                "resource_type": rtype,
                "resource_group": rg,
                "provisioning_state": prov_state,
            }));
        }
    }

    let mut stopped_resource_samples: Vec<Value> = Vec::new();
    if let Ok(sq) = stopped_samples_res {
        for row in &sq.rows {
            let id = cell_str(row, 0);
            let name = cell_str(row, 1);
            let rtype = cell_str(row, 2);
            let rg_raw = cell_str(row, 3);
            let rg = if rg_raw.is_empty() {
                extract_rg_from_arm_id(&id).unwrap_or_default()
            } else {
                rg_raw
            };
            let state_str = cell_str(row, 4);
            stopped_resource_samples.push(json!({
                "resource_id": id,
                "name": name,
                "resource_type": rtype,
                "resource_group": rg,
                "state": state_str,
            }));
        }
    }

    let mut top_baseline_items: Vec<Value> = Vec::new();
    if let Ok(tfq) = top_findings_res {
        for row in &tfq.rows {
            let rule_id = cell_str(row, 0);
            let severity = cell_str(row, 1);
            let cnt = cell_i64(row, 2).unwrap_or(0);
            let refs_raw = cell_str(row, 3);
            let sample_refs: Vec<&str> = refs_raw.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
            let sample_resources: Vec<&str> =
                sample_refs.iter().map(|r| r.rsplit('/').next().unwrap_or(r)).collect();
            let summary = if sample_resources.is_empty() {
                format!("{rule_id} 규칙 위반 {cnt}건")
            } else {
                format!("대상: {} 외 ({cnt}건)", sample_resources.join(", "))
            };
            top_baseline_items.push(json!({
                "rule_id": rule_id,
                "severity": severity,
                "count": cnt,
                "sample_resources": sample_resources,
                "sample_refs": sample_refs,
                "summary": summary,
            }));
        }
    }
    let (sev_high, sev_med, sev_low) = finding_sev_res
        .ok()
        .and_then(|res| res.rows.into_iter().next())
        .map(|r| {
            (
                cell_i64(&r, 0),
                cell_i64(&r, 1),
                cell_i64(&r, 2),
            )
        })
        .unwrap_or((None, None, None));
    let top_baseline_findings = json!({
        "items": top_baseline_items,
        "severity_counts": {
            "high": sev_high,
            "medium": sev_med,
            "low": sev_low
        }
    });

    let mut by_action_kind = serde_json::Map::new();
    if let Ok(act) = actions_res {
        for row in &act.rows {
            let k = cell_str(row, 0);
            let v = cell_i64(row, 1).unwrap_or(0);
            if !k.is_empty() {
                by_action_kind.insert(k, json!(v));
            }
        }
    }

    let mut auto_route = compliant_audit;
    let mut approval_route = hil_requested;
    let mut deferred_route = abstain_audit;
    let mut denied_route = 0_i64;
    if let Ok(cl) = control_loop_res {
        if !cl.rows.is_empty() {
            auto_route = 0;
            approval_route = 0;
            deferred_route = 0;
            denied_route = 0;
            for row in &cl.rows {
                let route = cell_str(row, 0).to_ascii_lowercase();
                let cnt = cell_i64(row, 1).unwrap_or(0);
                match route.as_str() {
                    "compliant" | "auto" | "allow" => auto_route += cnt,
                    "hil" | "approval" => approval_route += cnt,
                    "deny" | "denied" | "block" => denied_route += cnt,
                    _ => deferred_route += cnt,
                }
            }
        }
    }

    let total_incidents = cell_i64(&incident_counts, 0);
    let active_incidents = cell_i64(&incident_counts, 1);
    let resilience_inc = cell_i64(&incident_counts, 2).unwrap_or(0);
    let change_safety_inc = cell_i64(&incident_counts, 3).unwrap_or(0);
    let cost_inc = cell_i64(&incident_counts, 4).unwrap_or(0);
    let mut recent_observations: Vec<Value> = Vec::new();
    let mut inc_by_corr: HashMap<String, (String, String, String)> = HashMap::new();

    if let Ok(inc) = incidents_res {
        for row in &inc.rows {
            let cid = cell_str(row, 0);
            let st = cell_str(row, 1);
            let vert = cell_str(row, 2);
            let sev = cell_str(row, 3);
            let hist_cnt = cell_i64(row, 4).unwrap_or(0);
            let opened = cell_str(row, 5);
            let inc_num = cell_str(row, 6);
            let entry: Value = serde_json::from_str(&cell_str(row, 7)).unwrap_or(Value::Null);
            if !cid.is_empty() {
                inc_by_corr.insert(cid.clone(), (sev.clone(), st.clone(), vert.clone()));
            }
            let is_open = !matches!(st.to_ascii_lowercase().as_str(), "resolved" | "closed");
            let vert_ko = vertical_label_ko(&vert);
            let sev_ko = severity_label_ko(&sev);
            let st_ko = status_label_ko(&st);
            let is_security = entry.get("incident_class").and_then(Value::as_str) == Some("security");
            let kind_ko = if is_security { "보안 인시던트" } else { "장애" };
            let (tone, badge_label) = if is_open {
                (if is_security { "sec" } else { "sre" }, format!("{kind_ko} · {sev_ko}"))
            } else {
                ("live", "해결 완료".to_string())
            };
            let inc_href = format!("/operations/incidents?item={}", encode_item_param(&cid));
            let mut observation = json!({
                "id": cid,
                "target": cid,
                "incident_number": if inc_num.is_empty() { Value::Null } else { json!(inc_num) },
                "observation_class": "incident",
                "is_security": is_security,
                "category": format!("{kind_ko} · {vert_ko} · 기록 {hist_cnt}건"),
                "status": st_ko,
                "raw_status": st,
                "raw_vertical": vert,
                "raw_severity": sev,
                "badge_label": badge_label,
                "tone": tone,
                "history_count": hist_cnt,
                "observed_at": opened,
                "deep_link_panel": "incidents",
                "deep_link_item": cid,
                "href": inc_href,
                "summary": format!("{vert_ko} 영역에서 '{sev_ko}' 수준 장애가 '{st_ko}' 상태로 추적 중입니다 (기록 {hist_cnt}건).")
            });
            if let Some(fields) = observation.as_object_mut() {
                fields.extend(incident_facts(&entry));
            }
            recent_observations.push(observation);
        }
    }

    if let Ok(fres) = findings_res {
        for row in &fres.rows {
            let sig = cell_str(row, 0);
            let assessed_by = cell_str(row, 1);
            let rref = cell_str(row, 2);
            let pub_state = cell_str(row, 3);
            let rec_at = cell_str(row, 4);
            let short_target = rref.rsplit('/').next().unwrap_or(&rref).to_string();
            let sig_ko = if sig.contains("cpu") {
                "호스트 CPU 이상"
            } else if sig.contains("mem") {
                "메모리 사용량 이상"
            } else if sig.contains("disk") {
                "디스크 이상"
            } else {
                "이상 징후 분석"
            };
            let pub_ko = status_label_ko(&pub_state);
            let finding_href = format!("/evidence/audit?item={}", encode_item_param(&rref));
            recent_observations.push(json!({
                "observation_class": "anomaly",
                "id": rref,
                "target": short_target,
                "category": format!("자동 분석 감지 · {sig_ko}"),
                "status": pub_ko,
                "raw_status": pub_state,
                "raw_signal": sig,
                "assessed_by": assessed_by,
                "badge_label": "이상 징후 · 확인 필요",
                "tone": if sig.contains("cpu") || sig.contains("mem") { "sre" } else { "sec" },
                "icon": resource_icon_for(&sig, &rref, "Resource"),
                "observed_at": rec_at,
                "deep_link_panel": "audit",
                "deep_link_item": rref,
                "href": finding_href,
                "summary": format!("분석기가 {short_target} 대상에서 '{sig_ko}' 신호를 감지해 {pub_ko} 상태로 기록했습니다.")
            }));
        }
    }

    let br_opt = baseline_cov_res
        .ok()
        .and_then(|res| res.rows.into_iter().next());
    let baseline_violated = br_opt.as_ref().and_then(|r| cell_i64(r, 0));
    let baseline_compliant = br_opt.as_ref().and_then(|r| cell_i64(r, 1));
    let baseline_abstained = br_opt.as_ref().and_then(|r| cell_i64(r, 2));
    let baseline_completed_at = br_opt.as_ref().map(|r| cell_str(r, 3)).unwrap_or_default();
    let code_security_issues = code_issue_counts.unwrap_or_default().total;
    let ontology_links_total = links_res
        .ok()
        .and_then(|res| res.rows.first().and_then(|r| cell_i64(r, 0)));
    let analyzer_findings_count = recent_observations
        .iter()
        .filter(|v| {
            v.get("assessed_by")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.trim().is_empty())
                || v.get("deep_link_panel").and_then(Value::as_str) == Some("audit")
                || v.get("badge_label")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.starts_with("분석 감지"))
        })
        .count() as i64;

    // `None` means that the read failed, which is not the same as zero.
    let observed = observation_batch.ok().filter(|batch| batch.len() == 2).map(|batch| {
        [
            observation_classes::finding_rows(&batch[0].rows),
            observation_classes::sign_rows(&batch[1].rows),
        ]
    });
    let mut class_counts = serde_json::Map::new();
    for name in ["open_findings", "open_vulnerabilities", "open_security_signs", "open_anomalies"] {
        class_counts.insert(name.to_string(), Value::Null);
    }
    for observed in observed.into_iter().flatten() {
        recent_observations.extend(observed.rows);
        for (name, count) in observed.counts {
            class_counts.insert(name.to_string(), json!(count));
        }
    }
    recent_observations.sort_by_key(observation_classes::rank);

    let mut time_buckets: Vec<Value> = Vec::new();
    if let Ok(bres) = buckets_res {
        for row in bres.rows.iter().rev() {
            let bkt_at = cell_str(row, 6);
            time_buckets.push(json!({
                "label": cell_str(row, 0),
                "bucket_at": if bkt_at.is_empty() { Value::Null } else { json!(bkt_at) },
                "bucket_seconds": cell_i64(row, 7),
                "total": cell_i64(row, 1).unwrap_or(0),
                "auto": cell_i64(row, 2).unwrap_or(0),
                "sre": cell_i64(row, 3).unwrap_or(0),
                "sec": cell_i64(row, 4).unwrap_or(0),
                "human": cell_i64(row, 5).unwrap_or(0),
            }));
        }
    }

    #[derive(Clone)]
    struct HilParkRow {
        approval_id: String,
        target_resource_ref: String,
        rule_id: String,
        action_type: String,
        severity: String,
        status: String,
        expires_at: String,
    }

    let mut hil_by_corr: HashMap<String, HilParkRow> = HashMap::new();
    let mut hil_by_id: HashMap<String, HilParkRow> = HashMap::new();
    let mut hil_by_idem: HashMap<String, HilParkRow> = HashMap::new();
    if let Ok(hres) = hil_park_res {
        for row in &hres.rows {
            let approval_id = cell_str(row, 0);
            let corr_id = cell_str(row, 1);
            let target_ref = cell_str(row, 2);
            let rule_id = cell_str(row, 3);
            let action_type = cell_str(row, 4);
            let severity = cell_str(row, 5);
            let status = cell_str(row, 6);
            let expires_at = cell_str(row, 7);
            let idem_key = cell_str(row, 8);
            let entry = HilParkRow {
                approval_id: approval_id.clone(),
                target_resource_ref: target_ref,
                rule_id,
                action_type,
                severity,
                status,
                expires_at,
            };
            if !corr_id.is_empty() {
                hil_by_corr.entry(corr_id).or_insert_with(|| entry.clone());
            }
            if !approval_id.is_empty() {
                hil_by_id
                    .entry(approval_id)
                    .or_insert_with(|| entry.clone());
            }
            if !idem_key.is_empty() {
                hil_by_idem.entry(idem_key).or_insert(entry);
            }
        }
    }

    struct RawScatterPoint {
        id: String,
        seq: Option<i64>,
        source_table: &'static str,
        series: &'static str,
        risk_score: Option<i64>,
        severity: &'static str,
        severity_band: i64,
        epoch: f64,
        recorded_at: String,
        actor: String,
        action_kind: String,
        target: String,
        resource_name: String,
        resource_ref: String,
        resource_type: String,
        rule_id: String,
        action_type: String,
        approval_id: Option<String>,
        approval_status: Option<String>,
        expires_at: Option<String>,
        correlation_id: String,
        reason: String,
        mode: String,
        tier: String,
        deep_link_panel: &'static str,
        deep_link_item: String,
        href: String,
    }

    let mut raw_scatter: Vec<RawScatterPoint> = Vec::new();
    let mut anchor_epoch: Option<f64> = None;
    if let Ok(sres) = scatter_res {
        for row in sres.rows.iter().rev() {
            let seq = cell_i64(row, 0).unwrap_or(0);
            let actor = cell_str(row, 1);
            let action_kind = cell_str(row, 2);
            let mode = cell_str(row, 3);
            let target_raw = cell_str(row, 4);
            let tier = cell_str(row, 5);
            let Some(ep) = cell_f64(row, 6) else {
                continue;
            };
            let rec_at = cell_str(row, 7);
            if anchor_epoch.is_none() {
                anchor_epoch = cell_f64(row, 8);
            }
            let entry_approval_id = cell_str(row, 9);
            let corr_id = cell_str(row, 10);
            let entry_rule_id = cell_str(row, 11);
            let entry_action_type = cell_str(row, 12);
            let entry_severity = cell_str(row, 13);
            let entry_reason = cell_str(row, 14);
            let entry_decision = cell_str(row, 15);
            let idem_key = cell_str(row, 16);
            let entry_res_type = cell_str(row, 17);
            let measured_risk_score = cell_i64(row, 18);

            let idem_base = idem_key
                .strip_suffix(":hil_request")
                .or_else(|| idem_key.strip_suffix(":hil_timeout"))
                .unwrap_or(&idem_key);
            let hil_match = if !corr_id.is_empty() {
                hil_by_corr.get(&corr_id)
            } else {
                None
            }
            .or_else(|| {
                if !entry_approval_id.is_empty() {
                    hil_by_id.get(&entry_approval_id)
                } else {
                    None
                }
            })
            .or_else(|| {
                if !idem_base.is_empty() {
                    hil_by_idem.get(idem_base)
                } else {
                    None
                }
            });
            let inc_match = if !corr_id.is_empty() {
                inc_by_corr.get(&corr_id)
            } else {
                None
            };

            let series = classify_audit_series(&action_kind);
            let rule_id = hil_match
                .filter(|h| !h.rule_id.is_empty())
                .map(|h| h.rule_id.clone())
                .unwrap_or(entry_rule_id);
            let action_type = hil_match
                .filter(|h| !h.action_type.is_empty())
                .map(|h| h.action_type.clone())
                .unwrap_or(entry_action_type);
            let raw_severity = hil_match
                .filter(|h| !h.severity.is_empty())
                .map(|h| h.severity.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    if !entry_severity.is_empty() {
                        Some(entry_severity.as_str())
                    } else {
                        inc_match.map(|(s, _, _)| s.as_str())
                    }
                })
                .unwrap_or("");
            let (severity, severity_band) = normalize_event_severity(raw_severity, &action_kind);

            let idem_ref = extract_resource_from_idempotency_key(&idem_key);
            let resource_ref = hil_match
                .filter(|h| !h.target_resource_ref.is_empty())
                .map(|h| h.target_resource_ref.clone())
                .unwrap_or_else(|| {
                    if !target_raw.is_empty() {
                        target_raw.clone()
                    } else if !idem_ref.is_empty() {
                        idem_ref
                    } else {
                        String::new()
                    }
                });
            let resource_name = if !resource_ref.is_empty() {
                resource_ref
                    .rsplit('/')
                    .next()
                    .unwrap_or(&resource_ref)
                    .to_string()
            } else {
                String::new()
            };
            let resource_type = if !entry_res_type.is_empty() {
                entry_res_type
            } else {
                infer_resource_type_from_ref(&resource_ref, &rule_id)
            };

            let approval_id = hil_match
                .filter(|h| !h.approval_id.is_empty())
                .map(|h| h.approval_id.clone())
                .or({
                    if !entry_approval_id.is_empty() {
                        Some(entry_approval_id)
                    } else {
                        None
                    }
                });
            let approval_status = if action_kind.eq_ignore_ascii_case("hil.timeout") {
                Some("expired".to_string())
            } else if let Some(h) = hil_match {
                if !h.status.is_empty() {
                    Some(h.status.clone())
                } else {
                    Some("pending".to_string())
                }
            } else if action_kind.starts_with("hil.") {
                Some("pending".to_string())
            } else {
                None
            };
            let expires_at = hil_match
                .filter(|h| !h.expires_at.is_empty())
                .map(|h| h.expires_at.clone());
            let reason = if !entry_reason.is_empty() {
                entry_reason
            } else {
                entry_decision
            };

            let display_target = if !resource_name.is_empty() {
                resource_name.clone()
            } else if !resource_type.is_empty() {
                resource_type.clone()
            } else if !rule_id.is_empty() {
                rule_id.clone()
            } else {
                String::new()
            };
            let audit_item_id = format!("audit:{seq}");
            let (deep_link_panel, deep_link_item, href) = resolve_audit_deep_link(
                seq,
                approval_id.as_deref(),
                &corr_id,
                series,
                &action_kind,
            );
            raw_scatter.push(RawScatterPoint {
                id: audit_item_id,
                seq: Some(seq),
                source_table: "audit_log",
                series,
                risk_score: measured_risk_score,
                severity,
                severity_band,
                epoch: ep,
                recorded_at: rec_at,
                actor,
                action_kind,
                target: display_target,
                resource_name,
                resource_ref,
                resource_type,
                rule_id,
                action_type,
                approval_id,
                approval_status,
                expires_at,
                correlation_id: corr_id,
                reason,
                mode,
                tier,
                deep_link_panel,
                deep_link_item,
                href,
            });
        }
    }

    let win_secs = dashboard_window_seconds(window);
    if let Ok(jres) = journal_res {
        for row in jres.rows.iter().rev() {
            let wm = cell_i64(row, 0).unwrap_or(0);
            let subj = cell_str(row, 1);
            let mkind = cell_str(row, 2);
            let src_id = cell_str(row, 3);
            let Some(ep) = cell_f64(row, 4) else {
                continue;
            };
            let obs_at = cell_str(row, 5);
            let raw_subj_type = cell_str(row, 6);
            if let Some(j_anchor) = cell_f64(row, 7) {
                if anchor_epoch.is_none_or(|cur| j_anchor > cur) {
                    anchor_epoch = Some(j_anchor);
                }
            }
            let in_window = match anchor_epoch {
                Some(a_ep) => ep >= a_ep - win_secs && ep <= a_ep + 5.0,
                None => true,
            };
            if !in_window {
                continue;
            }
            let short_subj = subj.rsplit('/').next().unwrap_or(&subj).to_string();
            let inferred_rt = if !raw_subj_type.trim().is_empty() {
                raw_subj_type.trim().to_string()
            } else {
                infer_resource_type_from_ref(&subj, "")
            };
            let dl_item = if subj.is_empty() {
                format!("journal:{wm}")
            } else {
                subj.clone()
            };
            let dl_href = format!("/governance/ontology?item={}", encode_item_param(&dl_item));
            raw_scatter.push(RawScatterPoint {
                id: format!("journal:{wm}"),
                seq: None,
                source_table: "inventory_observation_journal",
                series: "auto",
                risk_score: None,
                severity: "info",
                severity_band: 0,
                epoch: ep,
                recorded_at: obs_at,
                actor: src_id,
                action_kind: format!("inventory.{mkind}"),
                target: short_subj.clone(),
                resource_name: short_subj,
                resource_ref: subj,
                resource_type: inferred_rt,
                rule_id: String::new(),
                action_type: String::new(),
                approval_id: None,
                approval_status: None,
                expires_at: None,
                correlation_id: String::new(),
                reason: String::new(),
                mode: "shadow".to_string(),
                tier: "T0".to_string(),
                deep_link_panel: "ontology",
                deep_link_item: dl_item,
                href: dl_href,
            });
        }
    }

    raw_scatter.sort_by(|a, b| a.epoch.total_cmp(&b.epoch));
    let n_pts = raw_scatter.len();
    let min_ep = raw_scatter.first().map(|p| p.epoch).unwrap_or(0.0);
    let max_ep = raw_scatter.last().map(|p| p.epoch).unwrap_or(min_ep);
    let span_seconds = if n_pts >= 2 {
        (max_ep - min_ep).max(0.0).round() as i64
    } else {
        0
    };
    let same_day = raw_scatter
        .first()
        .zip(raw_scatter.last())
        .is_some_and(|(a, b)| {
            a.recorded_at.len() >= 10
                && b.recorded_at.len() >= 10
                && a.recorded_at.is_ascii()
                && b.recorded_at.is_ascii()
                && a.recorded_at[..10] == b.recorded_at[..10]
        });

    let default_axis = dashboard_window_default_axis(window);
    let axis_labels: Vec<String> = if n_pts >= 2 {
        let i1 = (n_pts - 1) / 3;
        let i2 = ((n_pts - 1) * 2) / 3;
        vec![
            short_utc_axis_label(&raw_scatter[0].recorded_at, same_day),
            short_utc_axis_label(&raw_scatter[i1].recorded_at, same_day),
            short_utc_axis_label(&raw_scatter[i2].recorded_at, same_day),
            short_utc_axis_label(&raw_scatter[n_pts - 1].recorded_at, same_day),
        ]
    } else if n_pts == 1 {
        vec![
            default_axis[0].to_string(),
            default_axis[1].to_string(),
            short_utc_axis_label(&raw_scatter[0].recorded_at, true),
            short_utc_axis_label(&raw_scatter[0].recorded_at, true),
        ]
    } else {
        default_axis.iter().map(|s| (*s).to_string()).collect()
    };

    let earliest_at = raw_scatter
        .first()
        .map(|p| p.recorded_at.clone())
        .unwrap_or_default();

    let server_now_epoch_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let server_now_sec = (server_now_epoch_ms as f64) / 1000.0;
    let anchor_epoch_ms = anchor_epoch
        .or(if n_pts > 0 { Some(max_ep) } else { None })
        .map(|ep| (ep * 1000.0).round() as i64);
    let earliest_epoch_ms = if n_pts > 0 {
        Some((min_ep * 1000.0).round() as i64)
    } else {
        None
    };
    let has_recent_events = anchor_epoch
        .or(if n_pts > 0 { Some(max_ep) } else { None })
        .is_some_and(|a_ep| (server_now_sec - a_ep).abs() <= win_secs);

    let anchor_sec = anchor_epoch
        .or(if n_pts > 0 { Some(max_ep) } else { None })
        .unwrap_or(server_now_sec);
    let window_start_sec = anchor_sec - win_secs;
    let window_start_epoch_ms = (window_start_sec * 1000.0).round() as i64;
    let window_end_epoch_ms = (anchor_sec * 1000.0).round() as i64;
    let is_burst_compressed = n_pts >= 2 && (span_seconds as f64) < (win_secs * 0.15);

    let scatter_points: Vec<Value> = raw_scatter
        .into_iter()
        .enumerate()
        .map(|(i, pt)| {
            // Pure timestamp-proportional placement (zero synthetic index distortion)
            let offset_ratio = if n_pts <= 1 {
                0.95_f64
            } else if max_ep > min_ep {
                (0.02 + ((pt.epoch - min_ep) / (max_ep - min_ep)).clamp(0.0, 1.0) * 0.96)
                    .clamp(0.02, 0.98)
            } else {
                let idx_ratio = (i as f64) / ((n_pts - 1) as f64);
                (0.08 + idx_ratio * 0.84).clamp(0.08, 0.92)
            };
            let window_offset_ratio = if win_secs > 0.0 {
                ((pt.epoch - window_start_sec) / win_secs).clamp(0.015, 0.99)
            } else {
                offset_ratio
            };
            let offset_rounded = (offset_ratio * 10000.0).round() / 10000.0;
            let win_offset_rounded = (window_offset_ratio * 10000.0).round() / 10000.0;
            let time_label = short_utc_axis_label(&pt.recorded_at, true);
            let recorded_epoch_ms = (pt.epoch * 1000.0).round() as i64;
            json!({
                "id": pt.id,
                "seq": pt.seq,
                "source_table": pt.source_table,
                "series": pt.series,
                "risk_score": pt.risk_score,
                "severity": pt.severity,
                "severity_band": pt.severity_band,
                "offset_ratio": offset_rounded,
                "window_offset_ratio": win_offset_rounded,
                "recorded_at": pt.recorded_at,
                "recorded_epoch_ms": recorded_epoch_ms,
                "time_label": time_label,
                "actor": pt.actor,
                "action_kind": pt.action_kind,
                "target": pt.target,
                "resource_name": pt.resource_name,
                "resource_ref": pt.resource_ref,
                "resource_type": pt.resource_type,
                "rule_id": pt.rule_id,
                "action_type": pt.action_type,
                "approval_id": pt.approval_id,
                "approval_status": pt.approval_status,
                "expires_at": pt.expires_at,
                "correlation_id": pt.correlation_id,
                "reason": pt.reason,
                "mode": pt.mode,
                "tier": pt.tier,
                "deep_link_panel": pt.deep_link_panel,
                "deep_link_item": pt.deep_link_item,
                "href": pt.href
            })
        })
        .collect();

    let timeline_meta = json!({
        "window": window,
        "window_seconds": win_secs as i64,
        "window_start_epoch_ms": window_start_epoch_ms,
        "window_end_epoch_ms": window_end_epoch_ms,
        "is_burst_compressed": is_burst_compressed,
        "server_now_epoch_ms": server_now_epoch_ms,
        "anchor_at": if latest_at.is_empty() { Value::Null } else { json!(latest_at) },
        "anchor_epoch_ms": anchor_epoch_ms,
        "earliest_at": if earliest_at.is_empty() { Value::Null } else { json!(earliest_at) },
        "earliest_epoch_ms": earliest_epoch_ms,
        "span_seconds": span_seconds,
        "point_count": scatter_points.len(),
        "has_recent_events": has_recent_events,
        "axis_labels": axis_labels,
        "forecast_status": "not-measured",
        "forecast_reason": "실측 예측 시계열이 수집되지 않아 미래(+5m) 영역은 미측정으로 분리 표시합니다."
    });

    let forecast = json!({
        "measurement_status": "not-measured",
        "horizon": "+5m",
        "points": [],
        "reason": "no_measured_forecast_series"
    });

    let az_subs_res = db
        .query_single_readonly(concat!(
            "SELECT COALESCE(NULLIF(properties->>'subscription_id',''), NULLIF(properties->'properties'->>'subscriptionId',''), CASE WHEN id LIKE 'scope-%' THEN split_part(id, '/', 1) WHEN id LIKE '/subscriptions/%' THEN split_part(id, '/', 3) ELSE '' END) AS sub_key, \
             count(*), \
             COALESCE(NULLIF(MAX(CASE WHEN LOWER(COALESCE(properties->>'type','')) = 'subscription' THEN COALESCE(properties->>'name','') END), ''), '') \
             FROM ontology_resource WHERE ", resource_kinds::counted_resource_sql!(), " \
             GROUP BY 1 ORDER BY 2 DESC LIMIT 1000",
        ))
        .await;
    let subscriptions: Vec<Value> = az_subs_res
        .ok()
        .map(|res| {
            res.rows
                .iter()
                .filter_map(|row| {
                    let raw = cell_str(row, 0);
                    let trimmed = raw.trim();
                    if trimmed.is_empty() || is_unattributed_subscription_key(trimmed) {
                        return None;
                    }
                    let cnt = cell_i64(row, 1).unwrap_or(0);
                    let display_name = cell_str(row, 2);
                    let prefix: String = trimmed.chars().take(8).collect();
                    let masked = if !display_name.is_empty() && display_name != trimmed {
                        display_name.clone()
                    } else if trimmed.len() > 10 {
                        format!("sub-{prefix}…")
                    } else {
                        trimmed.to_string()
                    };
                    Some(json!({
                        "id": trimmed,
                        "name": if display_name.is_empty() { Value::Null } else { json!(display_name) },
                        "scope_id": subscription_scope_hash(trimmed),
                        "label": format!("{masked} ({cnt}개 리소스)"),
                        "resource_count": cnt
                    }))
                })
                .collect()
        })
        .unwrap_or_default();

    let group_rows =
        |res: Result<fdai_adapter_postgres::PgQueryResult, &'static str>| -> Vec<Value> {
            res.map(|r| {
            r.rows
                .iter()
                .map(|row| json!({ "id": cell_str(row, 0), "count": cell_i64(row, 1).unwrap_or(0) }))
                .collect()
        })
        .unwrap_or_default()
        };
    let scope_options = group_rows(subs_res);
    let top_resource_groups = group_rows(scoped_groups_res);

    let mut d_res = (0_i64, 0_i64, 0_i64, 0_i64);
    let mut d_cs = (0_i64, 0_i64, 0_i64, 0_i64);
    let mut d_cg = (0_i64, 0_i64, 0_i64, 0_i64);
    let mut d_un = (0_i64, 0_i64, 0_i64, 0_i64);
    let mut has_baseline_rows = false;
    if let Ok(rdq) = rules_dom_res {
        for row in &rdq.rows {
            has_baseline_rows = true;
            let rref = cell_str(row, 0);
            let tot = cell_i64(row, 1).unwrap_or(0);
            let comp = cell_i64(row, 2).unwrap_or(0);
            let viol = cell_i64(row, 3).unwrap_or(0);
            let abst = cell_i64(row, 4).unwrap_or(0);
            let slot = match classify_rule_vertical(&rref) {
                "resilience" => &mut d_res,
                "change-safety" => &mut d_cs,
                "cost-governance" => &mut d_cg,
                _ => &mut d_un,
            };
            slot.0 += tot;
            slot.1 += comp;
            slot.2 += viol;
            slot.3 += abst;
        }
    }
    // When older baseline-evaluation:outcomes:* rows are pruned (>7d), derive domain breakdown
    // from live 7-day measurement:control-loop:*, analyzer findings, code-security, and cost receipts.
    if !has_baseline_rows {
        if let Ok(cldq) = cl_dom_res {
            for row in &cldq.rows {
                let rtype = cell_str(row, 0);
                let tot = cell_i64(row, 1).unwrap_or(0);
                let comp = cell_i64(row, 2).unwrap_or(0);
                let hil = cell_i64(row, 3).unwrap_or(0);
                let abst = cell_i64(row, 4).unwrap_or(0);
                let slot = match classify_rule_vertical(&rtype) {
                    "resilience" => &mut d_res,
                    "change-safety" => &mut d_cs,
                    "cost-governance" => &mut d_cg,
                    _ => &mut d_un,
                };
                slot.0 += tot;
                slot.1 += comp;
                slot.2 += hil;
                slot.3 += abst;
            }
        }
        d_res.0 += analyzer_findings_count;
        d_res.2 += analyzer_findings_count;
        d_cs.0 += code_security_issues;
        d_cs.2 += code_security_issues;
    }
    let cost_run_cnt = cost_runs_res
        .ok()
        .and_then(|res| res.rows.first().and_then(|r| cell_i64(r, 0)))
        .unwrap_or(0);

    // Incidents and cost runs are not evaluation verdicts. They are kept as their own part of the
    // total so the four parts always add up to it.
    let build_dom_row =
        |key: &str, label: &str, tone: &str, stats: (i64, i64, i64, i64), records: i64| {
            let (evaluated, comp, viol, abst) = stats;
            let other = (evaluated - comp - viol - abst).max(0) + records;
            let tot = comp + viol + abst + other;
            let pct = |n: i64| pct_rounded(n, tot).unwrap_or(0.0);
            json!({
                "key": key,
                "label": label,
                "tone": tone,
                "total": tot,
                "compliant": comp,
                "violated": viol,
                "abstained": abst,
                "other": other,
                "compliant_pct": pct(comp),
                "violated_pct": pct(viol),
                "abstained_pct": pct(abst),
                "other_pct": pct(other)
            })
        };
    let domain_breakdown = vec![
        build_dom_row(
            "resilience",
            "복원력 (Resilience)",
            "live",
            d_res,
            resilience_inc,
        ),
        build_dom_row(
            "change-safety",
            "변경 안전 (Change Safety)",
            "human",
            d_cs,
            change_safety_inc,
        ),
        build_dom_row(
            "cost-governance",
            "비용 거버넌스 (FinOps)",
            "sre",
            d_cg,
            cost_inc + cost_run_cnt,
        ),
        build_dom_row("unattributed", "미귀속 (별도 분리)", "neutral", d_un, 0),
    ];
    let live_pulses = crate::recent_live_pulse_samples(
        server_now_epoch_ms.saturating_sub((win_secs as i64) * 1000),
        360,
    )
    .await;

    let data = json!({
        "filters": {
            "subscription": subscription,
            "window": window,
        },
        "observed_resources": observed_resources,
        "azure_resources": azure_resources,
        "ontology_links_total": ontology_links_total,
        "succeeded_resources": succeeded_resources,
        "failed_resources": failed_resources,
        "stopped_resources": stopped_resources,
        "stateless_resources": stateless_resources,
        "unobserved_resources": unobserved_resources,
        "delayed_resources": delayed_resources,
        "moving_resources": moving_resources,
        "failed_resource_samples": failed_resource_samples,
        "stopped_resource_samples": stopped_resource_samples,
        "top_baseline_findings": top_baseline_findings,
        "coverage_pct": coverage_pct,
        "active_rules_count": active_rules_count,
        "last_recorded_at": if latest_at.is_empty() { Value::Null } else { json!(latest_at) },
        "posture": {
            "event_count": event_count,
            "shadow_count": shadow_count,
            "enforce_count": enforce_count,
            "shadow_share": ratio_opt(shadow_count, event_count),
            "enforce_share": ratio_opt(enforce_count, event_count),
            "policy_escape_count": policy_escape_count,
            "audit_sample": {
                "from_seq": min_seq,
                "through_seq": max_seq,
                "row_count": event_count
            }
        },
        "routing": {
            "by_tier": {
                "T0": t0_count,
                "T1": t1_count,
                "T2": t2_count
            },
            "by_outcome": {
                "auto": auto_route,
                "approval": approval_route,
                "deferred": deferred_route,
                "denied": denied_route
            },
            "by_action_kind": Value::Object(by_action_kind)
        },
        "signals": {
            "active_incidents": active_incidents,
            "total_incidents": total_incidents,
            "hil_pending": hil_pending,
            "hil_requested_total": hil_requested,
            "hil_timeout_total": hil_timeout,
            "risk_gate_evaluations": risk_gate_audit,
            "analyzer_findings_count": analyzer_findings_count,
            "code_security_issues": code_security_issues,
            "by_class": class_counts,
            "baseline_violated": baseline_violated,
            "baseline_compliant": baseline_compliant,
            "baseline_abstained": baseline_abstained,
            "baseline_completed_at": if baseline_completed_at.is_empty() { Value::Null } else { json!(baseline_completed_at) }
        },
        "vertical_signals": {
            "resilience": resilience_inc,
            "change_safety": change_safety_inc,
            "cost_governance": cost_inc
        },
        "time_buckets": time_buckets,
        "scatter_points": scatter_points,
        "live_pulses": live_pulses,
        "timeline_meta": timeline_meta,
        "forecast": forecast,
        "domain_breakdown": domain_breakdown,
        "recent_observations": recent_observations,
        "subscriptions": subscriptions,
        "scope_options": scope_options,
        "top_resource_groups": top_resource_groups
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "data": data
    })
}

pub async fn fetch_resources(
    db: &DbHandle,
    filter: &ResourceFilter<'_>,
    sort: Option<(&str, bool)>,
) -> Value {
    crate::icon_catalog::refresh_image_products(db).await;
    let lim = clamp_limit(filter.limit, 50, 200);
    let off = filter.offset.unwrap_or(0).min(100_000);
    let kind_sql = filter.kind_sql();
    let base_where_sql = build_resource_where_sql(filter);
    let only = |where_sql: &str, kind: &str| {
        if where_sql.is_empty() {
            format!("WHERE {kind}")
        } else {
            format!("{where_sql} AND {kind}")
        }
    };
    let where_sql = only(&base_where_sql, kind_sql);
    // How many parts the same filters would find. The switch for them says this number.
    let parts_sql = format!(
        "SELECT count(*) FROM ontology_resource {} AND NOT {}",
        only(&base_where_sql, resource_kinds::WITH_PARTS_SQL),
        resource_kinds::COUNTED_SQL
    );
    let sub_scope_filter = ResourceFilter {
        subscription: filter.subscription,
        resource_group: None,
        resource_type: "all",
        status: "all",
        env: None,
        tag: None,
        search: None,
        lens: filter.lens,
        with_parts: filter.with_parts,
        limit: None,
        offset: None,
    };
    let scope_where_sql = only(&build_resource_where_sql(&sub_scope_filter), kind_sql);

    let eff_state = effective_resource_state_sql();
    let filtered_count_sql = format!("SELECT count(*) FROM ontology_resource {where_sql}");
    let row_category_sql = resource_category_sql();
    let order_sql = resource_order_sql(sort.map(|(key, _)| key), sort.is_some_and(|(_, desc)| desc));
    let list_sql = format!(
        "SELECT id, object_type, \
         COALESCE(properties->>'name', properties->>'title', id), \
         COALESCE(properties->>'type', object_type), \
         COALESCE(properties->'properties'->>'providerType', properties->>'provider_type', object_type), \
         COALESCE(properties->'properties'->>'subscriptionId', ''), \
         {RESOURCE_GROUP_EXPR_SQL}, \
         COALESCE(properties->>'location', properties->'properties'->>'location', ''), \
         {eff_state}, \
         revision, \
         to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         COALESCE((properties->'properties'->'tags')::text, (properties->'tags')::text, '{{}}'), \
         COALESCE((properties->'agent_profile')::text, (properties->'properties'->'agent_profile')::text, 'null'), \
         COALESCE((properties->'self_hosted_llm_profile')::text, (properties->'properties'->'self_hosted_llm_profile')::text, 'null'), \
         {row_category_sql} \
         FROM ontology_resource {where_sql} \
         ORDER BY {order_sql} \
         LIMIT {lim} OFFSET {off}"
    );

    let status_key = state_reads::status_key_sql();
    let status_summary_sql = format!(
        "SELECT count(*), count(*), \
         count(*) FILTER (WHERE s = 'sre'), count(*) FILTER (WHERE s = 'live'), \
         count(*) FILTER (WHERE s = 'sec'), count(*) FILTER (WHERE s = 'neutral'), \
         COALESCE(to_char(MAX(updated_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
         count(*) FILTER (WHERE s = 'stopped'), count(*) FILTER (WHERE s = 'stateless'), \
         count(*) FILTER (WHERE s = 'delayed'), count(*) FILTER (WHERE s = 'moving') \
         FROM (SELECT updated_at, {status_key} AS s FROM ontology_resource {scope_where_sql} OFFSET 0) r"
    );

    let category_sql = resource_category_sql();
    let cat_summary_sql = format!(
        "SELECT cat, count(*) FROM (SELECT {category_sql} AS cat FROM ontology_resource {scope_where_sql}) c GROUP BY 1"
    );
    let rg_sql = resource_group_counts_sql(&scope_where_sql, 5000);
    let bands_sql = resource_bands_sql(
        &where_sql,
        &format!("({eff_state} IN {PROBLEM_STATES_SQL})"),
    );

    let (summary_res, cnt_res, list_res, rg_res, cov_res, cat_res, agent_cov_res, bands_res, parts_res, reads) = tokio::join!(
        db.query_single_readonly(&status_summary_sql),
        db.query_single_readonly(&filtered_count_sql),
        db.query_single_readonly(&list_sql),
        db.query_single_readonly(&rg_sql),
        db.query_single_readonly(
            "SELECT state_type, count(*), count(*) FILTER (WHERE complete = true) \
             FROM operational_state_transition_coverage \
             WHERE state_type <> 'resource.operational_state' GROUP BY state_type ORDER BY count(*) DESC LIMIT 40"
        ),
        db.query_single_readonly(&cat_summary_sql),
        db.query_single_readonly(
            "SELECT value::text FROM state_kv WHERE key = 'ai-agent-discovery:coverage:v1' LIMIT 1"
        ),
        db.query_single_readonly(&bands_sql),
        db.query_single_readonly(&parts_sql),
        state_reads::StateReads::load(db),
    );

    let (Ok(sum_q), Ok(cnt_q), Ok(list_q)) = (summary_res, cnt_res, list_res) else {
        return db.not_measured(
            "overview",
            "/api/v1/overview/resources",
            "postgres_unreachable",
        );
    };

    let sr = sum_q.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let total_all = cell_i64(sr, 0).unwrap_or(0);
    let azure_count = cell_i64(sr, 1).unwrap_or(0);
    let sre_count = cell_i64(sr, 2).unwrap_or(0);
    let live_count = cell_i64(sr, 3).unwrap_or(0);
    let sec_count = cell_i64(sr, 4).unwrap_or(0);
    let neutral_count = cell_i64(sr, 5).unwrap_or(0);
    let last_observed_at = cell_str(sr, 6);
    let stopped_count = cell_i64(sr, 7).unwrap_or(0);
    let stateless_count = cell_i64(sr, 8).unwrap_or(0);
    let delayed_count = cell_i64(sr, 9).unwrap_or(0);
    let moving_count = cell_i64(sr, 10).unwrap_or(0);
    let mut by_category = serde_json::Map::new();
    if let Ok(cat_q) = &cat_res {
        for key in [
            "vm",
            "aks",
            "db",
            "network",
            "security",
            "storage",
            "telemetry",
            "agent",
            "other",
        ] {
            let cnt = cat_q
                .rows
                .iter()
                .find(|row| cell_str(row, 0) == key)
                .and_then(|row| cell_i64(row, 1))
                .unwrap_or(0);
            by_category.insert(key.to_string(), json!(cnt));
        }
        by_category.insert("all".to_string(), json!(total_all));
    }

    let filtered_total = cnt_q.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);

    let items: Vec<Value> = list_q
        .rows
        .iter()
        .map(|row| {
            let id = cell_str(row, 0);
            let object_type = cell_str(row, 1);
            let name = cell_str(row, 2);
            let rtype = cell_str(row, 3);
            let provider_type = cell_str(row, 4);
            let sub_id = cell_str(row, 5);
            let rg_raw = cell_str(row, 6);
            let rg = if rg_raw.is_empty() {
                extract_rg_from_arm_id(&id).unwrap_or_default()
            } else {
                rg_raw
            };
            let location = cell_str(row, 7);
            let prov_state = cell_str(row, 8);
            let revision = cell_i64(row, 9).unwrap_or(0);
            let updated_at = cell_str(row, 10);
            let tags_raw = cell_str(row, 11);
            let tags_parsed: Value = serde_json::from_str(&tags_raw)
                .ok()
                .filter(Value::is_object)
                .unwrap_or_else(|| json!({}));
            let tags_val = sanitize_resource_tags(&tags_parsed);
            let agent_profile_raw = cell_str(row, 12);
            let agent_profile_val: Value = serde_json::from_str(&agent_profile_raw)
                .ok()
                .filter(Value::is_object)
                .unwrap_or(Value::Null);
            let self_hosted_llm_raw = cell_str(row, 13);
            let self_hosted_llm_val: Value = serde_json::from_str(&self_hosted_llm_raw)
                .ok()
                .filter(Value::is_object)
                .unwrap_or(Value::Null);

            let (status, status_label, tone) =
                resource_status_display(&object_type, &rtype, &prov_state, reads.is_late(&id));
            let icon = resource_icon_of(&id, &rtype, &provider_type, &object_type);
            let kind_ko = resource_kind_ko(&id, &rtype);
            let category = cell_str(row, 14);
            let is_ai_agent = category == "agent";

            let (sub_display, group_kind, group_icon, group_label) = if !rg.is_empty() {
                (
                    rg.clone(),
                    "resource-group",
                    "/azure-icons/resource-groups.svg",
                    "리소스 그룹",
                )
            } else if !sub_id.is_empty() {
                let prefix: String = sub_id.chars().take(8).collect();
                (
                    format!("sub-{prefix}"),
                    "subscription",
                    "/azure-icons/subscriptions.svg",
                    "구독",
                )
            } else {
                (
                    object_type.clone(),
                    "ontology",
                    "/azure-icons/resource-graph.svg",
                    "리소스 카탈로그",
                )
            };
            let rg_display = if rg.is_empty() {
                if !sub_id.is_empty() {
                    "구독 최상위".to_string()
                } else {
                    "기본 그룹".to_string()
                }
            } else {
                rg.clone()
            };
            let prov_display = provisioning_display(status, &prov_state);
            let loc_display = if location.is_empty() {
                "전역".to_string()
            } else {
                location.clone()
            };

            let subscription_display = if !sub_id.is_empty() {
                let prefix: String = sub_id.chars().take(8).collect();
                format!("sub-{prefix}...")
            } else {
                "연결 구독".to_string()
            };

            json!({
                "id": id,
                "name": name,
                "object_type": object_type,
                "type": provider_type,
                "resource_type": rtype,
                "category": category,
                "sub": sub_display,
                "subscription_id": if sub_id.is_empty() { Value::Null } else { json!(sub_id) },
                "subscription_display": subscription_display,
                "group_kind": group_kind,
                "group_icon": group_icon,
                "group_label": group_label,
                "rg": rg_display,
                "location": loc_display,
                "tags": tags_val,
                "is_ai_agent": is_ai_agent,
                "agent_profile": agent_profile_val,
                "self_hosted_llm_profile": self_hosted_llm_val,
                "status": status,
                "statusLabel": status_label,
                "tone": tone,
                "icon": icon,
                "revision": revision,
                "updated_at": updated_at,
                "checked_at": reads.checked_at(&id),
                "lineage": format!("{loc_display} · 갱신 {revision}회"),
                "axes": {
                    "resource": format!("{status_label} · {kind_ko}"),
                    "operation": match status {
                        "sre" => "저하 관측",
                        "sec" => "보안 점검 필요",
                        "stopped" => "중지 상태",
                        "live" | "stateless" => status_label,
                        _ => "관측 대기",
                    },
                    "provisioning": prov_display,
                    "serving": "미측정",
                    // No availability source is collected. Only a stopped resource is known to be down.
                    "availability": if status == "stopped" { "중지됨" } else { "미측정" },
                    "observation": if updated_at.is_empty() { "미수집".to_string() } else { updated_at.clone() }
                },
                "note": format!("실시간 관측 중인 {kind_ko}입니다 (갱신 {revision}회)."),
                "actionHref": format!("/operations/incidents?q={}", encode_item_param(&name))
            })
        })
        .collect();

    let mut resource_groups: Vec<Value> = Vec::new();
    if let Ok(rg_q) = rg_res {
        for row in &rg_q.rows {
            let rg = cell_str(row, 0);
            let cnt = cell_i64(row, 1).unwrap_or(0);
            if !rg.is_empty() {
                resource_groups.push(json!({ "name": rg, "count": cnt }));
            }
        }
    }

    // Null when it was not read, so the screen does not take it for "no groups".
    let resource_bands: Value = bands_res.map_or(Value::Null, |q| {
        q.rows
            .iter()
            .map(|row| {
                json!({
                    "name": cell_str(row, 0),
                    "count": cell_i64(row, 1).unwrap_or(0),
                    "problems": cell_i64(row, 2).unwrap_or(0),
                    "scopes": cell_str(row, 3).split(',').filter(|v| !v.is_empty()).collect::<Vec<_>>(),
                })
            })
            .collect()
    });

    let mut coverage_rows: Vec<Value> = Vec::new();
    if let Ok(cov_q) = cov_res {
        for row in &cov_q.rows {
            coverage_rows.push(json!({
                "state_type": cell_str(row, 0),
                "segments": cell_i64(row, 1).unwrap_or(0),
                "complete_segments": cell_i64(row, 2).unwrap_or(0),
            }));
        }
    }

    let agent_discovery_coverage: Value = agent_cov_res
        .ok()
        .and_then(|q| q.rows.into_iter().next())
        .and_then(|row| {
            let raw = cell_str(&row, 0);
            serde_json::from_str::<Value>(&raw).ok().filter(Value::is_object)
        })
        .unwrap_or(Value::Null);

    let coverage_pct = if azure_count > 0 {
        pct_rounded((azure_count - neutral_count).max(0), azure_count)
    } else {
        None
    };
    let data = json!({
        "filters": {
            "subscription": filter.subscription,
            "resource_group": filter.resource_group,
            "resource_type": filter.resource_type,
            "status": filter.status,
            "env": filter.env,
            "tag": filter.tag,
            "search": filter.search,
            "lens": filter.lens,
            "limit": lim,
            "offset": off,
            "sort": sort.map(|(key, _)| key),
            "dir": sort.map(|(_, desc)| if desc { "descending" } else { "ascending" })
        },
        "total_count": total_all,
        "filtered_count": filtered_total,
        "azure_resource_count": azure_count,
        "unobserved_count": neutral_count,
        "stopped_count": stopped_count,
        "coverage_pct": coverage_pct,
        "last_observed_at": if last_observed_at.is_empty() { Value::Null } else { json!(last_observed_at) },
        "last_checked_at": reads.oldest_read(),
        "complete": true,
        "status_counts": {
            "all": total_all,
            "live": live_count,
            "stateless": stateless_count,
            "sre": sre_count,
            "sec": sec_count,
            "stopped": stopped_count,
            "moving": moving_count,
            // Null when no read is recorded: then nobody knows whether one is late.
            "delayed": if reads.is_known() { json!(delayed_count) } else { Value::Null },
            "uncollected": neutral_count,
            "neutral": neutral_count
        },
        "facets": {
            "resource_groups": resource_groups,
            "bands": resource_bands,
            "by_category": by_category,
            "parts": parts_res.ok().and_then(|q| q.rows.first().and_then(|row| cell_i64(row, 0)))
        },
        "detection_coverage": {
            "source": "operational_state_transition_coverage",
            "by_state_type": coverage_rows
        },
        "agent_discovery_coverage": agent_discovery_coverage,
        "resources": items,
        "items": items
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "total": filtered_total,
        "limit": lim,
        "offset": off,
        "items": data.get("items").cloned().unwrap_or(Value::Null),
        "data": data
    })
}
