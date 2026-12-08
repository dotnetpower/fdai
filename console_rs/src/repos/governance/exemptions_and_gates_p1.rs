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
    s.is_empty()
        || s == "*"
        || s == "all"
        || s == "%"
        || s.contains('*')
        || s.contains('%')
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

pub(super) fn is_valid_var_approval_id(raw: &str) -> bool {
    let s = raw.trim();
    is_safe_governance_token(s)
        && s.len() >= 6
        && s.len() <= 64
        && (s.starts_with("VAR-") || s.starts_with("APR-"))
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
    pub approved_by: String,
    pub rationale: String,
    #[serde(skip_deserializing)]
    pub now_ms: Option<i64>,
}

/// Validates a time-bounded `Var`-approved governance exemption request without mutating storage.
/// Fail-closed: rejects wildcard scope/targets (`wildcard_exemption_forbidden`),
/// oversized/control-char text, and `locked_mandatory=true` rules (`409 locked_constitutional_floor`).
pub fn validate_governance_exemption_request(
    req: &GovernanceExemptionCreateReq,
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
        || !is_safe_governance_token(&req.approved_by)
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
                "message": "Exemption ID, rule ID, exact subscription/target node, Var approver, and reason (8..=1024 chars, no control chars) are required."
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

    if shield_rule.locked_mandatory || !shield_rule.exemption_allowed {
        return Err((
            409,
            json!({
                "error": "locked_constitutional_floor",
                "code": "locked_constitutional_floor",
                "message": "This subscription security guard rule is a constitutional safety floor and cannot be granted a time-bounded exemption.",
                "rule_id": shield_rule.id,
                "signature_id": shield_rule.signature_id,
                "locked_mandatory": true,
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
            "approved_by": req.approved_by.trim(),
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
/// Fail-closed: rejects `locked_mandatory=true` rules with `409 locked_constitutional_floor`.
pub async fn create_governance_exemption(
    db: &DbHandle,
    req: &GovernanceExemptionCreateReq,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let (rule_id, signature_id, sync_payload) = validate_governance_exemption_request(req)?;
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

    let kv_key = format!("operator-state:governance:exemption:{}", req.exemption_id.trim());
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
            db.not_measured("governance", "/api/v4/governance/exemptions", &reason_code),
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
            db.not_measured("governance", "/api/v4/governance/exemptions/revoke", &reason_code),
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
    let Ok(qr) = db
        .query_single_readonly(
            "SELECT value::text FROM state_kv WHERE key LIKE 'operator-state:governance:exemption:%' ORDER BY key ASC LIMIT 256",
        )
        .await
    else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/exemptions",
            "postgres_unreachable",
        );
    };
    let exemptions: Vec<Value> = qr
        .rows
        .iter()
        .filter_map(|row| serde_json::from_str::<Value>(&cell_str(row, 0)).ok())
        .collect();
    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "count": exemptions.len(),
        "exemptions": exemptions
    })
}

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

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct CandidateRulePromoteReq {
    pub approved_by: String,
    pub var_approval_id: String,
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
                "/api/v4/governance/rules/candidates",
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
            "/api/v4/governance/rules/candidates",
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

/// Promotes a governance candidate rule (`Shadow` -> `Enforce`) with mandatory `Var` HIL approval.
/// Fail-closed: enforces strict `rc-` ID, distinct approver (`self_approval_forbidden`),
/// `VAR-`/`APR-` approval format, registered candidate existence, and `shadow_active` prior state.
pub async fn promote_candidate_rule(
    db: &DbHandle,
    candidate_id: &str,
    req: &CandidateRulePromoteReq,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let cid = candidate_id.trim();
    if !is_strict_candidate_id(cid)
        || !is_safe_governance_token(&req.approved_by)
        || !is_valid_var_approval_id(&req.var_approval_id)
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
                "message": "Valid `rc-` candidate ID, approver (approved_by), and Var approval reference (`VAR-`/`APR-`) are required."
            }),
        ));
    }
    if req.approved_by.trim().eq_ignore_ascii_case(actor.trim()) {
        return Err((
            403,
            json!({
                "error": "self_approval_forbidden",
                "code": "self_approval_forbidden",
                "message": "Requesting actor and Var approver identities must be distinct (no self-approval)."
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
            "SELECT value::text FROM state_kv WHERE key = '{}' LIMIT 1",
            kv_key.replace('\'', "''")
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
            json!(if target_mode == "enforce" { "active" } else { "candidate" }),
        );
        obj.insert(String::from("autonomy_mode"), json!(target_mode));
        obj.insert(
            String::from("mode"),
            json!(if target_mode == "enforce" { "Enforce" } else { "Shadow" }),
        );
        obj.insert(
            String::from("status"),
            json!(if target_mode == "enforce" { "enforce_active" } else { "shadow_active" }),
        );
        obj.insert(String::from("requires_hil_approval"), json!(true));
        obj.insert(String::from("approved_by"), json!(req.approved_by.trim()));
        obj.insert(String::from("var_approval_id"), json!(req.var_approval_id.trim()));
        obj.insert(String::from("shadow_verified"), json!(req.shadow_verified));
        obj.insert(
            String::from("reason"),
            json!(req.reason.as_deref().unwrap_or("Var HIL promotion review approved")),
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
                "/api/v4/governance/rules/candidates/promote",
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
            "/api/v4/governance/trust-routing",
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
                        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
                        .collect();
                    let event_key = format!(
                        "route-{}-{}-{}",
                        tier_up.to_ascii_lowercase(),
                        if rtype_slug.is_empty() { "event" } else { rtype_slug.as_str() },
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
    let obs_sql = "SELECT split_part(id, '/', 1) AS scope_prefix, count(*) \
                   FROM ontology_resource WHERE object_type = 'Resource' \
                   GROUP BY 1 ORDER BY 2 DESC LIMIT 20";
    let rg_sql = "SELECT split_part(id, '/', 3) AS rg, count(*) \
                  FROM ontology_resource \
                  WHERE object_type = 'Resource' AND split_part(id, '/', 2) = 'resource-group' \
                  GROUP BY 1 ORDER BY 2 DESC LIMIT 30";

    let (kv_res, obs_res, rg_res) = tokio::join!(
        db.query_single_readonly(kv_sql),
        db.query_single_readonly(obs_sql),
        db.query_single_readonly(rg_sql),
    );
    let Ok(kv_q) = kv_res else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/scope",
            "postgres_unreachable",
        );
    };

    let (scope_val, updated_at) = kv_q
        .rows
        .first()
        .map(|row| {
            let parsed = serde_json::from_str::<Value>(&cell_str(row, 0))
                .unwrap_or_else(|_| json!({}));
            (parsed, cell_str(row, 1))
        })
        .unwrap_or_else(|| (json!({}), String::new()));

    let observed_scopes: Vec<Value> = obs_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "scope": cell_str(row, 0),
                        "resource_count": cell_i64(row, 1)
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let observed_resource_groups: Vec<Value> = rg_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "resource_group": cell_str(row, 0),
                        "resource_count": cell_i64(row, 1)
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "axis_filter": clean_opt(axis_filter),
        "updated_at": updated_at,
        "monitoring": scope_val.get("monitoring").cloned().unwrap_or_else(|| json!({"axis": "monitoring", "entries": []})),
        "action": scope_val.get("action").cloned().unwrap_or_else(|| json!({"axis": "action", "entries": []})),
        "executor_boundary": scope_val.get("executor_boundary").cloned().unwrap_or_else(|| json!({})),
        "observed_scopes": observed_scopes,
        "observed_resource_groups": observed_resource_groups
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
        .or_else(|| props.get("addressSpace").and_then(|v| v.get("addressPrefixes")))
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
        t.contains("private-endpoint")
            || t.contains("private-dns")
            || t.contains("privatelink")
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
    if let Some(rest) = trimmed.strip_prefix("rg:").or_else(|| trimmed.strip_prefix("RG:")) {
        let rg = rest.trim();
        return (!rg.is_empty()).then(|| rg.to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    for marker in ["/resource-group/", "/resourcegroups/"] {
        if let Some(idx) = lower.find(marker) {
            let after = &trimmed[idx + marker.len()..];
            if let Some(rg) = after.split('/').next().map(str::trim).filter(|s| !s.is_empty()) {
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
    let raw_scope = explicit_scope
        .or(auto_rg_scope.as_deref())
        .unwrap_or("all");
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
                      GROUP BY 1 ORDER BY 2 DESC LIMIT 30";
    let all_total_sql = "SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'";
    let link_sql = "SELECT link_type, count(*) FROM ontology_link GROUP BY 1 ORDER BY 2 DESC LIMIT 15";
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
    let Ok(tq) = type_res else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/architecture",
            "postgres_unreachable",
        );
    };

    let resource_types: Vec<Value> = tq
        .rows
        .iter()
        .map(|r| json!({ "resource_type": cell_str(r, 0), "count": cell_i64(r, 1) }))
        .collect();
    let locations: Vec<Value> = loc_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| json!({ "location": cell_str(row, 0), "count": cell_i64(row, 1) }))
                .collect()
        })
        .unwrap_or_default();
    let resource_groups: Vec<Value> = all_rg_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| json!({ "resource_group": cell_str(row, 0), "count": cell_i64(row, 1) }))
                .collect()
        })
        .unwrap_or_default();
    let link_summary: Vec<Value> = link_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| json!({ "link_type": cell_str(row, 0), "count": cell_i64(row, 1) }))
                .collect()
        })
        .unwrap_or_default();
    let active_snapshot = snap_res.ok().and_then(|r| {
        r.rows.first().map(|row| {
            json!({
                "id": cell_str(row, 0),
                "status": cell_str(row, 1),
                "source": cell_str(row, 2),
                "resource_count": cell_i64(row, 3),
                "link_count": cell_i64(row, 4),
                "completed_at": cell_str(row, 5),
            })
        })
    });

    let all_fleet_resources = all_total_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(0);
    let sum_row = sum_res.ok().and_then(|r| r.rows.first().cloned());
    let total_resources = sum_row
        .as_ref()
        .and_then(|r| cell_i64(r, 0))
        .unwrap_or(0);
    let vnet_count = sum_row.as_ref().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let subnet_count = sum_row.as_ref().and_then(|r| cell_i64(r, 2)).unwrap_or(0);
    let pe_count = sum_row.as_ref().and_then(|r| cell_i64(r, 3)).unwrap_or(0);
    let nsg_count = sum_row.as_ref().and_then(|r| cell_i64(r, 4)).unwrap_or(0);
    let firewall_count = sum_row.as_ref().and_then(|r| cell_i64(r, 5)).unwrap_or(0);
    let (peering_count, route_count) = net_link_res
        .ok()
        .and_then(|r| r.rows.first().cloned())
        .map(|r| (cell_i64(&r, 0).unwrap_or(0), cell_i64(&r, 1).unwrap_or(0)))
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
        "label": format!("전체 실측 스코프 ({all_fleet_resources}건)"),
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

    let mut raw_nodes: Vec<RawArchNode> = Vec::new();
    if let Ok(nq) = nodes_res {
        for row in &nq.rows {
            let id = cell_str(row, 0);
            let rtype = cell_str(row, 1);
            let loc = cell_str(row, 2);
            let rev = cell_i64(row, 3);
            let parent_id = cell_str(row, 4);
            let props: Value =
                serde_json::from_str(&cell_str(row, 5)).unwrap_or_else(|_| json!({}));
            let dname = resolve_ontology_display_name(&id, "Resource", &props);
            let (sub, rg) = extract_sub_and_rg(&id, &props);
            let cidr = extract_real_cidr(&props);
            raw_nodes.push(RawArchNode {
                id,
                display_name: dname,
                resource_type: rtype,
                location: loc,
                subscription: sub,
                resource_group: rg,
                parent_id,
                cidr,
                revision: rev,
            });
        }
    }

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
                if let Some(row) = iq.rows.first() {
                    let id = cell_str(row, 0);
                    if !raw_nodes.iter().any(|n| n.id == id) {
                        let rtype = cell_str(row, 1);
                        let loc = cell_str(row, 2);
                        let rev = cell_i64(row, 3);
                        let parent_id = cell_str(row, 4);
                        let props: Value =
                            serde_json::from_str(&cell_str(row, 5)).unwrap_or_else(|_| json!({}));
                        let dname = resolve_ontology_display_name(&id, "Resource", &props);
                        let (sub, rg) = extract_sub_and_rg(&id, &props);
                        let cidr = extract_real_cidr(&props);
                        raw_nodes.insert(
                            0,
                            RawArchNode {
                                id: id.clone(),
                                display_name: dname,
                                resource_type: rtype,
                                location: loc,
                                subscription: sub,
                                resource_group: rg,
                                parent_id,
                                cidr,
                                revision: rev,
                            },
                        );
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
        let edges_sql = format!(
            "SELECT id::text, from_id, to_id, link_type \
             FROM ontology_link \
             WHERE link_type IN ('contains', 'attached_to', 'depends_on', 'peered_with', 'routes_to') \
               AND from_id IN ({in_list}) \
               AND to_id IN ({in_list}) \
             ORDER BY link_type ASC, from_id ASC LIMIT 160"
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

pub(super) fn is_blast_radius_meta_node(object_type: &str, resource_type: &str, link_type: &str) -> bool {
    object_type.trim().eq_ignore_ascii_case("ResourceType")
        || resource_type.trim().eq_ignore_ascii_case("ResourceType")
        || link_type.trim().eq_ignore_ascii_case("resource_classified_as")
}

pub async fn fetch_blast_radius(
    db: &DbHandle,
    target: Option<&str>,
    hop: Option<usize>,
) -> Value {
    let max_hop = hop.unwrap_or(3).clamp(1, 3);

    let target_sql = match clean_opt(target) {
        Some(t) => {
            let exact = pg_quote_literal(t);
            let pat = quote_like_contains(t);
            format!(
                "SELECT id, COALESCE(properties->>'name', id), COALESCE(properties->>'type', object_type), \
                 COALESCE(properties->>'location', '') \
                 FROM ontology_resource \
                 WHERE object_type <> 'ResourceType' \
                   AND COALESCE(properties->>'type', object_type) <> 'ResourceType' \
                   AND (id = {exact} OR COALESCE(properties->>'name','') = {exact} OR id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'name','') ILIKE {pat} ESCAPE '\\') \
                 ORDER BY CASE WHEN id = {exact} THEN 0 WHEN COALESCE(properties->>'name','') = {exact} THEN 1 ELSE 2 END \
                 LIMIT 1"
            )
        }
        None => "SELECT r.id, COALESCE(r.properties->>'name', r.id), COALESCE(r.properties->>'type', r.object_type), \
                 COALESCE(r.properties->>'location', '') \
                 FROM ontology_resource r \
                 JOIN ontology_link l ON (l.from_id = r.id OR l.to_id = r.id) AND l.link_type <> 'resource_classified_as' \
                 JOIN ontology_resource r2 ON r2.id = CASE WHEN l.from_id = r.id THEN l.to_id ELSE l.from_id END \
                 WHERE r.object_type = 'Resource' \
                   AND COALESCE(r.properties->>'type', r.object_type) <> 'ResourceType' \
                   AND r2.object_type <> 'ResourceType' \
                   AND COALESCE(r2.properties->>'type', r2.object_type) <> 'ResourceType' \
                 GROUP BY r.id, r.properties, r.object_type \
                 ORDER BY count(l.id) DESC \
                 LIMIT 1"
            .to_string(),
    };

    let cand_sql = "SELECT r.id, COALESCE(r.properties->>'name', r.id), \
                    COALESCE(r.properties->>'type', r.object_type), count(l.id) AS deg \
                    FROM ontology_resource r \
                    JOIN ontology_link l ON (l.from_id = r.id OR l.to_id = r.id) AND l.link_type <> 'resource_classified_as' \
                    JOIN ontology_resource r2 ON r2.id = CASE WHEN l.from_id = r.id THEN l.to_id ELSE l.from_id END \
                    WHERE r.object_type = 'Resource' \
                      AND COALESCE(r.properties->>'type', r.object_type) <> 'ResourceType' \
                      AND r2.object_type <> 'ResourceType' \
                      AND COALESCE(r2.properties->>'type', r2.object_type) <> 'ResourceType' \
                    GROUP BY r.id, r.properties, r.object_type \
                    ORDER BY deg DESC LIMIT 12";

    let (t_res, c_res) = tokio::join!(
        db.query_single_readonly(&target_sql),
        db.query_single_readonly(cand_sql),
    );
    let Ok(tq) = t_res else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/blast-radius",
            "postgres_unreachable",
        );
    };

    let candidates: Vec<Value> = c_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "id": cell_str(row, 0),
                        "name": cell_str(row, 1),
                        "resource_type": cell_str(row, 2),
                        "degree": cell_i64(row, 3),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let Some(t_row) = tq.rows.first() else {
        return json!({
            "measurement_status": "measured",
            "source": "postgres-direct",
            "target": target,
            "max_hop": max_hop,
            "hop_1": 0,
            "hop_2": 0,
            "hop_3": 0,
            "affected_resources": [],
            "type_breakdown": [],
            "candidates": candidates
        });
    };

    let target_id = cell_str(t_row, 0);
    let target_name = cell_str(t_row, 1);
    let target_type = cell_str(t_row, 2);
    let target_loc = cell_str(t_row, 3);
    let q_tid = pg_quote_literal(&target_id);

    let cte_sql = format!(
        "WITH \
         valid_links AS ( \
            SELECT l.from_id, l.to_id, l.link_type \
            FROM ontology_link l \
            JOIN ontology_resource rf ON rf.id = l.from_id \
            JOIN ontology_resource rt ON rt.id = l.to_id \
            WHERE l.link_type <> 'resource_classified_as' \
              AND rf.object_type <> 'ResourceType' \
              AND rt.object_type <> 'ResourceType' \
              AND COALESCE(rf.properties->>'type', rf.object_type) <> 'ResourceType' \
              AND COALESCE(rt.properties->>'type', rt.object_type) <> 'ResourceType' \
         ), \
         h1 AS ( \
            SELECT CASE WHEN from_id = {q_tid} THEN to_id ELSE from_id END AS node_id, \
                   min(link_type) AS via_link \
            FROM valid_links \
            WHERE from_id = {q_tid} OR to_id = {q_tid} \
            GROUP BY 1 \
         ), \
         h2 AS ( \
            SELECT CASE WHEN l.from_id = h1.node_id THEN l.to_id ELSE l.from_id END AS node_id, \
                   min(l.link_type) AS via_link \
            FROM h1 \
            JOIN valid_links l ON l.from_id = h1.node_id OR l.to_id = h1.node_id \
            WHERE CASE WHEN l.from_id = h1.node_id THEN l.to_id ELSE l.from_id END <> {q_tid} \
              AND NOT EXISTS (SELECT 1 FROM h1 x WHERE x.node_id = CASE WHEN l.from_id = h1.node_id THEN l.to_id ELSE l.from_id END) \
            GROUP BY 1 \
         ), \
         h3 AS ( \
            SELECT CASE WHEN l.from_id = h2.node_id THEN l.to_id ELSE l.from_id END AS node_id, \
                   min(l.link_type) AS via_link \
            FROM h2 \
            JOIN valid_links l ON l.from_id = h2.node_id OR l.to_id = h2.node_id \
            WHERE CASE WHEN l.from_id = h2.node_id THEN l.to_id ELSE l.from_id END <> {q_tid} \
              AND NOT EXISTS (SELECT 1 FROM h1 x WHERE x.node_id = CASE WHEN l.from_id = h2.node_id THEN l.to_id ELSE l.from_id END) \
              AND NOT EXISTS (SELECT 1 FROM h2 x WHERE x.node_id = CASE WHEN l.from_id = h2.node_id THEN l.to_id ELSE l.from_id END) \
            GROUP BY 1 \
         ), \
         best AS ( \
            SELECT node_id, 1 AS hop, via_link FROM h1 \
            UNION ALL \
            SELECT node_id, 2 AS hop, via_link FROM h2 WHERE {max_hop} >= 2 \
            UNION ALL \
            SELECT node_id, 3 AS hop, via_link FROM h3 WHERE {max_hop} >= 3 \
         )"
    );

    let counts_sql = format!(
        "{cte_sql} \
         SELECT \
            count(*) FILTER (WHERE hop = 1), \
            count(*) FILTER (WHERE hop = 2), \
            count(*) FILTER (WHERE hop = 3) \
         FROM best"
    );
    let sample_sql = format!(
        "{cte_sql}, ranked AS ( \
            SELECT b.node_id, b.hop, b.via_link, \
                   COALESCE(r.object_type, 'Resource') AS ot, \
                   COALESCE(r.properties->>'type', r.object_type, 'Resource') AS rtype, \
                   COALESCE(r.properties::text, '{{}}') AS props_txt, \
                   ROW_NUMBER() OVER ( \
                       PARTITION BY b.hop \
                       ORDER BY CASE \
                           WHEN COALESCE(r.properties->>'type', '') ILIKE '%role-assignment%' \
                             OR COALESCE(r.properties->>'type', '') ILIKE '%roleassignment%' THEN 1 \
                           ELSE 0 \
                       END ASC, \
                       b.node_id ASC \
                   ) AS rn \
            FROM best b \
            JOIN ontology_resource r ON r.id = b.node_id \
            WHERE r.object_type <> 'ResourceType' \
              AND COALESCE(r.properties->>'type', r.object_type) <> 'ResourceType' \
         ) \
         SELECT k.node_id, k.hop, k.via_link, k.ot, k.rtype, k.props_txt \
         FROM ranked k \
         WHERE k.rn <= 45 \
         ORDER BY k.hop ASC, k.rn ASC"
    );
    let breakdown_sql = format!(
        "{cte_sql} \
         SELECT COALESCE(r.properties->>'type', r.object_type, 'Resource') AS rtype, \
                b.hop, \
                count(*) AS cnt \
         FROM best b \
         JOIN ontology_resource r ON r.id = b.node_id \
         WHERE r.object_type <> 'ResourceType' \
           AND COALESCE(r.properties->>'type', r.object_type) <> 'ResourceType' \
         GROUP BY 1, 2 \
         ORDER BY b.hop ASC, cnt DESC, rtype ASC \
         LIMIT 60"
    );

    let (cnt_res, bq_res, brk_res) = tokio::join!(
        db.query_single_readonly(&counts_sql),
        db.query_single_readonly(&sample_sql),
        db.query_single_readonly(&breakdown_sql),
    );
    let (Ok(cnt_q), Ok(bq)) = (cnt_res, bq_res) else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/blast-radius",
            "postgres_unreachable",
        );
    };

    let cnt_row = cnt_q.rows.first();
    let hop_1 = cnt_row.and_then(|r| cell_i64(r, 0)).unwrap_or(0).max(0) as usize;
    let hop_2 = cnt_row.and_then(|r| cell_i64(r, 1)).unwrap_or(0).max(0) as usize;
    let hop_3 = cnt_row.and_then(|r| cell_i64(r, 2)).unwrap_or(0).max(0) as usize;
    let total_affected = hop_1 + hop_2 + hop_3;

    let mut affected = Vec::with_capacity(bq.rows.len());
    for row in &bq.rows {
        let nid = cell_str(row, 0);
        let h = cell_i64(row, 1).unwrap_or(1);
        let link_type = cell_str(row, 2);
        let ot = cell_str(row, 3);
        let rtype = cell_str(row, 4);
        if is_blast_radius_meta_node(&ot, &rtype, &link_type) {
            continue;
        }
        let props: Value =
            serde_json::from_str(&cell_str(row, 5)).unwrap_or_else(|_| json!({}));
        let dname = resolve_ontology_display_name(&nid, &ot, &props);
        affected.push(json!({
            "id": nid,
            "hop": h,
            "link_type": link_type,
            "object_type": ot,
            "object_type_ko": ontology_type_label_ko(&ot),
            "name": dname,
            "display_name": dname,
            "resource_type": rtype,
        }));
    }

    let type_breakdown: Vec<Value> = brk_res
        .map(|r| {
            r.rows
                .iter()
                .filter_map(|row| {
                    let rtype = cell_str(row, 0);
                    if rtype.eq_ignore_ascii_case("ResourceType") {
                        return None;
                    }
                    Some(json!({
                        "resource_type": rtype,
                        "hop": cell_i64(row, 1).unwrap_or(1),
                        "count": cell_i64(row, 2).unwrap_or(0),
                    }))
                })
                .collect()
        })
        .unwrap_or_default();

    let risk_class = if hop_1 >= 10 || (hop_1 + hop_2) >= 25 {
        "A3"
    } else if hop_1 >= 3 {
        "A2"
    } else {
        "A1"
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "target": target_name,
        "target_id": target_id,
        "target_type": target_type,
        "target_location": target_loc,
        "max_hop": max_hop,
        "risk_class": risk_class,
        "hop_1": hop_1,
        "hop_2": hop_2,
        "hop_3": hop_3,
        "total_affected": total_affected,
        "affected_resources": affected,
        "type_breakdown": type_breakdown,
        "candidates": candidates
    })
}
