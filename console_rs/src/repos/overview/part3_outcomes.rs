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

pub async fn fetch_outcomes(db: &DbHandle, period: &str, metric: &str) -> Value {
    let q_iv = pg_quote_literal(period_interval_sql(period));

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
         WHERE created_at >= anchor.ts - CAST({q_iv} AS interval)"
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
           WHERE created_at >= anchor.ts - CAST({q_iv} AS interval) \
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
         AND updated_at >= anchor.ts - CAST({q_iv} AS interval) \
         GROUP BY 1 ORDER BY count(*) FILTER (WHERE value->>'outcome' = 'violated') DESC, count(*) DESC LIMIT 2000"
    );

    // A rule acts only when its own records say so. One acting rule does not change the others.
    let acting_rules_sql = format!(
        "SELECT DISTINCT entry->>'rule_id' FROM audit_log \
         WHERE mode = 'enforce' AND COALESCE(entry->>'rule_id', '') <> '' \
         AND created_at >= NOW() - CAST({q_iv} AS interval) LIMIT 2000"
    );
    let t0_sql = t0_events_sql(&q_iv);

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

    let cov_sql = "SELECT state_type, count(*), count(*) FILTER (WHERE complete = true), \
         max(to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) \
         FROM operational_state_transition_coverage GROUP BY state_type ORDER BY count(*) DESC LIMIT 40";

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
    if rule_outcomes.is_empty() {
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
    if let Ok(csq) = code_sec_res {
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
    if let Ok(crq) = cost_rule_res {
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
            "window_end_at": window_end_at
        },
        "metric_states": {
            "auto-resolution": if auto_resolution_rate.is_some() { "measured" } else { "not-measured" },
            "human-touchpoints": if human_touchpoints_per_100.is_some() { "measured" } else { "not-measured" },
            "mttr": "not-measured",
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
            "mttr_seconds": Value::Null,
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

pub async fn fetch_control_assurance(db: &DbHandle) -> Value {
    let (audit_res, cl_res, catalog_res, cost_res, cov_res, trans_cov_res, hil_park_res) = tokio::join!(
        db.query_single_readonly(
            "SELECT count(*), \
             count(*) FILTER (WHERE mode = 'shadow'), \
             count(*) FILTER (WHERE mode = 'enforce'), \
             count(*) FILTER (WHERE action_kind = 'hil.requested'), \
             count(*) FILTER (WHERE action_kind = 'hil.timeout'), \
             count(*) FILTER (WHERE action_kind = 'risk_gate.unified'), \
             count(*) FILTER (WHERE action_kind = 'decision-evidence.admission-retained'), \
             count(*) FILTER (WHERE action_kind = 'handover.readiness.observed'), \
             count(*) FILTER (WHERE action_kind ILIKE '%escape%' OR action_kind ILIKE '%policy_violation%'), \
             count(*) FILTER (WHERE action_kind IN ('hil.approved', 'hil.rejected', 'hil.resolved', 'hil.completed')) \
             FROM audit_log"
        ),
        db.query_single_readonly(
            "SELECT COALESCE(value->>'gate_route', 'unknown'), \
             count(*), \
             count(*) FILTER (WHERE COALESCE(value->>'resource_type', '') <> '') \
             FROM state_kv WHERE key LIKE 'measurement:control-loop:%' \
             GROUP BY 1 ORDER BY count(*) DESC LIMIT 16"
        ),
        db.query_single_readonly(
            "SELECT \
             count(*) FILTER (WHERE object_type = 'Rule'), \
             count(*) FILTER (WHERE object_type = 'PolicyArtifact'), \
             count(*) FILTER (WHERE object_type = 'ActionType'), \
             count(*) FILTER (WHERE object_type = 'FrameworkControl'), \
             count(*) FILTER (WHERE object_type = 'BenchmarkValidation'), \
             count(*) FILTER (WHERE object_type = 'BenchmarkValidation' AND properties->>'passed' = 'true') \
             FROM ontology_resource"
        ),
        db.query_single_readonly(
            "SELECT count(*), COALESCE(SUM(observation_count), 0) \
             FROM cost_governance_analytics_run_receipt"
        ),
        db.query_single_readonly(
            "SELECT violated, compliant, abstained, complete FROM ( \
               SELECT COALESCE((value->>'violated_count')::bigint, 0) AS violated, \
                      COALESCE((value->>'compliant_count')::bigint, 0) AS compliant, \
                      COALESCE((value->>'abstained_count')::bigint, 0) AS abstained, \
                      COALESCE((value->>'complete')::boolean, false) AS complete, \
                      0 AS prio, updated_at AS ts \
               FROM state_kv WHERE key = 'baseline-evaluation:latest' OR key LIKE 'baseline-evaluation:coverage:%' \
               UNION ALL \
               SELECT count(*) FILTER (WHERE state = 'open') AS violated, \
                      NULL::bigint AS compliant, \
                      NULL::bigint AS abstained, \
                      false AS complete, \
                      1 AS prio, COALESCE(max(detected_at), NOW()) AS ts \
               FROM ontology_finding \
               HAVING count(*) > 0 \
             ) sub ORDER BY prio ASC, ts DESC LIMIT 1"
        ),
        db.query_single_readonly(
            "SELECT count(*) FROM operational_state_transition_coverage"
        ),
        db.query_single_readonly(
            concat!(
                "SELECT count(*), COUNT(*) FILTER (WHERE ",
                hil_park_pending_predicate_sql!(),
                ") FROM state_kv kv WHERE kv.key LIKE 'hil_park:%'"
            )
        ),
    );

    let (Ok(a), Ok(cat)) = (audit_res, catalog_res) else {
        return db.not_measured(
            "overview",
            "/api/v1/overview/control-assurance",
            "postgres_unreachable",
        );
    };

    let ar = a.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let cr = cat.rows.first().map(Vec::as_slice).unwrap_or(&[]);

    let total_events = cell_i64(ar, 0).unwrap_or(0);
    let shadow_count = cell_i64(ar, 1).unwrap_or(0);
    let enforce_count = cell_i64(ar, 2).unwrap_or(0);
    let hil_requested = cell_i64(ar, 3).unwrap_or(0);
    let hil_timeout = cell_i64(ar, 4).unwrap_or(0);
    let risk_gate_count = cell_i64(ar, 5).unwrap_or(0);
    let admission_retained = cell_i64(ar, 6).unwrap_or(0);
    let handover_observed = cell_i64(ar, 7).unwrap_or(0);
    let policy_escapes = cell_i64(ar, 8).unwrap_or(0);
    let hil_resolved = cell_i64(ar, 9).unwrap_or(0);
    let (hil_park_total, hil_park_pending) = hil_park_res
        .ok()
        .and_then(|res| res.rows.into_iter().next())
        .map(|r| (cell_i64(&r, 0).unwrap_or(0), cell_i64(&r, 1).unwrap_or(0)))
        .unwrap_or((0, 0));
    let hil_pending = if hil_park_total > 0 {
        hil_park_pending
    } else {
        (hil_requested - hil_timeout - hil_resolved).max(0)
    };

    let rules_count = cell_i64(cr, 0).unwrap_or(0);
    let policy_artifacts = cell_i64(cr, 1).unwrap_or(0);
    let action_types = cell_i64(cr, 2).unwrap_or(0);
    let framework_controls = cell_i64(cr, 3).unwrap_or(0);
    let benchmark_total = cell_i64(cr, 4).unwrap_or(0);
    let benchmark_passed = cell_i64(cr, 5).unwrap_or(0);

    let mut cl_auto = 0_i64;
    let mut cl_approval = 0_i64;
    let mut cl_deferred = 0_i64;
    let mut cl_denied = 0_i64;
    let mut cl_total = 0_i64;
    let mut cl_attributed = 0_i64;
    if let Ok(cl) = cl_res {
        for row in &cl.rows {
            let route = cell_str(row, 0).to_ascii_lowercase();
            let cnt = cell_i64(row, 1).unwrap_or(0);
            let attr = cell_i64(row, 2).unwrap_or(0);
            cl_total += cnt;
            cl_attributed += attr;
            match route.as_str() {
                "compliant" | "auto" | "allow" => cl_auto += cnt,
                "hil" | "approval" => cl_approval += cnt,
                "deny" | "denied" | "block" => cl_denied += cnt,
                _ => cl_deferred += cnt,
            }
        }
    }
    let unattributed_cl = (cl_total - cl_attributed).max(0);
    let attribution_pct = pct_rounded(cl_attributed, cl_total);

    let (cost_runs, cost_obs) = cost_res
        .ok()
        .and_then(|res| res.rows.into_iter().next())
        .map(|r| (cell_i64(&r, 0).unwrap_or(0), cell_i64(&r, 1).unwrap_or(0)))
        .unwrap_or((0, 0));
    let has_external_settlement = cost_obs > 0;

    let cov_row_opt = cov_res.ok().and_then(|res| res.rows.into_iter().next());
    let baseline_violated = cov_row_opt.as_ref().and_then(|r| cell_i64(r, 0));
    let baseline_compliant = cov_row_opt
        .as_ref()
        .and_then(|r| cell_i64(r, 1))
        .unwrap_or(0);
    let baseline_abstained = cov_row_opt
        .as_ref()
        .and_then(|r| cell_i64(r, 2))
        .unwrap_or(0);
    let baseline_complete = cov_row_opt
        .as_ref()
        .and_then(|r| cell_bool(r, 3))
        .unwrap_or(false);
    let trans_cov_total = trans_cov_res
        .ok()
        .and_then(|res| res.rows.first().and_then(|r| cell_i64(r, 0)))
        .unwrap_or(0);

    let benchmark_pass_pct = pct_rounded(benchmark_passed, benchmark_total);
    let baseline_eval_total =
        baseline_violated.unwrap_or(0) + baseline_compliant + baseline_abstained;
    let (effect_status, effect_verify_pct, effect_detail_en, effect_detail_ko) =
        if baseline_complete && baseline_eval_total > 0 {
            let pct = pct_rounded(
                baseline_compliant + baseline_violated.unwrap_or(0),
                baseline_eval_total,
            );
            (
                if pct.unwrap_or(0.0) >= 98.0 {
                    "pass"
                } else {
                    "warn"
                },
                pct,
                format!("Accepted {admission_retained} evidence records · baseline verification complete"),
                format!("확인 결과 수락 {admission_retained}건 · 기준선 점검 완료"),
            )
        } else if cl_total > 0 {
            let pct = pct_rounded(cl_attributed, cl_total);
            (
                if pct.unwrap_or(0.0) >= 98.0 {
                    "pass"
                } else {
                    "warn"
                },
                pct,
                format!("Automated checks {cl_total} · state tracking {trans_cov_total} segments · history {total_events}"),
                format!("자동 점검 {cl_total}건 · 상태 추적 {trans_cov_total}구간 · 운영 이력 {total_events}건"),
            )
        } else {
            (
                "not-measured",
                None,
                format!("Awaiting independent effect verification data ({admission_retained} accepted)"),
                format!("독립 효과 검증 데이터 수집 대기 (확인 결과 수락 {admission_retained}건)"),
            )
        };
    let (blast_status, blast_pct, blast_detail_en, blast_detail_ko) = if risk_gate_count > 0 {
        let pct = pct_rounded((risk_gate_count - policy_escapes).max(0), risk_gate_count);
        (
            if policy_escapes == 0 { "pass" } else { "fail" },
            pct,
            format!("{risk_gate_count} safety reviews · {handover_observed} steward handovers"),
            format!("안전 기준 심사 {risk_gate_count}건 · 담당자 인계 {handover_observed}건"),
        )
    } else {
        (
            "not-measured",
            None,
            "Awaiting safety review records".to_string(),
            "안전 기준 심사 기록 수집 대기".to_string(),
        )
    };

    let data = json!({
        "policy_escape_tolerance": 0,
        "policy_escape_observed": policy_escapes,
        "maturity": {
            "shadow_share": ratio_opt(shadow_count, total_events),
            "enforce_share": ratio_opt(enforce_count, total_events),
            "shadow_count": shadow_count,
            "enforce_count": enforce_count,
            "total_events": total_events,
            "recall_precedence": true
        },
        "guards": [
            {
                "code": "policy_escape_zero_guard",
                "title": "1. 안전 정책 위반 차단",
                "status": if policy_escapes == 0 { "pass" } else { "fail" },
                "value_pct": if policy_escapes == 0 { 100.0 } else { 0.0 },
                "detail": format!("Observed: {policy_escapes} policy escape(s) across {total_events} history events"),
                "detail_ko": format!("위반 {policy_escapes}건 (운영 이력 {total_events}건 대조)"),
                "threshold": "기준: 위반 0건 (엄격)"
            },
            {
                "code": "rollback_rehearsal_guard",
                "title": "2. 시나리오 · 복구 검증 통과율",
                "status": if benchmark_total == 0 { "not-measured" } else if benchmark_pass_pct.unwrap_or(0.0) >= 80.0 { "pass" } else { "warn" },
                "value_pct": benchmark_pass_pct,
                "detail": format!("Scenario verification: {benchmark_passed} / {benchmark_total} passed"),
                "detail_ko": format!("시나리오 검증 {benchmark_passed} / {benchmark_total}건 통과 (미통과 항목은 승격 차단)"),
                "threshold": "기준: 검증 통과 후 승격"
            },
            {
                "code": "effect_verification_guard",
                "title": "3. 독립 효과 · 결과 사후 검증",
                "status": effect_status,
                "value_pct": effect_verify_pct,
                "detail": effect_detail_en,
                "detail_ko": effect_detail_ko,
                "threshold": "기준: 98.0% 이상"
            },
            {
                "code": "blast_radius_limit_guard",
                "title": "4. 영향 반경 · 안전 심사 준수",
                "status": blast_status,
                "value_pct": blast_pct,
                "detail": blast_detail_en,
                "detail_ko": blast_detail_ko,
                "threshold": "기준: 100%"
            },
            {
                "code": "unattributed_effect_guard",
                "title": "5. 미귀속 상태 변경 추적",
                "status": if cl_total == 0 { "not-measured" } else if attribution_pct.unwrap_or(0.0) >= 98.0 { "pass" } else { "warn" },
                "value_pct": attribution_pct,
                "detail": format!("Attributed {cl_attributed} / {cl_total} ({unattributed_cl} unattributed separated)"),
                "detail_ko": format!("귀속 완료 {cl_attributed} / {cl_total}건 (미귀속 {unattributed_cl}건 별도 분리)"),
                "threshold": "기준: 98.0% 이상"
            },
            {
                "code": "external_settlement_guard",
                "title": "6. 외부 비용 정산 일치율",
                "status": if has_external_settlement { "pass" } else { "not-measured" },
                "value_pct": Value::Null,
                "detail": if has_external_settlement {
                    format!("Reconciled {cost_obs} cost observations")
                } else {
                    format!("Cost settlement data not collected ({cost_runs} run(s) · kept unmeasured)")
                },
                "detail_ko": if has_external_settlement {
                    format!("비용 관측 {cost_obs}건 정산 대조")
                } else {
                    format!("비용 정산 데이터 미수집 (실행 {cost_runs}건 · 미측정 유지)")
                },
                "threshold": "복구: 비용 수집기 연결 필요"
            }
        ],
        "guard_boundaries": {
            "external_settlement_guard": {
                "measurement_state": if has_external_settlement { "measured" } else { "not-measured" },
                "recovery_route": "/settings/integrations"
            }
        },
        "intervention_signals": {
            "hil_pending": hil_pending,
            "hil_requested_total": hil_requested,
            "hil_timeout_total": hil_timeout,
            "baseline_violated": baseline_violated,
            "unattributed_count": unattributed_cl,
            "hil_route": "/operations/hil-queue",
            "promotion_gates_route": "/governance/promotion-gates"
        },
        "catalog_counts": {
            "rules": rules_count,
            "policy_artifacts": policy_artifacts,
            "action_types": action_types,
            "framework_controls": framework_controls,
            "benchmark_validations": benchmark_total,
            "benchmark_passed": benchmark_passed
        },
        "control_path": {
            "auto": cl_auto,
            "approval": cl_approval,
            "deferred": cl_deferred,
            "denied": cl_denied,
            "total": cl_total,
            "auto_pct": pct_rounded(cl_auto, cl_total),
            "approval_pct": pct_rounded(cl_approval, cl_total),
            "deferred_pct": pct_rounded(cl_deferred + cl_denied, cl_total)
        }
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "data": data
    })
}

pub async fn fetch_verticals(db: &DbHandle, period: &str) -> Value {
    let q_iv = pg_quote_literal(period_interval_sql(period));
    let audit_sql = format!(
        "WITH anchor AS (SELECT COALESCE(max(created_at), NOW()) AS ts FROM audit_log) \
         SELECT count(*), \
         count(*) FILTER (WHERE LOWER(COALESCE(entry->>'tier', '')) = 't0') \
         FROM audit_log, anchor WHERE created_at >= anchor.ts - CAST({q_iv} AS interval)"
    );

    let (audit_res, inc_res, rules_res, cl_by_rt_res, cost_res, llm_res, code_issue_counts) = tokio::join!(
        db.query_single_readonly(&audit_sql),
        db.query_single_readonly(concat!(
            "SELECT COALESCE(projected_vertical, 'unattributed'), \
             count(*), \
             count(*) FILTER (WHERE ",
            incident_state_sql!(),
            " NOT IN ('resolved', 'closed')) \
             FROM operator_incident_projection WHERE ",
            current_incident_sql!(),
            " GROUP BY 1 ORDER BY count(*) DESC LIMIT 16"
        )),
        db.query_single_readonly(
            "SELECT COALESCE(value->>'rule_ref', ''), \
             count(*), \
             count(*) FILTER (WHERE value->>'outcome' = 'compliant'), \
             count(*) FILTER (WHERE value->>'outcome' = 'violated'), \
             count(*) FILTER (WHERE value->>'outcome' = 'abstained') \
             FROM state_kv WHERE key LIKE 'baseline-evaluation:outcomes:%' \
             GROUP BY 1 ORDER BY count(*) DESC LIMIT 200"
        ),
        db.query_single_readonly(
            "SELECT COALESCE(value->>'resource_type', ''), \
             count(*), \
             count(*) FILTER (WHERE value->>'gate_route' = 'compliant'), \
             count(*) FILTER (WHERE value->>'gate_route' = 'hil') \
             FROM state_kv WHERE key LIKE 'measurement:control-loop:%' \
             GROUP BY 1 ORDER BY count(*) DESC LIMIT 100"
        ),
        db.query_single_readonly(
            "SELECT count(*), COALESCE(SUM(observation_count), 0), \
             COALESCE(SUM(recommendation_count), 0), COALESCE(max(status), 'unknown') \
             FROM cost_governance_analytics_run_receipt"
        ),
        db.query_single_readonly("SELECT count(*) FROM llm_invocation"),
        crate::repos::operations::fetch_code_issue_counts(db),
    );

    let (Ok(a), Ok(inc)) = (audit_res, inc_res) else {
        return db.not_measured(
            "overview",
            "/api/v1/overview/verticals",
            "postgres_unreachable",
        );
    };

    let ar = a.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let event_count = cell_i64(ar, 0).unwrap_or(0);
    let t0_calls = cell_i64(ar, 1).unwrap_or(0);
    let llm_calls = llm_res
        .ok()
        .and_then(|res| res.rows.first().and_then(|r| cell_i64(r, 0)))
        .unwrap_or(0);
    let t0_savings_pct = pct_rounded(t0_calls, t0_calls + llm_calls);

    let mut res_inc_open = 0_i64;
    let mut res_inc_total = 0_i64;
    let mut cs_inc_open = 0_i64;
    let mut cs_inc_total = 0_i64;
    let mut cg_inc_open = 0_i64;
    let mut cg_inc_total = 0_i64;
    for row in &inc.rows {
        let v = cell_str(row, 0).to_ascii_lowercase();
        let tot = cell_i64(row, 1).unwrap_or(0);
        let open = cell_i64(row, 2).unwrap_or(0);
        match v.as_str() {
            "resilience" => {
                res_inc_total += tot;
                res_inc_open += open;
            }
            "change_safety" | "change-safety" => {
                cs_inc_total += tot;
                cs_inc_open += open;
            }
            "cost_governance" | "cost-governance" => {
                cg_inc_total += tot;
                cg_inc_open += open;
            }
            _ => {}
        }
    }

    let mut res_eval = 0_i64;
    let mut res_comp = 0_i64;
    let mut res_viol = 0_i64;
    let mut cs_eval = 0_i64;
    let mut cs_comp = 0_i64;
    let mut cs_viol = 0_i64;
    let mut cg_eval = 0_i64;
    let mut cg_comp = 0_i64;
    let mut cg_viol = 0_i64;
    let mut unattr_rules = 0_i64;

    let mut has_baseline_outcomes = false;
    if let Ok(rq) = rules_res {
        for row in &rq.rows {
            has_baseline_outcomes = true;
            let rref = cell_str(row, 0);
            let tot = cell_i64(row, 1).unwrap_or(0);
            let comp = cell_i64(row, 2).unwrap_or(0);
            let viol = cell_i64(row, 3).unwrap_or(0);
            match classify_rule_vertical(&rref) {
                "resilience" => {
                    res_eval += tot;
                    res_comp += comp;
                    res_viol += viol;
                }
                "change-safety" => {
                    cs_eval += tot;
                    cs_comp += comp;
                    cs_viol += viol;
                }
                "cost-governance" => {
                    cg_eval += tot;
                    cg_comp += comp;
                    cg_viol += viol;
                }
                _ => {
                    unattr_rules += tot;
                }
            }
        }
    }
    let mut cl_total = 0_i64;
    let mut cl_unattr = 0_i64;
    if let Ok(clrt) = cl_by_rt_res {
        for row in &clrt.rows {
            let rtype = cell_str(row, 0);
            let tot = cell_i64(row, 1).unwrap_or(0);
            let comp = cell_i64(row, 2).unwrap_or(0);
            let hil = cell_i64(row, 3).unwrap_or(0);
            cl_total += tot;
            if rtype.is_empty() {
                cl_unattr += tot;
            }
            if !has_baseline_outcomes {
                match classify_rule_vertical(&rtype) {
                    "resilience" => {
                        res_eval += tot;
                        res_comp += comp;
                        res_viol += hil;
                    }
                    "change-safety" => {
                        cs_eval += tot;
                        cs_comp += comp;
                        cs_viol += hil;
                    }
                    "cost-governance" => {
                        cg_eval += tot;
                        cg_comp += comp;
                        cg_viol += hil;
                    }
                    _ => {
                        unattr_rules += tot;
                    }
                }
            }
        }
    }
    if !has_baseline_outcomes {
        let code_issues = code_issue_counts.unwrap_or_default();
        let (sec_high, sec_total) = (code_issues.critical_high, code_issues.total);
        if sec_total > 0 {
            cs_eval += sec_total;
            cs_viol += sec_high;
        }
    }

    let (cost_runs, cost_obs, cost_recs, cost_status) = cost_res
        .ok()
        .and_then(|res| res.rows.into_iter().next())
        .map(|r| {
            (
                cell_i64(&r, 0).unwrap_or(0),
                cell_i64(&r, 1).unwrap_or(0),
                cell_i64(&r, 2).unwrap_or(0),
                cell_str(&r, 3),
            )
        })
        .unwrap_or((0, 0, 0, "unknown".to_string()));

    let total_baseline = res_eval + cs_eval + cg_eval + unattr_rules;
    let attributed_baseline = res_eval + cs_eval + cg_eval;
    let (attributed_events, unattributed_events, total_attr_den) = if has_baseline_outcomes {
        (
            attributed_baseline + (cl_total - cl_unattr).max(0),
            unattr_rules + cl_unattr,
            total_baseline + cl_total,
        )
    } else {
        (attributed_baseline, unattr_rules, total_baseline)
    };

    let data = json!({
        "filters": {
            "period": period
        },
        "axes": ["resilience", "change-safety", "cost-governance"],
        "event_count": event_count,
        "baseline_evaluations_total": total_baseline,
        "attributed_events": attributed_events,
        "unattributed_events": unattributed_events,
        "attribution_rate_pct": pct_rounded(attributed_events, total_attr_den),
        "verticals": {
            "resilience": {
                "title": "복원력 (Resilience)",
                "observed_events": res_eval + res_inc_total,
                "compliant_or_auto": res_comp,
                "auto_rate_pct": pct_rounded(res_comp, res_eval),
                "open_risks": res_inc_open,
                "violated_rules": res_viol,
                "incidents_total": res_inc_total,
                "verified_savings": Value::Null,
                "link": "/operations/incidents",
                "link_label": "장애 대응 열기 →"
            },
            "change-safety": {
                "title": "변경 안전 (Change Safety)",
                "observed_events": cs_eval + cs_inc_total,
                "compliant_or_auto": cs_comp,
                "auto_rate_pct": pct_rounded(cs_comp, cs_eval),
                "open_risks": cs_inc_open,
                "violated_rules": cs_viol,
                "incidents_total": cs_inc_total,
                "policy_escapes": 0,
                "verified_savings": Value::Null,
                "link": "/governance/promotion-gates",
                "link_label": "자동화 적용 심사 열기 →"
            },
            "cost-governance": {
                "title": "비용 거버넌스 (FinOps)",
                "observed_events": cg_eval + cost_runs + cg_inc_total,
                "compliant_or_auto": cg_comp,
                "auto_rate_pct": pct_rounded(cg_comp, cg_eval),
                "open_risks": cg_inc_open,
                "violated_rules": cg_viol,
                "incidents_total": cg_inc_total,
                "cost_runs": cost_runs,
                "cost_observations": cost_obs,
                "cost_recommendations": cost_recs,
                "collector_status": cost_status,
                "collector_status_label_ko": collector_status_label_ko(&cost_status),
                "t0_savings_pct": t0_savings_pct,
                "verified_savings": Value::Null,
                "link": "/overview/cost-governance",
                "link_label": "비용 거버넌스 열기 →"
            }
        },
        "unattributed_policy": {
            "separated": true,
            "zero_substitution_forbidden": true,
            "zero_events_is_not_zero_percent": true
        }
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "data": data
    })
}

pub async fn fetch_cost_governance(db: &DbHandle, surface: &str, budget: &str) -> Value {
    let budget_clean = budget.trim();
    let inv_filter_sql = if !budget_clean.is_empty() && !budget_clean.eq_ignore_ascii_case("all") {
        let pat = quote_like_contains(budget_clean);
        format!(
            "AND (COALESCE(properties->'properties'->>'resourceGroup', '') ILIKE {pat} ESCAPE '\\' \
             OR COALESCE(properties->'properties'->>'subscriptionId', '') ILIKE {pat} ESCAPE '\\')"
        )
    } else {
        String::new()
    };

    let receipts_sql = "SELECT run_id, package_id, scope_id, venue, status, \
        observation_count, trend_point_count, budget_count, recommendation_count, utilization_count, \
        COALESCE(failure_reason, ''), \
        to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
        FROM cost_governance_analytics_run_receipt ORDER BY recorded_at DESC LIMIT 30";

    let summary_sql = "SELECT count(*), \
        count(*) FILTER (WHERE status = 'disabled'), \
        count(*) FILTER (WHERE status IN ('completed', 'succeeded', 'ok')), \
        COALESCE(SUM(observation_count), 0), \
        COALESCE(SUM(recommendation_count), 0), \
        COALESCE(SUM(budget_count), 0), \
        COALESCE(SUM(utilization_count), 0), \
        count(DISTINCT scope_id), \
        max(to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) \
        FROM cost_governance_analytics_run_receipt";

    let daily_runs_sql = "SELECT to_char(date_trunc('day', recorded_at AT TIME ZONE 'UTC'), 'MM/DD'), \
        count(*), count(*) FILTER (WHERE status = 'disabled'), COALESCE(SUM(observation_count), 0) \
        FROM cost_governance_analytics_run_receipt \
        GROUP BY date_trunc('day', recorded_at AT TIME ZONE 'UTC') \
        ORDER BY date_trunc('day', recorded_at AT TIME ZONE 'UTC') DESC LIMIT 6";

    let scopes_sql = "SELECT scope_id, count(*), COALESCE(max(status), 'disabled') \
        FROM cost_governance_analytics_run_receipt GROUP BY 1 ORDER BY count(*) DESC LIMIT 8";

    let inv_scope_sql = format!(
        "SELECT COALESCE(properties->'properties'->>'resourceGroup', 'unscoped'), count(*) \
         FROM ontology_resource WHERE object_type = 'Resource' {inv_filter_sql} \
         GROUP BY 1 ORDER BY count(*) DESC LIMIT 6"
    );

    let all_rg_sql = "SELECT COALESCE(properties->'properties'->>'resourceGroup', ''), count(*) \
        FROM ontology_resource WHERE object_type = 'Resource' \
        AND COALESCE(properties->'properties'->>'resourceGroup', '') <> '' \
        GROUP BY 1 ORDER BY count(*) DESC LIMIT 8";

    let llm_ref_sql = "SELECT count(*), COALESCE(SUM(prompt_tokens + completion_tokens), 0), \
        COALESCE(SUM(cost), 0)::text FROM llm_invocation";

    let obs_subs_sql = "SELECT COALESCE(NULLIF(properties->>'subscription_id',''), NULLIF(properties->'properties'->>'subscriptionId',''), CASE WHEN id LIKE 'scope-%' THEN split_part(id, '/', 1) WHEN id LIKE '/subscriptions/%' THEN split_part(id, '/', 3) ELSE '' END) AS sub_key, \
        count(*), \
        COALESCE(NULLIF(MAX(CASE WHEN LOWER(COALESCE(properties->>'type','')) = 'subscription' THEN COALESCE(properties->>'name','') END), ''), '') \
        FROM ontology_resource WHERE object_type = 'Resource' GROUP BY 1 ORDER BY 2 DESC LIMIT 16";

    let (rec_res, sum_res, daily_res, scopes_res, inv_res, all_rg_res, llm_res, obs_cnt_res, obs_subs_res) = tokio::join!(
        db.query_single_readonly(receipts_sql),
        db.query_single_readonly(summary_sql),
        db.query_single_readonly(daily_runs_sql),
        db.query_single_readonly(scopes_sql),
        db.query_single_readonly(&inv_scope_sql),
        db.query_single_readonly(all_rg_sql),
        db.query_single_readonly(llm_ref_sql),
        db.query_single_readonly("SELECT count(*) FROM cost_observation"),
        db.query_single_readonly(obs_subs_sql),
    );

    let (Ok(rec_q), Ok(sum_q)) = (rec_res, sum_res) else {
        return db.not_measured(
            "overview",
            "/api/v1/overview/cost-governance",
            "postgres_unreachable",
        );
    };

    let sr = sum_q.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let total_runs = cell_i64(sr, 0).unwrap_or(0);
    let disabled_runs = cell_i64(sr, 1).unwrap_or(0);
    let completed_runs = cell_i64(sr, 2).unwrap_or(0);
    let obs_total = cell_i64(sr, 3).unwrap_or(0);
    let rec_total = cell_i64(sr, 4).unwrap_or(0);
    let budget_total = cell_i64(sr, 5).unwrap_or(0);
    let util_total = cell_i64(sr, 6).unwrap_or(0);
    let distinct_scopes = cell_i64(sr, 7).unwrap_or(0);
    let latest_recorded_at = cell_str(sr, 8);

    let cost_obs_rows = obs_cnt_res
        .ok()
        .and_then(|res| res.rows.first().and_then(|r| cell_i64(r, 0)))
        .unwrap_or(0);
    let collector_available = completed_runs > 0 && (obs_total > 0 || cost_obs_rows > 0);

    let receipts: Vec<Value> = rec_q
        .rows
        .iter()
        .map(|row| {
            let scope_raw = cell_str(row, 2);
            let scope_label = if scope_raw.len() > 28 {
                let prefix: String = scope_raw.chars().take(24).collect();
                format!("{prefix}...")
            } else {
                scope_raw
            };
            json!({
                "run_id": cell_str(row, 0),
                "package_id": cell_str(row, 1),
                "scope_label": scope_label,
                "venue": cell_str(row, 3),
                "status": cell_str(row, 4),
                "observation_count": cell_i64(row, 5).unwrap_or(0),
                "trend_point_count": cell_i64(row, 6).unwrap_or(0),
                "budget_count": cell_i64(row, 7).unwrap_or(0),
                "recommendation_count": cell_i64(row, 8).unwrap_or(0),
                "utilization_count": cell_i64(row, 9).unwrap_or(0),
                "failure_reason": cell_str(row, 10),
                "recorded_at": cell_str(row, 11)
            })
        })
        .collect();

    let latest_status = receipts
        .first()
        .and_then(|v| v.get("status").and_then(Value::as_str))
        .unwrap_or("unconfigured");

    let mut daily_runs: Vec<Value> = Vec::new();
    if let Ok(dq) = daily_res {
        for row in dq.rows.iter().rev() {
            daily_runs.push(json!({
                "label": cell_str(row, 0),
                "runs": cell_i64(row, 1).unwrap_or(0),
                "disabled_runs": cell_i64(row, 2).unwrap_or(0),
                "observations": cell_i64(row, 3).unwrap_or(0)
            }));
        }
    }

    let mut budget_options: Vec<Value> = vec![json!({
        "id": "all",
        "label": format!("전체 실측 스코프 (분석 실행 {total_runs}회 · {distinct_scopes}개 구독)")
    })];
    let mut seen_budget_subs: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    if let Ok(sq) = scopes_res {
        for row in &sq.rows {
            let raw = cell_str(row, 0);
            let cnt = cell_i64(row, 1).unwrap_or(0);
            let st = cell_str(row, 2);
            if !raw.is_empty() {
                let canonical_sub = raw.rsplit('/').next().unwrap_or(&raw).trim().to_string();
                seen_budget_subs.insert(canonical_sub.to_ascii_lowercase());
                let short_id: String = canonical_sub.chars().take(12).collect();
                let st_ko = collector_status_label_ko(&st);
                budget_options.push(json!({
                    "id": canonical_sub,
                    "label": format!("구독 {short_id}… ({st_ko} · 실행 {cnt}회)"),
                    "collector_status": st,
                    "collector_status_label_ko": st_ko
                }));
            }
        }
    }
    if let Ok(osq) = obs_subs_res {
        for row in &osq.rows {
            let sub_key = cell_str(row, 0);
            let res_cnt = cell_i64(row, 1).unwrap_or(0);
            let disp_name = cell_str(row, 2);
            let trimmed = sub_key.trim();
            if trimmed.is_empty()
                || is_unattributed_subscription_key(trimmed)
                || !seen_budget_subs.insert(trimmed.to_ascii_lowercase())
            {
                continue;
            }
            let short_id: String = trimmed.chars().take(12).collect();
            let sub_lbl = if !disp_name.is_empty() && disp_name != trimmed {
                disp_name
            } else {
                format!("구독 {short_id}…")
            };
            budget_options.push(json!({
                "id": trimmed,
                "label": format!("{sub_lbl} (비용 미측정 · 리소스 {res_cnt}개)"),
                "collector_status": "not-measured",
                "collector_status_label_ko": "미측정"
            }));
        }
    }
    if let Ok(rgq) = all_rg_res {
        for row in &rgq.rows {
            let rg = cell_str(row, 0);
            let cnt = cell_i64(row, 1).unwrap_or(0);
            if !rg.is_empty() {
                budget_options.push(json!({
                    "id": rg,
                    "label": format!("리소스 그룹: {rg} ({cnt}개 리소스)")
                }));
            }
        }
    }

    let mut inventory_groups: Vec<Value> = Vec::new();
    if let Ok(iq) = inv_res {
        for row in &iq.rows {
            let raw_grp = cell_str(row, 0);
            let grp_label = if raw_grp.trim().is_empty() || raw_grp.eq_ignore_ascii_case("unscoped")
            {
                String::from("구독·전역 스코프")
            } else {
                raw_grp
            };
            inventory_groups.push(json!({
                "group": grp_label,
                "resource_count": cell_i64(row, 1).unwrap_or(0)
            }));
        }
    }

    let llm_row = llm_res
        .ok()
        .and_then(|res| res.rows.into_iter().next())
        .unwrap_or_default();
    let llm_calls = cell_i64(&llm_row, 0).unwrap_or(0);
    let llm_tokens = cell_i64(&llm_row, 1).unwrap_or(0);
    let llm_cost_usd = cell_f64(&llm_row, 2);

    let data = json!({
        "filters": {
            "surface": surface,
            "budget": budget
        },
        "collector_available": collector_available,
        "availability": {
            "available": collector_available,
            "latest_status": latest_status,
            "latest_status_label_ko": collector_status_label_ko(latest_status),
            "source_label_ko": source_label_ko("focus-cost-export"),
            "raw_source": "focus-cost-export",
            "total_runs": total_runs,
            "disabled_runs": disabled_runs,
            "completed_runs": completed_runs,
            "distinct_scopes": distinct_scopes,
            "latest_recorded_at": if latest_recorded_at.is_empty() { Value::Null } else { json!(latest_recorded_at) },
            "reason": if collector_available { Value::Null } else { json!("focus_cost_collector_disabled") }
        },
        "summary": {
            "total_runs": total_runs,
            "disabled_runs": disabled_runs,
            "completed_runs": completed_runs,
            "observation_count": obs_total,
            "recommendation_count": rec_total,
            "budget_count": budget_total,
            "utilization_count": util_total,
            "cost_observation_rows": cost_obs_rows,
            "observed_spend": Value::Null,
            "forecast_spend": Value::Null,
            "savings_candidates": Value::Null,
            "verified_savings": Value::Null
        },
        "llm_cross_reference": {
            "invocations": llm_calls,
            "total_tokens": llm_tokens,
            "cost_usd": llm_cost_usd
        },
        "budget_options": budget_options,
        "daily_runs": daily_runs,
        "inventory_groups": inventory_groups,
        "receipts": receipts,
        "uncollected_policy": {
            "zero_substitution_forbidden": true,
            "recovery_route": "/settings/integrations"
        }
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "receipts": data.get("receipts").cloned().unwrap_or(Value::Null),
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
        "SELECT COALESCE(usage_scope, 'unknown'), count(*), \
         COALESCE(SUM(prompt_tokens + completion_tokens), 0), SUM(cost)::text, count(cost) \
         FROM llm_invocation \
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
