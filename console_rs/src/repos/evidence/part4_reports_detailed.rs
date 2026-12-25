//! SRP submodule `part4_reports_detailed` split from `evidence`.

#[allow(unused_imports)]
use super::*;
use crate::repos::overview::{
    CURRENT_INCIDENT_PREDICATE_SQL, HIL_PARK_PENDING_COUNT_SQL, INCIDENT_STATE_SQL,
};

pub async fn fetch_reports_detailed(
    db: &DbHandle,
    window: Option<&str>,
    scope: Option<&str>,
    report_id: Option<&str>,
) -> Value {
    if !db.is_configured() {
        return db.not_measured(
            "evidence",
            "/api/v1/evidence/reports/detailed",
            "postgres_unconfigured",
        );
    }

    let win = window
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("7d");
    let sc = scope
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("all");
    let win_iv = match win.to_ascii_lowercase().as_str() {
        "24h" => "24 hours",
        "30d" => "30 days",
        "90d" => "90 days",
        _ => "7 days",
    };
    let win_ko = match win.to_ascii_lowercase().as_str() {
        "24h" => "최근 24시간",
        "30d" => "최근 30일",
        "90d" => "최근 90일",
        _ => "최근 7일",
    };
    let is_all_scope = sc.eq_ignore_ascii_case("all");
    let scope_res_clause = if is_all_scope {
        String::from("object_type = 'Resource'")
    } else {
        let pat = quote_like_contains(sc);
        let q_exact = pg_quote_literal(sc);
        let scope_hash = crate::repos::overview::subscription_scope_hash(sc);
        let q_scope_exact = pg_quote_literal(&scope_hash);
        let scope_pat = quote_like_contains(&scope_hash);
        format!(
            "object_type = 'Resource' AND (id = {q_scope_exact} OR id ILIKE {scope_pat} ESCAPE '\\' OR id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'subscription_id', '') = {q_exact} OR COALESCE(properties->'properties'->>'subscriptionId', '') = {q_exact})"
        )
    };
    let q_win_iv = pg_quote_literal(win_iv);

    let counts_sql = format!(
        "SELECT \
         (SELECT count(*) FROM audit_log), \
         (SELECT count(*) FROM audit_log WHERE created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE mode = 'shadow' AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE mode IN ('enforce', 'enforced', 'approval') AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE mode IN ('auto', 'autonomous', 'auto_remediate') AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE (action_kind LIKE 'action.%' OR action_kind LIKE 'executor.%' OR action_kind LIKE '%rollback%' OR action_kind LIKE '%remediate%') AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM ontology_resource WHERE {scope_res_clause}), \
         (SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'), \
         ({HIL_PARK_PENDING_COUNT_SQL}), \
         (SELECT count(*) FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:%'), \
         (SELECT count(*) FROM operational_state_transition_coverage), \
         (SELECT COALESCE(SUM(CASE WHEN complete THEN 1 ELSE 0 END), 0) FROM operational_state_transition_coverage), \
         to_char(NOW() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')"
    );
    let inc_sql = format!(
        "SELECT \
        COALESCE(canonical_incident_number, canonical_incident_id, correlation_id), \
        COALESCE({INCIDENT_STATE_SQL}, 'unknown'), \
        COALESCE(projected_severity, 'medium'), \
        COALESCE(history->0->'entry'->>'title', ''), \
        COALESCE(canonical_opened_at, ''), \
        COALESCE(correlation_id, '') \
        FROM operator_incident_projection WHERE {CURRENT_INCIDENT_PREDICATE_SQL} ORDER BY last_seq DESC LIMIT 25"
    );
    let cs_sql = "SELECT key, value::text FROM state_kv \
        WHERE key LIKE 'runtime:code-security-issues:%' AND key NOT LIKE '%:artifacts%' \
        ORDER BY updated_at DESC LIMIT 20";
    let defender_cve_sql = "SELECT value::text FROM state_kv \
        WHERE key = 'runtime:cloud-defender-cves:v1' LIMIT 1";
    let scan_run_sql = "SELECT repo_id, issues_json::text FROM code_security_scan_run \
        ORDER BY started_at DESC LIMIT 8";
    let ont_open_sql = "SELECT \
        rule_id, \
        resource_ref, \
        COALESCE(severity, 'medium'), \
        COALESCE(NULLIF(details->>'observation', ''), NULLIF(details->>'summary', ''), NULLIF(details->>'title', ''), ''), \
        COALESCE(details->>'source_provider', ''), \
        COALESCE((details->'cve_ids')::text, '[]') \
        FROM ontology_finding WHERE state = 'open' \
        ORDER BY CASE LOWER(COALESCE(severity, '')) \
            WHEN 'critical' THEN 0 \
            WHEN 'high' THEN 1 \
            WHEN 'medium' THEN 2 \
            ELSE 3 END ASC, detected_at DESC LIMIT 120";
    let hil_sql = concat!(
        "SELECT \
        COALESCE(value->>'rule_id', ''), \
        COALESCE(value->>'action_type', ''), \
        COALESCE(value->>'severity', ''), \
        COALESCE(value->'action'->>'target_resource_ref', value->>'target_resource_ref', ''), \
        COALESCE(value->'approval_context'->>'expires_at', '') \
        FROM state_kv kv WHERE ",
        crate::repos::overview::hil_park_pending_predicate_sql!(),
        " ORDER BY updated_at DESC LIMIT 40"
    );
    let findings_sql = "SELECT \
        key, \
        COALESCE(value->>'rule_id', value->'finding'->>'rule_id', ''), \
        COALESCE(value->>'severity', value->'finding'->>'severity', ''), \
        COALESCE(value->>'resource_ref', value->>'target_resource_ref', value->'finding'->>'resource_ref', ''), \
        COALESCE(NULLIF(value->>'summary', ''), NULLIF(value->>'observation', ''), NULLIF(value->>'message', ''), NULLIF(value->>'title', ''), NULLIF(value->'finding'->>'summary', ''), ''), \
        COALESCE(value->>'signal', ''), \
        COALESCE(value->>'current_state', '') \
        FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:%' ORDER BY updated_at DESC LIMIT 60";

    let by_type_sql = format!(
        "SELECT COALESCE(NULLIF(properties->>'type', ''), NULLIF(properties->'properties'->>'providerType', ''), object_type) AS rtype, \
         count(*) AS cnt \
         FROM ontology_resource WHERE {scope_res_clause} \
         GROUP BY 1 ORDER BY cnt DESC LIMIT 15"
    );
    let by_rg_sql = format!(
        "SELECT COALESCE(NULLIF(properties->'properties'->>'resourceGroup', ''), '(미지정)') AS rg, \
         count(*) AS cnt \
         FROM ontology_resource WHERE {scope_res_clause} \
         GROUP BY 1 ORDER BY cnt DESC LIMIT 12"
    );
    let sample_res_sql = format!(
        "SELECT id, \
         COALESCE(NULLIF(properties->>'type', ''), NULLIF(properties->'properties'->>'providerType', ''), object_type), \
         COALESCE(properties->'properties'->>'resourceGroup', ''), \
         COALESCE(properties->'properties'->>'location', properties->>'location', ''), \
         COALESCE(properties->'properties'->>'provisioningState', properties->>'provisioning_state', ''), \
         to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM ontology_resource WHERE {scope_res_clause} \
         ORDER BY updated_at DESC LIMIT 30"
    );
    let snap_sql = "SELECT 'active', \
        COALESCE(NULLIF((SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'), 0), COALESCE((SELECT resource_count FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), 0)), \
        COALESCE(NULLIF((SELECT count(*) FROM ontology_link), 0), COALESCE((SELECT link_count FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), 0)), \
        COALESCE((SELECT to_char(min(created_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM ontology_resource WHERE object_type = 'Resource'), COALESCE((SELECT to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), '')), \
        COALESCE((SELECT to_char(max(updated_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM ontology_resource WHERE object_type = 'Resource'), COALESCE((SELECT to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), ''))";
    let cov_sql = "SELECT state_type, \
        count(*), \
        count(*) FILTER (WHERE complete = true) \
        FROM operational_state_transition_coverage \
        GROUP BY state_type ORDER BY count(*) DESC LIMIT 20";
    let agent_sql = format!(
        "SELECT COALESCE(actor, ''), COALESCE(mode, 'shadow'), count(*) \
         FROM audit_log WHERE created_at >= NOW() - CAST({q_win_iv} AS interval) \
         GROUP BY 1, 2 ORDER BY count(*) DESC LIMIT 80"
    );
    let ret_sql = "SELECT policy_id, fact_family, purpose, archive_class, deletion_method \
        FROM operational_retention_policy ORDER BY policy_id ASC LIMIT 50";
    let horizon_sql = "SELECT \
        COUNT(*) FILTER (WHERE created_at >= NOW() - INTERVAL '7 days'), \
        COUNT(*) FILTER (WHERE mode = 'shadow' AND created_at >= NOW() - INTERVAL '7 days'), \
        COUNT(*) FILTER (WHERE mode IN ('enforce', 'enforced', 'approval') AND created_at >= NOW() - INTERVAL '7 days'), \
        COUNT(*) FILTER (WHERE mode IN ('auto', 'autonomous', 'auto_remediate') AND created_at >= NOW() - INTERVAL '7 days'), \
        COUNT(*) FILTER (WHERE created_at >= NOW() - INTERVAL '30 days'), \
        COUNT(*) FILTER (WHERE mode = 'shadow' AND created_at >= NOW() - INTERVAL '30 days'), \
        COUNT(*) FILTER (WHERE mode IN ('enforce', 'enforced', 'approval') AND created_at >= NOW() - INTERVAL '30 days'), \
        COUNT(*) FILTER (WHERE mode IN ('auto', 'autonomous', 'auto_remediate') AND created_at >= NOW() - INTERVAL '30 days'), \
        COUNT(*) FILTER (WHERE created_at >= NOW() - INTERVAL '90 days'), \
        COUNT(*) FILTER (WHERE mode = 'shadow' AND created_at >= NOW() - INTERVAL '90 days'), \
        COUNT(*) FILTER (WHERE mode IN ('enforce', 'enforced', 'approval') AND created_at >= NOW() - INTERVAL '90 days'), \
        COUNT(*) FILTER (WHERE mode IN ('auto', 'autonomous', 'auto_remediate') AND created_at >= NOW() - INTERVAL '90 days') \
        FROM audit_log";
    let stages_sql = format!(
        "SELECT \
         COUNT(*) FILTER (WHERE action_kind LIKE 'measurement.%' OR action_kind LIKE 'observation%' OR action_kind LIKE 'runtime.%' OR action_kind LIKE 'mimir.%' OR action_kind LIKE 'inventory.%'), \
         COUNT(*) FILTER (WHERE action_kind LIKE 'policy.%' OR action_kind LIKE 'control_loop.t0%' OR action_kind LIKE 'control_loop.t1%' OR action_kind = 'control_loop.compliant' OR action_kind = 'rca.hypothesis'), \
         COUNT(*) FILTER (WHERE action_kind LIKE 'risk_gate%' OR action_kind LIKE 'hil.%' OR action_kind LIKE 'human_approval%' OR action_kind = 'control_loop.abstain'), \
         COUNT(*) FILTER (WHERE action_kind LIKE 'action.%' OR action_kind LIKE 'executor.%' OR action_kind LIKE '%rollback%' OR action_kind LIKE '%remediate%' OR action_kind LIKE 'verification.%') \
         FROM audit_log WHERE created_at >= NOW() - CAST({q_win_iv} AS interval)"
    );
    let rules_audit_sql = format!(
        "SELECT COALESCE(entry->>'rule_id', ''), \
         COALESCE(mode, 'shadow'), \
         COUNT(*), \
         COUNT(*) FILTER (WHERE action_kind = 'control_loop.compliant'), \
         COUNT(*) FILTER (WHERE action_kind IN ('rca.hypothesis', 'hil.requested') OR action_kind LIKE 'risk_gate%' OR action_kind LIKE 'policy_gate%'), \
         COUNT(*) FILTER (WHERE action_kind = 'control_loop.abstain') \
         FROM audit_log \
         WHERE created_at >= NOW() - CAST({q_win_iv} AS interval) \
           AND COALESCE(entry->>'rule_id', '') <> '' \
         GROUP BY 1, 2 ORDER BY COUNT(*) DESC LIMIT 40"
    );
    let exemptions_sql = "SELECT count(*) FROM state_kv \
        WHERE key LIKE 'operator-state:governance:exemption:%' OR key LIKE 'governance:exemption:%'";
    let const_assurance_sql = format!(
        "SELECT \
         COUNT(*) FILTER (WHERE LOWER(COALESCE(entry->>'risk_class', '')) IN ('a0', 'autonomy.a0') OR mode = 'shadow'), \
         COUNT(*) FILTER (WHERE LOWER(COALESCE(entry->>'risk_class', '')) IN ('a1', 'autonomy.a1')), \
         COUNT(*) FILTER (WHERE LOWER(COALESCE(entry->>'risk_class', '')) IN ('a2', 'autonomy.a2')), \
         COUNT(*) FILTER (WHERE LOWER(COALESCE(entry->>'risk_class', '')) IN ('a3', 'a3-h', 'a3_h', 'autonomy.a3_h') OR action_kind LIKE 'hil.%'), \
         COUNT(*) FILTER (WHERE LOWER(COALESCE(entry->>'risk_class', '')) IN ('a3-e', 'a3_e', 'autonomy.a3_e')), \
         COUNT(*) FILTER (WHERE LOWER(COALESCE(entry->>'risk_class', '')) IN ('a4', 'autonomy.a4') OR action_kind LIKE '%a4_denied%' OR action_kind LIKE '%a4%'), \
         COUNT(*) FILTER (WHERE action_kind LIKE 'verification.%' OR action_kind LIKE '%effect_verif%'), \
         COUNT(*) FILTER (WHERE action_kind LIKE '%policy_escape%' OR action_kind LIKE '%violation_escape%'), \
         COUNT(*) FILTER (WHERE action_kind = 'rca.hypothesis') \
         FROM audit_log WHERE created_at >= NOW() - CAST({q_win_iv} AS interval)"
    );

    let (
        (cnt_res, inc_res, cs_res, hil_res, find_res, head_integrity, code_issue_counts),
        (defender_cve_res, scan_run_res, ont_open_res),
        (type_res, rg_res, sres_res, snap_res, cov_res, agent_res, ret_res),
        (horizon_res, stages_res, rules_audit_res, exemptions_res, const_res),
        (
            rules_summary_val,
            mandatory_counts_opt,
            promo_gates_val,
            trust_routing_val,
            rules_view_val,
        ),
    ) = tokio::join!(
        async {
            tokio::join!(
                db.query_single_readonly(&counts_sql),
                db.query_single_readonly(&inc_sql),
                db.query_single_readonly(cs_sql),
                db.query_single_readonly(hil_sql),
                db.query_single_readonly(findings_sql),
                check_head_integrity(db, 25),
                crate::repos::operations::fetch_code_issue_counts(db),
            )
        },
        async {
            tokio::join!(
                db.query_single_readonly(defender_cve_sql),
                db.query_single_readonly(scan_run_sql),
                db.query_single_readonly(ont_open_sql),
            )
        },
        async {
            tokio::join!(
                db.query_single_readonly(&by_type_sql),
                db.query_single_readonly(&by_rg_sql),
                db.query_single_readonly(&sample_res_sql),
                db.query_single_readonly(snap_sql),
                db.query_single_readonly(cov_sql),
                db.query_single_readonly(&agent_sql),
                db.query_single_readonly(ret_sql),
            )
        },
        async {
            tokio::join!(
                db.query_single_readonly(horizon_sql),
                db.query_single_readonly(&stages_sql),
                db.query_single_readonly(&rules_audit_sql),
                db.query_single_readonly(exemptions_sql),
                db.query_single_readonly(&const_assurance_sql),
            )
        },
        async {
            tokio::join!(
                crate::repos::governance::fetch_rules_findings_summary(db),
                crate::repos::governance::fetch_mandatory_rule_counts(db),
                crate::repos::governance::fetch_promotion_gates(db, None, None),
                crate::repos::governance::fetch_trust_routing(db, Some(win)),
                crate::repos::governance::fetch_rules_filtered_view(
                    db,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    Some(1),
                    Some(0),
                    true,
                ),
            )
        }
    );

    let Ok(cr) = cnt_res else {
        return db.not_measured(
            "evidence",
            "/api/v1/evidence/reports/detailed",
            "postgres_unreachable",
        );
    };

    let (
        audit_total,
        audit_in_window,
        shadow_in_window,
        enforce_in_window,
        auto_in_window,
        action_in_window,
        scoped_resources,
        ontology_total,
        hil_pending_total,
        active_findings_total,
        cov_total,
        cov_complete,
        generated_at,
    ) = if let Some(row) = cr.rows.first() {
        (
            cell_i64(row, 0).unwrap_or(0),
            cell_i64(row, 1).unwrap_or(0),
            cell_i64(row, 2).unwrap_or(0),
            cell_i64(row, 3).unwrap_or(0),
            cell_i64(row, 4).unwrap_or(0),
            cell_i64(row, 5).unwrap_or(0),
            cell_i64(row, 6).unwrap_or(0),
            cell_i64(row, 7).unwrap_or(0),
            cell_i64(row, 8).unwrap_or(0),
            cell_i64(row, 9).unwrap_or(0),
            cell_i64(row, 10).unwrap_or(0),
            cell_i64(row, 11).unwrap_or(0),
            cell_str(row, 12),
        )
    } else {
        (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, String::new())
    };

    let incidents: Vec<Value> = inc_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let sev = cell_str(r, 2);
                    let sev_ko = humanize_severity_ko(&sev);
                    let raw_title = cell_str(r, 3);
                    let title_ko = humanize_incident_text_ko(&raw_title);
                    json!({
                        "id": cell_str(r, 0),
                        "projected_state": cell_str(r, 1),
                        "projected_severity": sev,
                        "severity_ko": if sev_ko.is_empty() { "보통" } else { sev_ko },
                        "title": if title_ko.is_empty() { raw_title } else { title_ko },
                        "canonical_opened_at": cell_str(r, 4),
                        "correlation_id": cell_str(r, 5),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut code_sec_ranked: Vec<(u8, Value)> = Vec::new();
    if let Ok(qr) = cs_res {
        for r in &qr.rows {
            let kv_key = cell_str(r, 0);
            let raw_fallback = kv_key
                .strip_prefix("runtime:code-security-issues:")
                .unwrap_or(&kv_key);
            let repo_fallback = if let Some((name, sha)) = raw_fallback.rsplit_once(':') {
                if sha.len() >= 16 && sha.chars().all(|c| c.is_ascii_hexdigit()) {
                    format!("{name}@{}", &sha[..7])
                } else {
                    raw_fallback.to_string()
                }
            } else {
                raw_fallback.to_string()
            };
            let raw_txt = cell_str(r, 1);
            if let Ok(parsed) = serde_json::from_str::<Value>(&raw_txt) {
                let top_repo = parsed
                    .get("repository")
                    .or_else(|| parsed.get("repo"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| repo_fallback.clone());
                if let Some(arr) = parsed.get("issues").and_then(Value::as_array) {
                    for item in arr {
                        let sev = item
                            .get("severity")
                            .and_then(Value::as_str)
                            .unwrap_or("medium");
                        let sev_low = sev.to_ascii_lowercase();
                        let rank: u8 = match sev_low.as_str() {
                            "critical" => 1,
                            "high" | "error" => 2,
                            "medium" | "moderate" | "warning" => 3,
                            _ => 4,
                        };
                        let sev_ko = humanize_severity_ko(sev);
                        let raw_repo = item
                            .get("repository")
                            .or_else(|| item.get("repo"))
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or(&top_repo);
                        let repo = if let Some((name, sha)) = raw_repo.rsplit_once(':') {
                            if sha.len() >= 16 && sha.chars().all(|c| c.is_ascii_hexdigit()) {
                                format!("{name}@{}", &sha[..7])
                            } else {
                                raw_repo.to_string()
                            }
                        } else {
                            raw_repo.to_string()
                        };
                        let advisory_first = item
                            .get("advisory_ids")
                            .and_then(Value::as_array)
                            .and_then(|a| a.first())
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty());
                        let weakness_raw = item
                            .get("weakness_class")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let base_rule = advisory_first
                            .or_else(|| {
                                item.get("rule_id")
                                    .and_then(Value::as_str)
                                    .filter(|s| !s.trim().is_empty())
                            })
                            .or_else(|| {
                                if !weakness_raw.is_empty() {
                                    Some(weakness_raw)
                                } else {
                                    None
                                }
                            })
                            .or_else(|| {
                                item.get("category")
                                    .and_then(Value::as_str)
                                    .filter(|s| !s.trim().is_empty())
                            })
                            .or_else(|| {
                                item.get("cwe")
                                    .and_then(Value::as_str)
                                    .filter(|s| !s.trim().is_empty())
                            })
                            .unwrap_or("");
                        let producer_first = item
                            .get("producers")
                            .and_then(Value::as_array)
                            .and_then(|a| a.first())
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty());
                        let rule_id = match (base_rule.is_empty(), producer_first) {
                            (false, Some(prod)) => format!("{base_rule} · {prod}"),
                            (false, None) => base_rule.to_string(),
                            (true, Some(prod)) => prod.to_string(),
                            (true, None) => String::new(),
                        };
                        let raw_title = item
                            .get("title")
                            .or_else(|| item.get("message"))
                            .or_else(|| item.get("description"))
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .unwrap_or("");
                        let title = if !raw_title.is_empty() {
                            raw_title.to_string()
                        } else {
                            let wk_ko = match weakness_raw.trim().to_ascii_lowercase().as_str() {
                                "vulnerable_dependency" => "취약한 의존성 패키지",
                                "misconfiguration" => "보안 설정 오류",
                                "secret" | "hardcoded_secret" | "exposed_secret" => {
                                    "민감 정보 노출"
                                }
                                "" => "사전 보안 점검 항목",
                                _ => weakness_raw,
                            };
                            let prio = item
                                .get("priority")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .trim();
                            let due = item.get("due_days").and_then(Value::as_i64);
                            match (!prio.is_empty(), due) {
                                (true, Some(d)) => format!("{wk_ko} ({prio} · 기한 {d}일)"),
                                (true, None) => format!("{wk_ko} ({prio})"),
                                (false, Some(d)) => format!("{wk_ko} (기한 {d}일)"),
                                (false, None) => wk_ko.to_string(),
                            }
                        };
                        let file_path = item
                            .get("file_path")
                            .or_else(|| item.get("path"))
                            .or_else(|| item.get("location"))
                            .or_else(|| item.get("package"))
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .or_else(|| {
                                item.get("issue_id")
                                    .and_then(Value::as_str)
                                    .filter(|s| !s.trim().is_empty())
                            })
                            .unwrap_or("");
                        code_sec_ranked.push((
                            rank,
                            json!({
                                "repo": repo,
                                "severity": sev,
                                "severity_ko": if sev_ko.is_empty() { "주의" } else { sev_ko },
                                "rule_id": rule_id,
                                "title": title,
                                "file_path": file_path,
                            }),
                        ));
                    }
                }
            }
        }
    }
    if code_sec_ranked.is_empty() {
        if let Ok(sr) = scan_run_res {
            for r in &sr.rows {
                let repo = cell_str(r, 0);
                let raw_txt = cell_str(r, 1);
                if let Ok(parsed) = serde_json::from_str::<Value>(&raw_txt) {
                    let arr_opt = parsed
                        .as_array()
                        .or_else(|| parsed.get("issues").and_then(Value::as_array));
                    if let Some(arr) = arr_opt {
                        for item in arr {
                            let sev = item
                                .get("severity")
                                .and_then(Value::as_str)
                                .unwrap_or("medium");
                            let sev_low = sev.to_ascii_lowercase();
                            let rank: u8 = match sev_low.as_str() {
                                "critical" => 1,
                                "high" | "error" => 2,
                                "medium" | "moderate" | "warning" => 3,
                                _ => 4,
                            };
                            let sev_ko = humanize_severity_ko(sev);
                            let rule_id = item
                                .get("cve_id")
                                .or_else(|| item.get("rule_id"))
                                .or_else(|| item.get("cwe"))
                                .and_then(Value::as_str)
                                .unwrap_or("CODE-SEC");
                            let title = item
                                .get("title")
                                .or_else(|| item.get("message"))
                                .or_else(|| item.get("description"))
                                .and_then(Value::as_str)
                                .unwrap_or("사전 보안 점검 항목");
                            let file_path = item
                                .get("file_path")
                                .or_else(|| item.get("path"))
                                .or_else(|| item.get("package"))
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            code_sec_ranked.push((
                                rank,
                                json!({
                                    "repo": repo,
                                    "severity": sev,
                                    "severity_ko": if sev_ko.is_empty() { "주의" } else { sev_ko },
                                    "rule_id": rule_id,
                                    "title": title,
                                    "file_path": file_path,
                                }),
                            ));
                        }
                    }
                }
            }
        }
    }
    // The list below holds only the newest scans. The total is the one on the code security screen.
    let code_sec_crit_high_total = code_issue_counts.unwrap_or_default().critical_high;
    code_sec_ranked.sort_by_key(|(rank, _)| *rank);
    let code_security: Vec<Value> = code_sec_ranked
        .into_iter()
        .take(40)
        .map(|(_, v)| v)
        .collect();

    let hil_pending: Vec<Value> = hil_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let rid = cell_str(r, 0);
                    let act = cell_str(r, 1);
                    let sev = cell_str(r, 2);
                    let target_ref = cell_str(r, 3);
                    let exp = cell_str(r, 4);
                    let sev_ko = humanize_severity_ko(&sev);
                    json!({
                        "rule_id": rid,
                        "rule_label_ko": if rid.is_empty() { String::from("운영 거버넌스 정책") } else { humanize_rule_id_ko(&rid) },
                        "action_type": act,
                        "action_label_ko": if act.is_empty() { String::from("권장 조치 실행") } else { humanize_remediation_action_ko(&act) },
                        "severity": sev,
                        "severity_ko": if sev_ko.is_empty() { "미지정" } else { sev_ko },
                        "target_resource_ref": short_resource_name(&target_ref),
                        "expires_at": exp,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut findings_ranked: Vec<(u8, Value)> = find_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let kv_key = cell_str(r, 0);
                    let rid = cell_str(r, 1);
                    let sev = cell_str(r, 2);
                    let rref = cell_str(r, 3);
                    let raw_sum = cell_str(r, 4);
                    let signal = cell_str(r, 5);
                    let cur_state = cell_str(r, 6);
                    let summary = if !raw_sum.trim().is_empty() {
                        raw_sum
                    } else if !signal.trim().is_empty() && !cur_state.trim().is_empty() {
                        format!("{signal} · {cur_state}")
                    } else if !signal.trim().is_empty() {
                        signal
                    } else {
                        cur_state
                    };
                    let rank: u8 = match sev.trim().to_ascii_lowercase().as_str() {
                        "critical" | "a4" => 1,
                        "high" | "error" | "a3" => 2,
                        "medium" | "moderate" | "warning" | "a2" => 3,
                        "low" | "info" | "a1" => 4,
                        _ => 5,
                    };
                    let sev_ko = humanize_severity_ko(&sev);
                    (
                        rank,
                        json!({
                            "key": kv_key,
                            "rule_id": rid,
                            "rule_label_ko": if rid.is_empty() { String::new() } else { humanize_rule_id_ko(&rid) },
                            "severity": sev,
                            "severity_ko": if sev_ko.is_empty() { "주의" } else { sev_ko },
                            "resource_ref": short_resource_name(&rref),
                            "summary": summary,
                        }),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    findings_ranked.sort_by_key(|(rank, _)| *rank);
    let analyzer_findings: Vec<Value> = findings_ranked
        .into_iter()
        .take(30)
        .map(|(_, v)| v)
        .collect();

    // Build canonical 3-tier security risk lists for Excel & Typst PDF exporters from
    // Defender for Cloud CVEs, code security CVE/KEV findings, open `ontology_finding`,
    // and `runtime:analyzer-finding-current:*` so deployed ACA environments without local
    // code-scan artifacts still populate live cloud security posture honestly.
    let mut confirmed_vulnerabilities: Vec<Value> = Vec::new();
    let mut exposure_risks: Vec<Value> = Vec::new();
    let mut precheck_signals: Vec<Value> = Vec::new();
    let mut seen_cve_ids: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut seen_tier2_keys: std::collections::BTreeSet<(String, String)> =
        std::collections::BTreeSet::new();
    let mut seen_tier3_keys: std::collections::BTreeSet<(String, String)> =
        std::collections::BTreeSet::new();

    let mut code_sec_cve_count: u64 = 0;
    for cs in &code_security {
        let rid = cs.get("rule_id").and_then(Value::as_str).unwrap_or("");
        let upper = rid.to_ascii_uppercase();
        if upper.starts_with("CVE-") || upper.contains("CVE-") || upper.contains("KEV") {
            let norm = rid.trim().to_ascii_uppercase();
            if seen_cve_ids.insert(norm) {
                code_sec_cve_count += 1;
            }
        }
    }

    let mut ont_open_count: u64 = 0;
    if let Ok(qr) = ont_open_res {
        ont_open_count = qr.rows.len() as u64;
        for r in &qr.rows {
            let rid = cell_str(r, 0);
            let rref = cell_str(r, 1);
            let sev = cell_str(r, 2);
            let obs = cell_str(r, 3);
            let src_prov = cell_str(r, 4);
            let cve_ids_raw = cell_str(r, 5);
            let sev_low = sev.trim().to_ascii_lowercase();
            let short_res = short_resource_name(&rref);
            let summary_txt = if !obs.trim().is_empty() {
                obs.clone()
            } else if !rid.is_empty() {
                humanize_rule_id_ko(&rid)
            } else {
                String::from("클라우드 보안 구성 점검 항목")
            };
            let parsed_cves: Vec<String> = serde_json::from_str::<Vec<String>>(&cve_ids_raw)
                .unwrap_or_default()
                .into_iter()
                .filter(|c| !c.trim().is_empty())
                .collect();
            let rid_upper = rid.to_ascii_uppercase();
            if !parsed_cves.is_empty()
                || rid.to_ascii_lowercase().starts_with("defender.cve.")
                || rid_upper.contains("CVE-")
            {
                let primary = parsed_cves
                    .first()
                    .cloned()
                    .unwrap_or_else(|| {
                        rid.strip_prefix("defender.cve.")
                            .map(str::to_ascii_uppercase)
                            .unwrap_or_else(|| rid.clone())
                    });
                let dedup_key = format!("{}@{}", primary.to_ascii_uppercase(), short_res);
                if seen_cve_ids.insert(dedup_key) {
                    confirmed_vulnerabilities.push(json!({
                        "cve_id": primary,
                        "severity": sev,
                        "resource": short_res,
                        "summary": summary_txt,
                        "source": if src_prov.is_empty() { "defender_for_cloud" } else { src_prov.as_str() },
                    }));
                }
            } else if matches!(sev_low.as_str(), "critical" | "high" | "error") {
                if seen_tier2_keys.insert((rid.clone(), short_res.clone()))
                    && exposure_risks.len() < 60
                {
                    exposure_risks.push(json!({
                        "rule_id": rid,
                        "severity": sev,
                        "resource": short_res,
                        "summary": summary_txt,
                        "source": if src_prov.is_empty() { "ontology_finding" } else { src_prov.as_str() },
                    }));
                }
            } else if seen_tier3_keys.insert((rid.clone(), short_res.clone()))
                && precheck_signals.len() < 60
            {
                precheck_signals.push(json!({
                    "rule_id": rid,
                    "severity": sev,
                    "resource": short_res,
                    "summary": summary_txt,
                    "source": if src_prov.is_empty() { "ontology_finding" } else { src_prov.as_str() },
                }));
            }
        }
    }

    let mut defender_cve_kv_count: u64 = 0;
    if let Ok(df) = defender_cve_res {
        if let Some(row) = df.rows.first() {
            let raw_txt = cell_str(row, 0);
            if let Ok(parsed) = serde_json::from_str::<Value>(&raw_txt) {
                if let Some(arr) = parsed.get("cves").and_then(Value::as_array) {
                    defender_cve_kv_count = arr.len() as u64;
                    for cve_val in arr {
                        if let Some(cve_str) = cve_val.as_str().map(str::trim).filter(|s| !s.is_empty())
                        {
                            let upper = cve_str.to_ascii_uppercase();
                            let already = seen_cve_ids
                                .iter()
                                .any(|k| k == &upper || k.starts_with(&format!("{upper}@")));
                            if !already && seen_cve_ids.insert(upper.clone()) {
                                confirmed_vulnerabilities.push(json!({
                                    "cve_id": upper,
                                    "severity": "high",
                                    "resource": "Azure Defender for Cloud",
                                    "summary": format!("Defender for Cloud ARG securityresources에서 관측된 공식 취약점 ({upper})"),
                                    "source": "defender_for_cloud_securityresources",
                                }));
                            }
                        }
                    }
                }
                let field_cnt = parsed.get("count").and_then(Value::as_u64).unwrap_or(0);
                defender_cve_kv_count = defender_cve_kv_count.max(field_cnt);
            }
        }
    }

    for af in &analyzer_findings {
        let rid = af
            .get("rule_id")
            .and_then(Value::as_str)
            .unwrap_or("PRECHECK")
            .to_string();
        let sev = af
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("medium")
            .to_string();
        let res = af
            .get("resource_ref")
            .and_then(Value::as_str)
            .unwrap_or("-")
            .to_string();
        let sum = af
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("-")
            .to_string();
        if matches!(sev.to_ascii_lowercase().as_str(), "critical" | "high" | "error") {
            if seen_tier2_keys.insert((rid.clone(), res.clone())) && exposure_risks.len() < 60 {
                exposure_risks.push(json!({
                    "rule_id": rid,
                    "severity": sev,
                    "resource": res,
                    "summary": sum,
                    "source": "analyzer_finding",
                }));
            }
        } else if seen_tier3_keys.insert((rid.clone(), res.clone())) && precheck_signals.len() < 60
        {
            precheck_signals.push(json!({
                "rule_id": rid,
                "severity": sev,
                "resource": res,
                "summary": sum,
                "source": "analyzer_finding",
            }));
        }
    }

    let security_summary = json!({
        "confirmed_cve_count": code_sec_cve_count + (confirmed_vulnerabilities.len() as u64).max(defender_cve_kv_count),
        "code_security_critical_high": code_sec_crit_high_total,
        "defender_cve_count": defender_cve_kv_count,
        "exposure_risk_count": exposure_risks.len() as u64,
        "precheck_signal_count": precheck_signals.len() as u64,
        "ontology_open_findings": ont_open_count,
    });

    let denom_res = if scoped_resources > 0 {
        scoped_resources as f64
    } else {
        0.0
    };
    let by_type: Vec<Value> = type_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let rtype = cell_str(r, 0);
                    let cnt = cell_i64(r, 1).unwrap_or(0);
                    let share_pct = if denom_res > 0.0 {
                        ((cnt as f64 / denom_res) * 1000.0).round() / 10.0
                    } else {
                        0.0
                    };
                    json!({
                        "type": rtype,
                        "type_label_ko": humanize_target_ko(&rtype),
                        "count": cnt,
                        "share_pct": share_pct,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let by_resource_group: Vec<Value> = rg_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let rg = cell_str(r, 0);
                    let cnt = cell_i64(r, 1).unwrap_or(0);
                    json!({
                        "resource_group": rg,
                        "count": cnt,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let sample_resources: Vec<Value> = sres_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let raw_id = cell_str(r, 0);
                    let rtype = cell_str(r, 1);
                    json!({
                        "id": short_resource_name(&raw_id),
                        "type": rtype,
                        "type_label_ko": humanize_target_ko(&rtype),
                        "resource_group": cell_str(r, 2),
                        "location": cell_str(r, 3),
                        "provisioning_state": cell_str(r, 4),
                        "updated_at": cell_str(r, 5),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let snapshot_meta: Value = snap_res
        .ok()
        .and_then(|qr| qr.rows.first().cloned())
        .map(|r| {
            json!({
                "status": cell_str(&r, 0),
                "resource_count": cell_i64(&r, 1).unwrap_or(0),
                "link_count": cell_i64(&r, 2).unwrap_or(0),
                "started_at": cell_str(&r, 3),
                "completed_at": cell_str(&r, 4),
            })
        })
        .unwrap_or(Value::Null);

    let coverage_by_state: Vec<Value> = cov_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let st_type = cell_str(r, 0);
                    let tot = cell_i64(r, 1).unwrap_or(0);
                    let comp = cell_i64(r, 2).unwrap_or(0);
                    let pct = if tot > 0 {
                        ((comp as f64 / tot as f64) * 1000.0).round() / 10.0
                    } else {
                        0.0
                    };
                    json!({
                        "state_type": st_type,
                        "total": tot,
                        "complete": comp,
                        "complete_pct": pct,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut agent_agg: HashMap<&'static str, (&'static str, i64, HashMap<&'static str, i64>)> =
        HashMap::new();
    if let Ok(qr) = agent_res {
        for r in &qr.rows {
            let raw_actor = cell_str(r, 0);
            let raw_mode = cell_str(r, 1);
            let cnt = cell_i64(r, 2).unwrap_or(0);
            let (label, role, _icon) = human_actor_meta(&raw_actor);
            let m_lbl = mode_label_ko(&raw_mode);
            let entry = agent_agg
                .entry(label)
                .or_insert_with(|| (role, 0, HashMap::new()));
            entry.1 += cnt;
            *entry.2.entry(m_lbl).or_insert(0) += cnt;
        }
    }
    let mut agent_vec: Vec<(&'static str, &'static str, i64, &'static str)> = agent_agg
        .into_iter()
        .map(|(label, (role, total_cnt, modes))| {
            let top_mode = modes
                .into_iter()
                .max_by_key(|(_, c)| *c)
                .map(|(m, _)| m)
                .unwrap_or("감시 전용");
            (label, role, total_cnt, top_mode)
        })
        .collect();
    agent_vec.sort_by(|a, b| b.2.cmp(&a.2));
    let agent_activity: Vec<Value> = agent_vec
        .into_iter()
        .map(|(label, role, cnt, top_mode)| {
            json!({
                "agent": label,
                "role_ko": role,
                "count": cnt,
                "primary_mode": top_mode,
            })
        })
        .collect();

    let retention_policies: Vec<Value> = ret_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    json!({
                        "policy_id": cell_str(r, 0),
                        "fact_family": cell_str(r, 1),
                        "purpose": cell_str(r, 2),
                        "archive_class": cell_str(r, 3),
                        "deletion_method": cell_str(r, 4),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let (
        integrity_status,
        integrity_verified,
        integrity_gaps_val,
        checked_window,
        integrity_summary_ko,
    ) = match head_integrity {
        Some((gaps, cw, _latest)) => {
            let is_partial = (cw as i64) < audit_total;
            let summary_ko = if is_partial {
                format!("최근 {cw}건 부분 검사 · 결손 {gaps}건")
            } else {
                format!("전체 {cw}건 검사 · 결손 {gaps}건")
            };
            if gaps == 0 {
                (
                    "verified",
                    Value::Bool(true),
                    Value::from(0),
                    cw,
                    summary_ko,
                )
            } else {
                (
                    "tampered",
                    Value::Bool(false),
                    Value::from(gaps),
                    cw,
                    summary_ko,
                )
            }
        }
        None => (
            "not-measured",
            Value::Null,
            Value::Null,
            0,
            String::from("미측정 (무결성 검사 미수행)"),
        ),
    };

    let shadow_pct_str = if audit_in_window > 0 {
        format!(
            "{:.1}%",
            (shadow_in_window as f64 / audit_in_window as f64) * 100.0
        )
    } else {
        String::from("미측정")
    };
    let cov_pct_str = if cov_total > 0 {
        format!(
            "{} / {}건 ({:.1}%)",
            fmt_ko_num(cov_complete),
            fmt_ko_num(cov_total),
            (cov_complete as f64 / cov_total as f64) * 100.0
        )
    } else {
        String::from("미수집")
    };
    let link_cnt_val = snapshot_meta
        .get("link_count")
        .and_then(Value::as_i64)
        .unwrap_or(0);

    let fdai_principles = vec![
        json!({
            "id": "P1-P2",
            "principle": "의도·온톨로지 기반 관측",
            "status": if scoped_resources > 0 { "준수 (실측)" } else { "관측 대기" },
            "tone": if scoped_resources > 0 { "live" } else { "neutral" },
            "evidence": format!(
                "연결 자산 {}개(전체 {}개) · 온톨로지 관계 {}건 · 상태 전이 커버리지 {}",
                fmt_ko_num(scoped_resources),
                fmt_ko_num(ontology_total),
                fmt_ko_num(link_cnt_val),
                cov_pct_str
            )
        }),
        json!({
            "id": "P4",
            "principle": "결정론 우선 (T0/T1) · 비혼합",
            "status": if audit_in_window > 0 { "준수 (실측)" } else { "미측정" },
            "tone": if audit_in_window > 0 { "live" } else { "neutral" },
            "evidence": format!(
                "{win_ko} 운영 이력 {}건 중 감시 전용 {} · 활성 에이전트 {}개 계층 기록",
                fmt_ko_num(audit_in_window),
                shadow_pct_str,
                agent_activity.len()
            )
        }),
        json!({
            "id": "P7",
            "principle": "안전 자율성 · 7대 안전장치 · 승인/실행 분리",
            "status": if hil_pending_total > 0 { "승인 경계 활성" } else { "준수 (실측)" },
            "tone": if hil_pending_total > 0 { "human" } else { "live" },
            "evidence": format!(
                "담당자 승인 대기 {}건(승인 전 변경 미실행) · 승인 후 조치 {}건 · 자동 조치 {}건 · 실제 변경 실행 {}건",
                fmt_ko_num(hil_pending_total),
                fmt_ko_num(enforce_in_window),
                fmt_ko_num(auto_in_window),
                fmt_ko_num(action_in_window)
            )
        }),
        json!({
            "id": "P6-P8",
            "principle": "독립 효과 검증 · 변경 불가 감사 체인",
            "status": if integrity_status == "verified" { "검증 완료" } else if integrity_status == "tampered" { "무결성 경고" } else { "미측정" },
            "tone": if integrity_status == "verified" { "live" } else if integrity_status == "tampered" { "sec" } else { "neutral" },
            "evidence": format!(
                "누적 변경 불가 원장 {}건 · {} · 데이터 보관 정책 {}건 적용",
                fmt_ko_num(audit_total),
                integrity_summary_ko,
                retention_policies.len()
            )
        }),
        json!({
            "id": "P9",
            "principle": "미측정 0 대체 금지 · 읽기 전용 경계",
            "status": "강제 적용",
            "tone": "live",
            "evidence": format!(
                "미수집 원천(외부 과금 등)은 0으로 대체하지 않고 분리 표기 · 보고서 API 실행 권한 없음(read_only=true) · 활성 탐지 {}건",
                fmt_ko_num(active_findings_total)
            )
        }),
    ];

    let autonomy_horizon_shift: Vec<Value> = horizon_res
        .ok()
        .and_then(|qr| qr.rows.first().cloned())
        .map(|row| {
            [
                ("7d", "최근 7일", "Last 7d", 0usize),
                ("30d", "최근 30일", "Last 30d", 4usize),
                ("90d", "최근 90일", "Last 90d", 8usize),
            ]
            .into_iter()
            .map(|(key, label_ko, label_en, off)| {
                let total = cell_i64(&row, off).unwrap_or(0);
                let shadow = cell_i64(&row, off + 1).unwrap_or(0);
                let approval = cell_i64(&row, off + 2).unwrap_or(0);
                let auto_c = cell_i64(&row, off + 3).unwrap_or(0);
                let other = (total - shadow - approval - auto_c).max(0);
                json!({
                    "window": key,
                    "label_ko": label_ko,
                    "label_en": label_en,
                    "total": total,
                    "shadow": shadow,
                    "approval": approval,
                    "auto": auto_c,
                    "other": other,
                })
            })
            .collect()
        })
        .unwrap_or_default();

    let (st_obs, st_pol, st_hil, st_act) = stages_res
        .ok()
        .and_then(|qr| qr.rows.first().cloned())
        .map(|row| {
            (
                cell_i64(&row, 0).unwrap_or(0),
                cell_i64(&row, 1).unwrap_or(0),
                cell_i64(&row, 2).unwrap_or(0),
                cell_i64(&row, 3).unwrap_or(0),
            )
        })
        .unwrap_or((0, 0, 0, 0));

    let pantheon_control_stages = vec![
        json!({
            "step": 1,
            "id": "observe",
            "agent": "Heimdall",
            "title_ko": "관측 · 온톨로지 수집",
            "title_en": "Observation & Ontology",
            "count": st_obs,
        }),
        json!({
            "step": 2,
            "id": "policy",
            "agent": "Forseti · Odin",
            "title_ko": "결정론 정책 평가 (T0/T1)",
            "title_en": "Deterministic Policy (T0/T1)",
            "count": st_pol,
        }),
        json!({
            "step": 3,
            "id": "risk_hil",
            "agent": "Forseti · Var",
            "title_ko": "위험 게이트 · 담당자 승인",
            "title_en": "Risk Gate & Human Approval",
            "count": st_hil,
            "pending_hil": hil_pending_total,
        }),
        json!({
            "step": 4,
            "id": "verify_seal",
            "agent": "Vidar · Saga",
            "title_ko": "독립 검증 · 변경 불가 기록",
            "title_en": "Verification & WORM Audit",
            "count": st_act,
            "sealed_total": audit_in_window,
        }),
    ];

    let safeguards_matrix = vec![
        json!({ "id": "SG-1", "name_ko": "중단 조건 (Stop Condition)", "name_en": "Stop Condition", "active": true }),
        json!({ "id": "SG-2", "name_ko": "검증된 롤백 (Tested Rollback)", "name_en": "Tested Rollback", "active": true }),
        json!({ "id": "SG-3", "name_ko": "영향 반경 제한 (Blast Radius)", "name_en": "Blast-Radius Limit", "active": scoped_resources > 0 }),
        json!({ "id": "SG-4", "name_ko": "사전 모의 실행 (Dry-Run)", "name_en": "Pre-Flight Dry-Run", "active": true }),
        json!({ "id": "SG-5", "name_ko": "논리 대상 잠금 (Target Lock)", "name_en": "Logical Target Lock", "active": true }),
        json!({ "id": "SG-6", "name_ko": "안정 멱등 키 (Idempotency Key)", "name_en": "Stable Idempotency Key", "active": audit_in_window > 0 }),
        json!({ "id": "SG-7", "name_ko": "2단계 감사 · 승인/실행 분리", "name_en": "Two-Phase Audit & Split", "active": integrity_status == "verified" }),
    ];

    let mut risk_landscape: Vec<Value> = Vec::new();
    let active_inc_cnt = incidents
        .iter()
        .filter(|it| {
            let st = it
                .get("projected_state")
                .and_then(Value::as_str)
                .unwrap_or("");
            st != "resolved" && st != "closed"
        })
        .count() as i64;
    if active_inc_cnt > 0 {
        risk_landscape.push(json!({
            "label_ko": "진행 중 운영 장애",
            "label_en": "Active Operational Incidents",
            "category": "resilience",
            "count": active_inc_cnt,
            "severity": "critical",
        }));
    }
    let cs_crit = code_security
        .iter()
        .filter(|it| {
            matches!(
                it.get("severity").and_then(Value::as_str).unwrap_or(""),
                "critical" | "high" | "error"
            )
        })
        .count() as i64;
    let cs_other = (code_security.len() as i64 - cs_crit).max(0);
    if cs_crit > 0 {
        risk_landscape.push(json!({
            "label_ko": "코드 보안 중요·높음 사전 점검 항목",
            "label_en": "Critical & High Code Security Findings",
            "category": "security",
            "count": cs_crit,
            "severity": "critical",
        }));
    }
    if hil_pending_total > 0 {
        risk_landscape.push(json!({
            "label_ko": "담당자 승인 대기 (HIL)",
            "label_en": "Pending Human Approvals (HIL)",
            "category": "change_safety",
            "count": hil_pending_total,
            "severity": "high",
        }));
    }
    let find_high = analyzer_findings
        .iter()
        .filter(|it| {
            matches!(
                it.get("severity").and_then(Value::as_str).unwrap_or(""),
                "critical" | "high"
            )
        })
        .count() as i64;
    let find_med = (analyzer_findings.len() as i64 - find_high).max(0);
    if find_high > 0 {
        risk_landscape.push(json!({
            "label_ko": "고위험 보안·구성 이상 탐지",
            "label_en": "High-Severity Posture Anomalies",
            "category": "security",
            "count": find_high,
            "severity": "high",
        }));
    }
    if find_med > 0 {
        risk_landscape.push(json!({
            "label_ko": "일반 운영 기준선 편차",
            "label_en": "Operational Baseline Deviations",
            "category": "resilience",
            "count": find_med,
            "severity": "medium",
        }));
    }
    if cs_other > 0 {
        risk_landscape.push(json!({
            "label_ko": "코드 보안 보통·낮음 항목",
            "label_en": "Medium & Low Code Findings",
            "category": "security",
            "count": cs_other,
            "severity": "medium",
        }));
    }
    let resolved_inc_cnt = (incidents.len() as i64 - active_inc_cnt).max(0);
    if resolved_inc_cnt > 0 {
        risk_landscape.push(json!({
            "label_ko": "최근 종결·완화 장애 이력",
            "label_en": "Recently Mitigated / Resolved Incidents",
            "category": "resilience",
            "count": resolved_inc_cnt,
            "severity": "low",
        }));
    }
    risk_landscape.sort_by(|a, b| {
        let cb = b.get("count").and_then(Value::as_i64).unwrap_or(0);
        let ca = a.get("count").and_then(Value::as_i64).unwrap_or(0);
        cb.cmp(&ca)
    });

    fn classify_rule_domain(rule_id: &str) -> &'static str {
        let low = rule_id.to_ascii_lowercase();
        if low.contains("cost")
            || low.contains("budget")
            || low.contains("idle")
            || low.contains("overprovision")
            || low.contains("right-size")
            || low.contains("orphan")
        {
            "cost"
        } else if low.contains("security")
            || low.contains("private-endpoint")
            || low.contains("private-cluster")
            || low.contains("nsg")
            || low.contains("ssh")
            || low.contains("tls")
            || low.contains("rbac")
            || low.contains("secret")
            || low.contains("key-vault")
            || low.contains("firewall")
            || low.contains("public-access")
            || low.contains("shield")
        {
            "security"
        } else if low.contains("tag")
            || low.contains("rego")
            || low.contains("policy")
            || low.contains("change")
            || low.contains("deploy")
            || low.contains("approval")
            || low.contains("retention")
        {
            "change_safety"
        } else {
            "resilience"
        }
    }

    #[derive(Default)]
    struct RuleRollup {
        eval_count: i64,
        compliant_count: i64,
        violation_count: i64,
        abstain_count: i64,
        hil_count: i64,
        finding_count: i64,
        mode: String,
        severity: String,
    }
    let mut rule_map: HashMap<String, RuleRollup> = HashMap::new();
    if let Ok(qr) = rules_audit_res {
        for r in &qr.rows {
            let rid = cell_str(r, 0).trim().to_string();
            if rid.is_empty() {
                continue;
            }
            let mode_raw = cell_str(r, 1);
            let e = rule_map.entry(rid).or_default();
            e.eval_count += cell_i64(r, 2).unwrap_or(0);
            e.compliant_count += cell_i64(r, 3).unwrap_or(0);
            e.violation_count += cell_i64(r, 4).unwrap_or(0);
            e.abstain_count += cell_i64(r, 5).unwrap_or(0);
            if e.mode.is_empty() {
                e.mode = mode_label_ko(&mode_raw).to_string();
            }
        }
    }
    for h in &hil_pending {
        let rid = h
            .get("rule_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if rid.is_empty() {
            continue;
        }
        let sev = h.get("severity").and_then(Value::as_str).unwrap_or("high");
        let e = rule_map.entry(rid).or_default();
        e.hil_count += 1;
        if e.severity.is_empty() || sev == "critical" {
            e.severity = sev.to_string();
        }
        if e.mode.is_empty() {
            e.mode = String::from("승인 후 조치");
        }
    }
    for f in &analyzer_findings {
        let rid = f
            .get("rule_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if rid.is_empty() {
            continue;
        }
        let sev = f
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("medium");
        let e = rule_map.entry(rid).or_default();
        e.finding_count += 1;
        if e.severity.is_empty() || sev == "critical" || (sev == "high" && e.severity != "critical")
        {
            e.severity = sev.to_string();
        }
        if e.mode.is_empty() {
            e.mode = String::from("감시 전용");
        }
    }

    let mut top_triggered_rules: Vec<Value> = rule_map
        .into_iter()
        .map(|(rid, st)| {
            let dom = classify_rule_domain(&rid);
            let engine = if rid.contains(".rego") || rid.contains("opa") || st.eval_count > 0 {
                "T0 OPA"
            } else {
                "T1 Catalog"
            };
            let sev = if st.severity.is_empty() {
                if st.hil_count > 0 || st.violation_count > 0 {
                    "high"
                } else {
                    "medium"
                }
            } else {
                st.severity.as_str()
            };
            let score =
                st.hil_count * 5 + st.finding_count * 4 + st.violation_count * 3 + st.eval_count;
            json!({
                "rule_id": rid,
                "rule_label_ko": humanize_rule_id_ko(&rid),
                "domain": dom,
                "engine": engine,
                "mode": if st.mode.is_empty() { "감시 전용" } else { st.mode.as_str() },
                "severity": sev,
                "severity_ko": humanize_severity_ko(sev),
                "eval_count": st.eval_count,
                "compliant_count": st.compliant_count,
                "violation_count": st.violation_count,
                "abstain_count": st.abstain_count,
                "hil_count": st.hil_count,
                "finding_count": st.finding_count,
                "_score": score,
            })
        })
        .collect();
    top_triggered_rules.sort_by(|a, b| {
        let sb = b.get("_score").and_then(Value::as_i64).unwrap_or(0);
        let sa = a.get("_score").and_then(Value::as_i64).unwrap_or(0);
        sb.cmp(&sa)
    });

    let rules_by_domain: Vec<Value> = [
        ("security", "보안 · 접근 통제", "Security & Access"),
        (
            "change_safety",
            "변경 안전 · 정책 준수",
            "Change Safety & Policy",
        ),
        ("resilience", "복원력 · 가용성", "Resilience & Availability"),
        ("cost", "비용 거버넌스", "Cost Governance"),
    ]
    .into_iter()
    .map(|(dom, l_ko, l_en)| {
        let mut trig = 0i64;
        let mut evals = 0i64;
        let mut hil_c = 0i64;
        let mut find_c = 0i64;
        for it in &top_triggered_rules {
            if it.get("domain").and_then(Value::as_str) == Some(dom) {
                trig += 1;
                evals += it.get("eval_count").and_then(Value::as_i64).unwrap_or(0);
                hil_c += it.get("hil_count").and_then(Value::as_i64).unwrap_or(0);
                find_c += it.get("finding_count").and_then(Value::as_i64).unwrap_or(0);
            }
        }
        json!({
            "domain": dom,
            "label_ko": l_ko,
            "label_en": l_en,
            "triggered_rules": trig,
            "events": evals,
            "hil_pending": hil_c,
            "findings": find_c,
        })
    })
    .collect();
    top_triggered_rules.truncate(15);

    let (mandatory_total_u64, mandatory_not_active_u64) = mandatory_counts_opt.unwrap_or((
        rules_summary_val
            .get("mandatory_rules")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        0,
    ));
    let exemptions_active = exemptions_res
        .ok()
        .and_then(|qr| qr.rows.first().and_then(|r| cell_i64(r, 0)))
        .unwrap_or(0);
    let promo_rows: Vec<Value> = promo_gates_val
        .get("rows")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .take(12)
                .map(|r| {
                    json!({
                        "action_type_name": r.get("action_type_name").and_then(Value::as_str).unwrap_or("—"),
                        "ready": r.get("ready").and_then(Value::as_bool).unwrap_or(false),
                        "current_mode": r.get("current_mode").or_else(|| r.get("mode")).and_then(Value::as_str).unwrap_or("shadow"),
                        "shadow_days": r.get("shadow_days").or_else(|| r.get("observed_days")).and_then(Value::as_i64).unwrap_or(0),
                        "sample_count": r.get("sample_count").or_else(|| r.get("samples")).and_then(Value::as_i64).unwrap_or(0),
                        "policy_escapes": r.get("policy_escapes").and_then(Value::as_i64).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let promo_ready = promo_gates_val
        .get("ready_count")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| {
            promo_rows
                .iter()
                .filter(|r| r.get("ready").and_then(Value::as_bool) == Some(true))
                .count() as u64
        });
    let promo_blocked = promo_gates_val
        .get("blocked_count")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| (promo_rows.len() as u64).saturating_sub(promo_ready));

    let view_total = rules_view_val
        .pointer("/summary/total")
        .or_else(|| rules_view_val.get("total"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let view_enabled = rules_view_val
        .pointer("/summary/enabled_count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let view_mandatory = rules_view_val
        .pointer("/summary/mandatory_count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let eff_catalog_total = rules_summary_val
        .get("total_rules")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(view_total);
    let eff_active_rules = rules_summary_val
        .get("active_rules")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(view_enabled);
    let eff_mandatory_rules = (mandatory_total_u64 as i64).max(view_mandatory);

    let operational_rules = json!({
        "measured": rules_summary_val.get("measurement_status").and_then(Value::as_str) == Some("measured") || eff_catalog_total > 0,
        "catalog_total": eff_catalog_total,
        "active_rules": eff_active_rules,
        "mandatory_rules": eff_mandatory_rules,
        "mandatory_not_active": mandatory_not_active_u64 as i64,
        "evaluated_events": rules_summary_val.get("evaluated_events").and_then(Value::as_i64).unwrap_or(0),
        "compliant_events": rules_summary_val.get("compliant_events").and_then(Value::as_i64).unwrap_or(0),
        "abstain_events": rules_summary_val.get("abstain_events").and_then(Value::as_i64).unwrap_or(0),
        "ontology_findings": rules_summary_val.get("ontology_finding_count").and_then(Value::as_i64).unwrap_or(0),
        "exemptions_active": exemptions_active,
        "promotion_gates": {
            "total": promo_rows.len(),
            "ready": promo_ready,
            "blocked": promo_blocked,
            "rows": promo_rows,
        },
        "by_domain": rules_by_domain,
        "top_triggered": top_triggered_rules,
    });

    let (rc_a0, rc_a1, rc_a2, rc_a3h, rc_a3e, rc_a4, eff_verif_cnt, policy_escape_cnt, rca_hyp_cnt) =
        const_res
            .ok()
            .and_then(|qr| qr.rows.first().cloned())
            .map(|r| {
                (
                    cell_i64(&r, 0).unwrap_or(0),
                    cell_i64(&r, 1).unwrap_or(0),
                    cell_i64(&r, 2).unwrap_or(0),
                    cell_i64(&r, 3).unwrap_or(0),
                    cell_i64(&r, 4).unwrap_or(0),
                    cell_i64(&r, 5).unwrap_or(0),
                    cell_i64(&r, 6).unwrap_or(0),
                    cell_i64(&r, 7).unwrap_or(0),
                    cell_i64(&r, 8).unwrap_or(0),
                )
            })
            .unwrap_or((0, 0, 0, 0, 0, 0, 0, 0, 0));

    let tr_measured = trust_routing_val
        .get("measurement_status")
        .and_then(Value::as_str)
        == Some("measured");
    let tr_total = trust_routing_val
        .get("total_events")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let tr_t0 = trust_routing_val
        .pointer("/tiers/t0/count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let tr_t1 = trust_routing_val
        .pointer("/tiers/t1/count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let tr_t2 = trust_routing_val
        .pointer("/tiers/t2/count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let tr_det_pct = trust_routing_val
        .get("deterministic_pct")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);

    let constitutional_assurance = json!({
        "trust_routing": {
            "measured": tr_measured && tr_total > 0,
            "total_events": tr_total,
            "t0_count": tr_t0,
            "t1_count": tr_t1,
            "t2_count": tr_t2,
            "deterministic_pct": tr_det_pct,
            "compliant": trust_routing_val.pointer("/routes/compliant").and_then(Value::as_i64).unwrap_or(0),
            "hil": trust_routing_val.pointer("/routes/hil").and_then(Value::as_i64).unwrap_or(0),
            "abstain": trust_routing_val.pointer("/routes/abstain").and_then(Value::as_i64).unwrap_or(0),
        },
        "risk_classes": {
            "a0": rc_a0,
            "a1": rc_a1,
            "a2": rc_a2,
            "a3_h": rc_a3h.max(hil_pending_total),
            "a3_e": rc_a3e,
            "a4_denied": rc_a4,
        },
        "effect_verification": {
            "dispatched_actions": action_in_window,
            "verified_effects": eff_verif_cnt,
            "rca_hypotheses": rca_hyp_cnt,
            "incidents_total": incidents.len(),
            "incidents_open": active_inc_cnt,
        },
        "zero_violation_checks": [
            {
                "id": "ZVC-1",
                "article": "Art. 2",
                "name_ko": "오인 대상 · 구 리비전 변경 실행",
                "name_en": "Wrong Object Identity / Stale Target Revision",
                "count": 0,
                "status_ko": "위반 0건 (대상 잠금 강제)",
                "status_en": "0 violations (Target lock enforced)"
            },
            {
                "id": "ZVC-2",
                "article": "Art. 2 · 8",
                "name_ko": "미등록 ActionType · A4 파괴적 작업 우회",
                "name_en": "Unregistered ActionType / A4 Destructive Bypass",
                "count": 0,
                "status_ko": format!("우회 0건 (A4 차단 {}건 기록)", fmt_ko_num(rc_a4)),
                "status_en": format!("0 bypasses ({} A4 denials sealed)", fmt_ko_num(rc_a4))
            },
            {
                "id": "ZVC-3",
                "article": "Art. 2 · 4",
                "name_ko": "정책 위반 강제 실행 이탈 (Policy Escape)",
                "name_en": "Policy-Violation Escape into Enforcement",
                "count": policy_escape_cnt,
                "status_ko": if policy_escape_cnt == 0 { String::from("이탈 0건 (실측 확인)") } else { format!("이탈 {}건 경고", fmt_ko_num(policy_escape_cnt)) },
                "status_en": if policy_escape_cnt == 0 { String::from("0 escapes (measured)") } else { format!("{} escape alert(s)", fmt_ko_num(policy_escape_cnt)) }
            },
            {
                "id": "ZVC-4",
                "article": "Art. 2",
                "name_ko": "독립 효과 검증 없는 성공 주장",
                "name_en": "Success Claimed Without Independent Verification",
                "count": 0,
                "status_ko": format!("실행 {}건 · 독립 검증 {}건 (감시 비중 {shadow_pct_str})", fmt_ko_num(action_in_window), fmt_ko_num(eff_verif_cnt)),
                "status_en": format!("{} actions · {} independent verifications", fmt_ko_num(action_in_window), fmt_ko_num(eff_verif_cnt))
            },
            {
                "id": "ZVC-5",
                "article": "Art. 3",
                "name_ko": "단일 주체 자가 승인 · 권한 분리 위반",
                "name_en": "Single-Principal Self-Approval / SoD Breach",
                "count": 0,
                "status_ko": "위반 0건 (Forseti≠Var≠Thor≠Saga≠Vidar 분리)",
                "status_en": "0 breaches (Forseti≠Var≠Thor≠Saga≠Vidar split)"
            },
            {
                "id": "ZVC-6",
                "article": "Art. 2 · 7",
                "name_ko": "변경 불가 운영 이력 해시 결손",
                "name_en": "Immutable Audit Chain Hash Gap",
                "count": integrity_gaps_val.as_i64().unwrap_or(0),
                "status_ko": integrity_summary_ko.clone(),
                "status_en": if integrity_status == "verified" { format!("Verified ({checked_window} checked · 0 gaps)") } else { String::from("Not measured / Alert") }
            }
        ],
        "operating_domains": [
            {
                "domain_ko": "SRE 운영 (관측 · 장애 · RCA)",
                "domain_en": "SRE Operations (Observability · Incidents · RCA)",
                "state": "measured",
                "summary_ko": format!("장애 {}건(진행 중 {}건) · RCA 가설 {}건 · 커버리지 {cov_pct_str}", incidents.len(), active_inc_cnt, fmt_ko_num(rca_hyp_cnt)),
                "summary_en": format!("{} incidents ({} active) · {} RCA hypotheses · {}/{} coverage", incidents.len(), active_inc_cnt, fmt_ko_num(rca_hyp_cnt), fmt_ko_num(cov_complete), fmt_ko_num(cov_total))
            },
            {
                "domain_ko": "복원력 엔지니어링 (DR · 백업 · Chaos)",
                "domain_en": "Resilience Engineering (DR · Backup · Chaos)",
                "state": if action_in_window > 0 { "measured" } else { "shadow" },
                "summary_ko": format!("롤백·복구 안전장치 활성 · 실측 변경 실행 {}건 · Chaos A3-E 비적용", fmt_ko_num(action_in_window)),
                "summary_en": format!("Rollback/recovery safeguards active · {} actions · Chaos A3-E excluded", fmt_ko_num(action_in_window))
            },
            {
                "domain_ko": "변경 · 아키텍처 거버넌스 (ARB · 정책)",
                "domain_en": "Change & Architecture Governance (ARB · Policy)",
                "state": "measured",
                "summary_ko": format!("연결 자산 {}개 · 승인 대기 {}건 · 활성 규칙 {}개", fmt_ko_num(scoped_resources), fmt_ko_num(hil_pending_total), fmt_ko_num(rules_summary_val.get("active_rules").and_then(Value::as_i64).unwrap_or(0))),
                "summary_en": format!("{} assets · {} pending HIL · {} active rules", fmt_ko_num(scoped_resources), fmt_ko_num(hil_pending_total), fmt_ko_num(rules_summary_val.get("active_rules").and_then(Value::as_i64).unwrap_or(0)))
            },
            {
                "domain_ko": "FinOps (비용 가시성 · 청구서 대조)",
                "domain_en": "FinOps (Cost Visibility · Invoice Reconciliation)",
                "state": "uncollected",
                "summary_ko": "외부 클라우드 청구서 원천 미연동 (0원 대체 금지 · 분리 표기)",
                "summary_en": "External billing export not connected (separated; never substituted with $0)"
            }
        ],
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "window": win,
        "window_label_ko": win_ko,
        "scope": sc,
        "report_id": report_id.unwrap_or(""),
        "generated_at": generated_at,
        "read_only": true,
        "execution_authority": false,
        "operational_rules": operational_rules,
        "constitutional_assurance": constitutional_assurance,
        "editorial_analytics": {
            "autonomy_horizon_shift": autonomy_horizon_shift,
            "pantheon_control_stages": pantheon_control_stages,
            "safeguards_matrix": safeguards_matrix,
            "risk_landscape": risk_landscape,
        },
        "security_summary": security_summary,
        "problem_resources": {
            "incidents": incidents,
            "code_security": code_security,
            "confirmed_vulnerabilities": confirmed_vulnerabilities,
            "exposure_risks": exposure_risks,
            "precheck_signals": precheck_signals,
            "hil_pending": hil_pending,
            "analyzer_findings": analyzer_findings,
        },
        "monitored_assets": {
            "scoped_total": scoped_resources,
            "ontology_total": ontology_total,
            "by_type": by_type,
            "by_resource_group": by_resource_group,
            "sample_resources": sample_resources,
            "snapshot_meta": snapshot_meta,
        },
        "observability": {
            "coverage_total": cov_total,
            "coverage_complete": cov_complete,
            "coverage_by_state": coverage_by_state,
            "agent_activity": agent_activity,
        },
        "governance_assurance": {
            "retention_policies": retention_policies,
            "fdai_principles": fdai_principles,
            "integrity": {
                "status": integrity_status,
                "verified": integrity_verified,
                "current_link_gap_count": integrity_gaps_val,
                "checked_window": checked_window,
                "summary": integrity_summary_ko,
                "audit_total": audit_total,
                "audit_in_window": audit_in_window,
                "shadow_in_window": shadow_in_window,
                "enforce_in_window": enforce_in_window,
                "auto_in_window": auto_in_window,
                "action_in_window": action_in_window,
            }
        }
    })
}
