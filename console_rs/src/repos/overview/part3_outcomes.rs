// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part3_outcomes` split from `overview`.

#[allow(unused_imports)]
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutcomeRuleDisplay {
    pub name: String,
    pub name_en: String,
    pub resource_type: String,
    pub domain: &'static str,
}

fn is_generic_or_raw_resource_type(raw: &str) -> bool {
    let low = raw.trim().to_ascii_lowercase();
    low.is_empty()
        || matches!(low.as_str(), "resource" | "azure.resource" | "unknown" | "*")
        || low.starts_with("scope-")
        || low.starts_with("resource:")
        || low.contains("/providers/")
        || low.contains("/resource-group/")
        || low.contains("/resourcegroups/")
        || low.starts_with("/subscriptions/")
}

fn normalize_outcome_rule_key(rule_ref: &str) -> String {
    let trimmed = rule_ref.trim();
    trimmed
        .strip_prefix("rule:")
        .unwrap_or(trimmed)
        .trim()
        .to_ascii_lowercase()
}

fn readable_rule_slug(clean_rule_id: &str) -> String {
    let trimmed = clean_rule_id.trim();
    let stripped = trimmed
        .strip_prefix("azure-builtin.-current--resourcetype---")
        .or_else(|| trimmed.strip_prefix("azure-builtin."))
        .or_else(|| trimmed.strip_prefix("rule."))
        .or_else(|| trimmed.strip_prefix("rule-"))
        .unwrap_or(trimmed);
    let cleaned = stripped
        .replace(['.', '_', '/'], " ")
        .replace("--", " ")
        .replace('-', " ");
    let collapsed: Vec<&str> = cleaned.split_whitespace().collect();
    collapsed.join(" ")
}

/// Resolves human-readable Korean/English rule display metadata and canonical resource type
/// for an operating-outcomes rule row, preventing raw `scope-.../resource-group/...` paths
/// from leaking into rule names or target-type labels.
pub fn resolve_baseline_outcome_display(
    rule_ref: &str,
    sample_resource_ref: &str,
    catalog_meta: Option<(&str, &str, &str, &str)>,
    ontology_meta: Option<(&str, &str, &str)>,
) -> OutcomeRuleDisplay {
    let clean_rule_id = rule_ref
        .trim()
        .strip_prefix("rule:")
        .unwrap_or(rule_ref.trim())
        .trim();

    let inferred_from_ref = infer_resource_type_from_ref(sample_resource_ref, clean_rule_id);
    let resource_type = catalog_meta
        .map(|(_, _, rt, _)| rt.trim())
        .filter(|rt| !is_generic_or_raw_resource_type(rt))
        .map(String::from)
        .or_else(|| {
            ontology_meta
                .map(|(_, rt, _)| rt.trim())
                .filter(|rt| !is_generic_or_raw_resource_type(rt))
                .map(String::from)
        })
        .or_else(|| {
            if !inferred_from_ref.is_empty() {
                Some(inferred_from_ref)
            } else {
                None
            }
        })
        .unwrap_or_else(|| "resource".to_string());

    let category = catalog_meta
        .map(|(_, _, _, cat)| cat.trim())
        .filter(|c| !c.is_empty())
        .or_else(|| {
            ontology_meta
                .map(|(_, _, cat)| cat.trim())
                .filter(|c| !c.is_empty())
        })
        .unwrap_or("");

    let domain = classify_rule_domain_with_meta(clean_rule_id, category, &resource_type);

    let name = if let Some((title_ko, title_en, _, _)) = catalog_meta {
        if !title_ko.trim().is_empty() {
            title_ko.trim().to_string()
        } else {
            crate::repos::governance::humanize_rule_title_ko(title_en, clean_rule_id, &resource_type)
        }
    } else if let Some((ont_title, _, _)) = ontology_meta {
        crate::repos::governance::humanize_rule_title_ko(ont_title, clean_rule_id, &resource_type)
    } else {
        crate::repos::governance::humanize_rule_title_ko("", clean_rule_id, &resource_type)
    };

    let name_en = catalog_meta
        .map(|(_, title_en, _, _)| title_en.trim())
        .filter(|t| !t.is_empty())
        .or_else(|| {
            ontology_meta
                .map(|(ont_title, _, _)| ont_title.trim())
                .filter(|t| !t.is_empty())
        })
        .map(String::from)
        .unwrap_or_else(|| {
            let slug = readable_rule_slug(clean_rule_id);
            if slug.is_empty() {
                "Operational Rule".to_string()
            } else {
                slug
            }
        });

    OutcomeRuleDisplay {
        name,
        name_en,
        resource_type,
        domain,
    }
}

fn short_rule_disambiguator(rule_id: &str) -> String {
    let clean = rule_id
        .trim()
        .strip_prefix("rule:")
        .unwrap_or(rule_id.trim())
        .trim();
    if clean.is_empty() {
        return String::new();
    }
    let parts: Vec<&str> = clean
        .split(['.', '/', ':'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let tail = if parts.len() >= 2 {
        format!("{} {}", parts[parts.len() - 2], parts[parts.len() - 1])
    } else {
        clean.to_string()
    };
    let readable = tail.replace(['-', '_'], " ");
    let collapsed: String = readable.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(36).collect()
}

/// Ensures distinct rules in `rule_outcomes` never collapse onto identical visible names
/// when heuristic title generation produces the same label for two different rule IDs.
pub fn disambiguate_duplicate_outcome_names(items: &mut [Value]) {
    let mut ko_counts: HashMap<String, usize> = HashMap::new();
    let mut en_counts: HashMap<String, usize> = HashMap::new();
    for item in items.iter() {
        if let Some(name) = item.get("name").and_then(Value::as_str) {
            let k = name.trim().to_string();
            if !k.is_empty() {
                *ko_counts.entry(k).or_insert(0) += 1;
            }
        }
        if let Some(name_en) = item.get("name_en").and_then(Value::as_str) {
            let k = name_en.trim().to_string();
            if !k.is_empty() {
                *en_counts.entry(k).or_insert(0) += 1;
            }
        }
    }
    for item in items.iter_mut() {
        let Some(obj) = item.as_object_mut() else {
            continue;
        };
        let rule_id = obj
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let hint = short_rule_disambiguator(&rule_id);
        if hint.is_empty() {
            continue;
        }
        if let Some(name) = obj.get("name").and_then(Value::as_str).map(str::to_string) {
            let trimmed = name.trim();
            if ko_counts.get(trimmed).copied().unwrap_or(0) > 1
                && !trimmed.to_ascii_lowercase().contains(&hint.to_ascii_lowercase())
            {
                obj.insert("name".to_string(), json!(format!("{trimmed} ({hint})")));
            }
        }
        if let Some(name_en) = obj
            .get("name_en")
            .and_then(Value::as_str)
            .map(str::to_string)
        {
            let trimmed = name_en.trim();
            if en_counts.get(trimmed).copied().unwrap_or(0) > 1
                && !trimmed.to_ascii_lowercase().contains(&hint.to_ascii_lowercase())
            {
                obj.insert("name_en".to_string(), json!(format!("{trimmed} ({hint})")));
            }
        }
    }
}

/// Resources sent with a rule, so its detail panel can name them. The count beside them is complete.
const RULE_TARGETS_SENT: usize = 200;

/// Outcomes of `scope`: `all`, a subscription or a resource group. With a scope, only records that name
/// a resource in it count. Code repositories and AI calls belong to no subscription, so their rows are
/// left out then. How complete the state records are is known only for all subscriptions together.
pub async fn fetch_outcomes(db: &DbHandle, period: &str, metric: &str, scope: &str) -> Value {
    let q_iv = pg_quote_literal(period_interval_sql(period));
    let audit_in_scope = and_in_scope_sql("COALESCE(entry->>'resource_ref', '')", scope);
    let rule_in_scope = and_in_scope_sql("COALESCE(value->>'resource_ref', '')", scope);

    let audit_win_sql = format!(
        "WITH anchor AS (SELECT COALESCE(max(created_at), NOW()) AS ts FROM audit_log) \
         SELECT count(*), \
         count(*) FILTER (WHERE action_kind = 'control_loop.compliant'), \
         count(*) FILTER (WHERE action_kind = 'control_loop.abstain'), \
         count(*) FILTER (WHERE action_kind = 'hil.requested'), \
         count(*) FILTER (WHERE action_kind = 'hil.timeout'), \
         count(*) FILTER (WHERE action_kind = 'risk_gate.unified'), \
         count(*) FILTER (WHERE mode = 'shadow'), \
         count(*) FILTER (WHERE mode = 'enforce'), \
         to_char((SELECT ts FROM anchor) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         count(*) FILTER (WHERE action_kind LIKE '%violation%' OR action_kind LIKE '%denied%' OR action_kind LIKE '%policy_escape%') \
         FROM audit_log, anchor \
         WHERE created_at >= anchor.ts - CAST({q_iv} AS interval){audit_in_scope}"
    );

    let trend_sql = format!(
        "WITH anchor AS ( \
           SELECT COALESCE(max(created_at), NOW()) AS ts, \
                  COALESCE(max(created_at) - min(created_at), INTERVAL '0 seconds') AS span \
           FROM audit_log \
         ), bucketed AS ( \
           SELECT CASE \
             WHEN anchor.span < INTERVAL '1 hour' THEN date_trunc('minute', created_at AT TIME ZONE 'Asia/Seoul') \
             WHEN anchor.span < INTERVAL '2 days' THEN date_trunc('hour', created_at AT TIME ZONE 'Asia/Seoul') \
             ELSE date_trunc('day', created_at AT TIME ZONE 'Asia/Seoul') \
           END AS bkt_ts, \
           CASE \
             WHEN anchor.span < INTERVAL '1 hour' THEN to_char(created_at AT TIME ZONE 'Asia/Seoul', 'HH24:MI') \
             WHEN anchor.span < INTERVAL '2 days' THEN to_char(created_at AT TIME ZONE 'Asia/Seoul', 'MM/DD HH24:00') \
             ELSE to_char(created_at AT TIME ZONE 'Asia/Seoul', 'MM/DD') \
           END AS bkt, \
           action_kind \
           FROM audit_log, anchor \
           WHERE created_at >= anchor.ts - CAST({q_iv} AS interval){audit_in_scope} \
         ) \
         SELECT bkt, \
         count(*) FILTER (WHERE action_kind IN ('risk_gate.unified', 'control_loop.abstain', 'rca.hypothesis', 'control_loop.compliant', 'control_loop.t0_evaluate', 'control_loop.t1_evaluate', 'control_loop.t2_evaluate', 'analyzer.finding.detected')), \
         count(*) FILTER (WHERE action_kind = 'hil.requested') \
         FROM bucketed \
         GROUP BY bkt_ts, bkt ORDER BY bkt_ts DESC LIMIT 92"
    );

    let rules_sql = format!(
        "WITH anchor AS (SELECT COALESCE(max(created_at), NOW()) AS ts FROM audit_log) \
         SELECT COALESCE(value->>'rule_ref', 'unknown'), \
         count(*), \
         count(*) FILTER (WHERE value->>'outcome' = 'violated'), \
         count(*) FILTER (WHERE value->>'outcome' = 'compliant'), \
         count(*) FILTER (WHERE value->>'outcome' = 'abstained'), \
         COALESCE(max(value->>'resource_ref'), ''), \
         COALESCE(to_json((array_agg(value->>'resource_ref' ORDER BY value->>'resource_ref') \
           FILTER (WHERE value->>'outcome' = 'violated'))[1:{RULE_TARGETS_SENT}])::text, '[]'), \
         COALESCE(max(value->>'evaluated_at'), '') \
         FROM state_kv, anchor WHERE key LIKE 'baseline-evaluation:outcomes:%' \
         AND updated_at >= anchor.ts - CAST({q_iv} AS interval){rule_in_scope} \
         GROUP BY 1 ORDER BY count(*) FILTER (WHERE value->>'outcome' = 'violated') DESC, count(*) DESC LIMIT 2000"
    );

    // A rule acts only when its own records say so. One acting rule does not change the others.
    let acting_rules_sql = format!(
        "SELECT DISTINCT entry->>'rule_id' FROM audit_log \
         WHERE mode = 'enforce' AND COALESCE(entry->>'rule_id', '') <> '' \
         AND created_at >= NOW() - CAST({q_iv} AS interval) LIMIT 2000"
    );
    let t0_sql = t0_events_sql(&q_iv);

    // An incident that was closed without a recovery, such as one that turned out to be a finding, has
    // no recovery time.
    let recovery_sql = format!(
        "SELECT extract(epoch FROM avg(recovered - opened))::bigint, count(*) FROM ( \
           SELECT DISTINCT ON (correlation_id) opened, recovered \
           FROM (SELECT correlation_id, last_seq, history->0->'entry'->>'resource_ref' AS resource, \
               CASE WHEN canonical_opened_at ~ '^\\d{{4}}-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\d' \
                 THEN left(canonical_opened_at, 19)::timestamp END AS opened, \
               (SELECT max((step->>'created_at')::timestamptz AT TIME ZONE 'UTC') \
                FROM jsonb_array_elements(history) step WHERE step->'entry'->>'to_state' = 'resolved') AS recovered \
             FROM operator_incident_projection \
             WHERE valid_to_seq IS NULL AND projected_state IN ('resolved', 'closed')) known \
           WHERE recovered >= opened AND recovered >= (now() AT TIME ZONE 'UTC') - CAST({q_iv} AS interval){} \
           ORDER BY correlation_id, last_seq DESC) one",
        and_in_scope_sql("COALESCE(resource, '')", scope)
    );

    let cl_rules_sql = format!(
        "WITH anchor AS (SELECT COALESCE(max(created_at), NOW()) AS ts FROM audit_log) \
         SELECT COALESCE(value->>'resource_type', 'unknown'), \
         count(*), \
         count(*) FILTER (WHERE value->>'gate_route' = 'hil'), \
         count(*) FILTER (WHERE value->>'gate_route' = 'compliant'), \
         count(*) FILTER (WHERE value->>'gate_route' = 'abstain'), \
         COALESCE(max(value->>'event_type'), 'inventory.resource_changed') \
         FROM state_kv, anchor WHERE key LIKE 'measurement:control-loop:%' \
         AND updated_at >= anchor.ts - CAST({q_iv} AS interval) \
         GROUP BY 1 ORDER BY count(*) DESC LIMIT 12"
    );

    let catalog_rules_sql = "SELECT id, COALESCE(properties->>'resource_type', 'resource'), \
         COALESCE(properties->>'severity', 'medium'), \
         COALESCE(properties->>'title', properties->>'name', ''), \
         COALESCE(properties->>'category', '') \
         FROM ontology_resource WHERE object_type = 'Rule' ORDER BY id ASC LIMIT 200";

    // Nothing writes `resource.operational_state` any more: the availability of a machine covers
    // its stops. Its old rows would show a recording that seems to have stopped for good.
    let cov_sql = "SELECT state_type, count(*), count(*) FILTER (WHERE complete = true), \
         max(to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) \
         FROM operational_state_transition_coverage \
             WHERE state_type <> 'resource.operational_state' GROUP BY state_type ORDER BY count(*) DESC LIMIT 40";

    let code_sec_sql = format!(
        "WITH anchor AS (SELECT COALESCE(max(created_at), NOW()) AS ts FROM audit_log) \
         SELECT key, value::text \
         FROM state_kv, anchor WHERE key LIKE 'runtime:code-security-issues:%' \
         AND key NOT LIKE '%:artifacts%' \
         AND updated_at >= anchor.ts - CAST({q_iv} AS interval) \
         ORDER BY updated_at DESC LIMIT 8"
    );

    let cost_rule_sql = format!(
        "WITH anchor AS (SELECT COALESCE(max(created_at), NOW()) AS ts FROM audit_log) \
         SELECT \
         (SELECT count(*) FROM cost_governance_analytics_run_receipt, anchor WHERE recorded_at >= anchor.ts - CAST({q_iv} AS interval)), \
         (SELECT count(*) FILTER (WHERE status IN ('completed', 'succeeded', 'ok')) FROM cost_governance_analytics_run_receipt, anchor WHERE recorded_at >= anchor.ts - CAST({q_iv} AS interval)), \
         (SELECT count(*) FROM llm_invocation WHERE occurred_at >= NOW() - CAST({q_iv} AS interval))"
    );

    let (
        audit_res,
        trend_res,
        rules_res,
        cl_rules_res,
        cat_rules_res,
        cov_res,
        code_sec_res,
        cost_rule_res,
        acting_res,
        t0_res,
        recovery_res,
    ) = tokio::join!(
        db.query_single_readonly(&audit_win_sql),
        db.query_single_readonly(&trend_sql),
        db.query_single_readonly(&rules_sql),
        db.query_single_readonly(&cl_rules_sql),
        db.query_single_readonly(catalog_rules_sql),
        db.query_single_readonly(cov_sql),
        db.query_single_readonly(&code_sec_sql),
        db.query_single_readonly(&cost_rule_sql),
        db.query_single_readonly(&acting_rules_sql),
        db.query_single_readonly(&t0_sql),
        db.query_single_readonly(&recovery_sql),
    );
    let acting_rules: std::collections::HashSet<String> = acting_res
        .map(|res| {
            res.rows
                .iter()
                .map(|row| normalize_outcome_rule_key(&cell_str(row, 0)))
                .collect()
        })
        .unwrap_or_default();
    let t0_events = t0_res
        .ok()
        .and_then(|res| res.rows.first().and_then(|row| cell_i64(row, 0)));

    let recovery = recovery_res.ok().and_then(|res| res.rows.into_iter().next()).unwrap_or_default();
    let recovered_incidents = cell_i64(&recovery, 1);
    let mttr_seconds = cell_i64(&recovery, 0);

    let (Ok(a), Ok(cov)) = (audit_res, cov_res) else {
        return db.not_measured(
            "overview",
            "/api/v1/overview/outcomes",
            "postgres_unreachable",
        );
    };

    let ar = a.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let event_count = cell_i64(ar, 0).unwrap_or(0);
    let compliant = cell_i64(ar, 1).unwrap_or(0);
    let abstain = cell_i64(ar, 2).unwrap_or(0);
    let hil_req = cell_i64(ar, 3).unwrap_or(0);
    let hil_timeout = cell_i64(ar, 4).unwrap_or(0);
    let risk_gate = cell_i64(ar, 5).unwrap_or(0);
    let shadow_cnt = cell_i64(ar, 6).unwrap_or(0);
    let enforce_cnt = cell_i64(ar, 7).unwrap_or(0);
    let window_end_at = cell_str(ar, 8);
    let policy_violations = cell_i64(ar, 9).unwrap_or(0);

    let mut trend_series: Vec<Value> = Vec::new();
    let mut trend_detected_total = 0_i64;
    if let Ok(tq) = trend_res {
        for row in tq.rows.iter().rev() {
            let det = cell_i64(row, 1).unwrap_or(0);
            let alt = cell_i64(row, 2).unwrap_or(0);
            trend_detected_total += det;
            trend_series.push(json!({
                "label": cell_str(row, 0),
                "detected": det,
                "alerts": alt,
                "suppressed": (det - alt).max(0)
            }));
        }
    }

    let decided = compliant + hil_req + abstain;
    let eval_denom = trend_detected_total.max(decided).max(risk_gate);
    let auto_resolution_rate = pct_rounded(compliant, decided);
    let human_touchpoints_per_100 =
        ratio_opt(hil_req * 100, event_count).map(|v| (v * 10.0).round() / 10.0);
    let suppression_rate = if eval_denom > 0 {
        pct_rounded((eval_denom - hil_req).max(0), eval_denom)
    } else {
        None
    };

    let coverage_by_state: Vec<Value> = cov
        .rows
        .iter()
        .map(|row| {
            json!({
                "state_type": cell_str(row, 0),
                "coverage_segments": cell_i64(row, 1).unwrap_or(0),
                "complete_segments": cell_i64(row, 2).unwrap_or(0),
                "latest_recorded_at": cell_str(row, 3),
            })
        })
        .collect();

    let mut ont_rule_meta: HashMap<String, (String, String, String)> = HashMap::new();
    if let Ok(catq) = &cat_rules_res {
        for row in &catq.rows {
            let rid = cell_str(row, 0);
            let key = normalize_outcome_rule_key(&rid);
            if key.is_empty() {
                continue;
            }
            ont_rule_meta.insert(
                key,
                (cell_str(row, 3), cell_str(row, 1), cell_str(row, 4)),
            );
        }
    }

    let mut wanted_rule_ids: Vec<String> = Vec::new();
    if let Ok(rq) = &rules_res {
        for row in &rq.rows {
            let rid = cell_str(row, 0);
            if !rid.is_empty() {
                wanted_rule_ids.push(rid);
            }
        }
    }
    if wanted_rule_ids.is_empty() {
        if let Ok(catq) = &cat_rules_res {
            for row in catq.rows.iter().take(12) {
                let rid = cell_str(row, 0);
                if !rid.is_empty() {
                    wanted_rule_ids.push(rid);
                }
            }
        }
    }
    let catalog_meta_map =
        crate::repos::governance::resolve_rule_display_meta_map(db, &wanted_rule_ids).await;

    let mut rule_outcomes: Vec<Value> = Vec::new();
    let mut total_rule_violated = 0_i64;
    let mut total_rule_evaluated = 0_i64;
    if let Ok(rq) = rules_res {
        for row in &rq.rows {
            let rule_ref = cell_str(row, 0);
            let evaluated = cell_i64(row, 1).unwrap_or(0);
            let violated = cell_i64(row, 2).unwrap_or(0);
            let comp = cell_i64(row, 3).unwrap_or(0);
            let abst = cell_i64(row, 4).unwrap_or(0);
            let sample_res = cell_str(row, 5);
            total_rule_violated += violated;
            total_rule_evaluated += evaluated;
            let norm_key = normalize_outcome_rule_key(&rule_ref);
            let cat_meta = catalog_meta_map.get(&norm_key).map(|m| {
                (
                    m.title_ko.as_str(),
                    m.title_en.as_str(),
                    m.resource_type.as_str(),
                    m.category.as_str(),
                )
            });
            let ont_meta = ont_rule_meta
                .get(&norm_key)
                .map(|(t, rt, c)| (t.as_str(), rt.as_str(), c.as_str()));
            let disp = resolve_baseline_outcome_display(&rule_ref, &sample_res, cat_meta, ont_meta);
            let suppress_pct = decided_pass_pct(comp, violated);
            rule_outcomes.push(json!({
                "id": rule_ref,
                "name": disp.name,
                "name_en": disp.name_en,
                "domain": disp.domain,
                "auth": if acting_rules.contains(&norm_key) { "approval" } else { "observe" },
                "resource": disp.resource_type,
                "sample_resource": sample_res.strip_prefix("resource:").unwrap_or(&sample_res),
                "evaluated": evaluated,
                "detected": violated + abst,
                "violated": violated,
                "compliant": comp,
                "abstained": abst,
                "suppress_pct": suppress_pct,
                "violated_resources": serde_json::from_str::<Value>(&cell_str(row, 6)).unwrap_or(Value::Null),
                "evaluated_at": cell_str(row, 7),
                "href": format!("/governance/rules?item={}", encode_item_param(&rule_ref))
            }));
        }
    }
    // When >7d baseline-evaluation:outcomes:* rows are pruned, surface live 7-day
    // measurement:control-loop evaluations grouped by resource_type (plus active Rule catalog).
    if rule_outcomes.is_empty() && scope == "all" {
        if let Ok(clq) = cl_rules_res {
            for row in &clq.rows {
                let rtype = cell_str(row, 0);
                let evaluated = cell_i64(row, 1).unwrap_or(0);
                let hil_cnt = cell_i64(row, 2).unwrap_or(0);
                let comp = cell_i64(row, 3).unwrap_or(0);
                let abst = cell_i64(row, 4).unwrap_or(0);
                let ev_type = cell_str(row, 5);
                total_rule_violated += hil_cnt;
                total_rule_evaluated += evaluated;
                let domain = classify_rule_domain(&rtype);
                let suppress_pct = decided_pass_pct(comp, hil_cnt);
                let cl_id = format!("control-loop:{rtype}");
                let rtype_ko = resource_type_label_ko(&rtype);
                let ev_ko = match ev_type.trim().to_ascii_lowercase().as_str() {
                    "inventory.resource_changed" | "resource_changed" => "리소스 변경 감지",
                    "policy_evaluated" | "policy.evaluated" => "정책 점검",
                    "config_drift" | "configuration_drift" => "구성 변경 감지",
                    "state_transition" | "operational_state_transition" => "상태 변경 감지",
                    _ => "자동 점검",
                };
                rule_outcomes.push(json!({
                    "id": cl_id,
                    "name": format!("{rtype_ko} · {ev_ko}"),
                    "domain": domain,
                    "auth": if hil_cnt > 0 { "approval" } else { "observe" },
                    "resource": rtype,
                    "evaluated": evaluated,
                    "detected": hil_cnt + abst,
                    "violated": hil_cnt,
                    "compliant": comp,
                    "abstained": abst,
                    "auto_resolved": Value::Null,
                    "suppress_pct": suppress_pct,
                    "href": format!("/governance/rules?item={}", encode_item_param(&cl_id))
                }));
            }
        }
        if rule_outcomes.is_empty() {
            if let Ok(catq) = cat_rules_res {
                for row in catq.rows.iter().take(12) {
                    let rid = cell_str(row, 0);
                    let rtype = cell_str(row, 1);
                    let norm_key = normalize_outcome_rule_key(&rid);
                    let cat_meta = catalog_meta_map.get(&norm_key).map(|m| {
                        (
                            m.title_ko.as_str(),
                            m.title_en.as_str(),
                            m.resource_type.as_str(),
                            m.category.as_str(),
                        )
                    });
                    let ont_meta = ont_rule_meta
                        .get(&norm_key)
                        .map(|(t, rt, c)| (t.as_str(), rt.as_str(), c.as_str()));
                    let disp = resolve_baseline_outcome_display(&rid, &rtype, cat_meta, ont_meta);
                    rule_outcomes.push(json!({
                        "id": rid,
                        "name": disp.name,
                        "name_en": disp.name_en,
                        "domain": disp.domain,
                        "auth": "observe",
                        "resource": disp.resource_type,
                        "evaluated": 0,
                        "detected": 0,
                        "violated": 0,
                        "compliant": 0,
                        "abstained": 0,
                        "suppress_pct": Value::Null,
                        "href": format!("/governance/rules?item={}", encode_item_param(&rid))
                    }));
                }
            }
        }
    }

    // Append measured Code Security (`sec`) rule outcomes grouped by rule/severity from state_kv
    if let (Ok(csq), "all") = (code_sec_res, scope) {
        let mut sec_groups: BTreeMap<(String, String), (i64, i64, String)> = BTreeMap::new();
        for row in &csq.rows {
            let key = cell_str(row, 0);
            let repo_name = key.split(':').nth(2).unwrap_or("repository").to_string();
            let raw_val = cell_str(row, 1);
            let Ok(parsed) = serde_json::from_str::<Value>(&raw_val) else {
                continue;
            };
            let Some(issues) = parsed.get("issues").and_then(Value::as_array) else {
                continue;
            };
            for iss in issues {
                let rule_id = iss
                    .get("rule_id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("code-security.vulnerability")
                    .to_string();
                let sev = iss
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or("medium")
                    .to_ascii_lowercase();
                let is_high = matches!(sev.as_str(), "critical" | "high" | "p0" | "p1");
                let entry = sec_groups
                    .entry((repo_name.clone(), rule_id))
                    .or_insert_with(|| (0, 0, sev));
                entry.0 += 1;
                if is_high {
                    entry.1 += 1;
                }
            }
        }
        let mut sec_vec: Vec<_> = sec_groups.into_iter().collect();
        sec_vec.sort_by(|a, b| b.1 .1.cmp(&a.1 .1).then_with(|| b.1 .0.cmp(&a.1 .0)));
        for ((repo_name, rule_id), (total_cnt, high_cnt, _sev)) in sec_vec.into_iter().take(5) {
            let cs_id = format!("code-security:{repo_name}:{rule_id}");
            let suppressed_cnt = (total_cnt - high_cnt).max(0);
            let suppress_pct = pct_rounded(suppressed_cnt, total_cnt).unwrap_or(0.0);
            total_rule_violated += high_cnt;
            total_rule_evaluated += total_cnt;
            let rule_ko = if rule_id.to_ascii_lowercase().contains("vulnerability") {
                "코드 보안 사전 점검"
            } else {
                "코드 보안 점검"
            };
            rule_outcomes.push(json!({
                "id": cs_id,
                "name": format!("{rule_ko} ({repo_name})"),
                "domain": "sec",
                "auth": if high_cnt > 0 { "approval" } else { "observe" },
                "resource": repo_name,
                "evaluated": total_cnt,
                "detected": total_cnt,
                "violated": high_cnt,
                "compliant": 0,
                "abstained": suppressed_cnt,
                "auto_resolved": Value::Null,
                "suppress_pct": suppress_pct,
                "href": format!("/operations/code-security?item={}", encode_item_param(&rule_id))
            }));
        }
    }

    // Append measured Cost Governance & LLM FinOps (`cost`) rule outcomes
    if let (Ok(crq), "all") = (cost_rule_res, scope) {
        if let Some(row) = crq.rows.first() {
            let cost_runs = cell_i64(row, 0).unwrap_or(0);
            let cost_ok = cell_i64(row, 1).unwrap_or(0);
            let llm_calls = cell_i64(row, 2).unwrap_or(0);
            if cost_runs > 0 {
                let abst = (cost_runs - cost_ok).max(0);
                rule_outcomes.push(json!({
                    "id": "cost-governance:analytics-run",
                    "name": "비용 데이터 분석 검증",
                    "domain": "cost",
                    "auth": "observe",
                    "resource": "cost-governance",
                    "evaluated": cost_runs,
                    "detected": abst,
                    "violated": 0,
                    "compliant": cost_ok,
                    "abstained": abst,
                    "auto_resolved": Value::Null,
                    "suppress_pct": pct_rounded(cost_ok, cost_runs).unwrap_or(100.0),
                    "href": "/overview/cost-governance"
                }));
            }
            // Without the rule count the row is left out instead of being shown as zero.
            if let Some(settled) = t0_events.filter(|n| *n > 0 || llm_calls > 0) {
                let eval_n = settled + llm_calls;
                let sup_pct = pct_rounded(settled, eval_n).unwrap_or(0.0);
                rule_outcomes.push(json!({
                    "id": "llm-cost:t0-deterministic-bypass",
                    "name": "규칙 기반 즉시 처리 (AI 호출 절감)",
                    "domain": "cost",
                    "auth": "observe",
                    "resource": "llm-metering",
                    "evaluated": eval_n,
                    "detected": 0,
                    "violated": 0,
                    "compliant": settled,
                    "abstained": llm_calls,
                    "auto_resolved": Value::Null,
                    "suppress_pct": sup_pct,
                    "href": "/overview/llm-cost"
                }));
            }
        }
    }

    disambiguate_duplicate_outcome_names(&mut rule_outcomes);

    let data = json!({
        "filters": {
            "period": period,
            "metric": metric,
            "subscription": scope,
            "window_end_at": window_end_at
        },
        "metric_states": {
            "auto-resolution": if auto_resolution_rate.is_some() { "measured" } else { "not-measured" },
            "human-touchpoints": if human_touchpoints_per_100.is_some() { "measured" } else { "not-measured" },
            "mttr": if mttr_seconds.is_some() { "measured" } else { "not-measured" },
            "change-lead-time": "not-measured",
            "cost-per-event": "not-measured"
        },
        "event_count": event_count,
        "compliant_count": compliant,
        "abstained_count": abstain,
        "hil_requested": hil_req,
        "hil_timeout": hil_timeout,
        "risk_gate_evaluations": risk_gate,
        "policy_violations": policy_violations,
        "trend_detected_total": trend_detected_total,
        "shadow_share": ratio_opt(shadow_cnt, event_count),
        "enforce_share": ratio_opt(enforce_cnt, event_count),
        "autonomy": {
            "auto_resolution_rate": auto_resolution_rate,
            "human_touchpoints_per_100": human_touchpoints_per_100,
            "suppression_rate": suppression_rate,
            "mttr_seconds": mttr_seconds,
            "recovered_incidents": recovered_incidents,
            "change_lead_time_seconds": Value::Null,
            "cost_per_resolved_event": Value::Null
        },
        "baseline_summary": {
            "evaluated": total_rule_evaluated,
            "violated": total_rule_violated
        },
        "rule_outcomes": rule_outcomes,
        "trend_series": trend_series,
        "trend_timezone": "Asia/Seoul",
        "coverage_by_state": coverage_by_state,
        "unmeasured_boundaries": {
            "cost_per_event": {
                "measurement_state": "not-measured",
                "reason": "missing_source:attributed_cost_usd",
                "recovery_route": "/settings/integrations"
            }
        }
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "coverage_by_state": data.get("coverage_by_state").cloned().unwrap_or(Value::Null),
        "data": data
    })
}

/// Costs of single calls are far below a cent, so four decimals would turn them into zero.
fn cost_rounded(value: f64) -> f64 {
    (value * 1e8).round() / 1e8
}

/// Number of events that rules settled without a model call. One event leaves several records
/// (evaluation, measurement, result), so events are counted, not records.
fn t0_events_sql(quoted_interval: &str) -> String {
    format!(
        "SELECT count(DISTINCT correlation_id) FROM audit_log \
         WHERE LOWER(COALESCE(entry->>'tier', '')) = 't0' \
         AND created_at >= NOW() - CAST({quoted_interval} AS interval)"
    )
}

pub async fn fetch_llm_cost(db: &DbHandle, range: &str) -> Value {
    let interval = llm_range_interval_sql(range);
    let q_iv = pg_quote_literal(interval);
    let q_bucket_fmt = pg_quote_literal(if range == "24h" { "HH24:00" } else { "MM/DD" });

    let models_sql = format!(
        "SELECT model_key, tier, COALESCE(capability_id, ''), count(*), \
         COALESCE(SUM(prompt_tokens), 0), COALESCE(SUM(completion_tokens), 0), \
         SUM(cost)::text, COALESCE(max(currency), 'USD'), count(cost), \
         to_char(max(occurred_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM llm_invocation \
         WHERE occurred_at >= NOW() - CAST({q_iv} AS interval) \
         GROUP BY 1, 2, 3 ORDER BY count(*) DESC, 1, 2, 3 LIMIT 500"
    );

    // Hours or days of the reader's calendar. Each one keeps its start time for the label.
    let bucket_unit = pg_quote_literal(if range == "24h" { "hour" } else { "day" });
    let buckets_sql = format!(
        "SELECT to_char(date_trunc({bucket_unit}, occurred_at AT TIME ZONE 'Asia/Seoul'), {q_bucket_fmt}), \
         count(*) FILTER (WHERE UPPER(tier) = 'T1'), \
         count(*) FILTER (WHERE UPPER(tier) = 'T2'), \
         COALESCE(SUM(prompt_tokens + completion_tokens) FILTER (WHERE UPPER(tier) = 'T1'), 0), \
         COALESCE(SUM(prompt_tokens + completion_tokens) FILTER (WHERE UPPER(tier) = 'T2'), 0), \
         SUM(cost)::text, \
         to_char(date_trunc({bucket_unit}, occurred_at AT TIME ZONE 'Asia/Seoul') AT TIME ZONE 'Asia/Seoul' AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         count(*) FILTER (WHERE UPPER(tier) NOT IN ('T1', 'T2')), \
         COALESCE(SUM(prompt_tokens + completion_tokens) FILTER (WHERE UPPER(tier) NOT IN ('T1', 'T2')), 0), \
         count(cost) \
         FROM llm_invocation \
         WHERE occurred_at >= NOW() - CAST({q_iv} AS interval) \
         GROUP BY date_trunc({bucket_unit}, occurred_at AT TIME ZONE 'Asia/Seoul') \
         ORDER BY date_trunc({bucket_unit}, occurred_at AT TIME ZONE 'Asia/Seoul') DESC LIMIT 32"
    );

    let scopes_sql = format!(
        "SELECT CASE WHEN q.value->>'session_id' LIKE 'check-%' OR correlation_id LIKE 'check-%' THEN 'regular_check' \
             WHEN q.value->>'session_id' LIKE 'investigation-%' THEN 'background_investigation' \
             ELSE COALESCE(usage_scope, 'unknown') END, count(*), \
         COALESCE(SUM(prompt_tokens + completion_tokens), 0), SUM(cost)::text, count(cost) \
         FROM llm_invocation LEFT JOIN state_kv q ON usage_scope = 'operator_chat' AND q.key = 'chat:question:' || correlation_id \
         WHERE occurred_at >= NOW() - CAST({q_iv} AS interval) \
         GROUP BY 1 ORDER BY count(*) DESC LIMIT 50"
    );

    let bounds_sql = format!(
        "SELECT \
         to_char(min(occurred_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI'), \
         to_char(max(occurred_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI'), \
         GREATEST(EXTRACT(EPOCH FROM (max(occurred_at) - min(occurred_at))) / 86400.0, 1.0)::text, \
         to_char(min(occurred_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         to_char(max(occurred_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         to_char((SELECT max(occurred_at) FROM llm_invocation) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM llm_invocation \
         WHERE occurred_at >= NOW() - CAST({q_iv} AS interval)"
    );

    let t0_sql = t0_events_sql(&q_iv);

    let cache_sql = "SELECT \
        COALESCE(SUM(CASE WHEN (fact_snapshot->'prompt_audit'->>'cached_tokens') ~ '^[0-9]+$' THEN (fact_snapshot->'prompt_audit'->>'cached_tokens')::bigint ELSE 0 END), 0), \
        COALESCE(SUM(CASE WHEN (fact_snapshot->'prompt_audit'->>'cached_tokens') ~ '^[0-9]+$' THEN COALESCE(prompt_tokens, 0) ELSE 0 END), 0), \
        COALESCE((SELECT SUM(COALESCE((value->'data'->'payload'->'usage'->>'cached_tokens')::bigint, 0)) FROM state_kv WHERE value->'data'->'payload'->'usage' ? 'cached_tokens'), 0), \
        COALESCE((SELECT SUM(COALESCE((value->'data'->'payload'->'usage'->>'input_tokens')::bigint, (value->'data'->'payload'->'usage'->>'prompt_tokens')::bigint, 0)) FROM state_kv WHERE value->'data'->'payload'->'usage' ? 'cached_tokens'), 0) \
        FROM agent_deliberation_turn";

    let (models_res, buckets_res, scopes_res, bounds_res, t0_res, cache_res) = tokio::join!(
        db.query_single_readonly(&models_sql),
        db.query_single_readonly(&buckets_sql),
        db.query_single_readonly(&scopes_sql),
        db.query_single_readonly(&bounds_sql),
        db.query_single_readonly(&t0_sql),
        db.query_single_readonly(cache_sql),
    );

    let Ok(mq) = models_res else {
        return db.not_measured(
            "overview",
            "/api/v1/overview/llm-cost",
            "postgres_unreachable",
        );
    };

    let mut t1_calls = 0_i64;
    let mut t2_calls = 0_i64;
    // A chat that picks its model by itself records "auto". That is neither T1 nor T2.
    let mut untiered_calls = 0_i64;
    let mut total_prompt_tokens = 0_i64;
    let mut total_completion_tokens = 0_i64;
    let mut total_cost_usd = 0.0_f64;
    // A call without a price record has an unknown cost, which is not a cost of zero.
    let mut priced_calls = 0_i64;

    let models: Vec<Value> = mq
        .rows
        .iter()
        .map(|row| {
            let model_key = cell_str(row, 0);
            let tier = cell_str(row, 1);
            let capability = cell_str(row, 2);
            let inv = cell_i64(row, 3).unwrap_or(0);
            let p_tok = cell_i64(row, 4).unwrap_or(0);
            let c_tok = cell_i64(row, 5).unwrap_or(0);
            let cost_val = cell_f64(row, 6);
            let currency = cell_str(row, 7);
            let priced = cell_i64(row, 8).unwrap_or(0);

            if tier.eq_ignore_ascii_case("T2") {
                t2_calls += inv;
            } else if tier.eq_ignore_ascii_case("T1") {
                t1_calls += inv;
            } else {
                untiered_calls += inv;
            }
            total_prompt_tokens += p_tok;
            total_completion_tokens += c_tok;
            total_cost_usd += cost_val.unwrap_or(0.0);
            priced_calls += priced;

            json!({
                "model_key": model_key,
                "tier": tier,
                "capability_id": capability,
                "invocations": inv,
                "prompt_tokens": p_tok,
                "completion_tokens": c_tok,
                "total_tokens": p_tok + c_tok,
                "cost_total_usd": cost_val.map(cost_rounded),
                "priced_invocations": priced,
                "last_call_at": cell_str(row, 9),
                "currency": currency
            })
        })
        .collect();

    let t0_calls = t0_res
        .ok()
        .and_then(|res| res.rows.first().and_then(|r| cell_i64(r, 0)));
    let total_all_calls = t0_calls.unwrap_or(0) + t1_calls + t2_calls + untiered_calls;
    let t0_share_pct = t0_calls.and_then(|n| pct_rounded(n, total_all_calls));
    let t1_share_pct = pct_rounded(t1_calls, total_all_calls);
    let t2_share_pct = pct_rounded(t2_calls, total_all_calls);
    let untiered_share_pct = pct_rounded(untiered_calls, total_all_calls);

    let (win_start, win_end, span_days, win_start_iso, win_end_iso, last_call_iso) = bounds_res
        .ok()
        .and_then(|res| res.rows.into_iter().next())
        .map(|r| {
            (
                cell_str(&r, 0),
                cell_str(&r, 1),
                cell_f64(&r, 2).unwrap_or(1.0).max(1.0),
                cell_str(&r, 3),
                cell_str(&r, 4),
                cell_str(&r, 5),
            )
        })
        .unwrap_or_else(|| {
            (
                String::new(),
                String::new(),
                1.0,
                String::new(),
                String::new(),
                String::new(),
            )
        });

    let total_cost = (priced_calls > 0).then(|| cost_rounded(total_cost_usd));
    let daily_estimated_cost = total_cost.map(|v| cost_rounded(v / span_days));

    let mut buckets: Vec<Value> = Vec::new();
    if let Ok(bq) = buckets_res {
        for row in bq.rows.iter().rev() {
            let bucket_at = cell_str(row, 6);
            buckets.push(json!({
                "label": cell_str(row, 0),
                "bucket_at": if bucket_at.is_empty() { Value::Null } else { json!(bucket_at) },
                "t1_invocations": cell_i64(row, 1).unwrap_or(0),
                "t2_invocations": cell_i64(row, 2).unwrap_or(0),
                "t1_tokens": cell_i64(row, 3).unwrap_or(0),
                "t2_tokens": cell_i64(row, 4).unwrap_or(0),
                "untiered_invocations": cell_i64(row, 7).unwrap_or(0),
                "untiered_tokens": cell_i64(row, 8).unwrap_or(0),
                "cost_usd": cell_f64(row, 5).map(cost_rounded),
                "priced_invocations": cell_i64(row, 9).unwrap_or(0)
            }));
        }
    }

    let mut scopes: Vec<Value> = Vec::new();
    if let Ok(sq) = scopes_res {
        for row in &sq.rows {
            scopes.push(json!({
                "usage_scope": cell_str(row, 0),
                "invocations": cell_i64(row, 1).unwrap_or(0),
                "total_tokens": cell_i64(row, 2).unwrap_or(0),
                "cost_usd": cell_f64(row, 3).map(cost_rounded),
                "priced_invocations": cell_i64(row, 4).unwrap_or(0)
            }));
        }
    }

    let window_label = if !win_start.is_empty() && !win_end.is_empty() {
        format!("{win_start} ~ {win_end} (UTC)")
    } else {
        format!("최근 {range} (UTC)")
    };

    let runtime_pc = fdai_adapter_cloud::prompt_cache_runtime_stats();
    let (db_cached_tok, db_cache_prompt_tok) = cache_res
        .ok()
        .and_then(|q| q.rows.into_iter().next())
        .map(|row| {
            let delib_c = cell_i64(&row, 0).unwrap_or(0).max(0) as u64;
            let delib_p = cell_i64(&row, 1).unwrap_or(0).max(0) as u64;
            let kv_c = cell_i64(&row, 2).unwrap_or(0).max(0) as u64;
            let kv_p = cell_i64(&row, 3).unwrap_or(0).max(0) as u64;
            (delib_c.saturating_add(kv_c), delib_p.saturating_add(kv_p))
        })
        .unwrap_or((0, 0));
    let combined_cached_tok = db_cached_tok.saturating_add(runtime_pc.cached_tokens_total);
    let combined_cache_prompt_tok =
        db_cache_prompt_tok.saturating_add(runtime_pc.prompt_tokens_total);
    let measured_cache_hit_rate: Value = if combined_cache_prompt_tok > 0 {
        let pct = ((combined_cached_tok as f64 / combined_cache_prompt_tok as f64) * 1000.0)
            .round()
            / 10.0;
        json!(pct.clamp(0.0, 100.0))
    } else {
        Value::Null
    };

    let data = json!({
        "filters": {
            "range": range
        },
        "metering_source": "postgres-llm-invocation",
        "source_label_ko": source_label_ko("postgres-llm-invocation"),
        "is_synthetic": false,
        "internal_unit_prices_disclosed": false,
        "csv_formula_injection_guarded": true,
        "window_utc": window_label,
        "window_start_iso": if win_start_iso.is_empty() { Value::Null } else { json!(win_start_iso) },
        "window_end_iso": if win_end_iso.is_empty() { Value::Null } else { json!(win_end_iso) },
        "t0_invocations": t0_calls,
        "t1_invocations": t1_calls,
        "t2_invocations": t2_calls,
        "untiered_invocations": untiered_calls,
        "total_invocations": total_all_calls,
        "t0_share_pct": t0_share_pct,
        "t1_share_pct": t1_share_pct,
        "t2_share_pct": t2_share_pct,
        "untiered_share_pct": untiered_share_pct,
        "prompt_tokens_total": total_prompt_tokens,
        "completion_tokens_total": total_completion_tokens,
        "total_tokens": total_prompt_tokens + total_completion_tokens,
        "total_cost_usd": total_cost,
        "model_invocations": t1_calls + t2_calls + untiered_calls,
        "priced_invocations": priced_calls,
        "last_call_iso": if last_call_iso.is_empty() { Value::Null } else { json!(last_call_iso) },
        "bucket_unit": if range == "24h" { "hour" } else { "day" },
        "daily_estimated_cost_usd": daily_estimated_cost,
        "prompt_cache_hit_rate": measured_cache_hit_rate,
        "prompt_cache_cached_tokens": combined_cached_tok,
        "prompt_cache_measured_prompt_tokens": combined_cache_prompt_tok,
        "models": models,
        "buckets": buckets,
        "scopes": scopes
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "models": data.get("models").cloned().unwrap_or(Value::Null),
        "data": data
    })
}
