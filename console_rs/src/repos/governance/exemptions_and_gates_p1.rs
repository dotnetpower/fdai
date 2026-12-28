//! Submodule `exemptions_and_gates_p1` split from `repos::governance` for SRP compliance.

#[allow(unused_imports)]
use super::*;

pub(super) const MIN_CANDIDATE_BACKTEST_SAMPLES: usize = 23;
pub(super) const MAX_GOVERNANCE_TEXT_BYTES: usize = 1024;
pub(super) const MAX_STRUCTURAL_PATTERN_BYTES: usize = 512;

pub(super) fn has_forbidden_control_chars(raw: &str) -> bool {
    raw.chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
}

pub(super) fn is_wildcard_exemption_scope(raw: &str) -> bool {
    let s = raw.trim().to_ascii_lowercase();
    s.is_empty() || s == "*" || s == "all" || s == "%" || s.contains('*') || s.contains('%')
}

pub(super) fn is_strict_candidate_id(raw: &str) -> bool {
    let s = raw.trim();
    s.starts_with("rc-")
        && s.len() >= 6
        && s.len() <= 96
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub(super) fn is_safe_governance_token(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 160
        && !s.contains("..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '@' | '/'))
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct GovernanceExemptionCreateReq {
    pub exemption_id: String,
    pub rule_id: String,
    pub subscription_id: String,
    pub target_node_id: String,
    pub expires_at_ms: i64,
    pub rationale: String,
    #[serde(skip_deserializing)]
    pub now_ms: Option<i64>,
}

/// Validates a time-bounded governance exemption that `approver` grants, without mutating storage.
/// The approver is the authenticated caller. A name in the request is ignored.
/// Fail-closed: rejects wildcard scope/targets (`wildcard_exemption_forbidden`),
/// oversized/control-char text, and rules that take no exemption (`409 rule_takes_no_exemption`).
pub fn validate_governance_exemption_request(
    req: &GovernanceExemptionCreateReq,
    approver: &str,
) -> Result<(String, String, Value), (u16, Value)> {
    let rule_id = req.rule_id.trim();
    if is_wildcard_exemption_scope(&req.subscription_id)
        || is_wildcard_exemption_scope(&req.target_node_id)
    {
        return Err((
            400,
            json!({
                "error": "wildcard_exemption_forbidden",
                "code": "wildcard_exemption_forbidden",
                "message": "Bulk exemptions for wildcard (*) subscriptions or global target nodes are not allowed."
            }),
        ));
    }
    if !is_safe_governance_token(&req.exemption_id)
        || !is_safe_governance_token(rule_id)
        || !is_safe_governance_token(approver)
        || !is_safe_governance_token(&req.subscription_id)
        || req.target_node_id.trim().is_empty()
        || req.target_node_id.len() > 256
        || req.rationale.trim().len() < 8
        || req.rationale.len() > MAX_GOVERNANCE_TEXT_BYTES
        || has_forbidden_control_chars(&req.rationale)
        || has_forbidden_control_chars(&req.target_node_id)
    {
        return Err((
            400,
            json!({
                "error": "invalid_exemption_request",
                "code": "invalid_exemption_request",
                "message": "Exemption ID, rule ID, exact subscription/target node, and reason (8..=1024 chars, no control chars) are required."
            }),
        ));
    }

    let Some(shield_rule) = find_subscription_shield_rule(rule_id) else {
        return Err((
            404,
            json!({
                "error": "rule_not_found",
                "code": "unknown_subscription_shield_rule",
                "rule_id": rule_id
            }),
        ));
    };

    if !shield_rule.exemption_allowed {
        return Err((
            409,
            json!({
                "error": "rule_takes_no_exemption",
                "code": "rule_takes_no_exemption",
                "message": "This rule reports attacks and takes no exemption for one resource. Turn the whole rule off instead.",
                "rule_id": shield_rule.id,
                "signature_id": shield_rule.signature_id,
                "exemption_allowed": false
            }),
        ));
    }

    let now_ms = req.now_ms.unwrap_or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
    });
    if req.expires_at_ms <= now_ms {
        return Err((
            400,
            json!({
                "error": "exemption_already_expired",
                "code": "invalid_expiry",
                "message": "Exemption expiry timestamp (expires_at_ms) must be in the future."
            }),
        ));
    }
    if req.expires_at_ms.saturating_sub(now_ms) > MAX_EXEMPTION_TTL_MS {
        return Err((
            400,
            json!({
                "error": "exemption_ttl_too_long",
                "code": "ttl_exceeds_90_days",
                "message": "Time-bounded human-approval exemptions cannot exceed 90 days."
            }),
        ));
    }

    let sync_payload = json!({
        "schema_version": "1.0.0",
        "subscription_id": req.subscription_id.trim(),
        "rule_id": shield_rule.id,
        "exemption": {
            "exemption_id": req.exemption_id.trim(),
            "signature_id": shield_rule.signature_id,
            "target_node_id": req.target_node_id.trim(),
            "expires_at_ms": req.expires_at_ms,
            "approved_by": approver.trim(),
            "rationale": req.rationale.trim()
        }
    });
    Ok((
        shield_rule.id.clone(),
        shield_rule.signature_id.clone(),
        sync_payload,
    ))
}

/// Validates and persists a time-bounded `Var`-approved governance exemption in `state_kv`.
/// Fail-closed: refuses a rule that takes no exemption with `409 rule_takes_no_exemption`.
pub async fn create_governance_exemption(
    db: &DbHandle,
    req: &GovernanceExemptionCreateReq,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let (rule_id, signature_id, sync_payload) = validate_governance_exemption_request(req, actor)?;
    if !db.is_configured() || !db.mutations_allowed() {
        return Ok(json!({
            "status": "validated_pending_persistence",
            "persisted": false,
            "pg_persisted": false,
            "rule_id": rule_id,
            "signature_id": signature_id,
            "sync_payload": sync_payload
        }));
    }

    let kv_key = format!(
        "operator-state:governance:exemption:{}",
        req.exemption_id.trim()
    );
    match db
        .execute_audited_kv_mutation(
            &kv_key,
            &sync_payload.to_string(),
            actor,
            "governance.exemption.created",
            idempotency_key,
        )
        .await
    {
        Ok(receipt) => Ok(json!({
            "status": "persisted",
            "persisted": true,
            "pg_persisted": true,
            "rule_id": rule_id,
            "signature_id": signature_id,
            "sync_payload": sync_payload,
            "receipt": receipt
        })),
        Err(reason_code) => Err((
            503,
            db.not_measured("governance", "/api/v1/governance/exemptions", &reason_code),
        )),
    }
}

/// Records an audited tombstone revoking a previously created governance exemption (`GOV-RT-17`).
pub async fn revoke_governance_exemption(
    db: &DbHandle,
    exemption_id: &str,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let eid = exemption_id.trim();
    if !is_safe_governance_token(eid) {
        return Err((
            400,
            json!({
                "error": "invalid_exemption_id",
                "code": "invalid_exemption_id",
                "message": "Invalid exemption ID."
            }),
        ));
    }
    let tombstone = json!({
        "schema_version": "1.0.0",
        "exemption_id": eid,
        "status": "revoked",
        "revoked_by": actor
    });
    if !db.is_configured() || !db.mutations_allowed() {
        return Ok(json!({
            "status": "revoked_pending_persistence",
            "persisted": false,
            "exemption_id": eid,
            "record": tombstone
        }));
    }
    let kv_key = format!("operator-state:governance:exemption:{eid}");
    match db
        .execute_audited_kv_mutation(
            &kv_key,
            &tombstone.to_string(),
            actor,
            "governance.exemption.revoked",
            idempotency_key,
        )
        .await
    {
        Ok(receipt) => Ok(json!({
            "status": "revoked",
            "persisted": true,
            "exemption_id": eid,
            "record": tombstone,
            "receipt": receipt
        })),
        Err(reason_code) => Err((
            503,
            db.not_measured(
                "governance",
                "/api/v1/governance/exemptions/revoke",
                &reason_code,
            ),
        )),
    }
}

pub async fn list_governance_exemptions(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return json!({
            "measurement_status": "not-measured",
            "source": "governance-exemptions",
            "count": 0,
            "exemptions": []
        });
    }
    // Exemptions in force come first, so that the limit cuts off ended ones.
    let sql = format!(
        "SELECT value::text, {EXEMPTION_STATUS_SQL}, \
                count(*) FILTER (WHERE {EXEMPTION_STATUS_SQL} = 'active') OVER (), count(*) OVER () \
         FROM state_kv WHERE key LIKE 'operator-state:governance:exemption:%' \
         ORDER BY ({EXEMPTION_STATUS_SQL} = 'active') DESC, key ASC LIMIT 256"
    );
    let Ok(qr) = db.query_single_readonly(&sql).await else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/exemptions",
            "postgres_unreachable",
        );
    };
    let exemptions: Vec<Value> = qr
        .rows
        .iter()
        .filter_map(|row| {
            let mut record = serde_json::from_str::<Value>(&cell_str(row, 0)).ok()?;
            record
                .as_object_mut()?
                .insert(String::from("status"), json!(cell_str(row, 1)));
            Some(record)
        })
        .collect();
    let count_at = |col: usize| qr.rows.first().and_then(|row| cell_i64(row, col)).unwrap_or(0);
    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "count": count_at(3),
        "active_count": count_at(2),
        "exemptions": exemptions
    })
}

/// State of a saved exemption record. A revoked one keeps its key as a tombstone, and an expired one
/// ended by itself. A record without a readable expiry is never in force.
pub(crate) const EXEMPTION_STATUS_SQL: &str = "\
    CASE WHEN value->>'status' = 'revoked' THEN 'revoked' \
         WHEN value->'exemption'->>'expires_at_ms' ~ '^[0-9]{1,18}$' THEN \
           CASE WHEN (value->'exemption'->>'expires_at_ms')::bigint > EXTRACT(EPOCH FROM now()) * 1000 \
                THEN 'active' ELSE 'expired' END \
         ELSE 'expired' END";

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CandidateRuleCreateReq {
    pub candidate_id: String,
    pub episode_id: String,
    pub invariant_id: String,
    pub structural_pattern: String,
    pub backtest_samples: usize,
    pub backtest_precision_bps: u16,
    pub backtest_false_positive_bps: u16,
    pub eligible_for_shadow_promotion: bool,
    pub reason_ko: String,
    #[serde(default)]
    pub provenance_urls: Vec<String>,
    #[serde(default)]
    pub corroboration_tier: Option<String>,
    #[serde(default)]
    pub deliberation_summary_ko: Option<String>,
    #[serde(default)]
    pub pearl_rung3_action: Option<String>,
    #[serde(default)]
    pub declarative_ast: Option<fdai_contracts::threat_pattern_ast::DeclarativeThreatPatternAst>,
}

/// The signed-in person who sends this is the approver, so the request cannot name one.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateRulePromoteReq {
    pub target_mode: String,
    #[serde(default)]
    pub shadow_verified: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

/// Persists a backtest-verified unknown-vuln rule candidate into `state_kv` with `origin = "candidate"`.
pub async fn register_candidate_rule(
    db: &DbHandle,
    req: &CandidateRuleCreateReq,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    if !is_strict_candidate_id(&req.candidate_id)
        || find_subscription_shield_rule(&req.candidate_id).is_some()
        || !is_safe_governance_token(&req.episode_id)
        || !is_safe_governance_token(&req.invariant_id)
        || req.structural_pattern.trim().is_empty()
        || req.structural_pattern.len() > MAX_STRUCTURAL_PATTERN_BYTES
        || req.reason_ko.len() > MAX_GOVERNANCE_TEXT_BYTES
        || has_forbidden_control_chars(&req.structural_pattern)
        || has_forbidden_control_chars(&req.reason_ko)
    {
        return Err((
            400,
            json!({
                "error": "invalid_candidate_identifier",
                "code": "invalid_candidate_identifier",
                "message": "Candidate ID must start with `rc-` (6..=96 chars), and pattern (<=512) and reason (<=1024) must contain no control characters."
            }),
        ));
    }
    if !req.eligible_for_shadow_promotion
        || req.backtest_samples < MIN_CANDIDATE_BACKTEST_SAMPLES
        || req.backtest_precision_bps < 9000
        || req.backtest_precision_bps > 10_000
        || req.backtest_false_positive_bps >= 100
    {
        return Err((
            409,
            json!({
                "error": "candidate_backtest_gate_not_met",
                "code": "candidate_backtest_gate_not_met",
                "message": "Only candidate rules passing the 30-day backtest floor (>=23 samples, 90..=100% precision, <1% FP rate) can be registered."
            }),
        ));
    }
    if let Some(ref ast) = req.declarative_ast {
        if let Err(ast_err) = ast.validate() {
            return Err((
                400,
                json!({
                    "error": "invalid_declarative_threat_ast",
                    "code": ast_err,
                    "message": "Declarative threat pattern AST failed closed-vocabulary ontology validation."
                }),
            ));
        }
    }
    let clean_urls: Vec<String> = req
        .provenance_urls
        .iter()
        .take(8)
        .filter(|u| u.trim().starts_with("https://") && u.len() <= 512)
        .map(|u| String::from(u.trim()))
        .collect();
    let payload = json!({
        "schema_version": "1.0.0",
        "id": req.candidate_id.trim(),
        "candidate_id": req.candidate_id.trim(),
        "episode_id": req.episode_id.trim(),
        "invariant_id": req.invariant_id.trim(),
        "origin": "candidate",
        "proposed_by": actor,
        "source": if clean_urls.is_empty() { "subscription-shield-candidate" } else { "threat-intel-pantheon-candidate" },
        "category": "security",
        "severity": "high",
        "structural_pattern": req.structural_pattern.trim(),
        "autonomy_mode": "shadow",
        "mode": "Shadow",
        "status": "pending_shadow_review",
        "requires_hil_approval": true,
        "backtest_samples": req.backtest_samples,
        "backtest_precision_bps": req.backtest_precision_bps,
        "backtest_false_positive_bps": req.backtest_false_positive_bps,
        "eligible_for_shadow_promotion": true,
        "reason_ko": req.reason_ko.trim(),
        "provenance_urls": clean_urls,
        "corroboration_tier": req.corroboration_tier,
        "deliberation_summary_ko": req.deliberation_summary_ko,
        "pearl_rung3_action": req.pearl_rung3_action,
        "declarative_ast": req.declarative_ast,
    });
    if !db.is_configured() || !db.mutations_allowed() {
        return Ok(json!({
            "status": "validated_pending_persistence",
            "persisted": false,
            "origin": "candidate",
            "candidate": payload
        }));
    }
    let kv_key = format!(
        "operator-state:governance:rule-candidate:{}",
        req.candidate_id.trim()
    );
    match db
        .execute_audited_kv_mutation(
            &kv_key,
            &payload.to_string(),
            actor,
            "governance.rule_candidate.registered",
            idempotency_key,
        )
        .await
    {
        Ok(receipt) => Ok(json!({
            "status": "registered",
            "persisted": true,
            "origin": "candidate",
            "candidate": payload,
            "receipt": receipt
        })),
        Err(reason_code) => Err((
            503,
            db.not_measured(
                "governance",
                "/api/v1/governance/rules/candidates",
                &reason_code,
            ),
        )),
    }
}

pub async fn list_candidate_rules(db: &DbHandle) -> Value {
    if !db.is_configured() {
        return json!({
            "measurement_status": "not-measured",
            "source": "governance-rule-candidates",
            "count": 0,
            "candidates": []
        });
    }
    let Ok(qr) = db
        .query_single_readonly(
            "SELECT value::text FROM state_kv WHERE key LIKE 'operator-state:governance:rule-candidate:%' ORDER BY key ASC LIMIT 256",
        )
        .await
    else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/rules/candidates",
            "postgres_unreachable",
        );
    };
    let candidates: Vec<Value> = qr
        .rows
        .iter()
        .filter_map(|row| serde_json::from_str::<Value>(&cell_str(row, 0)).ok())
        .collect();
    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "count": candidates.len(),
        "candidates": candidates
    })
}

/// Promotes a governance candidate rule (`Shadow` -> `Enforce`). `actor` is the signed-in approver.
/// Fail-closed: enforces a strict `rc-` ID, a registered candidate, an approver other than the one
/// who registered it (`self_approval_forbidden`), and the `shadow_active` prior state.
pub async fn promote_candidate_rule(
    db: &DbHandle,
    candidate_id: &str,
    req: &CandidateRulePromoteReq,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let cid = candidate_id.trim();
    if !is_strict_candidate_id(cid)
        || !is_safe_governance_token(actor)
        || req
            .reason
            .as_deref()
            .is_some_and(|r| r.len() > MAX_GOVERNANCE_TEXT_BYTES || has_forbidden_control_chars(r))
    {
        return Err((
            400,
            json!({
                "error": "invalid_promotion_approval",
                "code": "invalid_promotion_approval",
                "message": "A valid `rc-` candidate ID, a signed-in approver, and a reason of at most 1024 characters are required."
            }),
        ));
    }
    let target_mode = req.target_mode.trim().to_ascii_lowercase();
    if !matches!(target_mode.as_str(), "shadow" | "enforce") {
        return Err((
            400,
            json!({
                "error": "invalid_target_mode",
                "code": "invalid_target_mode",
                "message": "target_mode must be either shadow or enforce."
            }),
        ));
    }
    if target_mode == "enforce" && !req.shadow_verified {
        return Err((
            409,
            json!({
                "error": "shadow_verification_required_before_enforce",
                "code": "shadow_verification_required_before_enforce",
                "message": "Candidate rules can only be promoted to enforce after shadow verification (shadow_verified=true)."
            }),
        ));
    }
    let existing_candidate = if db.is_configured() {
        let kv_key = format!("operator-state:governance:rule-candidate:{cid}");
        let sql = format!(
            "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
            pg_quote_literal(&kv_key)
        );
        db.query_single_readonly(&sql)
            .await
            .ok()
            .and_then(|qr| qr.rows.first().map(|row| cell_str(row, 0)))
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
    } else {
        None
    };
    if db.is_configured() {
        let Some(ref existing) = existing_candidate else {
            return Err((
                404,
                json!({
                    "error": "candidate_not_registered_for_promotion",
                    "code": "candidate_not_registered_for_promotion",
                    "message": "Candidates without prior backtest registration cannot be promoted."
                }),
            ));
        };
        // A candidate from before this rule names no proposer, so it must be registered again.
        let Some(proposer) = existing.get("proposed_by").and_then(Value::as_str) else {
            return Err((
                409,
                json!({
                    "error": "candidate_proposer_unknown",
                    "code": "candidate_proposer_unknown",
                    "message": "Nobody is recorded as the proposer of this candidate. Register it again."
                }),
            ));
        };
        if proposer.trim().eq_ignore_ascii_case(actor.trim()) {
            return Err((
                403,
                json!({
                    "error": "self_approval_forbidden",
                    "code": "self_approval_forbidden",
                    "message": "Another person must approve a candidate that you registered."
                }),
            ));
        }
        let current_status = existing
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("pending_shadow_review");
        if target_mode == "enforce" && current_status != "shadow_active" {
            return Err((
                409,
                json!({
                    "error": "shadow_active_state_required_before_enforce",
                    "code": "shadow_active_state_required_before_enforce",
                    "message": "Candidate rules must pass through shadow_active before promotion to enforce_active.",
                    "current_status": current_status
                }),
            ));
        }
    }
    let mut promoted = existing_candidate.unwrap_or_else(|| json!({}));
    if let Some(obj) = promoted.as_object_mut() {
        obj.insert(String::from("schema_version"), json!("1.0.0"));
        obj.insert(String::from("id"), json!(cid));
        obj.insert(String::from("candidate_id"), json!(cid));
        obj.insert(
            String::from("origin"),
            json!(if target_mode == "enforce" {
                "active"
            } else {
                "candidate"
            }),
        );
        obj.insert(String::from("autonomy_mode"), json!(target_mode));
        obj.insert(
            String::from("mode"),
            json!(if target_mode == "enforce" {
                "Enforce"
            } else {
                "Shadow"
            }),
        );
        obj.insert(
            String::from("status"),
            json!(if target_mode == "enforce" {
                "enforce_active"
            } else {
                "shadow_active"
            }),
        );
        obj.insert(String::from("requires_hil_approval"), json!(true));
        obj.insert(String::from("approved_by"), json!(actor.trim()));
        obj.remove("var_approval_id");
        obj.insert(String::from("shadow_verified"), json!(req.shadow_verified));
        obj.insert(
            String::from("reason"),
            json!(req
                .reason
                .as_deref()
                .unwrap_or("approved without a reason")),
        );
    }
    if !db.is_configured() || !db.mutations_allowed() {
        return Ok(json!({
            "status": "validated_pending_persistence",
            "persisted": false,
            "record": promoted
        }));
    }
    let kv_key = format!("operator-state:governance:rule-candidate:{cid}");
    match db
        .execute_audited_kv_mutation(
            &kv_key,
            &promoted.to_string(),
            actor,
            "governance.rule_candidate.promoted",
            idempotency_key,
        )
        .await
    {
        Ok(receipt) => Ok(json!({
            "status": "promoted",
            "persisted": true,
            "record": promoted,
            "receipt": receipt
        })),
        Err(reason_code) => Err((
            503,
            db.not_measured(
                "governance",
                "/api/v1/governance/rules/candidates/promote",
                &reason_code,
            ),
        )),
    }
}

pub(super) fn trust_routing_window_clause(window: Option<&str>) -> (&'static str, &'static str) {
    match clean_opt(window).map(|w| w.to_ascii_lowercase()).as_deref() {
        Some("24h") | Some("1d") => ("24h", " AND created_at >= now() - INTERVAL '24 hours'"),
        Some("7d") => ("7d", " AND created_at >= now() - INTERVAL '7 days'"),
        Some("30d") => ("30d", " AND created_at >= now() - INTERVAL '30 days'"),
        _ => ("all", ""),
    }
}

pub async fn fetch_trust_routing(db: &DbHandle, window: Option<&str>) -> Value {
    let (resolved_window, time_clause) = trust_routing_window_clause(window);
    let tier_sql = format!(
        "SELECT COALESCE(entry->>'tier', 'unknown'), \
         COALESCE(entry->>'gate_route', 'unknown'), count(*) \
         FROM audit_log \
         WHERE action_kind = 'measurement.control_loop.v1'{time_clause} \
         GROUP BY 1, 2 ORDER BY 3 DESC"
    );
    let extra_sql = format!(
        "SELECT action_kind, count(*) FROM audit_log \
         WHERE action_kind IN ('control_loop.compliant', 'control_loop.abstain', \
                               'control_loop.t0_evaluate', 'control_loop.t1_evaluate', 'risk_gate.unified', \
                               'rca.hypothesis', 'decision-evidence.admission-retained'){time_clause} \
         GROUP BY 1"
    );
    let recent_sql = format!(
        "SELECT seq, \
         to_char(created_at AT TIME ZONE 'UTC', 'HH24:MI:SS'), \
         action_kind, \
         COALESCE(entry->>'tier', 't1'), \
         COALESCE(entry->>'gate_route', entry->>'t1_outcome', 'observed'), \
         COALESCE(entry->>'source', actor), \
         COALESCE(entry->>'resource_type', entry->>'event_type', action_kind), \
         COALESCE(entry->>'reason', entry->>'t1_reason', entry->>'stage', action_kind), \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM audit_log \
         WHERE action_kind IN ('measurement.control_loop.v1', 'control_loop.t0_evaluate', \
                               'control_loop.t1_evaluate', 'control_loop.compliant', 'control_loop.abstain'){time_clause} \
         ORDER BY seq DESC LIMIT 8"
    );
    let domain_sql = format!(
        "SELECT COALESCE(NULLIF(entry->>'domain', ''), \
                         NULLIF(entry->>'resource_type', ''), \
                         NULLIF(entry->>'event_type', ''), \
                         action_kind) AS domain_key, \
                COALESCE(entry->>'tier', 't1') AS tier_key, \
                count(*) \
         FROM audit_log \
         WHERE action_kind = 'measurement.control_loop.v1'{time_clause} \
         GROUP BY 1, 2 ORDER BY 3 DESC LIMIT 48"
    );
    let (tier_res, extra_res, recent_res, domain_res) = tokio::join!(
        db.query_single_readonly(&tier_sql),
        db.query_single_readonly(&extra_sql),
        db.query_single_readonly(&recent_sql),
        db.query_single_readonly(&domain_sql),
    );
    let Ok(tier_q) = tier_res else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/trust-routing",
            "postgres_unreachable",
        );
    };

    let mut t0_count: i64 = 0;
    let mut t1_count: i64 = 0;
    let mut t2_count: i64 = 0;
    let mut unknown_count: i64 = 0;
    let mut abstain_route_count: i64 = 0;
    let mut compliant_route_count: i64 = 0;
    let mut hil_route_count: i64 = 0;
    let mut breakdown: Vec<Value> = Vec::new();

    for row in &tier_q.rows {
        let tier = cell_str(row, 0).to_ascii_lowercase();
        let route = cell_str(row, 1).to_ascii_lowercase();
        let cnt = cell_i64(row, 2).unwrap_or(0);
        match tier.as_str() {
            "t0" => t0_count += cnt,
            "t1" => t1_count += cnt,
            "t2" => t2_count += cnt,
            _ => unknown_count += cnt,
        }
        match route.as_str() {
            "abstain" => abstain_route_count += cnt,
            "compliant" => compliant_route_count += cnt,
            "hil" => hil_route_count += cnt,
            _ => {}
        }
        breakdown.push(json!({
            "tier": tier,
            "gate_route": route,
            "count": cnt
        }));
    }

    let classified_total = t0_count + t1_count + t2_count;
    let total_events = classified_total + unknown_count;
    let denom = if total_events > 0 {
        total_events as f64
    } else {
        1.0
    };
    let round1 = |v: f64| (v * 10.0).round() / 10.0;
    let t0_pct = if total_events > 0 {
        round1((t0_count as f64 / denom) * 100.0)
    } else {
        0.0
    };
    let t1_pct = if total_events > 0 {
        round1(((t1_count + unknown_count) as f64 / denom) * 100.0)
    } else {
        0.0
    };
    let t2_pct = if total_events > 0 {
        round1((t2_count as f64 / denom) * 100.0)
    } else {
        0.0
    };
    let deterministic_pct = round1((100.0 - t2_pct).clamp(0.0, 100.0));

    let mut stage_counts = Map::new();
    if let Ok(eq) = extra_res {
        for row in &eq.rows {
            let kind = cell_str(row, 0);
            let cnt = cell_i64(row, 1).unwrap_or(0);
            stage_counts.insert(kind, Value::from(cnt));
        }
    }

    let recent_events: Vec<Value> = recent_res
        .map(|r| {
            r.rows
                .iter()
                .enumerate()
                .map(|(idx, row)| {
                    let tier_up = cell_str(row, 3).to_ascii_uppercase();
                    let rtype = cell_str(row, 6);
                    let rtype_slug: String = rtype
                        .chars()
                        .map(|c| {
                            if c.is_ascii_alphanumeric() {
                                c.to_ascii_lowercase()
                            } else {
                                '-'
                            }
                        })
                        .collect();
                    let event_key = format!(
                        "route-{}-{}-{}",
                        tier_up.to_ascii_lowercase(),
                        if rtype_slug.is_empty() {
                            "event"
                        } else {
                            rtype_slug.as_str()
                        },
                        idx + 1
                    );
                    json!({
                        "event_key": event_key,
                        "seq": cell_i64(row, 0),
                        "time": cell_str(row, 1),
                        "created_at": cell_str(row, 8),
                        "action_kind": cell_str(row, 2),
                        "tier": tier_up,
                        "gate_route": cell_str(row, 4),
                        "source": cell_str(row, 5),
                        "resource_type": rtype,
                        "resource_label": humanize_trust_domain_ko(&rtype),
                        "reason": cell_str(row, 7)
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut domain_acc: HashMap<String, (i64, i64, i64)> = HashMap::new();
    if let Ok(dq) = domain_res {
        for row in &dq.rows {
            let domain_key = cell_str(row, 0);
            if domain_key.is_empty() {
                continue;
            }
            let tier_key = cell_str(row, 1).to_ascii_lowercase();
            let cnt = cell_i64(row, 2).unwrap_or(0);
            let entry = domain_acc.entry(domain_key).or_insert((0, 0, 0));
            match tier_key.as_str() {
                "t0" => entry.0 += cnt,
                "t2" => entry.2 += cnt,
                _ => entry.1 += cnt,
            }
        }
    }
    let mut domain_rows: Vec<(String, i64, i64, i64, i64)> = domain_acc
        .into_iter()
        .map(|(dom, (c0, c1, c2))| (dom, c0 + c1 + c2, c0, c1, c2))
        .collect();
    domain_rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let domain_breakdown: Vec<Value> = domain_rows
        .into_iter()
        .take(6)
        .map(|(dom, tot, c0, c1, c2)| {
            let d = if tot > 0 { tot as f64 } else { 1.0 };
            json!({
                "domain": dom,
                "domain_label": humanize_trust_domain_ko(&dom),
                "total": tot,
                "t0_count": c0,
                "t1_count": c1,
                "t2_count": c2,
                "t0_pct": round1((c0 as f64 / d) * 100.0),
                "t1_pct": round1((c1 as f64 / d) * 100.0),
                "t2_pct": round1((c2 as f64 / d) * 100.0)
            })
        })
        .collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "window": resolved_window,
        "total_events": total_events,
        "classified_events": classified_total,
        "tiers": {
            "t0": { "count": t0_count, "pct": t0_pct },
            "t1": { "count": t1_count, "pct": t1_pct, "unclassified_abstain": unknown_count },
            "t2": { "count": t2_count, "pct": t2_pct }
        },
        "routes": {
            "compliant": compliant_route_count,
            "hil": hil_route_count,
            "abstain": abstain_route_count
        },
        "deterministic_pct": deterministic_pct,
        "verifier_abstain_count": abstain_route_count,
        "stage_counts": stage_counts,
        "breakdown": breakdown,
        "domain_breakdown": domain_breakdown,
        "recent_events": recent_events
    })
}

pub async fn fetch_scope(db: &DbHandle, axis_filter: Option<&str>) -> Value {
    let kv_sql = "SELECT value::text, to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                  FROM state_kv WHERE key = 'operator-projection:operations:scope.effective' LIMIT 1";
    let settings_scope_sql = crate::db::EFFECTIVE_AZURE_SCOPE_SELECT;
    let obs_sql = "SELECT split_part(id, '/', 1) AS scope_prefix, count(*) \
                   FROM ontology_resource WHERE object_type = 'Resource' AND id LIKE 'scope-%' \
                   GROUP BY 1 ORDER BY 2 DESC LIMIT 20";
    let (kv_res, settings_scope_res, obs_res, rg_res) = tokio::join!(
        db.query_single_readonly(kv_sql),
        db.query_single_readonly(settings_scope_sql),
        db.query_single_readonly(obs_sql),
        db.query_single_readonly(scope_groups::SCOPE_GROUPS_SQL),
    );
    let Ok(kv_q) = kv_res else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/scope",
            "postgres_unreachable",
        );
    };

    let (scope_val, updated_at) = kv_q
        .rows
        .first()
        .map(|row| {
            let parsed =
                serde_json::from_str::<Value>(&cell_str(row, 0)).unwrap_or_else(|_| json!({}));
            (parsed, cell_str(row, 1))
        })
        .unwrap_or_else(|| (json!({}), String::new()));

    let observed_scopes: Vec<Value> = obs_res
        .map(|r| {
            r.rows
                .iter()
                .filter(|row| !crate::repos::overview::is_unattributed_subscription_key(&cell_str(row, 0)))
                .map(|row| {
                    json!({
                        "scope": cell_str(row, 0),
                        "resource_count": cell_i64(row, 1)
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut monitoring_val = scope_val
        .get("monitoring")
        .cloned()
        .unwrap_or_else(|| json!({"axis": "monitoring", "entries": []}));
    if let Ok(sq) = settings_scope_res {
        if let Some(srow) = sq.rows.first() {
            let s_parsed =
                serde_json::from_str::<Value>(&cell_str(srow, 0)).unwrap_or_else(|_| json!({}));
            if !s_parsed
                .get("disconnected")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                if let Some(saved_scopes) = s_parsed.get("scopes").and_then(Value::as_array) {
                    if !saved_scopes.is_empty() {
                        let mut merged_entries: Vec<Value> = Vec::new();
                        let mut seen_addr = std::collections::BTreeSet::new();
                        for sc in saved_scopes {
                            let Some(sub_id) = sc
                                .get("subscriptionId")
                                .or_else(|| sc.get("subscription_id"))
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                            else {
                                continue;
                            };
                            let mode = sc.get("mode").and_then(Value::as_str).unwrap_or("all");
                            let rgs = sc
                                .get("resourceGroups")
                                .and_then(Value::as_array)
                                .map(|a| {
                                    a.iter()
                                        .filter_map(Value::as_str)
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or_default();
                            if mode == "resourceGroups" && !rgs.is_empty() {
                                for rg in rgs {
                                    let addr = format!("{sub_id}/{rg}");
                                    if seen_addr.insert(addr.to_ascii_lowercase()) {
                                        merged_entries.push(json!({
                                            "subscription": sub_id,
                                            "address": addr,
                                            "level": "resource_group",
                                            "resource_group": rg,
                                            "state": "included"
                                        }));
                                    }
                                }
                            } else if seen_addr.insert(sub_id.to_ascii_lowercase()) {
                                merged_entries.push(json!({
                                    "subscription": sub_id,
                                    "address": sub_id,
                                    "level": "subscription",
                                    "resource_group": Value::Null,
                                    "state": "included"
                                }));
                            }
                        }
                        if !merged_entries.is_empty() {
                            monitoring_val = json!({
                                "axis": "monitoring",
                                "entries": merged_entries
                            });
                        }
                    }
                }
            }
        }
    }

    let action_val = scope_val
        .get("action")
        .cloned()
        .unwrap_or_else(|| json!({"axis": "action", "entries": []}));
    let entries_of = |axis: &Value| axis["entries"].as_array().cloned().unwrap_or_default();
    let (monitoring, action) = (entries_of(&monitoring_val), entries_of(&action_val));
    let subscriptions = monitoring
        .iter()
        .chain(&action)
        .filter_map(|e| e["subscription"].as_str())
        .map(|id| (crate::repos::overview::subscription_scope_hash(id), id.to_string()))
        .collect();
    // Null when the read failed, so the screen says so instead of showing no groups.
    let groups = rg_res
        .ok()
        .map(|r| scope_groups::scope_groups(&r.rows, &monitoring, &action, &subscriptions));
    let unobserved = groups.as_ref().map(|g| {
        let mut list = scope_groups::unobserved_entries(&monitoring, g);
        list.extend(scope_groups::unobserved_entries(&action, g));
        list
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "axis_filter": clean_opt(axis_filter),
        "updated_at": updated_at,
        "monitoring": monitoring_val,
        "action": action_val,
        "executor_boundary": scope_val.get("executor_boundary").cloned().unwrap_or_else(|| json!({})),
        "observed_scopes": observed_scopes,
        "observed_resource_groups": groups,
        "unobserved_entries": unobserved
    })
}

pub(super) fn extract_real_cidr(props: &Value) -> String {
    let inner = props.get("properties").unwrap_or(props);
    if let Some(prefix) = inner
        .get("addressPrefix")
        .or_else(|| props.get("addressPrefix"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return prefix.to_string();
    }
    if let Some(arr) = inner
        .get("addressSpace")
        .and_then(|v| v.get("addressPrefixes"))
        .or_else(|| {
            props
                .get("addressSpace")
                .and_then(|v| v.get("addressPrefixes"))
        })
        .and_then(Value::as_array)
    {
        let joined: Vec<&str> = arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .take(2)
            .collect();
        if !joined.is_empty() {
            return joined.join(", ");
        }
    }
    String::new()
}

pub(super) fn classify_arch_edge_category(
    link_type: &str,
    src_type: &str,
    dst_type: &str,
) -> &'static str {
    if link_type == "peered_with" {
        return "peering";
    }
    let is_pe = |t: &str| {
        t.contains("private-endpoint") || t.contains("private-dns") || t.contains("privatelink")
    };
    if is_pe(src_type) || is_pe(dst_type) {
        return "pe";
    }
    let is_sec = |t: &str| {
        t.contains("nsg")
            || t.contains("secret-store")
            || t.contains("key-vault")
            || t.contains("managed-identity")
            || t.contains("firewall")
            || t.contains("authorization")
    };
    if is_sec(src_type) || is_sec(dst_type) {
        return "security";
    }
    "traffic"
}

pub(super) fn extract_arch_rg_from_item(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed
        .strip_prefix("rg:")
        .or_else(|| trimmed.strip_prefix("RG:"))
    {
        let rg = rest.trim();
        return (!rg.is_empty()).then(|| rg.to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    for marker in ["/resource-group/", "/resourcegroups/"] {
        if let Some(idx) = lower.find(marker) {
            let after = &trimmed[idx + marker.len()..];
            if let Some(rg) = after
                .split('/')
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(rg.to_string());
            }
        }
    }
    None
}

pub(super) fn is_arch_rg_item_only(raw: &str) -> bool {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("rg:") {
        return true;
    }
    for marker in ["/resource-group/", "/resourcegroups/"] {
        if let Some(idx) = lower.find(marker) {
            let after = &trimmed[idx + marker.len()..];
            return !after.is_empty() && !after.contains('/');
        }
    }
    false
}

/// Every real relationship of the drawn resources, also to resources outside the drawing.
/// The drawing holds at most 48 resources, so its own lines are not the full list.
pub(super) async fn fetch_arch_direct_links(
    db: &DbHandle,
    ids: &[String],
) -> Option<HashMap<String, Vec<Value>>> {
    let mut out: HashMap<String, Vec<Value>> = HashMap::new();
    if ids.is_empty() {
        return Some(out);
    }
    let in_list = ids.iter().map(|id| pg_quote_literal(id)).collect::<Vec<_>>().join(", ");
    let links = "'contains', 'attached_to', 'depends_on', 'peered_with', 'routes_to', 'emits_to'";
    let prio = sql_ontology_resource_priority_case(
        "COALESCE(o.properties->>'type', o.object_type, '')",
        false,
    );
    let sql = format!(
        "SELECT x.node_id, x.other_id, x.link_type, x.outgoing, \
                COALESCE(o.properties->>'name', x.other_id), COALESCE(o.properties->>'type', o.object_type, '') \
         FROM ( \
            SELECT from_id AS node_id, to_id AS other_id, link_type, 'out' AS outgoing FROM ontology_link \
            WHERE link_type IN ({links}) AND from_id IN ({in_list}) \
            UNION ALL \
            SELECT to_id, from_id, link_type, 'in' FROM ontology_link \
            WHERE link_type IN ({links}) AND to_id IN ({in_list}) \
         ) x LEFT JOIN ontology_resource o ON o.id = x.other_id \
         WHERE x.node_id <> x.other_id \
           AND COALESCE(o.properties->>'type', '') <> 'authorization.role-assignment' \
         ORDER BY x.node_id, {prio}, x.link_type, 5, x.other_id"
    );
    let res = db.query_single_readonly(&sql).await.ok()?;
    for row in &res.rows {
        let other_id = cell_str(row, 1);
        let rtype = cell_str(row, 5);
        out.entry(cell_str(row, 0)).or_default().push(json!({
            "name": resolve_ontology_display_name(&other_id, "Resource", &json!({
                "name": cell_str(row, 4), "resource_type": rtype
            })),
            "id": other_id,
            "resource_type": rtype,
            "link_type": cell_str(row, 2),
            "direction": cell_str(row, 3),
        }));
    }
    Some(out)
}

pub async fn fetch_architecture(
    db: &DbHandle,
    scope: Option<&str>,
    layer: Option<&str>,
    item: Option<&str>,
) -> Value {
    let cleaned_item = clean_opt(item);
    let explicit_scope = clean_opt(scope);
    let mut auto_rg_scope: Option<String> = None;
    if explicit_scope.is_none() {
        if let Some(it) = cleaned_item {
            if let Some(rg) = extract_arch_rg_from_item(it) {
                auto_rg_scope = Some(format!("rg:{rg}"));
            } else {
                let exact = pg_quote_literal(it);
                let exact_low = pg_quote_literal(&it.to_ascii_lowercase());
                let find_rg_sql = format!(
                    "SELECT split_part(id, '/', 3) FROM ontology_resource \
                     WHERE object_type = 'Resource' \
                       AND (id = {exact} OR lower(id) = {exact_low} OR lower(COALESCE(properties->>'name', '')) = {exact_low}) \
                     LIMIT 1"
                );
                if let Ok(rq) = db.query_single_readonly(&find_rg_sql).await {
                    if let Some(row) = rq.rows.first() {
                        let rg = cell_str(row, 0);
                        if !rg.is_empty() {
                            auto_rg_scope = Some(format!("rg:{rg}"));
                        }
                    }
                }
            }
        }
    }
    let raw_scope = explicit_scope.or(auto_rg_scope.as_deref()).unwrap_or("all");
    let mut clauses: Vec<String> = vec!["object_type = 'Resource'".to_string()];
    let mut active_scope_id = "all".to_string();
    if !raw_scope.eq_ignore_ascii_case("all") {
        if let Some(rg_name) = raw_scope.strip_prefix("rg:") {
            let rg_trimmed = rg_name.trim();
            if !rg_trimmed.is_empty() {
                active_scope_id = format!("rg:{rg_trimmed}");
                clauses.push(format!(
                    "split_part(id, '/', 3) = {}",
                    pg_quote_literal(rg_trimmed)
                ));
            }
        } else if raw_scope.starts_with("scope-") {
            active_scope_id = raw_scope.to_string();
            let pat = quote_like_contains(raw_scope);
            clauses.push(format!("id ILIKE {pat} ESCAPE '\\'"));
        } else {
            active_scope_id = format!("rg:{raw_scope}");
            clauses.push(format!(
                "split_part(id, '/', 3) = {}",
                pg_quote_literal(raw_scope)
            ));
        }
    }
    if let Some(lyr) = clean_opt(layer) {
        let pat = quote_like_contains(lyr);
        clauses.push(format!(
            "COALESCE(properties->>'type','') ILIKE {pat} ESCAPE '\\'"
        ));
    }
    let where_sql = format!("WHERE {}", clauses.join(" AND "));

    let type_sql = format!(
        "SELECT COALESCE(properties->>'type', object_type) AS rtype, count(*) \
         FROM ontology_resource {where_sql} \
         GROUP BY 1 ORDER BY 2 DESC LIMIT 30"
    );
    let loc_sql = format!(
        "SELECT COALESCE(NULLIF(properties->>'location', ''), 'global') AS loc, count(*) \
         FROM ontology_resource {where_sql} \
         GROUP BY 1 ORDER BY 2 DESC LIMIT 15"
    );
    let all_rg_sql = "SELECT split_part(id, '/', 3) AS rg, count(*) \
                      FROM ontology_resource \
                      WHERE object_type = 'Resource' AND split_part(id, '/', 2) = 'resource-group' \
                      GROUP BY 1 ORDER BY 2 DESC LIMIT 2000";
    let all_total_sql = "SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'";
    let link_sql =
        "SELECT link_type, count(*) FROM ontology_link GROUP BY 1 ORDER BY 2 DESC LIMIT 15";
    let snap_sql = "SELECT id, status, source, resource_count, link_count, \
                    to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                    FROM inventory_snapshot WHERE status = 'active' ORDER BY completed_at DESC LIMIT 1";
    let summary_sql = format!(
        "SELECT \
            count(*), \
            count(*) FILTER (WHERE COALESCE(properties->>'type','') = 'network.vnet'), \
            count(*) FILTER (WHERE COALESCE(properties->>'type','') = 'network.subnet'), \
            count(*) FILTER (WHERE COALESCE(properties->>'type','') = 'network.private-endpoint'), \
            count(*) FILTER (WHERE COALESCE(properties->>'type','') = 'network.nsg'), \
            count(*) FILTER (WHERE COALESCE(properties->>'type','') ILIKE '%firewall%') \
         FROM ontology_resource {where_sql}"
    );
    let net_link_cnt_sql = "SELECT \
        count(*) FILTER (WHERE link_type = 'peered_with'), \
        count(*) FILTER (WHERE link_type = 'routes_to') \
        FROM ontology_link";

    // Core infrastructure priority ordering (exclude noisy role-assignment rows when infra exists)
    let nodes_sql = format!(
        "SELECT id, COALESCE(properties->>'type', object_type) AS rtype, \
         COALESCE(NULLIF(properties->>'location', ''), 'global'), \
         revision, COALESCE(properties->>'parent_id', ''), COALESCE(properties::text, '{{}}') \
         FROM ontology_resource {where_sql} \
         AND COALESCE(properties->>'type', '') <> 'resource-group' \
         ORDER BY \
            CASE \
              WHEN COALESCE(properties->>'type','') IN ('network.vnet','network.subnet','network.load-balancer','network.nat-gateway','network.private-endpoint','application-gateway') THEN 0 \
              WHEN COALESCE(properties->>'type','') IN ('kubernetes-cluster','kubernetes-node-pool','compute.container-app','compute.container-app-environment','compute.container-app-job','compute.vm-scale-set','compute.vm') THEN 1 \
              WHEN COALESCE(properties->>'type','') IN ('postgresql-server','cosmos-db','cache','object-storage','event-hub','service-bus','container-registry','llm-endpoint','llm-model-deployment') THEN 2 \
              WHEN COALESCE(properties->>'type','') IN ('secret-store','network.nsg','network.private-dns-zone','managed-identity','log-workspace','application-insights') THEN 3 \
              WHEN COALESCE(properties->>'type','') = 'authorization.role-assignment' THEN 9 \
              ELSE 5 \
            END, \
            split_part(id, '/', 3) ASC, id ASC \
         LIMIT 48"
    );

    let (
        type_res,
        loc_res,
        all_rg_res,
        all_total_res,
        link_res,
        snap_res,
        sum_res,
        net_link_res,
        nodes_res,
    ) = tokio::join!(
        db.query_single_readonly(&type_sql),
        db.query_single_readonly(&loc_sql),
        db.query_single_readonly(all_rg_sql),
        db.query_single_readonly(all_total_sql),
        db.query_single_readonly(link_sql),
        db.query_single_readonly(snap_sql),
        db.query_single_readonly(&summary_sql),
        db.query_single_readonly(net_link_cnt_sql),
        db.query_single_readonly(&nodes_sql),
    );
    // One failed read would draw an empty or partial map that looks like a measured one.
    let (Ok(tq), Ok(loc_res), Ok(all_rg_res), Ok(all_total_res), Ok(link_res)) =
        (type_res, loc_res, all_rg_res, all_total_res, link_res)
    else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/architecture",
            "postgres_unreachable",
        );
    };
    let (Ok(snap_res), Ok(sum_res), Ok(net_link_res), Ok(nq)) =
        (snap_res, sum_res, net_link_res, nodes_res)
    else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/architecture",
            "postgres_unreachable",
        );
    };

    let resource_types: Vec<Value> = tq
        .rows
        .iter()
        .map(|r| json!({ "resource_type": cell_str(r, 0), "count": cell_i64(r, 1) }))
        .collect();
    let locations: Vec<Value> = loc_res
        .rows
        .iter()
        .map(|row| json!({ "location": cell_str(row, 0), "count": cell_i64(row, 1) }))
        .collect();
    let resource_groups: Vec<Value> = all_rg_res
        .rows
        .iter()
        .map(|row| json!({ "resource_group": cell_str(row, 0), "count": cell_i64(row, 1) }))
        .collect();
    let link_summary: Vec<Value> = link_res
        .rows
        .iter()
        .map(|row| json!({ "link_type": cell_str(row, 0), "count": cell_i64(row, 1) }))
        .collect();
    let active_snapshot = snap_res.rows.first().map(|row| {
            json!({
                "id": cell_str(row, 0),
                "status": cell_str(row, 1),
                "source": cell_str(row, 2),
                "resource_count": cell_i64(row, 3),
                "link_count": cell_i64(row, 4),
                "completed_at": cell_str(row, 5),
            })
    });

    let all_fleet_resources = all_total_res
        .rows
        .first()
        .and_then(|row| cell_i64(row, 0))
        .unwrap_or(0);
    let sum_row = sum_res.rows.first().cloned();
    let total_resources = sum_row.as_ref().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let vnet_count = sum_row.as_ref().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let subnet_count = sum_row.as_ref().and_then(|r| cell_i64(r, 2)).unwrap_or(0);
    let pe_count = sum_row.as_ref().and_then(|r| cell_i64(r, 3)).unwrap_or(0);
    let nsg_count = sum_row.as_ref().and_then(|r| cell_i64(r, 4)).unwrap_or(0);
    let firewall_count = sum_row.as_ref().and_then(|r| cell_i64(r, 5)).unwrap_or(0);
    let (peering_count, route_count) = net_link_res
        .rows
        .first()
        .map(|r| (cell_i64(r, 0).unwrap_or(0), cell_i64(r, 1).unwrap_or(0)))
        .unwrap_or((0, 0));

    let total_links: i64 = link_summary
        .iter()
        .filter_map(|v| v.get("count").and_then(Value::as_i64))
        .sum();
    let network_resource_count: i64 = resource_types
        .iter()
        .filter(|v| {
            v.get("resource_type")
                .and_then(Value::as_str)
                .is_some_and(|t| t.contains("vnet") || t.contains("network"))
        })
        .filter_map(|v| v.get("count").and_then(Value::as_i64))
        .sum();

    // Build views list
    let mut views: Vec<Value> = vec![json!({
        "id": "all",
        "label": format!("전체 리소스 ({all_fleet_resources}개)"),
        "count": all_fleet_resources
    })];
    for rg in &resource_groups {
        let name = rg
            .get("resource_group")
            .and_then(Value::as_str)
            .unwrap_or("");
        let cnt = rg.get("count").and_then(Value::as_i64).unwrap_or(0);
        if !name.is_empty() {
            views.push(json!({
                "id": format!("rg:{name}"),
                "resource_group": name,
                "label": format!("{name} ({cnt}건)"),
                "count": cnt
            }));
        }
    }
    if let Some(rg_name) = active_scope_id.strip_prefix("rg:") {
        if !rg_name.is_empty()
            && !views
                .iter()
                .any(|v| v.get("id").and_then(Value::as_str) == Some(active_scope_id.as_str()))
        {
            views.push(json!({
                "id": active_scope_id.clone(),
                "resource_group": rg_name,
                "label": format!("{rg_name} ({total_resources}건)"),
                "count": total_resources
            }));
        }
    }

    // Parse raw nodes and index their types and containers
    struct RawArchNode {
        id: String,
        display_name: String,
        resource_type: String,
        location: String,
        subscription: String,
        resource_group: String,
        parent_id: String,
        cidr: String,
        revision: Option<i64>,
    }

    let read_node = |row: &Vec<Option<String>>| -> RawArchNode {
        let id = cell_str(row, 0);
        let props: Value =
            serde_json::from_str(&cell_str(row, 5)).unwrap_or_else(|_| json!({}));
        let (subscription, resource_group) = extract_sub_and_rg(&id, &props);
        RawArchNode {
            display_name: resolve_ontology_display_name(&id, "Resource", &props),
            resource_type: cell_str(row, 1),
            location: cell_str(row, 2),
            revision: cell_i64(row, 3),
            parent_id: cell_str(row, 4),
            cidr: extract_real_cidr(&props),
            id,
            subscription,
            resource_group,
        }
    };
    let mut raw_nodes: Vec<RawArchNode> = nq.rows.iter().map(read_node).collect();

    // Ensure deep-linked item is guaranteed to be included in raw_nodes (before edge lookup)
    let mut focused_item: Option<String> = None;
    let mut focused_container_id: Option<String> = None;
    if let Some(it) = cleaned_item {
        let it_low = it.to_ascii_lowercase();
        let norm_path = |s: &str| -> String {
            let low = s.trim().trim_end_matches('/').to_ascii_lowercase();
            if let Some(idx) = low.find("/resource-group/") {
                low[idx..].to_string()
            } else if let Some(idx) = low.find("/resourcegroups/") {
                format!("/resource-group/{}", &low[idx + "/resourcegroups/".len()..])
            } else {
                low
            }
        };
        let it_norm = norm_path(it);
        let find_match = |list: &[RawArchNode]| -> Option<String> {
            list.iter()
                .find(|n| {
                    n.id.eq_ignore_ascii_case(it)
                        || norm_path(&n.id) == it_norm
                        || n.display_name.eq_ignore_ascii_case(it)
                })
                .map(|n| n.id.clone())
        };
        focused_item = find_match(&raw_nodes);
        let is_rg_only = is_arch_rg_item_only(it);
        if focused_item.is_none() && (!is_rg_only || raw_nodes.is_empty()) {
            let exact = pg_quote_literal(it);
            let exact_low = pg_quote_literal(&it_low);
            let item_sql = format!(
                "SELECT id, COALESCE(properties->>'type', object_type) AS rtype, \
                 COALESCE(NULLIF(properties->>'location', ''), 'global'), \
                 revision, COALESCE(properties->>'parent_id', ''), COALESCE(properties::text, '{{}}') \
                 FROM ontology_resource \
                 WHERE object_type = 'Resource' \
                   AND (id = {exact} OR lower(id) = {exact_low} OR lower(COALESCE(properties->>'name', '')) = {exact_low}) \
                 LIMIT 1"
            );
            if let Ok(iq) = db.query_single_readonly(&item_sql).await {
                if let Some(node) = iq.rows.first().map(read_node) {
                    let id = node.id.clone();
                    raw_nodes.insert(0, node);
                    // Draw what it is connected to as well, or it would stand alone in the drawing.
                    let own = pg_quote_literal(&id);
                    let near_sql = format!(
                        "SELECT id, COALESCE(properties->>'type', object_type), \
                         COALESCE(NULLIF(properties->>'location', ''), 'global'), \
                         revision, COALESCE(properties->>'parent_id', ''), COALESCE(properties::text, '{{}}') \
                         FROM ontology_resource \
                         WHERE object_type = 'Resource' \
                           AND COALESCE(properties->>'type', '') NOT IN ('resource-group', 'subscription', 'authorization.role-assignment', 'authorization.role-definition') \
                           AND id IN (SELECT to_id FROM ontology_link WHERE from_id = {own} AND link_type = ANY(ARRAY['contains','attached_to','depends_on','peered_with','routes_to']) \
                                      UNION SELECT from_id FROM ontology_link WHERE to_id = {own} AND link_type = ANY(ARRAY['contains','attached_to','depends_on','peered_with','routes_to'])) \
                         ORDER BY id LIMIT 16"
                    );
                    if let Ok(near) = db.query_single_readonly(&near_sql).await {
                        for n in near.rows.iter().map(read_node) {
                            if !raw_nodes.iter().any(|known| known.id == n.id) {
                                raw_nodes.insert(1, n);
                            }
                        }
                    }
                    focused_item = Some(id);
                }
            }
        }
        if let Some(rg_name) = extract_arch_rg_from_item(it) {
            focused_container_id = Some(format!("rg:{rg_name}"));
            if focused_item.is_none() {
                focused_item = raw_nodes
                    .iter()
                    .find(|n| n.resource_group.eq_ignore_ascii_case(&rg_name))
                    .or_else(|| raw_nodes.first())
                    .map(|n| n.id.clone());
            }
        }
    }

    let mut node_type_map: HashMap<String, String> = HashMap::new();
    for n in &raw_nodes {
        node_type_map.insert(n.id.clone(), n.resource_type.clone());
    }

    // Query ONLY real ontology_link edges strictly between selected nodes[]
    let mut edges: Vec<Value> = Vec::new();
    let mut node_attached_container: HashMap<String, String> = HashMap::new();
    if !raw_nodes.is_empty() {
        let quoted_ids: Vec<String> = raw_nodes.iter().map(|n| pg_quote_literal(&n.id)).collect();
        let in_list = quoted_ids.join(", ");
        let from_prio_sql = sql_ontology_resource_priority_case(
            "COALESCE(rf.properties->>'type', rf.properties->>'resource_type', rf.object_type, '')",
            false,
        );
        let to_prio_sql = sql_ontology_resource_priority_case(
            "COALESCE(rt.properties->>'type', rt.properties->>'resource_type', rt.object_type, '')",
            false,
        );
        let edges_sql = format!(
            "SELECT l.id::text, l.from_id, l.to_id, l.link_type \
             FROM ontology_link l \
             LEFT JOIN ontology_resource rf ON rf.id = l.from_id \
             LEFT JOIN ontology_resource rt ON rt.id = l.to_id \
             WHERE l.link_type IN ('contains', 'attached_to', 'depends_on', 'peered_with', 'routes_to') \
               AND l.from_id IN ({in_list}) \
               AND l.to_id IN ({in_list}) \
             ORDER BY LEAST({from_prio_sql}, {to_prio_sql}) ASC, \
                      GREATEST({from_prio_sql}, {to_prio_sql}) ASC, \
                      CASE l.link_type WHEN 'attached_to' THEN 0 WHEN 'depends_on' THEN 1 WHEN 'peered_with' THEN 2 WHEN 'routes_to' THEN 3 WHEN 'contains' THEN 4 ELSE 5 END ASC, \
                      l.from_id ASC, l.to_id ASC LIMIT 160"
        );
        if let Ok(eq) = db.query_single_readonly(&edges_sql).await {
            for row in &eq.rows {
                let eid = cell_str(row, 0);
                let src = cell_str(row, 1);
                let dst = cell_str(row, 2);
                let lt = cell_str(row, 3);
                if src == dst {
                    continue;
                }
                let st = node_type_map.get(&src).map(String::as_str).unwrap_or("");
                let dt = node_type_map.get(&dst).map(String::as_str).unwrap_or("");
                if (lt == "attached_to" || lt == "contains")
                    && (dt == "network.subnet" || dt == "network.vnet")
                {
                    node_attached_container
                        .entry(src.clone())
                        .or_insert_with(|| dst.clone());
                } else if lt == "contains" && (st == "network.subnet" || st == "network.vnet") {
                    node_attached_container
                        .entry(dst.clone())
                        .or_insert_with(|| src.clone());
                }
                let category = classify_arch_edge_category(&lt, st, dt);
                edges.push(json!({
                    "id": eid,
                    "source": src,
                    "target": dst,
                    "link_type": lt,
                    "category": category
                }));
            }
        }
    }

    let direct_links = fetch_arch_direct_links(
        db,
        &raw_nodes.iter().map(|n| n.id.clone()).collect::<Vec<_>>(),
    )
    .await;

    // Build real containers (VNet / Subnet / Resource Group) and assign container_id per node
    type ContainerEntry = (String, String, String, Option<String>, usize);
    let mut container_map: HashMap<String, ContainerEntry> = HashMap::new();
    let mut container_order: Vec<String> = Vec::new();
    fn ensure_container(
        container_map: &mut HashMap<String, ContainerEntry>,
        container_order: &mut Vec<String>,
        cid: String,
        kind: &str,
        name: String,
        subtitle: String,
        parent: Option<String>,
    ) {
        if let std::collections::hash_map::Entry::Vacant(slot) = container_map.entry(cid) {
            container_order.push(slot.key().clone());
            slot.insert((kind.to_string(), name, subtitle, parent, 0));
        }
    }

    // Register real VNet / Subnet nodes as containers first
    let mut vnet_subnet_ids: HashMap<String, String> = HashMap::new();
    for n in &raw_nodes {
        if n.resource_type == "network.vnet" || n.resource_type == "network.subnet" {
            let kind = if n.resource_type == "network.vnet" {
                "vnet"
            } else {
                "subnet"
            };
            let subtitle = if !n.cidr.is_empty() {
                format!("{} · {}", n.cidr, n.location)
            } else if !n.resource_group.is_empty() {
                format!("{} · {}", n.resource_group, n.location)
            } else {
                n.location.clone()
            };
            let parent = if !n.parent_id.is_empty() {
                Some(n.parent_id.clone())
            } else {
                None
            };
            ensure_container(
                &mut container_map,
                &mut container_order,
                n.id.clone(),
                kind,
                n.display_name.clone(),
                subtitle,
                parent,
            );
            vnet_subnet_ids.insert(n.id.clone(), kind.to_string());
        }
    }

    let mut nodes: Vec<Value> = Vec::with_capacity(raw_nodes.len());
    for n in &raw_nodes {
        let cid = if vnet_subnet_ids.contains_key(&n.id) {
            n.id.clone()
        } else if let Some(attached) = node_attached_container.get(&n.id) {
            if container_map.contains_key(attached) {
                attached.clone()
            } else {
                let rg_key = if n.resource_group.is_empty() {
                    "rg:managed".to_string()
                } else {
                    format!("rg:{}", n.resource_group)
                };
                let rg_label = if n.resource_group.is_empty() {
                    "관리 리소스".to_string()
                } else {
                    n.resource_group.clone()
                };
                let kind = if rg_label.starts_with("mc_") || rg_label.starts_with("me_") {
                    "managed"
                } else {
                    "resource_group"
                };
                ensure_container(
                    &mut container_map,
                    &mut container_order,
                    rg_key.clone(),
                    kind,
                    rg_label,
                    n.location.clone(),
                    Some(n.subscription.clone()),
                );
                rg_key
            }
        } else if container_map.contains_key(&n.parent_id) {
            n.parent_id.clone()
        } else {
            let rg_key = if n.resource_group.is_empty() {
                "rg:managed".to_string()
            } else {
                format!("rg:{}", n.resource_group)
            };
            let rg_label = if n.resource_group.is_empty() {
                "관리 리소스".to_string()
            } else {
                n.resource_group.clone()
            };
            let kind = if rg_label.starts_with("mc_") || rg_label.starts_with("me_") {
                "managed"
            } else {
                "resource_group"
            };
            ensure_container(
                &mut container_map,
                &mut container_order,
                rg_key.clone(),
                kind,
                rg_label,
                n.location.clone(),
                Some(n.subscription.clone()),
            );
            rg_key
        };

        if let Some(entry) = container_map.get_mut(&cid) {
            entry.4 += 1;
        }
        nodes.push(json!({
            "id": n.id,
            "name": n.display_name,
            "display_name": n.display_name,
            "object_type_ko": ontology_type_label_ko("Resource"),
            "resource_type": n.resource_type,
            "location": n.location,
            "subscription": n.subscription,
            "resource_group": n.resource_group,
            "container_id": cid,
            "revision": n.revision,
            // Null when the read failed, so the panel says so instead of showing zero.
            "direct_links": direct_links.as_ref().map(|m| m.get(&n.id).cloned().unwrap_or_default()),
            "status": "observed"
        }));
    }

    let containers: Vec<Value> = container_order
        .into_iter()
        .filter_map(|cid| {
            container_map
                .remove(&cid)
                .map(|(kind, name, subtitle, parent_id, count)| {
                    json!({
                        "id": cid,
                        "kind": kind,
                        "name": name,
                        "subtitle": subtitle,
                        "parent_id": parent_id,
                        "resource_count": count
                    })
                })
        })
        .collect();

    let top_resources: Vec<Value> = nodes.iter().take(12).cloned().collect();
    let sample_links: Vec<Value> = edges.iter().take(12).cloned().collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "active_scope": active_scope_id,
        "requested_item": cleaned_item,
        "focused_item": focused_item,
        "focused_container_id": focused_container_id,
        "total_resources": total_resources,
        "total_links": total_links,
        "resource_group_count": resource_groups.len(),
        "network_resource_count": network_resource_count,
        "summary": {
            "vnet_count": vnet_count,
            "subnet_count": subnet_count,
            "private_endpoint_count": pe_count,
            "nsg_count": nsg_count,
            "firewall_count": firewall_count,
            "peering_count": peering_count,
            "route_count": route_count,
            "total_resources": total_resources,
            "total_links": total_links
        },
        "views": views,
        "containers": containers,
        "nodes": nodes,
        "edges": edges,
        "active_snapshot": active_snapshot,
        "resource_types": resource_types,
        "locations": locations,
        "resource_groups": resource_groups,
        "link_summary": link_summary,
        "top_resources": top_resources,
        "sample_links": sample_links
    })
}
