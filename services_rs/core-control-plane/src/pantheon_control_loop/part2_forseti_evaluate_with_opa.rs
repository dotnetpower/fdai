//! SRP submodule `part2_forseti_evaluate_with_opa` split from `pantheon_control_loop`.

#[allow(unused_imports)]
use super::*;

const RULE_ACTIVATION_KEY_PREFIX: &str = "operator-state:governance:rule-activation:";
const MAX_RULE_ACTIVATION_OVERRIDES: usize = 5_000;

pub(super) fn read_rule_activation_overrides(
    rows: &[Vec<Option<String>>],
) -> Result<BTreeMap<String, bool>, String> {
    if rows.len() > MAX_RULE_ACTIVATION_OVERRIDES + 1 {
        return Err(String::from("rule_activation_overrides_limit_exceeded"));
    }
    let enabled = |value: &Value| {
        if value
            .get("mode")
            .and_then(Value::as_str)
            .is_some_and(|mode| mode.trim().eq_ignore_ascii_case("disabled"))
        {
            Ok(false)
        } else {
            value
                .get("enabled")
                .and_then(Value::as_bool)
                .ok_or_else(|| String::from("invalid_rule_activation_override"))
        }
    };
    let mut bulk = BTreeMap::new();
    let mut individual = BTreeMap::new();
    for row in rows {
        let [Some(key), Some(raw)] = row.as_slice() else {
            return Err(String::from("invalid_rule_activation_row"));
        };
        let value: Value = serde_json::from_str(raw)
            .map_err(|_| String::from("invalid_rule_activation_json"))?;
        if key == RULE_ACTIVATIONS_KV_KEY {
            let entries = value
                .get("activations")
                .and_then(Value::as_object)
                .ok_or_else(|| String::from("invalid_bulk_rule_activations"))?;
            for (id, value) in entries {
                bulk.insert(id.clone(), enabled(value)?);
            }
        } else {
            let id = key
                .strip_prefix(RULE_ACTIVATION_KEY_PREFIX)
                .filter(|id| !id.is_empty())
                .ok_or_else(|| String::from("invalid_rule_activation_key"))?;
            individual.insert(id.to_string(), enabled(&value)?);
        }
    }
    if individual.len() > MAX_RULE_ACTIVATION_OVERRIDES {
        return Err(String::from("rule_activation_overrides_limit_exceeded"));
    }
    bulk.extend(individual);
    Ok(bulk)
}

/// Bounds the stored per-resource outcomes of one full pass.
const MAX_STORED_OUTCOMES: usize = 20_000;

/// The statements that store one outcome per rule and resource, in bounded batches.
pub(super) fn outcome_upsert_sqls(
    rows: &[(String, String, &'static str)],
    now_iso: &str,
) -> Vec<String> {
    rows[..rows.len().min(MAX_STORED_OUTCOMES)]
        .chunks(150)
        .map(|chunk| {
            let values: Vec<String> = chunk
                .iter()
                .map(|(rule_id, res_ref, outcome)| {
                    let kh = &sha256_hex(format!("{rule_id}|{res_ref}").as_bytes())[..16];
                    let value = json!({
                        "rule_ref": rule_id,
                        "resource_ref": res_ref,
                        "outcome": outcome,
                        "evaluated_at": now_iso,
                        "source": PANTHEON_EVALUATOR_IDENTITY,
                    });
                    format!(
                        "({}, {}::jsonb, NOW())",
                        pg_quote_literal(&format!("baseline-evaluation:outcomes:{kh}")),
                        pg_quote_literal(&value.to_string()),
                    )
                })
                .collect();
            format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES {} \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
                values.join(", ")
            )
        })
        .collect()
}

pub(super) async fn forseti_evaluate_with_opa(
    dsn: &str,
    opa_bin_opt: Option<&Path>,
    policies_dir: &Path,
    filter_ids: Option<&BTreeSet<String>>,
    now_iso: &str,
) -> Result<ForsetiEvalReport, String> {
    let opa_bin = opa_bin_opt.ok_or_else(|| String::from("opa_binary_unavailable_abstain"))?;
    if !policies_dir.is_dir() {
        return Err(String::from("policies_dir_missing_abstain"));
    }

    let started = Instant::now();
    let pg_cfg = PgConnectionConfig::from_dsn(dsn).map_err(|e| format!("invalid dsn: {e}"))?;
    let mut client = PgWireClient::connect(&pg_cfg)
        .await
        .map_err(|e| format!("pg connect failed: {e}"))?;

    // 1. Load operator rule activation overrides (never mutates .rego policy files).
    // Merge both bulk `operator-state:governance:rule-activations` AND per-rule
    // `operator-state:governance:rule-activation:<rule_id>` overrides written by Console.
    let act_sql = format!(
        "SELECT key, value::text FROM state_kv WHERE key = {} OR key LIKE {} LIMIT {}",
        pg_quote_literal(RULE_ACTIVATIONS_KV_KEY),
        pg_quote_literal(&format!("{RULE_ACTIVATION_KEY_PREFIX}%")),
        MAX_RULE_ACTIVATION_OVERRIDES + 2,
    );
    let activation_rows = client
        .simple_query(&act_sql)
        .await
        .map_err(|_| String::from("rule_activation_overrides_read_failed"))?;
    let activation_overrides = read_rule_activation_overrides(&activation_rows.rows)?;

    // 2. Load Rego-backed rules from `operator-projection:workflow:rule.list` (cached by heap version).
    let raw_rego_rules = load_rego_rules_cached(&mut client).await?;

    let mut rules_by_type: BTreeMap<String, Vec<RuleMeta>> = BTreeMap::new();
    let mut active_rules_count = 0usize;
    for row in raw_rego_rules.iter() {
        let mandatory = matches!(
            row.severity.to_ascii_lowercase().as_str(),
            "critical" | "high" | "sev1" | "sev2" | "p0" | "p1"
        );
        let enabled = mandatory
            || activation_overrides
                .get(&row.id)
                .copied()
                .unwrap_or(row.origin == "active");
        if enabled {
            active_rules_count += 1;
        }
        rules_by_type
            .entry(row.resource_type.clone())
            .or_default()
            .push(RuleMeta {
                rule_id: row.id.clone(),
                pkg_key: row.pkg_key.clone(),
                severity: normalize_severity(&row.severity),
                category: row.category.clone(),
                title: row.title.clone(),
                enabled,
            });
    }

    // 3. Load live `ontology_resource` rows whose `type` has at least one active Rego rule.
    // Push down incremental `filter_ids` via indexed `AND id IN (...)`; support 50+ subscriptions
    // (up to 10,000 resources) in bounded 120-item OPA evaluation chunks.
    let res_sql = if let Some(fids) = filter_ids.filter(|s| !s.is_empty() && s.len() <= 500) {
        let quoted_ids: Vec<String> = fids.iter().map(|id| pg_quote_literal(id)).collect();
        format!(
            "SELECT id, properties::text FROM ontology_resource \
             WHERE object_type = 'Resource' AND id IN ({}) \
             ORDER BY updated_at DESC LIMIT 10000",
            quoted_ids.join(", ")
        )
    } else {
        String::from(
            "SELECT id, properties::text FROM ontology_resource \
             WHERE object_type = 'Resource' \
             ORDER BY updated_at DESC LIMIT 10000",
        )
    };
    let res_rows = client
        .simple_query(&res_sql)
        .await
        .map_err(|e| format!("load ontology_resource failed: {e}"))?;

    let mut candidates: Vec<ProjectedRegoInput> = Vec::new();
    let mut role_subjects: Vec<(usize, RoleSubject)> = Vec::new();
    for row in &res_rows.rows {
        let id = row.first().and_then(|v| v.as_deref()).unwrap_or("").trim();
        let raw_props = row.get(1).and_then(|v| v.as_deref()).unwrap_or("{}");
        if id.is_empty() {
            continue;
        }
        if let Some(fids) = filter_ids {
            if !fids.contains(id) {
                continue;
            }
        }
        let Ok(envelope) = serde_json::from_str::<Value>(raw_props) else {
            continue;
        };
        let Some(proj) = project_resource_for_rego(id, &envelope) else {
            continue;
        };
        if rules_by_type
            .get(&proj.resource_type)
            .is_some_and(|rs| rs.iter().any(|r| r.enabled))
        {
            if let Some(subject) = RoleSubject::from_envelope(&envelope) {
                role_subjects.push((candidates.len(), subject));
            }
            candidates.push(proj);
        }
    }
    if !role_subjects.is_empty() {
        let roles = RoleAssignmentEvidence::load(&mut client).await?;
        for (index, subject) in &role_subjects {
            roles.apply(subject, &mut candidates[*index]);
        }
    }

    // 4. Evaluate ALL candidate resources in bounded chunks of 120 via real OPA (`opa eval`).
    let mut opa_results: Vec<Value> = Vec::with_capacity(candidates.len());
    for chunk in candidates.chunks(120) {
        let mut res_chunk = run_opa_batch_eval(opa_bin, policies_dir, chunk).await?;
        opa_results.append(&mut res_chunk);
    }

    // 5. Interpret OPA Policy-as-Code verdicts with Evidence-Governed Abstention.
    let mut current_open: Vec<(RuleMeta, &ProjectedRegoInput, String)> = Vec::new();
    let mut evaluated_compliant_pairs: BTreeSet<(String, String)> = BTreeSet::new();
    let mut outcome_rows: Vec<(String, String, &'static str)> = Vec::new();
    let mut compliant_checks = 0usize;
    let mut abstained_checks = 0usize;
    let mut verdict_events: Vec<VerdictEvent> = Vec::new();

    for (proj, eval_val) in candidates.iter().zip(opa_results.iter()) {
        let Some(rules) = rules_by_type.get(&proj.resource_type) else {
            continue;
        };
        let mut resource_violated = false;
        let mut resource_compliant = 0usize;
        for rule in rules {
            if !rule.enabled {
                continue;
            }
            if let Some(req_prop) = required_observed_prop_for_rule(&rule.rule_id) {
                if !proj.observed_props.contains(req_prop) {
                    abstained_checks += 1;
                    outcome_rows.push((rule.rule_id.clone(), proj.resource_ref.clone(), "abstained"));
                    continue;
                }
            }
            let pkg_obj = eval_val
                .get(&rule.pkg_key.0)
                .and_then(|d| d.get(&rule.pkg_key.1));
            // Evidence-governed fail-closed: a missing Rego package or non-boolean `deny`
            // MUST abstain rather than fabricating compliance.
            let Some(denied) = pkg_obj.and_then(|o| o.get("deny")).and_then(Value::as_bool) else {
                abstained_checks += 1;
                outcome_rows.push((rule.rule_id.clone(), proj.resource_ref.clone(), "abstained"));
                continue;
            };
            if denied {
                resource_violated = true;
                let reason = pkg_obj
                    .and_then(|o| o.get("deny_reason"))
                    .and_then(Value::as_str)
                    .unwrap_or("policy_violation")
                    .to_string();
                outcome_rows.push((rule.rule_id.clone(), proj.resource_ref.clone(), "violated"));
                current_open.push((rule.clone(), proj, reason));
            } else {
                compliant_checks += 1;
                resource_compliant += 1;
                outcome_rows.push((rule.rule_id.clone(), proj.resource_ref.clone(), "compliant"));
                evaluated_compliant_pairs.insert((rule.rule_id.clone(), proj.resource_ref.clone()));
            }
        }
        if !resource_violated && resource_compliant > 0 && filter_ids.is_some() {
            verdict_events.push(VerdictEvent {
                action_kind: String::from("control_loop.compliant"),
                tier: String::from("t0"),
                gate_route: String::from("compliant"),
                rule_id: String::new(),
                severity: String::from("low"),
                resource_ref: proj.resource_ref.clone(),
                resource_name: proj.resource_name.clone(),
                resource_type: proj.resource_type.clone(),
                reason: format!("opa_t0_compliant:{resource_compliant}_rules_passed"),
                observation: format!(
                    "{} ({}) 대상 T0 OPA/Rego {}개 규칙 준수 확인",
                    proj.resource_name, proj.resource_type, resource_compliant
                ),
            });
        }
    }

    current_open.sort_by(|a, b| {
        severity_rank(&a.0.severity)
            .cmp(&severity_rank(&b.0.severity))
            .then_with(|| a.0.rule_id.cmp(&b.0.rule_id))
            .then_with(|| a.1.resource_ref.cmp(&b.1.resource_ref))
    });

    // Serialize the write reconciliation, not the OPA or network calls.
    client
        .simple_query(fdai_http_runtime::pg_adapter::BEGIN_FINDING_WRITE_SQL)
        .await
        .map_err(|_| String::from("finding_reconciliation_begin_failed"))?;
    let existing_sql = "SELECT id::text, rule_id, resource_ref FROM ontology_finding \
                        WHERE state = 'open' \
                          AND details->>'evaluator' IN ('fdai.pantheon.forseti.t0_opa', 'fdai.delivery.rule_evaluator')";
    let mut existing_open: BTreeMap<(String, String), String> = BTreeMap::new();
    let existing_rows = client
        .simple_query(existing_sql)
        .await
        .map_err(|_| String::from("open_findings_read_failed"))?;
    for row in existing_rows.rows {
        let [Some(fid), Some(rid), Some(rref)] = row.as_slice() else {
            return Err(String::from("invalid_open_finding_row"));
        };
        existing_open.insert((rid.clone(), rref.clone()), fid.clone());
    }

    let mut current_pairs: BTreeSet<(String, String)> = BTreeSet::new();
    let mut newly_opened = 0usize;
    let mut newly_resolved = 0usize;
    let mut committed_alerts = Vec::new();

    for (rule, proj, reason) in &current_open {
        let pair = (rule.rule_id.clone(), proj.resource_ref.clone());
        if !current_pairs.insert(pair.clone()) {
            continue;
        }
        let observation = format!("{} - {} ({})", rule.title, proj.resource_name, reason);
        if !existing_open.contains_key(&pair) {
            let details = json!({
                "evaluator": PANTHEON_EVALUATOR_IDENTITY,
                "policy_engine": "opa-rego",
                "reason": reason,
                "observation": observation,
                "resource_name": proj.resource_name,
                "resource_type": proj.resource_type,
                "category": rule.category,
                "execution_authority": false,
            });
            let rref_lit = pg_quote_literal(&proj.resource_ref);
            let rule_lit = pg_quote_literal(&rule.rule_id);
            let open_pair_sql = format!(
                "SELECT 1 FROM ontology_finding \
                 WHERE rule_id = {rule_lit} AND resource_ref = {rref_lit} AND state = 'open'"
            );
            let ins_sql = format!(
                "INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, details, detected_at) \
                 SELECT {rule_lit}, r.id, {}, 'open', {}::jsonb, {}::timestamptz \
                 FROM ontology_resource r WHERE r.id = {rref_lit} \
                   AND NOT EXISTS ({open_pair_sql}) \
                 RETURNING id",
                pg_quote_literal(&rule.severity),
                pg_quote_literal(&details.to_string()),
                pg_quote_literal(now_iso),
            );
            let inserted = client
                .simple_query(&ins_sql)
                .await
                .map_err(|_| String::from("finding_insert_failed"))?;
            let finding_id = match inserted.rows.as_slice() {
                [row] => match row.as_slice() {
                    [Some(id)] => id,
                    _ => return Err(String::from("finding_insert_receipt_invalid")),
                },
                [] => {
                    let existing = client
                        .simple_query(&format!("{open_pair_sql} LIMIT 1"))
                        .await
                        .map_err(|_| String::from("finding_open_pair_read_failed"))?;
                    if !existing.rows.is_empty() {
                        continue;
                    }
                    return Err(String::from("finding_resource_missing_at_insert"));
                }
                _ => return Err(String::from("finding_insert_receipt_invalid")),
            };
            newly_opened += 1;
            let alert_sev = crate::operational_alert_dispatcher::AlertSeverity::parse_lossy(&rule.severity);
            if alert_sev >= crate::operational_alert_dispatcher::AlertSeverity::High {
                let sub_scope = proj.resource_ref.split('/').next().unwrap_or("scope-opa").to_string();
                let alert = crate::operational_alert_dispatcher::OperationalAlertEvent {
                    source: String::from("pantheon_forseti_opa"),
                    alert_kind: String::from("forseti_opa_violation"),
                    severity: alert_sev,
                    subscription_id: sub_scope,
                    resource_id: proj.resource_ref.clone(),
                    title: format!("Forseti T0 OPA Violation: {}", rule.title),
                    summary: observation.clone(),
                    recommended_guard: Some(rule.rule_id.clone()),
                    evidence_digest: format!("opa:{}:{}", rule.rule_id, proj.resource_name),
                    observed_at: now_iso.to_string(),
                };
                let alert_id = sha256_hex(format!("forseti-finding:{finding_id}").as_bytes())[..16].to_string();
                let alert_sql = crate::operational_alert_dispatcher::build_operational_alert_persist_sql(&alert_id, &alert);
                client
                    .simple_query(&alert_sql)
                    .await
                    .map_err(|_| String::from("finding_console_alert_write_failed"))?;
                crate::operational_alert_dispatcher::enqueue_finding_deliveries(
                    &mut client,
                    &alert_id,
                    &alert,
                )
                .await
                .map_err(String::from)?;
                committed_alerts.push((alert_id, alert));
            }
            verdict_events.push(VerdictEvent {
                action_kind: String::from("control_loop.t0_evaluate"),
                tier: String::from("t0"),
                gate_route: String::from("hil"),
                rule_id: rule.rule_id.clone(),
                severity: rule.severity.clone(),
                resource_ref: proj.resource_ref.clone(),
                resource_name: proj.resource_name.clone(),
                resource_type: proj.resource_type.clone(),
                reason: reason.clone(),
                observation,
            });
        }
    }

    // Evidence-governed resolution: ONLY resolve an open finding when this evaluation pass
    // EXPLICITLY observed and verified compliance (`deny == false`) for `(rule_id, resource_ref)`.
    // Never auto-resolve findings for abstained rules or resources outside the fetched slice.
    for (pair, fid) in &existing_open {
        if let Some(fids) = filter_ids {
            if !fids.contains(&pair.1) {
                continue;
            }
        }
        if !current_pairs.contains(pair) && evaluated_compliant_pairs.contains(pair) {
            let upd_sql = format!(
                "UPDATE ontology_finding SET state = 'resolved', resolved_at = {}::timestamptz \
                 WHERE id = {}::uuid AND state = 'open' RETURNING id",
                pg_quote_literal(now_iso),
                pg_quote_literal(fid),
            );
            let updated = client
                .simple_query(&upd_sql)
                .await
                .map_err(|_| String::from("finding_resolution_failed"))?;
            if updated.rows.is_empty() {
                continue;
            }
            newly_resolved += 1;
            verdict_events.push(VerdictEvent {
                action_kind: String::from("control_loop.compliant"),
                tier: String::from("t0"),
                gate_route: String::from("compliant"),
                rule_id: pair.0.clone(),
                severity: String::from("low"),
                resource_ref: pair.1.clone(),
                resource_name: pair.1.rsplit('/').next().unwrap_or(&pair.1).to_string(),
                resource_type: String::from("resource"),
                reason: format!("resolved:{}", pair.0),
                observation: format!("규칙 '{}' 위반 해소 확인 (OPA/Rego T0 검증)", pair.0),
            });
        }
    }

    // 7. Reconcile top bounded findings into `state_kv('runtime:analyzer-finding-current:rule:*')`
    //    and update `observation-campaign:source:rules` health (full reconcile only for cleanup).
    if filter_ids.is_none() {
        let mut desired_kv: BTreeSet<String> = BTreeSet::new();
        for (rule, proj, reason) in current_open.iter().take(MAX_STATE_KV_FINDINGS) {
            let key_hash = &sha256_hex(format!("{}|{}", rule.rule_id, proj.resource_ref).as_bytes())[..16];
            let kv_key = format!("runtime:analyzer-finding-current:rule:{key_hash}");
            desired_kv.insert(kv_key.clone());
            let finding_id = sha256_hex(format!("opa-t0|{}|{}", rule.rule_id, proj.resource_ref).as_bytes());
            let obs_digest = format!(
                "sha256:{}",
                sha256_hex(format!("{}|{}|{}", rule.rule_id, proj.resource_ref, reason).as_bytes())
            );
            let kv_val = json!({
                "schema_version": "1.0.0",
                "finding_id": finding_id,
                "assessed_by": "Forseti",
                "rule_id": rule.rule_id,
                "signal": rule.rule_id,
                "severity": rule.severity,
                "status": "active",
                "current_state": "degraded",
                "resource_kind": proj.resource_type,
                "resource_ref": proj.resource_ref,
                "observation": format!("{} - {} ({})", rule.title, proj.resource_name, reason),
                "observation_key": format!("{}:{}", proj.resource_ref, rule.rule_id),
                "observation_digest": obs_digest,
                "evidence_state": "complete",
                "evidence_complete": true,
                "evidence_gaps": [],
                "evidence_refs": [format!("ontology_resource:{}", proj.resource_ref)],
                "cause_claim_supported": false,
                "execution_authority": false,
                "publication": "published",
                "recovery_closed": false,
                "revision": 1,
                "first_seen_at": now_iso,
                "occurred_at": now_iso,
                "recorded_at": now_iso,
                "notification_changed_at": now_iso,
                "notification_reason": "opened",
                "notification_version": 1,
                "source": PANTHEON_EVALUATOR_IDENTITY,
            });
            upsert_current_finding(&mut client, &kv_key, &kv_val)
                .await
                .map_err(|_| String::from("finding_projection_write_failed"))?;
        }
        let existing_kv = client
            .simple_query(
                "SELECT key FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:rule:%' LIMIT 2000",
            )
            .await
            .map_err(|_| String::from("finding_projection_read_failed"))?;
        for row in &existing_kv.rows {
            if let Some(k) = row
                .first()
                .and_then(|v| v.as_deref())
                .filter(|k| !desired_kv.contains(*k))
            {
                let del_sql = format!("DELETE FROM state_kv WHERE key = {}", pg_quote_literal(k));
                client
                    .simple_query(&del_sql)
                    .await
                    .map_err(|_| String::from("finding_projection_cleanup_failed"))?;
            }
        }
    }

    client
        .simple_query("COMMIT")
        .await
        .map_err(|_| String::from("finding_reconciliation_commit_failed"))?;
    for (alert_id, alert) in committed_alerts {
        crate::operational_alert_dispatcher::record_committed_finding_alert(alert_id, alert);
    }
    let duration_ms = started.elapsed().as_millis() as u64;
    let health_val = json!({
        "source_id": "rules",
        "domain": "rules",
        "status": "healthy",
        "coverage": "ready",
        "freshness": "fresh",
        "owner_agent": "Forseti",
        "policy_engine": "opa-rego",
        "duration_ms": duration_ms,
        "active_rules_loaded": active_rules_count,
        "resources_scanned": candidates.len(),
        "open_findings": current_open.len(),
        "compliant_checks": compliant_checks,
        "abstained_checks": abstained_checks,
        "reason_codes": [],
        "observed_at": now_iso,
    });
    let _ = upsert_state_kv(&mut client, "observation-campaign:source:rules", &health_val).await;
    if filter_ids.is_none() {
        let total_checks = compliant_checks + current_open.len() + abstained_checks;
        let baseline_latest = json!({
            "completed_at": now_iso,
            "violated_count": current_open.len(),
            "compliant_count": compliant_checks,
            "abstained_count": abstained_checks,
            "total_evaluated": total_checks,
            "resources_scanned": candidates.len(),
            "active_rules_loaded": active_rules_count,
            "policy_engine": "opa-rego",
            "assessed_by": "Forseti",
            "source": PANTHEON_EVALUATOR_IDENTITY,
        });
        let _ = upsert_state_kv(&mut client, "baseline-evaluation:latest", &baseline_latest).await;
        let baseline_coverage = json!({
            "completed_at": now_iso,
            "evaluated_resources": candidates.len(),
            "violated_count": current_open.len(),
            "compliant_count": compliant_checks,
            "abstained_count": abstained_checks,
            "active_rules_loaded": active_rules_count,
            "outcomes_total": outcome_rows.len(),
            "outcomes_stored": outcome_rows.len().min(MAX_STORED_OUTCOMES),
            "coverage_pct": coverage_pct(total_checks - abstained_checks, total_checks),
            "source": PANTHEON_EVALUATOR_IDENTITY,
        });
        let _ = upsert_state_kv(
            &mut client,
            "baseline-evaluation:latest:coverage",
            &baseline_coverage,
        )
        .await;
        if !outcome_rows.is_empty() {
            let mut stored = true;
            for sql in outcome_upsert_sqls(&outcome_rows, now_iso) {
                stored &= client.simple_query(&sql).await.is_ok();
            }
            // Drop the rows of earlier passes last, so a reader never finds the results missing.
            if stored {
                let _ = client
                    .simple_query(&format!(
                        "DELETE FROM state_kv WHERE key LIKE 'baseline-evaluation:outcomes:%' \
                         AND value->>'evaluated_at' IS DISTINCT FROM {}",
                        pg_quote_literal(now_iso)
                    ))
                    .await;
            }
        }
    }
    let _ = client.terminate().await;

    Ok(ForsetiEvalReport {
        resources_evaluated: candidates.len(),
        open_findings: current_open.len(),
        newly_opened,
        newly_resolved,
        compliant_checks,
        abstained_checks,
        verdict_events,
    })
}

/// Share of the checks that produced a verdict. An abstained check is not covered.
pub(super) fn coverage_pct(decided: usize, total: usize) -> f64 {
    if total == 0 {
        return 0.0;
    }
    (decided as f64 / total as f64 * 1000.0).round() / 10.0
}

/// Appends one entry to the hash chain inside the caller's transaction. Every `audit_log` writer
/// uses this function, because the hash covers the previous entry only when all of them agree on it.
pub(crate) async fn append_chained_audit_entry(
    client: &mut PgWireClient,
    event_id: &str,
    correlation_id: &str,
    actor: &str,
    action_kind: &str,
    mode: &str,
    entry_json: &str,
) -> Result<(i64, String), String> {
    client
        .simple_query(&format!(
            "SELECT pg_advisory_xact_lock({SAGA_AUDIT_ADVISORY_LOCK_KEY})"
        ))
        .await
        .map_err(|e| format!("advisory lock failed: {e}"))?;
    let head = client
        .simple_query("SELECT entry_hash FROM audit_log ORDER BY seq DESC LIMIT 1")
        .await
        .map_err(|e| format!("read head hash failed: {e}"))?;
    let previous_hash = head
        .rows
        .first()
        .and_then(|row| row.first())
        .and_then(|cell| cell.as_deref())
        .filter(|hash| !hash.is_empty())
        .unwrap_or("0000000000000000000000000000000000000000000000000000000000000000")
        .to_string();
    let entry_hash = sha256_hex(
        format!(
            "{previous_hash}|{event_id}|{correlation_id}|{actor}|{action_kind}|{mode}|{entry_json}"
        )
        .as_bytes(),
    );
    let inserted = client
        .simple_query(&format!(
            "INSERT INTO audit_log \
             (event_id, correlation_id, actor, action_kind, mode, entry, previous_hash, entry_hash, created_at) \
             VALUES ({}::uuid, {}, {}, {}, {}, {}::jsonb, {}, {}, NOW()) RETURNING seq",
            pg_quote_literal(event_id),
            pg_quote_literal(correlation_id),
            pg_quote_literal(actor),
            pg_quote_literal(action_kind),
            pg_quote_literal(mode),
            pg_quote_literal(entry_json),
            pg_quote_literal(&previous_hash),
            pg_quote_literal(&entry_hash),
        ))
        .await
        .map_err(|e| format!("audit_log insert failed: {e}"))?;
    let seq = inserted
        .rows
        .first()
        .and_then(|row| row.first())
        .and_then(|cell| cell.as_deref())
        .and_then(|seq| seq.parse::<i64>().ok())
        .ok_or_else(|| String::from("audit_insert_receipt_invalid"))?;
    Ok((seq, entry_hash))
}

/// A unique event id for an audit entry that has no source event.
pub(crate) fn new_audit_event_id() -> String {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let count = NEXT.fetch_add(1, Ordering::Relaxed);
    deterministic_uuid_v4(&format!("audit:{}:{nanos}:{count}", std::process::id()))
}

/// Saga single-writer append-only `audit_log` writer preserving cryptographic hash chain integrity.
pub(super) async fn saga_append_audit_entry(
    dsn: &str,
    env: &PantheonEnvelope,
) -> Result<Option<(i64, String, bool)>, String> {
    let pg_cfg = PgConnectionConfig::from_dsn(dsn).map_err(|e| format!("invalid dsn: {e}"))?;
    let mut client = PgWireClient::connect(&pg_cfg)
        .await
        .map_err(|e| format!("pg connect failed: {e}"))?;

    let action_kind = env
        .payload
        .get("action_kind")
        .and_then(Value::as_str)
        .unwrap_or("control_loop.t0_evaluate");
    let actor = env
        .payload
        .get("actor")
        .and_then(Value::as_str)
        .unwrap_or("fdai.pantheon.forseti");
    let mode = "shadow";
    let mut entry = env.payload.clone();
    if let Some(obj) = entry.as_object_mut() {
        obj.insert(String::from("event_id"), Value::String(env.event_id.clone()));
        obj.insert(
            String::from("correlation_id"),
            Value::String(env.correlation_id.clone()),
        );
        obj.insert(
            String::from("idempotency_key"),
            Value::String(env.idempotency_key.clone()),
        );
        obj.insert(String::from("action_kind"), Value::String(action_kind.to_string()));
        obj.insert(String::from("actor"), Value::String(actor.to_string()));
        obj.insert(String::from("mode"), Value::String(String::from(mode)));
        obj.insert(String::from("recorded_at"), Value::String(env.emitted_at.clone()));
        obj.insert(String::from("audit_writer"), Value::String(String::from("Saga")));
    }
    let entry_json = serde_json::to_string(&entry).map_err(|e| format!("entry json: {e}"))?;

    client
        .simple_query("BEGIN ISOLATION LEVEL READ COMMITTED")
        .await
        .map_err(|e| e.to_string())?;
    let tx_res: Result<Option<(i64, String, bool)>, String> = async {
        client
            .simple_query(&format!(
                "SELECT pg_advisory_xact_lock({SAGA_AUDIT_ADVISORY_LOCK_KEY})"
            ))
            .await
            .map_err(|e| format!("advisory lock failed: {e}"))?;

        if matches!(action_kind, "incident.open" | "incident.transition") {
            let entry_lit = pg_quote_literal(&entry_json);
            let event_id_lit = pg_quote_literal(&env.event_id);
            let existing = client
                .simple_query(&format!(
                    "SELECT seq::text, entry_hash, (entry = {entry_lit}::jsonb)::text \
                     FROM audit_log WHERE event_id = {event_id_lit}::uuid ORDER BY seq LIMIT 1"
                ))
                .await
                .map_err(|_| String::from("incident_audit_replay_read_failed"))?;
            if let Some(row) = existing.rows.first() {
                let [Some(seq), Some(entry_hash), Some(exact_match)] = row.as_slice() else {
                    return Err(String::from("incident_audit_replay_receipt_invalid"));
                };
                if exact_match != "true" {
                    return Err(String::from("incident_audit_event_identity_conflict"));
                }
                let seq = seq
                    .parse::<i64>()
                    .map_err(|_| String::from("incident_audit_replay_receipt_invalid"))?;
                return Ok(Some((seq, entry_hash.clone(), false)));
            }
        }
        if action_kind == "incident.open" && super::canonical_incident_cursor::owns_envelope(env) {
            let query = super::canonical_incident_cursor::covered_open_sql(env)
                .ok_or_else(|| String::from("incident_audit_open_identity_invalid"))?;
            let active = client
                .simple_query(&query)
                .await
                .map_err(|_| String::from("incident_audit_projection_read_failed"))?;
            if !active.rows.is_empty() {
                return Ok(None);
            }
        }

        let (seq, entry_hash) = append_chained_audit_entry(
            &mut client,
            &env.event_id,
            &env.correlation_id,
            actor,
            action_kind,
            mode,
            &entry_json,
        )
        .await?;
        Ok(Some((seq, entry_hash, true)))
    }
    .await;

    match tx_res {
        Ok(pair) => {
            client.simple_query("COMMIT").await.map_err(|e| e.to_string())?;
            let _ = client.terminate().await;
            Ok(pair)
        }
        Err(err) => {
            let _ = client.simple_query("ROLLBACK").await;
            let _ = client.terminate().await;
            Err(err)
        }
    }
}

/// Writes a current finding without losing its history. An unchanged finding keeps its first-seen
/// time and revision; a changed observation starts the next revision.
pub(super) async fn upsert_current_finding(
    client: &mut PgWireClient,
    key: &str,
    value: &Value,
) -> Result<(), String> {
    client
        .simple_query(&current_finding_upsert_sql(key, value))
        .await
        .map(|_| ())
}

pub(super) fn current_finding_upsert_sql(key: &str, value: &Value) -> String {
    format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ({}, {}::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET updated_at = NOW(), value = EXCLUDED.value \
           || jsonb_build_object( \
                'first_seen_at', COALESCE(state_kv.value->'first_seen_at', EXCLUDED.value->'first_seen_at'), \
                'occurred_at', COALESCE(state_kv.value->'occurred_at', EXCLUDED.value->'occurred_at')) \
           || CASE WHEN state_kv.value->>'observation_digest' = EXCLUDED.value->>'observation_digest' \
              THEN jsonb_build_object( \
                'revision', COALESCE(state_kv.value->'revision', '1'::jsonb), \
                'notification_version', COALESCE(state_kv.value->'notification_version', '1'::jsonb), \
                'notification_reason', COALESCE(state_kv.value->'notification_reason', '\"opened\"'::jsonb), \
                'notification_changed_at', COALESCE(state_kv.value->'notification_changed_at', EXCLUDED.value->'notification_changed_at')) \
              ELSE jsonb_build_object( \
                'revision', COALESCE((state_kv.value->>'revision')::int, 1) + 1, \
                'notification_version', COALESCE((state_kv.value->>'notification_version')::int, 1) + 1, \
                'notification_reason', 'observation_changed') END",
        pg_quote_literal(key),
        pg_quote_literal(&value.to_string()),
    )
}

pub(super) async fn upsert_state_kv(client: &mut PgWireClient, key: &str, value: &Value) -> Result<(), String> {
    let key_lit = pg_quote_literal(key);
    let val_lit = pg_quote_literal(&value.to_string());
    client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({key_lit}, {val_lit}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
        ))
        .await
        .map(|_| ())
        .map_err(|e| format!("state_kv upsert failed: {e}"))
}

pub(super) fn normalize_severity(sev: &str) -> String {
    match sev.trim().to_ascii_lowercase().as_str() {
        "critical" | "sev1" | "p0" => String::from("critical"),
        "high" | "sev2" | "p1" => String::from("high"),
        "low" | "info" | "sev4" | "p3" => String::from("low"),
        _ => String::from("medium"),
    }
}

pub(super) fn severity_rank(sev: &str) -> u8 {
    match sev {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        _ => 3,
    }
}

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    fdai_contracts::digest::sha256_hex_raw(bytes)
}

pub(super) fn deterministic_uuid_v4(seed: &str) -> String {
    let h = sha256_hex(seed.as_bytes());
    format!(
        "{}-{}-4{}-a{}-{}",
        &h[0..8],
        &h[8..12],
        &h[13..16],
        &h[17..20],
        &h[20..32]
    )
}

pub(super) fn current_unix_secs() -> u64 {
    fdai_contracts::digest::now_unix_secs()
}

/// Evaluate Forseti's T0/T1 verdict through the Zero-I/O HOT subtractive risk gate.
/// Strictly subtractive: may only downgrade `auto -> hil -> abstain`, never upgrades or grants authority.
#[must_use]
pub fn evaluate_forseti_verdict_hot(
    rule_id: &str,
    resource_ref: &str,
    base_gate_route: &str,
    observed_fields: usize,
    domain_brier_ema: f64,
    h2_seq: u64,
) -> (
    String,
    fdai_domain_core::higher_order_monitor::HotBindingContract,
    fdai_domain_core::higher_order_monitor::HotRiskGateAdjustmentContract,
) {
    use fdai_domain_core::higher_order_monitor::{
        apply_hot_subtractive_risk_gate, bind_higher_order_thought, compute_recurrent_convergence,
        evaluate_pre_reasoning_meta, DEFAULT_IGNITION_THRESHOLD,
    };
    use fdai_domain_core::GateVerdict;

    let base_verdict = match base_gate_route.trim().to_ascii_lowercase().as_str() {
        "auto" | "allow" | "auto_approve" => GateVerdict::Auto,
        "deny" | "block" => GateVerdict::Deny,
        "abstain" | "unmeasured" => GateVerdict::Abstain,
        _ => GateVerdict::Hil,
    };
    let s1_id = format!("s1-forseti-{}-{}", rule_id.trim(), h2_seq);
    let pre = evaluate_pre_reasoning_meta(
        &s1_id,
        usize::from(!resource_ref.trim().is_empty()),
        1,
        observed_fields.min(4),
        2,
        domain_brier_ema,
        1,
    );
    let claimed_conf = if observed_fields >= 2 { 0.85 } else { 0.70 };
    let verify_rate = if observed_fields >= 2 { 0.95 } else { 0.45 };
    let conv = compute_recurrent_convergence(
        usize::from(pre.recommended_sweeps),
        claimed_conf,
        Some(verify_rate),
        usize::from(pre.tot_active),
        false,
    );
    let binding = bind_higher_order_thought(
        &pre,
        claimed_conf,
        conv,
        DEFAULT_IGNITION_THRESHOLD,
        domain_brier_ema,
        h2_seq,
    );
    let (adjusted, adj_contract) =
        apply_hot_subtractive_risk_gate(base_verdict, claimed_conf, &binding, domain_brier_ema, false);
    let route_out = if adj_contract.downgraded {
        match adjusted {
            GateVerdict::Auto => String::from("auto"),
            GateVerdict::Hil => String::from("hil"),
            GateVerdict::Abstain => String::from("abstain"),
            GateVerdict::Deny => String::from("deny"),
        }
    } else {
        base_gate_route.to_string()
    };
    (route_out, binding, adj_contract)
}
