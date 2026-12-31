// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Submodule `assessment_interviews` split from `repos::governance` for SRP compliance.

#[allow(unused_imports)]
use super::*;

pub(super) const EMBEDDED_CSA_DEVOPS_JSON: &str =
    include_str!("../../../../rule-catalog/framework-assessments/csa-assessments/devops.json");

pub(super) const ASSESSMENT_INTERVIEWS_KV_KEY: &str =
    "operator-state:governance:assessment-interviews";

pub(super) static CSA_ASSESSMENT_CATALOGS: OnceLock<HashMap<&'static str, Value>> = OnceLock::new();

pub(super) fn csa_assessment_catalogs() -> &'static HashMap<&'static str, Value> {
    CSA_ASSESSMENT_CATALOGS.get_or_init(|| {
        let mut map = HashMap::new();
        for (key, raw) in [
            ("casa", EMBEDDED_CSA_CASA_JSON),
            ("alz-review", EMBEDDED_CSA_ALZ_REVIEW_JSON),
            ("golive", EMBEDDED_CSA_GOLIVE_JSON),
            ("mission-critical", EMBEDDED_CSA_MISSION_CRITICAL_JSON),
            ("waf-maturity", EMBEDDED_CSA_WAF_MATURITY_JSON),
            ("finops", EMBEDDED_CSA_FINOPS_JSON),
            ("devops", EMBEDDED_CSA_DEVOPS_JSON),
        ] {
            if let Ok(val) = serde_json::from_str::<Value>(raw) {
                map.insert(key, val);
            }
        }
        map
    })
}

pub fn is_csa_assessment_key(raw: &str) -> Option<&'static str> {
    let norm = raw.trim().to_ascii_lowercase();
    let stripped = norm.strip_prefix("fw-").unwrap_or(&norm);
    match stripped {
        "casa" | "azure-casa" => Some("casa"),
        "alz-review" | "alz" | "azure-alz-review" => Some("alz-review"),
        "golive" | "go-live" | "azure-waf-golive" => Some("golive"),
        "mission-critical" | "mission_critical" | "mc" => Some("mission-critical"),
        "waf-maturity" | "waf_maturity" | "maturity" => Some("waf-maturity"),
        "finops" | "finops-review" => Some("finops"),
        "devops" | "devops-capability" => Some("devops"),
        _ => None,
    }
}

pub fn csa_assessment_counts() -> Map<String, Value> {
    let cats = csa_assessment_catalogs();
    let mut out = Map::new();
    for (k, json_key) in [
        ("casa", "casa"),
        ("alz-review", "alz_review"),
        ("golive", "golive"),
        ("mission-critical", "mission_critical"),
        ("waf-maturity", "waf_maturity"),
        ("finops", "finops"),
        ("devops", "devops"),
    ] {
        let cnt = cats
            .get(k)
            .and_then(|d| d.get("question_count"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        out.insert(json_key.to_string(), Value::from(cnt));
    }
    out
}

const ASSESSMENT_INTERVIEWS_CACHE_TTL_SECS: u64 = 30;
static ASSESSMENT_INTERVIEWS_CACHE: OnceLock<RwLock<Option<(u64, Instant, Map<String, Value>)>>> =
    OnceLock::new();

fn invalidate_assessment_interviews_cache() {
    if let Ok(mut guard) = ASSESSMENT_INTERVIEWS_CACHE
        .get_or_init(|| RwLock::new(None))
        .write()
    {
        *guard = None;
    }
}

async fn load_assessment_interviews_fresh(db: &DbHandle) -> Map<String, Value> {
    if !db.is_configured() {
        return Map::new();
    }
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(ASSESSMENT_INTERVIEWS_KV_KEY)
    );
    let Ok(qr) = db.query_single_readonly(&sql).await else {
        return Map::new();
    };
    let Some(raw) = qr
        .rows
        .first()
        .map(|row| cell_str(row, 0))
        .filter(|s| !s.is_empty())
    else {
        return Map::new();
    };
    serde_json::from_str::<Value>(&raw)
        .ok()
        .and_then(|v| v.get("responses").and_then(Value::as_object).cloned())
        .unwrap_or_default()
}

pub async fn load_assessment_interviews(db: &DbHandle) -> Map<String, Value> {
    if !db.is_configured() {
        return Map::new();
    }
    let scope_key = db.cache_scope_key();
    let cache = ASSESSMENT_INTERVIEWS_CACHE.get_or_init(|| RwLock::new(None));
    if let Ok(guard) = cache.read() {
        if let Some((cached_scope, ts, map)) = guard.as_ref() {
            if *cached_scope == scope_key
                && ts.elapsed().as_secs() < ASSESSMENT_INTERVIEWS_CACHE_TTL_SECS
            {
                return map.clone();
            }
        }
    }
    let fresh = load_assessment_interviews_fresh(db).await;
    if let Ok(mut w) = cache.write() {
        *w = Some((scope_key, Instant::now(), fresh.clone()));
    }
    fresh
}

pub(super) static ASSESSMENT_INTERVIEWS_WRITE_LOCK: OnceLock<tokio::sync::Mutex<()>> =
    OnceLock::new();

pub(super) fn assessment_interviews_write_lock() -> &'static tokio::sync::Mutex<()> {
    ASSESSMENT_INTERVIEWS_WRITE_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

pub(super) fn is_valid_assessment_control_id(cid: &str) -> bool {
    !cid.is_empty()
        && cid.len() <= 64
        && cid
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_' | '.'))
}

pub(super) fn catalog_contains_control_id(canon_key: &str, cid_norm: &str) -> bool {
    csa_assessment_catalogs()
        .get(canon_key)
        .and_then(|doc| doc.get("controls"))
        .and_then(Value::as_array)
        .is_some_and(|ctrls| {
            ctrls.iter().any(|c| {
                c.get("control_id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| id.trim().eq_ignore_ascii_case(cid_norm))
            })
        })
}

pub fn is_unified_interview_scope_key(raw: &str) -> Option<&'static str> {
    if let Some(csa) = is_csa_assessment_key(raw) {
        return Some(csa);
    }
    let norm = raw.trim().to_ascii_lowercase();
    let stripped = norm.strip_prefix("fw-").unwrap_or(&norm);
    match stripped {
        "mcsb" => Some("mcsb"),
        "caf" => Some("caf"),
        "wara" => Some("wara"),
        "waf" | "best-practice" | "best_practice" => Some("waf"),
        "msrc" | "cve" | "sec-cve" => Some("msrc"),
        "unknown-vuln" | "sec-unknown" | "zero-day" => Some("unknown-vuln"),
        "rule" | "rules" => Some("rule"),
        _ => None,
    }
}

pub(super) const MAX_ASSESSMENT_INTERVIEWS: usize = 2048;

pub(super) fn sanitize_optional_evidence_ref(raw: &str) -> Result<String, (u16, Value)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.len() > 300 || trimmed.chars().any(char::is_control) || trimmed.contains("..") {
        return Err((
            400,
            json!({ "code": "invalid_evidence_ref", "message": "Evidence reference must be a valid https:// URL or internal path (/)." }),
        ));
    }
    let low = trimmed.to_ascii_lowercase();
    let is_safe =
        low.starts_with("https://") || (trimmed.starts_with('/') && !trimmed.starts_with("//"));
    if !is_safe {
        return Err((
            400,
            json!({ "code": "invalid_evidence_ref", "message": "Evidence reference allows only https:// URLs or internal paths (/)." }),
        ));
    }
    Ok(trimmed.to_string())
}

#[allow(clippy::too_many_arguments)]
pub async fn save_assessment_interview(
    db: &DbHandle,
    assessment_key: &str,
    control_id: &str,
    selected_choices: &[String],
    note: &str,
    evidence_ref: &str,
    responder: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let Some(canon_key) = is_unified_interview_scope_key(assessment_key) else {
        return Err((
            400,
            json!({ "code": "invalid_assessment", "message": "Unsupported assessment framework." }),
        ));
    };
    let cid = control_id.trim();
    if !is_valid_assessment_control_id(cid) {
        return Err((
            400,
            json!({ "code": "invalid_control_id", "message": "Valid control ID format is required." }),
        ));
    }
    let cid_norm = cid.to_ascii_uppercase();
    if is_csa_assessment_key(canon_key).is_some()
        && !catalog_contains_control_id(canon_key, &cid_norm)
    {
        return Err((
            400,
            json!({ "code": "unknown_control_id", "message": "Control ID does not exist in the selected assessment catalog." }),
        ));
    }
    let clean_evidence_ref = sanitize_optional_evidence_ref(evidence_ref)?;
    if !db.is_configured() {
        return Err((
            503,
            json!({ "code": "postgres_unconfigured", "message": "PostgreSQL ledger is not configured." }),
        ));
    }
    if !db.mutations_allowed() {
        return Err((
            403,
            json!({ "code": "db_writes_disabled", "message": "Cannot save interview responses in read-only mode." }),
        ));
    }
    let _write_guard = assessment_interviews_write_lock().lock().await;
    let mut responses = load_assessment_interviews_fresh(db).await;
    let entry_key = format!("{canon_key}:{cid_norm}");
    if !responses.contains_key(&entry_key) && responses.len() >= MAX_ASSESSMENT_INTERVIEWS {
        return Err((
            400,
            json!({ "code": "interview_limit_reached", "message": "Interview ledger maximum capacity (2,048 entries) reached." }),
        ));
    }
    let now_iso = format_utc_now_iso();
    let clean_choices: Vec<String> = selected_choices
        .iter()
        .map(|s| utf8_truncate(s.trim(), 96))
        .filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
        .take(24)
        .collect();
    let record = json!({
        "assessment_key": canon_key,
        "control_id": cid_norm,
        "selected_choices": clean_choices,
        "note": utf8_truncate(note.trim(), 1200),
        "evidence_ref": clean_evidence_ref,
        "responder": utf8_truncate(responder.trim(), 96),
        "source": "operator-interview",
        "execution_authority": false,
        "updated_at": now_iso
    });
    responses.insert(entry_key.clone(), record.clone());
    let total_count = responses.len();
    let doc = json!({
        "schema_version": "1.0.0",
        "updated_at": now_iso,
        "response_count": total_count,
        "responses": responses
    });
    db.execute_audited_kv_mutation(
        ASSESSMENT_INTERVIEWS_KV_KEY,
        &doc.to_string(),
        responder,
        "governance.assessment.interview.save",
        idempotency_key,
    )
    .await
    .map_err(|_err| {
        (
            500,
            json!({ "code": "interview_persist_failed", "message": "Failed to save interview response to the ledger. Please retry shortly." }),
        )
    })?;
    invalidate_assessment_interviews_cache();
    Ok(json!({
        "persisted": true,
        "entry_key": entry_key,
        "actor": utf8_truncate(responder.trim(), 96),
        "satisfaction": interview_satisfaction(canon_key, &record),
        "response": record,
        "total_responses": total_count,
        "total_response_count": total_count
    }))
}

/// What a saved answer says about the control. Several checked answers read as the least favourable
/// one. An answer no rule can judge stays `unknown`: the maturity assessments describe practices
/// without saying which of them are enough, and a note alone states no result.
pub(super) fn interview_satisfaction(assessment_key: &str, interview: &Value) -> &'static str {
    // Ordered from the least to the most favourable answer.
    let verdicts: &[(&str, &'static str)] = match assessment_key {
        "msrc" => &[
            ("remediation_scheduled", "unverified"),
            ("mitigation_applied", "mitigated"),
            ("patched_verified", "satisfied"),
            ("not_affected_component", "not_applicable"),
        ],
        "mcsb" | "caf" | "wara" | "waf" => &[
            ("planned_remediation", "violated"),
            ("partial_with_mitigation", "mitigated"),
            ("implemented_verified", "satisfied"),
            ("not_applicable_scope", "not_applicable"),
        ],
        _ => &[],
    };
    let chosen = |code: &str| {
        interview
            .get("selected_choices")
            .and_then(Value::as_array)
            .is_some_and(|choices| choices.iter().any(|c| c.as_str() == Some(code)))
    };
    verdicts
        .iter()
        .find(|(code, _)| chosen(code))
        .map_or("unknown", |(_, verdict)| verdict)
}

pub(super) fn format_utc_now_iso() -> String {
    crate::repos::advisor::now_iso()
}

/// A stored time as ISO 8601. Older records hold `unix:<seconds>`, which no screen can read.
pub(super) fn stored_time_iso(stored: &str) -> String {
    match stored.strip_prefix("unix:").and_then(|secs| secs.parse().ok()) {
        Some(secs) => crate::repos::advisor::epoch_iso(secs),
        None => stored.to_owned(),
    }
}

#[cfg(test)]
mod stored_time_tests {
    use super::{format_utc_now_iso, stored_time_iso};

    #[test]
    fn a_stored_time_can_be_read_as_a_date() {
        assert_eq!(stored_time_iso("unix:1798713224"), "2026-12-31T10:33:44Z");
        assert_eq!(stored_time_iso("2026-12-31T10:33:44Z"), "2026-12-31T10:33:44Z");
        assert_eq!(stored_time_iso(""), "");
        let now = format_utc_now_iso();
        assert!(now.starts_with("20") && now.ends_with('Z'), "{now}");
    }
}

pub async fn fetch_csa_assessment(
    db: &DbHandle,
    fw_key: &str,
    search: Option<&str>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Value {
    let Some(canon_key) = is_csa_assessment_key(fw_key) else {
        return json!({
            "measurement_status": "not-measured",
            "reason": "unsupported_csa_assessment"
        });
    };
    let Some(cat_doc) = csa_assessment_catalogs().get(canon_key) else {
        return json!({
            "measurement_status": "not-measured",
            "reason": "csa_catalog_unavailable"
        });
    };

    let lim = clamp_limit(limit, 120, 500);
    let off = offset.unwrap_or(0).min(10_000);
    let q_low = clean_opt(search).map(|s| s.to_ascii_lowercase());

    let (interviews, observed_types, baseline_outcomes, shield_outcomes, onto_index) = if db
        .is_configured()
    {
        let (iv, bo, so, oi) = tokio::join!(
            load_assessment_interviews(db),
            load_baseline_outcomes(db),
            load_subscription_shield_live_outcomes(db),
            load_governance_ontology_index(db),
        );
        let types: HashSet<String> = oi
            .resources
            .iter()
            .map(|r| r.resource_type_low.clone())
            .filter(|s| !s.is_empty())
            .collect();
        (iv, types, bo, so, oi)
    } else {
        (
            Map::new(),
            HashSet::new(),
            Arc::new(HashMap::new()),
            HashMap::new(),
            Arc::new(GovernanceOntologyIndex::default()),
        )
    };

    let raw_controls = cat_doc
        .get("controls")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut automated_cnt = 0usize;
    let mut semi_cnt = 0usize;
    let mut manual_cnt = 0usize;
    let mut interviewed_cnt = 0usize;
    let mut auto_verified_cnt = 0usize;
    let mut interview_req_cnt = 0usize;
    let mut in_scope_cnt = 0usize;
    let mut not_in_scope_cnt = 0usize;

    let mut enriched = Vec::with_capacity(raw_controls.len());
    for ctrl in &raw_controls {
        let control_id = ctrl.get("control_id").and_then(Value::as_str).unwrap_or("");
        let code = ctrl
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or(control_id);
        let title_en = ctrl.get("title").and_then(Value::as_str).unwrap_or("");
        let title_ko = ctrl
            .get("title_ko")
            .and_then(Value::as_str)
            .unwrap_or(title_en);
        let area_en = ctrl
            .get("area")
            .and_then(Value::as_str)
            .unwrap_or("General");
        let area_ko = ctrl
            .get("area_ko")
            .and_then(Value::as_str)
            .unwrap_or(area_en);
        let tier = ctrl
            .get("automation_tier")
            .and_then(Value::as_str)
            .unwrap_or("manual_evidence");
        let severity = ctrl
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("medium");
        let owner_slot = ctrl
            .get("owner_slot")
            .and_then(Value::as_str)
            .unwrap_or("governance-owner");
        let cadence_days = ctrl
            .get("cadence_days")
            .and_then(Value::as_u64)
            .unwrap_or(90);
        let q_type = ctrl
            .get("question_type")
            .and_then(Value::as_str)
            .unwrap_or("multiSelect");
        let source_url = ctrl.get("source_url").and_then(Value::as_str).unwrap_or("");
        let interview_guide_ko = ctrl
            .get("interview_guide_ko")
            .and_then(Value::as_str)
            .unwrap_or("");
        let azure_service = ctrl
            .get("azure_service")
            .and_then(Value::as_str)
            .unwrap_or("");
        let choices = ctrl.get("choices").cloned().unwrap_or_else(|| json!([]));
        let crosswalk: Vec<String> = ctrl
            .get("crosswalk")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();

        match tier {
            "automated" => automated_cnt += 1,
            "semi_automated" => semi_cnt += 1,
            _ => manual_cnt += 1,
        }

        // Go-Live / CSA service scoping against live ontology_resource via canonical buckets
        let svc_types: Vec<String> = ctrl
            .get("azure_service_types")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.to_ascii_lowercase())
                    .collect()
            })
            .unwrap_or_default();
        let in_scope: Option<bool> =
            framework_live_evaluator::service_types_match_inventory(&svc_types, &onto_index);
        if in_scope == Some(false) {
            not_in_scope_cnt += 1;
        } else {
            in_scope_cnt += 1;
        }

        // Aggregate live auto-prefill outcomes from crosswalked shield/baseline rules + live ARM properties
        let mut auto_violated = 0i64;
        let mut auto_compliant = 0i64;
        let mut auto_abstained = 0i64;
        let mut auto_evaluated = false;
        let mut v_refs: Vec<String> = Vec::new();
        let mut c_refs: Vec<String> = Vec::new();
        let mut a_refs: Vec<String> = Vec::new();
        let mut last_ts_secs: u64 = 0;
        let mut eval_agent = "fdai.pantheon.forseti";
        let mut live_eval_reason_ko: Option<String> = None;
        for cw in &crosswalk {
            if let Some(o) = baseline_outcomes.get(cw) {
                auto_evaluated = true;
                auto_violated += o.violated;
                auto_compliant += o.compliant;
                auto_abstained += o.abstained;
                v_refs.extend(o.sample_violated.iter().cloned());
                c_refs.extend(o.sample_compliant.iter().cloned());
                a_refs.extend(o.sample_abstained.iter().cloned());
                last_ts_secs = last_ts_secs.max(o.last_updated_secs);
            }
            if let Some(sr) = find_subscription_shield_rule(cw) {
                if let Some(so) = shield_outcomes.get(&sr.signature_id) {
                    if so.evaluated {
                        auto_evaluated = true;
                        auto_violated += i64::try_from(so.violated).unwrap_or(0);
                        auto_compliant += i64::try_from(so.compliant).unwrap_or(0);
                        auto_abstained += i64::try_from(so.abstained).unwrap_or(0);
                        v_refs.extend(so.sample_violated_resources.iter().cloned());
                        last_ts_secs = last_ts_secs.max((so.observed_at_ms.max(0) as u64) / 1000);
                    }
                }
            }
        }
        if !auto_evaluated && in_scope != Some(false) {
            let live_ctx = framework_live_evaluator::LiveEvalContext {
                framework_key: canon_key,
                control_id,
                title: title_en,
                area: area_en,
                onto_index: &onto_index,
                baseline_outcomes: &baseline_outcomes,
                shield_outcomes: &shield_outcomes,
            };
            if let Some(ev) = framework_live_evaluator::evaluate_framework_control_live(&live_ctx) {
                auto_evaluated = true;
                auto_violated += ev.violated;
                auto_compliant += ev.compliant;
                auto_abstained += ev.abstained;
                v_refs.extend(ev.sample_violated);
                c_refs.extend(ev.sample_compliant);
                a_refs.extend(ev.sample_abstained);
                eval_agent = ev.observed_by_agent;
                live_eval_reason_ko = Some(ev.summary_reason_ko);
            }
        }
        let mut obs_hints = svc_types.clone();
        if obs_hints.is_empty() {
            obs_hints = framework_live_evaluator::extract_canonical_resource_hints(
                &crosswalk,
                area_en,
                title_en,
                azure_service,
            );
        }
        let is_org_control = framework_live_evaluator::is_pure_organizational_control(
            canon_key,
            control_id,
            title_en,
            area_en,
            tier,
            &obs_hints,
        );
        let force_unobs = if (is_org_control || tier == "manual_evidence") && !auto_evaluated {
            Some("조직·절차 기반 수동 통제로 자동 관측이 불가합니다.")
        } else {
            None
        };
        let mut obs_ev = build_observation_evidence_json(
            &onto_index,
            &obs_hints,
            auto_evaluated,
            &v_refs,
            &c_refs,
            &a_refs,
            auto_violated,
            auto_compliant,
            auto_abstained,
            eval_agent,
            last_ts_secs,
            15,
            force_unobs,
        );
        if let (Some(reason), Some(obj)) = (live_eval_reason_ko, obs_ev.as_object_mut()) {
            obj.insert("live_eval_reason_ko".to_string(), Value::String(reason));
        }

        let iv_key = format!("{canon_key}:{}", control_id.to_ascii_uppercase());
        let interview = interviews
            .get(&iv_key)
            .or_else(|| interviews.get(&format!("{canon_key}:{control_id}")))
            .cloned();

        if interview.is_some() {
            interviewed_cnt += 1;
        }
        // What was measured decides before what somebody answered.
        let (assessment_state, satisfaction) = if in_scope == Some(false) {
            ("not_in_scope", "not_applicable")
        } else if auto_evaluated && auto_violated > 0 {
            auto_verified_cnt += 1;
            ("auto_violated", "violated")
        } else if auto_evaluated && auto_compliant > 0 {
            auto_verified_cnt += 1;
            ("auto_compliant", "satisfied")
        } else if let Some(iv) = &interview {
            ("operator_interviewed", interview_satisfaction(canon_key, iv))
        } else if is_org_control || tier == "manual_evidence" {
            interview_req_cnt += 1;
            ("interview_required", "unknown")
        } else {
            interview_req_cnt += 1;
            ("awaiting_evidence", "unknown")
        };

        let obs_tier = obs_ev
            .get("observability_tier")
            .and_then(Value::as_str)
            .unwrap_or("unobservable_manual");
        let matched_total = obs_ev
            .pointer("/summary/matched_total")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        let needs_interview = is_high_or_critical_severity(severity)
            && matches!(assessment_state, "interview_required" | "awaiting_evidence")
            && in_scope != Some(false);
        let interview_request = if needs_interview || interview.is_some() {
            json!({
                "request_id": iv_key,
                "domain_kind": "framework",
                "assessment_key": canon_key,
                "control_id": control_id,
                "severity": severity,
                "status": if interview.is_some() { "answered" } else { "open" },
                "reason_unobservable_ko": framework_live_evaluator::build_unobservable_reason_ko(
                    is_org_control,
                    obs_tier,
                    matched_total,
                ),
                "question_ko": interview_guide_ko,
                "cadence_days": cadence_days,
                "execution_authority": false
            })
        } else {
            Value::Null
        };

        if let Some(q) = &q_low {
            let hay = format!(
                "{control_id} {code} {title_ko} {title_en} {area_ko} {area_en} {azure_service}"
            )
            .to_ascii_lowercase();
            if !hay.contains(q.as_str()) {
                continue;
            }
        }

        enriched.push(json!({
            "control_id": control_id,
            "id": control_id,
            "code": code,
            "framework": canon_key,
            "title": title_en,
            "title_ko": title_ko,
            "area": area_en,
            "area_ko": area_ko,
            "severity": severity,
            "question_type": q_type,
            "automation_tier": tier,
            "assessment_state": assessment_state,
            "satisfaction": satisfaction,
            "owner_slot": owner_slot,
            "cadence_days": cadence_days,
            "azure_service": azure_service,
            "in_scope": in_scope,
            "rationale": title_en,
            "rationale_ko": interview_guide_ko,
            "source_url": source_url,
            "crosswalk": crosswalk,
            "rule_ids": crosswalk,
            "choices": choices,
            "interview": interview,
            "interview_request": interview_request,
            "observation_evidence": obs_ev,
            "auto_prefill": {
                "evaluated": auto_evaluated,
                "violated": auto_violated,
                "compliant": auto_compliant
            },
            "enablement": { "mode": if tier == "automated" { "enforce" } else { "shadow" } }
        }));
    }

    let filtered_total = enriched.len();
    let page: Vec<Value> = enriched.into_iter().skip(off).take(lim).collect();
    let mut counts = csa_assessment_counts();
    counts.insert("total_csa".to_string(), Value::from(raw_controls.len()));

    json!({
        "measurement_status": "measured",
        "source": if db.is_configured() { "postgres-direct+official-catalog" } else { "official-catalog" },
        "framework": canon_key,
        "active_framework": canon_key,
        "is_csa_assessment": true,
        "title_ko": cat_doc.get("title_ko").cloned().unwrap_or_else(|| json!(canon_key)),
        "title_en": cat_doc.get("title_en").cloned().unwrap_or_else(|| json!(canon_key)),
        "description_ko": cat_doc.get("description_ko").cloned().unwrap_or_else(|| json!("")),
        "duration_label": cat_doc.get("duration_label").cloned().unwrap_or_else(|| json!("")),
        "framework_version": cat_doc.get("source_version").cloned().unwrap_or_else(|| json!("")),
        "source_digest": cat_doc.get("source_digest").cloned().unwrap_or_else(|| json!("")),
        "evaluation_source": "official-ms-assessments+live-prefill",
        "counts": counts,
        "csa_summary": {
            "total": raw_controls.len(),
            "filtered_total": filtered_total,
            "automated": automated_cnt,
            "semi_automated": semi_cnt,
            "manual_evidence": manual_cnt,
            "interviewed": interviewed_cnt,
            "auto_verified": auto_verified_cnt,
            "interview_required": interview_req_cnt,
            "in_scope_count": in_scope_cnt,
            "not_in_scope_count": not_in_scope_cnt,
            "observed_ontology_types": observed_types.len()
        },
        "total_frameworks_controls": raw_controls.len(),
        "controls": page
    })
}

#[derive(Clone)]
struct CachedFrameworkCounts {
    mcsb_cnt: i64,
    caf_cnt: i64,
    wara_cnt: i64,
    waf_cnt: i64,
    versions: Map<String, Value>,
    eval_sources: Map<String, Value>,
}

const FRAMEWORK_COUNTS_CACHE_TTL_SECS: u64 = 30;
static FRAMEWORK_COUNTS_CACHE: OnceLock<RwLock<Option<(u64, Instant, CachedFrameworkCounts)>>> =
    OnceLock::new();

async fn load_framework_counts_cached(db: &DbHandle) -> Result<CachedFrameworkCounts, String> {
    let scope_key = db.cache_scope_key();
    let cache = FRAMEWORK_COUNTS_CACHE.get_or_init(|| RwLock::new(None));
    if let Ok(guard) = cache.read() {
        if let Some((cached_scope, ts, data)) = guard.as_ref() {
            if *cached_scope == scope_key && ts.elapsed().as_secs() < FRAMEWORK_COUNTS_CACHE_TTL_SECS
            {
                return Ok(data.clone());
            }
        }
    }
    let counts_sql = "SELECT key, \
        COALESCE(jsonb_array_length(value->'controls'), 0), \
        COALESCE(value->>'framework_version', value->>'source_revision', ''), \
        COALESCE(value->>'evaluation_source', '') \
        FROM state_kv \
        WHERE key IN ( \
            'operator-projection:workflow:mcsb-assessment.list', \
            'operator-projection:workflow:caf.list', \
            'operator-projection:workflow:wara.list', \
            'operator-projection:workflow:best-practice.list' \
        )";
    let cq = db.query_single_readonly(counts_sql).await?;
    let mut mcsb_cnt: i64 = 0;
    let mut caf_cnt: i64 = 0;
    let mut wara_cnt: i64 = 0;
    let mut waf_cnt: i64 = 0;
    let mut versions = Map::new();
    let mut eval_sources = Map::new();
    for row in &cq.rows {
        let k = cell_str(row, 0);
        let cnt = cell_i64(row, 1).unwrap_or(0);
        let ver = cell_str(row, 2);
        let esrc = cell_str(row, 3);
        let fw_name = match k.as_str() {
            "operator-projection:workflow:mcsb-assessment.list" => {
                mcsb_cnt = cnt;
                "mcsb"
            }
            "operator-projection:workflow:caf.list" => {
                caf_cnt = cnt;
                "caf"
            }
            "operator-projection:workflow:wara.list" => {
                wara_cnt = cnt;
                "wara"
            }
            "operator-projection:workflow:best-practice.list" => {
                waf_cnt = cnt;
                "waf"
            }
            _ => continue,
        };
        versions.insert(fw_name.to_string(), Value::String(ver));
        eval_sources.insert(fw_name.to_string(), Value::String(esrc));
    }
    let fresh = CachedFrameworkCounts {
        mcsb_cnt,
        caf_cnt,
        wara_cnt,
        waf_cnt,
        versions,
        eval_sources,
    };
    if let Ok(mut w) = cache.write() {
        *w = Some((scope_key, Instant::now(), fresh.clone()));
    }
    Ok(fresh)
}

pub async fn warm_framework_summary_shared_caches(db: &DbHandle) {
    if !db.is_configured() {
        return;
    }
    let _ = tokio::join!(
        load_framework_counts_cached(db),
        load_rule_catalog_snapshot(db),
        load_governance_ontology_index(db),
        load_baseline_outcomes(db),
        load_subscription_shield_live_outcomes(db),
        load_assessment_interviews(db),
        load_effective_cve_catalog_async(db),
        fetch_msrc_projection_and_runtime_cves_with_ops_sec(db),
    );
}

pub async fn fetch_frameworks(
    db: &DbHandle,
    framework: Option<&str>,
    search: Option<&str>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Value {
    let selected = match clean_opt(framework).map(str::to_ascii_lowercase).as_deref() {
        Some("mcsb") | Some("fw-mcsb") => "mcsb",
        Some("caf") | Some("fw-caf") => "caf",
        Some("wara") | Some("fw-wara") => "wara",
        Some("waf") | Some("best-practice") | Some("best_practice") | Some("fw-waf") => "waf",
        Some("msrc") | Some("fw-msrc") => "msrc",
        _ => "all",
    };
    let lim = clamp_limit(limit, 120, 500);
    let off = offset.unwrap_or(0).min(100_000);

    let target_fw = if selected == "all" { "mcsb" } else { selected };
    let target_key = match target_fw {
        "mcsb" => Some("operator-projection:workflow:mcsb-assessment.list"),
        "caf" => Some("operator-projection:workflow:caf.list"),
        "wara" => Some("operator-projection:workflow:wara.list"),
        "waf" => Some("operator-projection:workflow:best-practice.list"),
        _ => None,
    };

    let (
        counts_res,
        rule_snap_res,
        controls_res,
        onto_index,
        baseline_outcomes,
        shield_outcomes,
        interviews,
        effective_msrc,
        msrc_rt_bundle,
    ) = if let Some(kv_key) = target_key {
        let (a, b, c, oi, bo, so, iv, em, mr) = tokio::join!(
            load_framework_counts_cached(db),
            load_rule_catalog_snapshot(db),
            load_framework_controls_cached(db, kv_key),
            load_governance_ontology_index(db),
            load_baseline_outcomes(db),
            load_subscription_shield_live_outcomes(db),
            load_assessment_interviews(db),
            load_effective_cve_catalog_async(db),
            fetch_msrc_projection_and_runtime_cves_with_ops_sec(db),
        );
        (a, b, Some(c), oi, bo, so, iv, em, mr)
    } else {
        let (a, b, oi, bo, so, iv, em, mr) = tokio::join!(
            load_framework_counts_cached(db),
            load_rule_catalog_snapshot(db),
            load_governance_ontology_index(db),
            load_baseline_outcomes(db),
            load_subscription_shield_live_outcomes(db),
            load_assessment_interviews(db),
            load_effective_cve_catalog_async(db),
            fetch_msrc_projection_and_runtime_cves_with_ops_sec(db),
        );
        (a, b, None, oi, bo, so, iv, em, mr)
    };

    let Ok(cached_counts) = counts_res else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/frameworks",
            "postgres_unreachable",
        );
    };

    let mcsb_cnt = cached_counts.mcsb_cnt;
    let caf_cnt = cached_counts.caf_cnt;
    let wara_cnt = cached_counts.wara_cnt;
    let waf_cnt = cached_counts.waf_cnt;
    let mut versions = cached_counts.versions;
    let mut eval_sources = cached_counts.eval_sources;

    let (rule_list_msrc_cnt, security_rule_cnt) = rule_snap_res
        .ok()
        .map(|s| (s.details_msrc_cnt, s.details_security_cnt))
        .unwrap_or((0, 0));

    let msrc_catalog = &effective_msrc.catalog;
    let (msrc_proj_cnt, runtime_cves_arc, _rt_db_ok, ops_sec) = msrc_rt_bundle;
    let runtime_cves = (*runtime_cves_arc).clone();
    let catalog_cve_cnt = msrc_catalog.cves.len() as i64;
    let msrc_urgent_cnt = msrc_catalog
        .cves
        .iter()
        .filter(|c| is_urgent_msrc_advisory(c, &runtime_cves))
        .count() as i64;
    let msrc_runtime_matched_early = msrc_catalog
        .cves
        .iter()
        .filter(|c| runtime_cves.contains(&c.cve_id))
        .count() as i64;
    let runtime_extra_est = (runtime_cves.len() as i64).saturating_sub(msrc_runtime_matched_early);
    let mut msrc_cnt = if msrc_urgent_cnt > 0 || runtime_extra_est > 0 {
        msrc_urgent_cnt + runtime_extra_est
    } else {
        msrc_proj_cnt.max(rule_list_msrc_cnt)
    };
    let msrc_eval_source = if msrc_proj_cnt > 0 {
        "msrc-csaf-shadow-assessment"
    } else if catalog_cve_cnt > 0 {
        "repository-catalog"
    } else {
        "state_kv"
    };
    versions.insert(
        "msrc".to_string(),
        Value::String(msrc_catalog.source_revision.clone()),
    );
    eval_sources.insert(
        "msrc".to_string(),
        Value::String(msrc_eval_source.to_string()),
    );

    let mut controls: Vec<Value> = Vec::new();
    let mut fw_open_high_interviews = 0usize;
    let mut fw_answered_interviews = 0usize;
    let mut fw_auto_observed_cnt = 0usize;
    let mut fw_not_in_scope_cnt = 0usize;
    let mut msrc_runtime_violated_cnt = 0usize;
    let mut msrc_extra_runtime_cnt = 0usize;
    let mut runtime_cves = runtime_cves;

    if target_fw == "msrc" {
        let msrc_page = build_msrc_framework_controls_page(
            msrc_catalog,
            &ops_sec,
            &onto_index,
            &interviews,
            &mut runtime_cves,
            search,
            lim,
            off,
        );
        msrc_extra_runtime_cnt = msrc_page.extra_runtime_count;
        msrc_runtime_violated_cnt = msrc_page.runtime_violated_in_page;
        fw_auto_observed_cnt = msrc_page.auto_observed_count;
        fw_not_in_scope_cnt = msrc_page.not_in_scope_count;
        fw_answered_interviews = msrc_page.answered_interviews;
        fw_open_high_interviews = msrc_page.open_high_interviews;
        controls = msrc_page.controls;
        if search.is_none() {
            let refreshed_urgent = msrc_catalog
                .cves
                .iter()
                .filter(|c| is_urgent_msrc_advisory(c, &runtime_cves))
                .count() as i64;
            msrc_cnt = (refreshed_urgent + msrc_extra_runtime_cnt as i64)
                .max(msrc_proj_cnt.max(rule_list_msrc_cnt));
        }
    } else if let Some(Ok(fw_cache)) = controls_res {
        let search_low = clean_opt_bounded(search).map(|q| q.to_lowercase());
        for item in fw_cache
            .controls
            .iter()
            .filter(|c| {
                search_low
                    .as_deref()
                    .is_none_or(|q| c.search_blob_lower.contains(q))
            })
            .skip(off)
            .take(lim)
        {
            let control_id = item.control_id.clone();
            let raw_id = item.raw_id.clone();
            let title = item.title.clone();
            let area = item.area.clone();
            let severity = item.severity.clone();
            let rationale = item.rationale.clone();
            let source_url = item.source_url.clone();
            let owner_slot = item.owner_slot.clone();
            let satisfaction = item.satisfaction.clone();
            let enablement = item.enablement.clone();
            let crosswalk = item.crosswalk.clone();
            let rule_ids_val = item.rule_ids_val.clone();

            let mut linked_rules: Vec<String> = rule_ids_val
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            if linked_rules.is_empty() {
                if let Some(cw_arr) = crosswalk.as_array() {
                    for cw in cw_arr {
                        if let Some(tref) = cw.get("target_ref").and_then(Value::as_str) {
                            linked_rules.push(tref.to_string());
                        }
                    }
                }
            }
            let area_ko = framework_domain_label_ko(&area);
            let title_ko = crate::repos::framework_i18n::framework_control_title_ko(
                target_fw,
                &control_id,
                &title,
            );
            let rationale_ko = crate::repos::framework_i18n::framework_control_rationale_ko(
                target_fw,
                &control_id,
                &title_ko,
                &area_ko,
                &rationale,
            );
            let mut auto_violated = 0i64;
            let mut auto_compliant = 0i64;
            let mut auto_abstained = 0i64;
            let mut auto_evaluated = false;
            let mut v_refs: Vec<String> = Vec::new();
            let mut c_refs: Vec<String> = Vec::new();
            let mut a_refs: Vec<String> = Vec::new();
            let mut last_ts_secs: u64 = 0;
            for rid in &linked_rules {
                if let Some(o) = baseline_outcomes.get(rid) {
                    auto_evaluated = true;
                    auto_violated += o.violated;
                    auto_compliant += o.compliant;
                    auto_abstained += o.abstained;
                    v_refs.extend(o.sample_violated.iter().cloned());
                    c_refs.extend(o.sample_compliant.iter().cloned());
                    a_refs.extend(o.sample_abstained.iter().cloned());
                    last_ts_secs = last_ts_secs.max(o.last_updated_secs);
                }
                if let Some(sr) = find_subscription_shield_rule(rid) {
                    if let Some(so) = shield_outcomes.get(&sr.signature_id) {
                        if so.evaluated {
                            auto_evaluated = true;
                            auto_violated += i64::try_from(so.violated).unwrap_or(0);
                            auto_compliant += i64::try_from(so.compliant).unwrap_or(0);
                            auto_abstained += i64::try_from(so.abstained).unwrap_or(0);
                            v_refs.extend(so.sample_violated_resources.iter().cloned());
                            last_ts_secs =
                                last_ts_secs.max((so.observed_at_ms.max(0) as u64) / 1000);
                        }
                    }
                }
            }
            let mut eval_agent = if target_fw == "mcsb" {
                "fdai.pantheon.forseti"
            } else {
                "fdai.pantheon.forseti"
            };
            let mut live_eval_reason_ko: Option<String> = None;
            if !auto_evaluated {
                let live_ctx = framework_live_evaluator::LiveEvalContext {
                    framework_key: target_fw,
                    control_id: &control_id,
                    title: &title,
                    area: &area,
                    onto_index: &onto_index,
                    baseline_outcomes: &baseline_outcomes,
                    shield_outcomes: &shield_outcomes,
                };
                if let Some(ev) = framework_live_evaluator::evaluate_framework_control_live(&live_ctx) {
                    auto_evaluated = true;
                    auto_violated += ev.violated;
                    auto_compliant += ev.compliant;
                    auto_abstained += ev.abstained;
                    v_refs.extend(ev.sample_violated);
                    c_refs.extend(ev.sample_compliant);
                    a_refs.extend(ev.sample_abstained);
                    eval_agent = ev.observed_by_agent;
                    live_eval_reason_ko = Some(ev.summary_reason_ko);
                }
            }
            let type_hints = extract_hints_from_rule_ids_and_text(&linked_rules, &area, &title);
            let is_org_control = framework_live_evaluator::is_pure_organizational_control(
                target_fw,
                &control_id,
                &title,
                &area,
                if auto_evaluated { "automated" } else { "manual_evidence" },
                &type_hints,
            );
            let force_unobs = if !auto_evaluated && (is_org_control || (linked_rules.is_empty() && type_hints.is_empty())) {
                Some("조직·절차 기반 수동 통제로 자동 관측이 불가합니다.")
            } else {
                None
            };
            let mut obs_ev = build_observation_evidence_json(
                &onto_index,
                &type_hints,
                auto_evaluated,
                &v_refs,
                &c_refs,
                &a_refs,
                auto_violated,
                auto_compliant,
                auto_abstained,
                eval_agent,
                last_ts_secs,
                15,
                force_unobs,
            );
            if let (Some(reason), Some(obj)) = (live_eval_reason_ko, obs_ev.as_object_mut()) {
                obj.insert("live_eval_reason_ko".to_string(), Value::String(reason));
            }
            let obs_tier = obs_ev
                .get("observability_tier")
                .and_then(Value::as_str)
                .unwrap_or("unobservable_manual");
            let matched_total = obs_ev
                .pointer("/summary/matched_total")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            let iv_key = format!("{target_fw}:{}", control_id.to_ascii_uppercase());
            let interview = interviews
                .get(&iv_key)
                .or_else(|| interviews.get(&format!("{target_fw}:{control_id}")))
                .cloned();
            let high_impact = is_high_or_critical_severity(&severity);
            // Null says that the source of this control gives no severity.
            let given_severity = Some(severity).filter(|text| !text.is_empty());
            if obs_tier == "auto_observed" {
                fw_auto_observed_cnt += 1;
            } else if obs_tier == "not_in_scope" {
                fw_not_in_scope_cnt += 1;
            }
            if interview.is_some() {
                fw_answered_interviews += 1;
            }
            let needs_high_interview = !auto_evaluated
                && (high_impact || is_org_control)
                && matches!(obs_tier, "partially_observed" | "unobservable_manual")
                && interview.is_none();
            if needs_high_interview {
                fw_open_high_interviews += 1;
            }
            let effective_state = if auto_evaluated && auto_violated > 0 {
                "auto_violated"
            } else if auto_evaluated && auto_compliant > 0 {
                "auto_compliant"
            } else if obs_tier == "not_in_scope" {
                "not_in_scope"
            } else if interview.is_some() {
                "operator_interviewed"
            } else if needs_high_interview {
                "interview_required"
            } else {
                "awaiting_evidence"
            };
            let interview_request = if needs_high_interview || interview.is_some() {
                json!({
                    "request_id": iv_key,
                    "domain_kind": "framework",
                    "assessment_key": target_fw,
                    "control_id": control_id,
                    "severity": given_severity,
                    "status": if interview.is_some() { "answered" } else { "open" },
                    "reason_unobservable_ko": framework_live_evaluator::build_unobservable_reason_ko(
                        is_org_control,
                        obs_tier,
                        matched_total,
                    ),
                    "question_ko": rationale_ko,
                    "choices": standard_framework_interview_choices(),
                    "cadence_days": 90,
                    "execution_authority": false
                })
            } else {
                Value::Null
            };

            controls.push(json!({
                "control_id": control_id,
                "id": raw_id,
                "framework": target_fw,
                "title": title,
                "title_ko": title_ko,
                "area": area,
                "area_ko": area_ko,
                "severity": given_severity,
                "rationale": utf8_truncate(&rationale, 500),
                "rationale_ko": utf8_truncate(&rationale_ko, 500),
                "source_url": source_url,
                "owner_slot": owner_slot,
                "satisfaction": match effective_state {
                    "auto_violated" => "violated",
                    "auto_compliant" => "satisfied",
                    "not_in_scope" => "not_applicable",
                    "operator_interviewed" => interview
                        .as_ref()
                        .map_or("unknown", |iv| interview_satisfaction(target_fw, iv)),
                    _ => satisfaction.as_str(),
                },
                "assessment_state": effective_state,
                "automation_tier": if auto_evaluated { "automated" } else if obs_tier == "partially_observed" { "semi_automated" } else { "manual_evidence" },
                "choices": if needs_high_interview || interview.is_some() { standard_framework_interview_choices() } else { json!([]) },
                "interview": interview,
                "interview_request": interview_request,
                "observation_evidence": obs_ev,
                "auto_prefill": {
                    "evaluated": auto_evaluated,
                    "violated": auto_violated,
                    "compliant": auto_compliant
                },
                "enablement": enablement,
                "crosswalk": crosswalk,
                "rule_ids": linked_rules
            }));
        }
    }

    let fw_version = versions
        .get(target_fw)
        .and_then(Value::as_str)
        .unwrap_or("postgres-projection")
        .to_string();
    let eval_source = eval_sources
        .get(target_fw)
        .and_then(Value::as_str)
        .unwrap_or("state_kv")
        .to_string();

    let runtime_cve_count = runtime_cves.len() as i64;
    let msrc_runtime_matched = msrc_catalog
        .cves
        .iter()
        .filter(|c| runtime_cves.contains(&c.cve_id))
        .count() as i64;
    let msrc_runtime_violated_total = if search.is_none() {
        let extra_total = if target_fw == "msrc" {
            msrc_extra_runtime_cnt
        } else {
            usize::try_from(runtime_cve_count.saturating_sub(msrc_runtime_matched)).unwrap_or(0)
        };
        extra_total + usize::try_from(msrc_runtime_matched).unwrap_or(0)
    } else {
        msrc_runtime_violated_cnt
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "framework": selected,
        "active_framework": target_fw,
        "framework_version": fw_version,
        "evaluation_source": eval_source,
        "counts": {
            "mcsb": mcsb_cnt,
            "caf": caf_cnt,
            "wara": wara_cnt,
            "waf": waf_cnt,
            "msrc": msrc_cnt,
            "casa": csa_assessment_counts().get("casa").and_then(Value::as_u64).unwrap_or(25),
            "alz_review": csa_assessment_counts().get("alz_review").and_then(Value::as_u64).unwrap_or(38),
            "golive": csa_assessment_counts().get("golive").and_then(Value::as_u64).unwrap_or(70),
            "mission_critical": csa_assessment_counts().get("mission_critical").and_then(Value::as_u64).unwrap_or(43),
            "waf_maturity": csa_assessment_counts().get("waf_maturity").and_then(Value::as_u64).unwrap_or(26),
            "finops": csa_assessment_counts().get("finops").and_then(Value::as_u64).unwrap_or(27),
            "devops": csa_assessment_counts().get("devops").and_then(Value::as_u64).unwrap_or(65)
        },
        "msrc_summary": {
            "total_cves": msrc_catalog.cves.len(),
            "total_advisories": msrc_catalog.total_advisories,
            "urgent_advisories_count": msrc_cnt,
            "exploited_count": msrc_catalog.exploited_count,
            "publicly_disclosed_count": msrc_catalog.publicly_disclosed_count,
            "product_mapping_count": msrc_catalog.product_mapping_count,
            "runtime_detected_cves": runtime_cve_count,
            "runtime_msrc_matched": msrc_runtime_matched,
            "runtime_violated_count": msrc_runtime_violated_total,
            "interview_required_count": fw_open_high_interviews,
            "operator_verified_count": fw_answered_interviews,
            "not_in_scope_count": fw_not_in_scope_cnt,
            "source_revision": msrc_catalog.source_revision,
            "evaluation_source": msrc_eval_source
        },
        "msrc_security_rules_linked": security_rule_cnt,
        "total_frameworks_controls": mcsb_cnt + caf_cnt + wara_cnt + waf_cnt + msrc_cnt,
        "interview_queue_summary": {
            "open_high_impact_count": fw_open_high_interviews,
            "answered_count": fw_answered_interviews,
            "auto_observed_count": fw_auto_observed_cnt,
            "not_in_scope_count": fw_not_in_scope_cnt,
            "execution_authority": false
        },
        "limit": lim,
        "offset": off,
        "controls": controls
    })
}

pub(super) fn active_rule_guidance_ko(
    rule_id: &str,
) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    match rule_id {
        "cache.zone-redundant" => Some((
            "캐시 인스턴스가 단일 가용 영역(`count(zones) < 2`)에만 배치되어 영역 장애 시 서비스 중단 위험에 노출됩니다.",
            "`remediate.enable-zone-redundancy` 조치를 통해 캐시 인스턴스를 최소 2개 이상의 가용 영역(`zones` >= 2)에 분산 구성합니다.",
            "단일 가용 영역 장애 발생 시 전체 캐시 증발과 백엔드 데이터베이스 부하 폭주(Stampede)를 방지합니다.",
            "최신 인벤토리 스냅샷에서 `property.cache.zones` 속성을 확인하여 2개 이상의 가용 영역이 활성화되었는지 검증합니다.",
        )),
        "compute.vm-scale-set.zone-redundancy" => Some((
            "가상 머신 확장 집합(VMSS)이 단일 영역에 고정되어 있거나 영역 지정 없이 배포되어 있습니다.",
            "VM 확장 집합을 2개 이상의 가용 영역(`zones` >= 2)에 분산 배치하고 영역 균형 스케일링을 활성화합니다.",
            "특정 가용 영역에 장애가 발생하더라도 수평 확장 컴퓨팅 용량과 부하 분산 트래픽 처리를 중단 없이 유지합니다.",
            "`property.compute.vm-scale-set.zones` 속성에 2개 이상의 영역이 기록되고 T0 평가 결과가 준수(Compliant)인지 확인합니다.",
        )),
        "compute.vm.environment-tag.required" => Some((
            "가상 머신에 `environment` 태그가 누락되어 해당 리소스의 운영 등급과 수명주기 정책 범위를 식별할 수 없습니다.",
            "`remediate.tag-add` 교정 템플릿을 통해 표준화된 `environment` 태그(예: prod, staging, dev)를 부여합니다.",
            "운영·스테이징·개발 환경을 정해진 규칙대로 구분하여 변경 안전성, 패치 일정, 비용 거버넌스 정책을 정확히 적용합니다.",
            "다음 인벤토리 관측에서 `property.compute.vm.tags.required_tag` 값이 정상적으로 존재하는지 확인합니다.",
        )),
        "compute.vm.managed-identity.assigned" => Some((
            "가상 머신에 관리 ID(`identity_type`)가 할당되지 않아 애플리케이션이 별도 비밀키나 연결 문자열에 의존합니다.",
            "`remediate.assign-identity` 조치를 통해 가상 머신에 시스템 할당 또는 사용자 할당 관리 ID를 연결합니다.",
            "인스턴스 메타데이터 서비스(IMDS) 기반 Entra ID 단기 토큰을 사용하여 호스트 내 정적 자격 증명 유출 위험을 제거합니다.",
            "인벤토리의 `property.compute.vm.identity_type` 속성과 할당된 관리 ID의 최소 권한 RBAC 범위를 검증합니다.",
        )),
        "disk.snapshot-policy.required" => Some((
            "관리 디스크의 `snapshot_policy_present`가 `false`여서 자동화된 스냅샷 복구 지점이 생성되지 않습니다.",
            "`remediate.enable-backup-protection` 조치를 통해 디스크를 자동 스냅샷 및 백업 보호 정책에 등록합니다.",
            "구성 변경 실패나 데이터 손상 발생 시 즉시 되돌릴 수 있는 최신 디스크 복구 지점을 보장합니다.",
            "`property.disk.snapshot_policy_present == true` 상태와 최근 스냅샷 복구 지점 생성 이력을 확인합니다.",
        )),
        "kubernetes-cluster.diagnostic-settings-required" => Some((
            "AKS 클러스터에 컨트롤 플레인 진단 로그를 Log Analytics 워크스페이스로 보내는 진단 설정이 없습니다.",
            "`remediate.enable-diagnostic-settings` 조치를 통해 감사 및 컨트롤러 로그를 중앙 워크스페이스로 전송하도록 구성합니다.",
            "인시던트 근본 원인 분석(RCA)과 보안 포렌식을 위한 컨트롤 플레인 감사 로그(`kube-audit` 등)를 빠짐없이 확보합니다.",
            "`property.kubernetes-cluster.diagnostic_settings` 속성과 대상 워크스페이스의 로그 수집 상태를 검증합니다.",
        )),
        "kubernetes-cluster.network-policy" => Some((
            "클러스터의 `network_policy`가 비활성화되어 모든 파드 간 네트워크 통신이 무제한 허용됩니다.",
            "클러스터에 `azure` 또는 `calico` 네트워크 정책 엔진을 구성하여 파드 간 트래픽 제어를 활성화합니다.",
            "클러스터 내부에서 침해된 파드가 다른 네임스페이스나 워크로드로 수평 이동(Lateral Movement)하는 것을 차단합니다.",
            "인벤토리 스냅샷에서 `property.kubernetes-cluster.network_policy` 값이 `azure` 또는 `calico`로 설정되었는지 확인합니다.",
        )),
        "kubernetes-cluster.private-cluster" | "kubernetes.cluster.private-cluster" => Some((
            "`private_cluster_enabled`가 `true`가 아니어서 클러스터 API 서버 엔드포인트가 외부 인터넷에 노출됩니다.",
            "`remediate.restrict-network-access` 템플릿을 통해 프라이빗 클러스터 모드(`private_cluster_enabled = true`)를 적용합니다.",
            "Kubernetes API 서버를 공용 인터넷 공격 표면에서 완전히 격리하고 Private Link 사설 네트워크로만 접근을 제한합니다.",
            "`property.kubernetes-cluster.private_cluster_enabled == true` 여부와 프라이빗 DNS 해석 상태를 검증합니다.",
        )),
        "kubernetes-cluster.rbac-enabled" => Some((
            "`azure_rbac_enabled`가 비활성화되어 공유 로컬 관리자 kubeconfig 자격 증명에 의존하고 있습니다.",
            "`remediate.enable-rbac` 조치를 통해 Kubernetes 권한 부여용 Azure RBAC 통합(`azure_rbac_enabled = true`)을 활성화합니다.",
            "클러스터 권한 제어를 Entra ID 조건부 액세스, PIM 권한 상승, 중앙 감사 로그와 단일 체계로 통합합니다.",
            "클러스터 인벤토리 레코드에서 `property.kubernetes-cluster.azure_rbac_enabled == true` 상태를 확인합니다.",
        )),
        "kubernetes-node-pool.multi-zone" => Some((
            "노드 풀이 단일 가용 영역에만 배치되어 있거나 영역 중복 구성(`availability_zones`)이 누락되어 있습니다.",
            "`remediate.enable-zone-redundancy`를 통해 노드 풀을 최소 2개 이상의 가용 영역(`availability_zones` >= 2)에 분산 구성합니다.",
            "데이터센터 단일 가용 영역 장애 시에도 파드 재스케일링과 워크로드 가용성이 중단 없이 유지되도록 보장합니다.",
            "`property.kubernetes-node-pool.availability_zones`에 2개 이상의 영역이 포함되고 노드가 균형 배치되었는지 확인합니다.",
        )),
        "llm-endpoint.t2-proposer-unavailable" => Some((
            "구성된 모든 T2 추론 제안자 모델 엔드포인트에서 최종 호출 실패(`t2_proposer_unavailable`)가 관측됩니다.",
            "인간 승인 검토를 거쳐 `ops.switch-t2-proposer-route` 조치로 검증된 대체 모델 경로로 안전하게 전환합니다.",
            "T2 프론티어 모델 경로가 모두 실패했을 때 임의 동작 대신 인간 개입 검토 및 경로 전환 절차로 안전하게 폴백합니다.",
            "`llm-endpoint` 상태 프로브 복구와 T2 교차 검증 가용성을 확인한 뒤 추론 경로를 재개합니다.",
        )),
        "managed-identity.role-assignment.no-privileged-subscription-scope" => Some((
            "워크로드 관리 ID에 구독 전체 범위(`/subscriptions/<id>`)의 Owner, Contributor 등 고권한 역할이 부여되어 있습니다.",
            "`remediate.right-size-role` 조치를 통해 권한 범위를 실제 필요한 리소스 또는 리소스 그룹의 최소 권한 역할로 축소합니다.",
            "단일 워크로드 관리 ID가 침해되더라도 구독 전체 리소스의 탈취나 삭제(전체 영향 범위 확산)로 이어지는 것을 차단합니다.",
            "`property.managed-identity.role_assignments`를 검사하여 구독 범위의 고권한 역할 할당이 완전히 제거되었는지 확인합니다.",
        )),
        "managed-identity.role-assignment.no-wildcard-action" => Some((
            "관리 ID에 할당된 역할 정의의 `actions` 또는 `data_actions`에 모든 작업을 허용하는 와일드카드(`*`)가 포함되어 있습니다.",
            "`remediate.right-size-role` 조치를 통해 와일드카드 역할을 명시적인 최소 권한 작업 목록만 가진 역할로 교체합니다.",
            "워크로드 관리 ID가 수행할 수 있는 모든 작업을 명시적으로 제한하여 최소 권한 원칙과 감사 투명성을 보장합니다.",
            "`property.managed-identity.role_assignments`의 모든 역할 할당에 와일드카드(`*`) 권한이 없는지 검증합니다.",
        )),
        "network.nsg.no-inbound-any-rdp" => Some((
            "NSG 보안 규칙에 소스 `*` 또는 `Any`로부터 대상 포트 3389(RDP)를 허용하는 인바운드 규칙이 존재합니다.",
            "`remediate.restrict-network-access`로 무제한 RDP 허용 규칙을 제거·제한하고 Azure Bastion 또는 사설 연결을 사용합니다.",
            "Windows 가상 머신에 대한 직접적인 RDP 무차별 대입 공격과 원격 익스플로잇 공격 경로를 원천 차단합니다.",
            "`property.network.nsg.security_rules`를 확인하여 비신뢰 소스로부터의 TCP/3389 인바운드 허용이 없는지 검증합니다.",
        )),
        "network.nsg.no-inbound-any-ssh" => Some((
            "NSG 보안 규칙에 소스 `*` 또는 `Any`로부터 대상 포트 22(SSH)를 허용하는 인바운드 규칙이 존재합니다.",
            "`remediate.restrict-network-access`로 무제한 SSH 허용 규칙을 제거하고 Bastion 또는 JIT 접근만 허용합니다.",
            "Linux 관리 포트(SSH TCP/22)를 겨냥한 자동화된 봇넷 스캔과 무차별 대입 공격을 차단합니다.",
            "`property.network.nsg.security_rules`에서 포트 22를 포괄하는 무제한 인바운드 허용 규칙이 없는지 확인합니다.",
        )),
        "network.nsg.no-internet-inbound-rdp" => Some((
            "더 낮은 우선순위 번호(더 높은 우선순위)의 차단 규칙 없이 인터넷(`0.0.0.0/0` 등)에서 TCP/3389로 진입 가능한 허용 규칙이 존재합니다.",
            "`remediate.restrict-network-access`를 통해 인터넷 노출 RDP 허용 규칙을 제거하거나 상위 우선순위 거부 규칙을 적용합니다.",
            "포트 범위, 접두사 목록, 규칙 우선순위를 종합 분석하여 실제 인터넷에서 도달 가능한 RDP 노출을 정밀하게 차단합니다.",
            "`property.network.nsg.inbound_security_rules`의 우선순위 조합을 평가하여 인터넷발 TCP/3389 도달이 불가한지 검증합니다.",
        )),
        "network.nsg.no-internet-inbound-ssh" => Some((
            "상위 우선순위 거부 규칙 없이 인터넷(`Internet`, `0.0.0.0/0` 등)에서 TCP/22로 진입 가능한 인바운드 허용 규칙이 존재합니다.",
            "`remediate.restrict-network-access` 템플릿을 적용하여 인터넷발 TCP/22 인바운드 노출을 차단합니다.",
            "와일드카드 포트, CIDR 목록, NSG 우선순위를 종합 평가하여 실제 인터넷에서 도달 가능한 SSH 노출을 정밀 차단합니다.",
            "`property.network.nsg.inbound_security_rules` 평가 결과 인터넷발 TCP/22 트래픽이 거부되는지 검증합니다.",
        )),
        "network.vnet.ddos-plan.required" => Some((
            "공용 IP가 있는 가상 네트워크에 DDoS 보호 계획이 없어 대용량 DDoS 공격으로 서비스가 멈출 수 있습니다.",
            "가상 네트워크에 Azure DDoS 보호 계획을 연결하거나 공용 IP에 IP 보호를 켭니다. 둘 다 월 비용이 있어 FDAI가 스스로 켜지 않습니다.",
            "외부 접점 가상 네트워크에 대해 적응형 트래픽 스크러빙과 DDoS 공격 완화 메트릭을 제공합니다.",
            "Azure에서 가상 네트워크에 DDoS 보호 계획이 보이는지 확인합니다. 다음 점검에서 위반이 닫힙니다.",
        )),
        "object-storage.cost-center-tag.required" => Some((
            "오브젝트 스토리지 계정에 `cost_center` 태그가 누락되어 비용 귀속 부서를 식별할 수 없습니다.",
            "`remediate.tag-add` 교정 템플릿을 통해 스토리지 계정에 `cost_center` 태그를 부여합니다.",
            "모든 스토리지 계정의 저장 용량 및 전송 요금을 책임 비용 센터(Cost Center)에 누락 없이 귀속시킵니다.",
            "스토리지 계정 인벤토리에서 `property.object-storage.tags.required_tag` 값을 확인합니다.",
        )),
        "object-storage.diagnostic-settings-required" => Some((
            "오브젝트 스토리지 계정에 Blob 및 스토리지 로그를 Log Analytics로 전송하는 진단 설정이 없습니다.",
            "`remediate.enable-diagnostic-settings` 조치를 통해 스토리지 진단 로그 전송을 활성화합니다.",
            "데이터 유출 탐지 및 규정 준수 감사를 위해 스토리지 읽기·쓰기·삭제 진단 로그를 중앙 워크스페이스에 보존합니다.",
            "`property.object-storage.diagnostic_settings`에 활성 Log Analytics 대상이 포함되었는지 검증합니다.",
        )),
        "object-storage.encryption-at-rest.required" => Some((
            "Azure가 저장 데이터를 한 번 암호화하고 있지만, 두 번째 계층인 인프라 암호화(`infrastructure_encryption_enabled`)는 꺼져 있습니다.",
            "인프라 암호화는 스토리지 계정을 만들 때만 켤 수 있습니다. 이중 암호화가 필요하면 새 계정을 만들어 데이터를 옮기고, 필요하지 않으면 예외로 등록합니다.",
            "서비스 수준 암호화와 물리 인프라 수준 암호화의 이중 계층으로 저장 데이터를 안전하게 보호합니다.",
            "인벤토리에서 `property.object-storage.infrastructure_encryption_enabled == true` 상태를 확인합니다.",
        )),
        "object-storage.https-only.required" => Some((
            "오브젝트 스토리지 계정이 평문 HTTP 요청을 허용(`enable_https_traffic_only == false`)하고 있습니다.",
            "`remediate.set-tls-policy` 조치를 통해 HTTPS 전용 트래픽 강제(`enable_https_traffic_only = true`)를 설정합니다.",
            "평문 HTTP 통신을 통한 중간자 공격(MITM)과 SAS 토큰·데이터 도청 위험을 원천 차단합니다.",
            "`property.object-storage.enable_https_traffic_only == true` 설정과 평문 HTTP 요청 거부를 확인합니다.",
        )),
        "object-storage.min-tls-version" => Some((
            "오브젝트 스토리지의 최소 TLS 버전(`min_tls_version`)이 구형 `TLS1_0` 또는 `TLS1_1`로 허용되어 있습니다.",
            "`remediate.set-tls-policy` 템플릿을 통해 최소 TLS 버전을 `TLS1_2` 이상으로 상향 설정합니다.",
            "스토리지 엔드포인트에서 취약한 구형 TLS 1.0/1.1 프로토콜 다운그레이드 협상을 차단합니다.",
            "인벤토리 스냅샷에서 `property.object-storage.min_tls_version` 값이 `TLS1_2`인지 검증합니다.",
        )),
        "object-storage.owner-tag.required" => Some((
            "오브젝트 스토리지 계정에 필수 `owner` 태그가 누락되어 관리 책임자를 즉시 확인할 수 없습니다.",
            "`remediate.tag-add` 템플릿을 통해 스토리지 계정에 `owner` 태그를 부여합니다.",
            "모든 스토리지 계정에 보안 인시던트 대응 및 접근 검토를 담당할 책임 주체(Owner)를 명확히 연결합니다.",
            "인벤토리에서 `property.object-storage.tags.required_tag` 태그 값이 기록되었는지 확인합니다.",
        )),
        "object-storage.private-endpoint.required" => Some((
            "오브젝트 스토리지에 공용 네트워크 접근이 열려 있거나 연결된 프라이빗 엔드포인트가 없습니다.",
            "`remediate.restrict-network-access`를 통해 공용 네트워크 접근을 끄고 프라이빗 엔드포인트를 구성합니다.",
            "스토리지 데이터 플레인 트래픽을 사설 VNet 내부로 격리하고 공용 인터넷을 통한 데이터 접근을 차단합니다.",
            "인벤토리에서 `public_network_access_enabled == false` 및 `private_endpoints` 연결 상태를 확인합니다.",
        )),
        "object-storage.public-access.deny" => Some((
            "스토리지 계정의 익명 공용 액세스(`public_access == true`)가 허용되어 비인증 노출 위험이 있습니다.",
            "`remediate.disable-public-access` 조치를 통해 계정 수준의 익명 공용 액세스를 비활성화합니다.",
            "개별 컨테이너 ACL이 잘못 설정되더라도 계정 수준에서 익명 공용 Blob 열람과 유출을 원천 차단합니다.",
            "다음 인벤토리 평가에서 `property.object-storage.public_access == false` 상태를 검증합니다.",
        )),
        "object-storage.shared-key-access.disabled" => Some((
            "스토리지 계정이 공유 마스터 키 인증(`allow_shared_key_access == true`)을 허용하고 있습니다.",
            "호출 워크로드를 관리 ID로 전환한 후 `remediate.enable-rbac` 조치로 공유 키 접근(`allow_shared_key_access = false`)을 차단합니다.",
            "계정 전체 권한을 가진 마스터 공유 키 우회를 차단하고 주체별 Entra ID RBAC 인가 및 감사 추적을 강제합니다.",
            "인벤토리에서 `property.object-storage.allow_shared_key_access == false` 상태를 검증합니다.",
        )),
        "object-storage.soft-delete-blob" => Some((
            "Blob 소프트 삭제(`blob_soft_delete_enabled`)가 비활성화되어 삭제 시 데이터가 즉시 영구 소실됩니다.",
            "`remediate.enable-backup-protection` 조치를 통해 Blob 소프트 삭제 및 보존 기간 정책을 활성화합니다.",
            "삭제된 Blob 객체를 지정된 보존 기간 동안 소프트 삭제 상태로 유지하여 무손실 복구를 보장합니다.",
            "스토리지 인벤토리 스냅샷에서 `property.object-storage.blob_soft_delete_enabled == true` 여부를 확인합니다.",
        )),
        "object-storage.versioning-enabled" => Some((
            "Blob 버전 관리(`blob_versioning_enabled`)가 꺼져 있어 덮어쓰기 시 이전 데이터가 즉시 유실됩니다.",
            "`remediate.enable-backup-protection` 조치를 통해 Blob 자동 버전 관리를 활성화합니다.",
            "객체 덮어쓰기나 변조 발생 시마다 이전 버전을 자동으로 보존하여 시점 복구 능력을 제공합니다.",
            "인벤토리에서 `property.object-storage.blob_versioning_enabled == true` 설정을 확인합니다.",
        )),
        "ops.change-summary" => Some((
            "운영자 또는 예약 작업이 `request_kind == 'change-summary'` 마커가 포함된 리소스 그룹 이벤트를 발행합니다.",
            "`ops.publish-change-summary` ActionType을 실행하여 감사 로그 기반 변경 요약 보고서를 생성·게시합니다.",
            "운영자 요청이나 예약 주기에 따라 운영 이력 기반의 변경 요약 보고서를 정해진 규칙대로 생성·발행합니다.",
            "생성된 `ChangeSummary` 산출물과 대상 리소스 그룹의 Saga 감사 증적을 확인합니다.",
        )),
        "postgresql-server.diagnostic-settings-required" => Some((
            "PostgreSQL 서버에 로그를 중앙 Log Analytics 워크스페이스로 전송하는 진단 설정이 구성되어 있지 않습니다.",
            "`remediate.enable-diagnostic-settings` 조치를 통해 PostgreSQL 진단 로그 전송 설정을 활성화합니다.",
            "데이터베이스 연결·쿼리·오류 로그를 중앙 수집하여 장애 분석과 보안 감사를 위한 가시성을 확보합니다.",
            "인벤토리에서 `property.postgresql-server.diagnostic_settings` 설정이 유효한지 검증합니다.",
        )),
        "postgresql-server.direct-query-tool-access" => Some((
            "허용된 서비스 계정이 아닌 사용자가 psql, DBeaver, DataGrip, pgAdmin 등 쿼리 도구로 PostgreSQL에 직접 접속한 것이 감지되었습니다.",
            "심각(Critical) 보안 경보를 즉시 발송하고 운영 이력에 기록합니다. 세션 차단이나 방화벽 제한은 승인 대기함(`/operations/hil-queue`)에서 담당자 승인 후에만 실행합니다.",
            "비인가 직접 DB 조회·변경으로 인한 데이터 유출 및 장애 위험을 즉시 차단하고, 사전 승인된 긴급 점검(Break-glass)만 예외적으로 추적합니다.",
            "Azure Log Analytics(`PostgreSQLLogs`) 및 `pg_stat_activity`에서 비허용 계정·출발지 IP·쿼리 도구 시그니처 3중 신호를 교차 검증합니다.",
        )),
        "postgresql-server.encryption-at-rest" => Some((
            "PostgreSQL 서버의 저장 데이터 암호화(`encryption_at_rest_enabled`)가 `false`로 관측됩니다.",
            "`remediate.enable-encryption` 조치를 통해 PostgreSQL 저장 데이터 암호화를 활성화합니다.",
            "데이터 파일, 트랜잭션 로그(WAL), 백업 스냅샷을 저장 상태에서 암호화하여 물리·스토리지 유출을 방지합니다.",
            "인벤토리에서 `property.postgresql-server.encryption_at_rest_enabled == true` 여부를 확인합니다.",
        )),
        "postgresql-server.high-availability" => Some((
            "PostgreSQL 서버의 고가용성 모드(`ha_mode`)가 `ZoneRedundant`가 아닌 단일 인스턴스 또는 단일 영역 상태입니다.",
            "`remediate.enable-zone-redundancy` 조치를 통해 PostgreSQL 고가용성 모드를 `ZoneRedundant`로 구성합니다.",
            "가용 영역 간 동기식 대기 복제본을 유지하여 영역 장애 시 운영자 개입 없이 즉시 자동 장애 조치를 수행합니다.",
            "`property.postgresql-server.ha_mode == 'ZoneRedundant'` 설정과 대기 서버 정상 상태를 검증합니다.",
        )),
        "postgresql-server.point-in-time-restore" => Some((
            "PostgreSQL 백업 보존 일수(`backup_retention_days`)가 최소 요구 기준(기본 7일)보다 짧게 설정되어 있습니다.",
            "`remediate.enable-backup-protection` 조치를 통해 백업 보존 일수(`backup_retention_days`)를 최소 기준 이상으로 상향합니다.",
            "최소 7일 이상의 백업 및 로그 보존 주기를 유지하여 데이터 손상 시 원하는 시점으로 정밀 복원할 수 있습니다.",
            "인벤토리에서 `property.postgresql-server.backup_retention_days` 값이 기준 일수 이상인지 확인합니다.",
        )),
        "postgresql-server.ssl-enforcement" => Some((
            "PostgreSQL 서버에 SSL 연결 강제(`ssl_enforcement`)가 비활성화되어 평문 접속이 가능합니다.",
            "`remediate.enable-encryption` 조치를 통해 PostgreSQL 서버의 SSL/TLS 연결 강제를 활성화합니다.",
            "데이터베이스 네트워크 경로에서 자격 증명과 쿼리 결과가 평문으로 도청되는 것을 방지합니다.",
            "인벤토리에서 `property.postgresql-server.ssl_enforcement`가 활성화 상태인지 검증합니다.",
        )),
        "resource-group.cost-center-tag.required" => Some((
            "리소스 그룹에 `cost_center` 태그가 지정되지 않아 비용 귀속 조직을 식별할 수 없습니다.",
            "`remediate.tag-add` 조치를 통해 리소스 그룹에 표준 `cost_center` 태그를 추가합니다.",
            "리소스 그룹 단위에서 하위 리소스 비용의 재무 귀속 기준(FinOps Cost Attribution)을 확립합니다.",
            "리소스 그룹 인벤토리에서 `property.resource-group.tags.required_tag` 존재 여부를 확인합니다.",
        )),
        "resource-group.environment-tag.required" => Some((
            "리소스 그룹에 `environment` 태그가 없어 운영·개발 환경 구분이 불명확합니다.",
            "`remediate.tag-add` 조치를 통해 리소스 그룹에 `environment` 태그를 부여합니다.",
            "리소스 그룹 전체에 환경별 거버넌스, 승인 게이트, 경보 기준이 일관되게 적용되도록 보장합니다.",
            "인벤토리에서 리소스 그룹의 `environment` 태그 설정을 검증합니다.",
        )),
        "resource-group.owner-tag.required" => Some((
            "리소스 그룹에 `owner` 태그가 누락되어 책임 담당자가 지정되어 있지 않습니다.",
            "`remediate.tag-add` 조치를 통해 리소스 그룹에 `owner` 태그를 지정합니다.",
            "인시던트 발생 및 정기 보안 검토 시 각 리소스 그룹의 책임 팀·담당자를 즉시 식별할 수 있습니다.",
            "인벤토리에서 리소스 그룹의 `owner` 태그 값을 확인합니다.",
        )),
        "resource-group.role-assignment.owner-count-within-limit" => Some((
            "리소스 그룹에 허용 상한(`max_owner_count`, 기본 3명)을 초과하는 주체에게 Owner 역할이 부여되어 있습니다.",
            "`remediate.right-size-role` 조치를 통해 불필요한 Owner 할당을 최소 권한 역할로 축소하여 상한 이하로 유지합니다.",
            "리소스 그룹 범위에서 최고 권한(Owner)의 무분별한 확산을 막고 명확한 관리 책임성을 유지합니다.",
            "`property.resource-group.role_assignments`에서 Owner 역할 보유 주체 수가 상한 이하인지 검증합니다.",
        )),
        "secret-store.diagnostic-settings-required" => Some((
            "비밀 저장소(`secret-store`)에 `AuditEvent` 감사 로그를 Log Analytics로 전송하는 진단 설정이 없습니다.",
            "`remediate.enable-diagnostic-settings`를 통해 `AuditEvent` 진단 로그 전송을 활성화합니다.",
            "모든 비밀값·암호화 키·인증서 조회 및 변경 이력을 중앙 감사 워크스페이스에 보존하여 침해 여부를 추적합니다.",
            "`property.secret-store.diagnostic_settings`에서 `AuditEvent` 워크스페이스 전송 설정을 확인합니다.",
        )),
        "secret-store.public-network-access.disabled" => Some((
            "비밀 저장소에 공용 네트워크 접근(`public_network_access_enabled == true`)이 허용되어 있습니다.",
            "`remediate.restrict-network-access` 조치를 통해 비밀 저장소의 공용 네트워크 접근을 비활성화합니다.",
            "공용 인터넷에서의 비밀 저장소 접근 시도와 탈취된 토큰을 이용한 외부 유출을 차단합니다.",
            "인벤토리에서 `property.secret-store.public_network_access_enabled == false` 상태를 확인합니다.",
        )),
        "secret-store.purge-protection.enabled" => Some((
            "영구 삭제 방지(`purge_protection_enabled`)가 비활성화되어 삭제된 비밀값이 보존 기간 중 영구 파기될 수 있습니다.",
            "HIL 승인을 거치는 `remediate.enable-purge-protection` 조치로 영구 삭제 방지(`purge_protection_enabled = true`)를 활성화합니다.",
            "랜섬웨어나 악의적인 내부자가 소프트 삭제된 암호화 키·비밀값을 강제로 영구 파기하는 것을 방지합니다.",
            "인벤토리에서 `property.secret-store.purge_protection_enabled == true` 설정을 검증합니다.",
        )),
        "secret-store.rbac-authorization.enabled" => Some((
            "비밀 저장소가 레거시 자격 증명 모음 액세스 정책(`rbac_authorization_enabled != true`)을 사용하고 있습니다.",
            "`remediate.enable-rbac` 조치를 통해 비밀 저장소의 Azure RBAC 권한 부여 모델을 활성화합니다.",
            "개별 비밀값·키 단위의 세분화된 최소 권한 RBAC 제어와 PIM 적시 권한 부여를 가능하게 합니다.",
            "인벤토리에서 `property.secret-store.rbac_authorization_enabled == true` 상태를 확인합니다.",
        )),
        "secret-store.rotation-overdue" => Some((
            "비밀값의 생성 후 경과 일수(`age_days`)가 최대 허용 주기(`max_age_days`, 기본 90일)를 초과했습니다.",
            "`remediate.rotate-secret` 조치를 통해 만료된 비밀값을 새 버전으로 교체하고 연동 구성을 갱신합니다.",
            "장기 미교체 비밀값의 노출 기간을 제한하고 정기적인 자격 증명 교체(Rotation) 주기를 강제합니다.",
            "비밀값 교체 후 인벤토리에서 `property.secret-store.age_days`가 허용 주기 이내인지 확인합니다.",
        )),
        "secret-store.soft-delete.enabled" => Some((
            "비밀 저장소에 소프트 삭제(`soft_delete_enabled`)가 비활성화되어 있습니다.",
            "`remediate.enable-backup-protection` 조치를 통해 비밀 저장소 소프트 삭제를 활성화합니다.",
            "실수로 삭제된 비밀값, 암호화 키, 인증서를 보존 기간 내에 데이터 손실 없이 복원할 수 있도록 보장합니다.",
            "인벤토리에서 `property.secret-store.soft_delete_enabled == true` 설정을 확인합니다.",
        )),
        "sql-database.audit-enabled" => Some((
            "SQL 데이터베이스의 보안 감사(`audit_enabled`)가 비활성화되어 있습니다.",
            "`remediate.enable-diagnostic-settings` 조치를 통해 SQL 데이터베이스 감사를 활성화하고 워크스페이스에 연결합니다.",
            "데이터베이스 인증, 스키마 변경, 민감 데이터 조회 활동을 기록하여 보안 조사 및 감사 추적성을 확보합니다.",
            "인벤토리에서 `property.sql-database.audit_enabled == true` 상태를 검증합니다.",
        )),
        "sql-database.diagnostic-settings-required" => Some((
            "SQL 데이터베이스에 중앙 로그 워크스페이스로 연결된 진단 설정(`diagnostic_settings`)이 없습니다.",
            "`remediate.enable-diagnostic-settings` 조치를 통해 SQL 데이터베이스 진단 설정을 구성합니다.",
            "데드락, 타임아웃, 리소스 포화도 및 감사 원격 분석 데이터를 중앙 관측성 워크스페이스로 실시간 수집합니다.",
            "인벤토리에서 `property.sql-database.diagnostic_settings` 설정이 유효한지 확인합니다.",
        )),
        "sql-database.geo-redundant-backup" => Some((
            "SQL 데이터베이스의 지역 중복 백업(`geo_redundant_backup_enabled`)이 비활성화되어 리전 장애 시 백업 유실 위험이 있습니다.",
            "`remediate.enable-backup-protection` 조치를 통해 지역 중복 백업 스토리지를 활성화합니다.",
            "주 리전 전체 재해 발생 시에도 쌍으로 연결된 보조 리전에서 데이터베이스 백업을 안전하게 복원할 수 있습니다.",
            "인벤토리에서 `property.sql-database.geo_redundant_backup_enabled == true` 상태를 확인합니다.",
        )),
        "sql-database.tde-required" => Some((
            "SQL 데이터베이스의 투명한 데이터 암호화(`tde_enabled == false`)가 꺼져 있어 데이터 파일이 평문으로 저장됩니다.",
            "`remediate.enable-tde` 조치를 통해 투명한 데이터 암호화(`tde_enabled = true`)를 즉시 활성화합니다.",
            "애플리케이션 변경 없이 SQL 데이터베이스 파일, 트랜잭션 로그, 백업을 실시간으로 저장 암호화합니다.",
            "SQL 데이터베이스 인벤토리 레코드에서 `property.sql-database.tde_enabled == true` 상태를 검증합니다.",
        )),
        "sql-database.zone-redundant" => Some((
            "SQL 데이터베이스가 단일 영역 구성(`zone_redundant != true`)으로 실행되고 있습니다.",
            "`remediate.enable-zone-redundancy` 조치를 통해 SQL 데이터베이스 영역 중복(`zone_redundant = true`)을 활성화합니다.",
            "SQL 데이터베이스 컴퓨팅과 스토리지를 여러 가용 영역에 복제하여 영역 장애 시 무손실 자동 전환을 제공합니다.",
            "인벤토리에서 `property.sql-database.zone_redundant == true` 여부를 확인합니다.",
        )),
        "subscription.role-assignment.no-guest-privileged" => Some((
            "외부 게스트(Guest) 주체에 구독 범위의 Owner, Contributor, User Access Administrator 등 고권한 역할이 할당되어 있습니다.",
            "`remediate.right-size-role` 조치를 통해 외부 게스트 계정의 구독 범위 고권한 역할을 회수하거나 최소 권한으로 축소합니다.",
            "외부 테넌트(B2B Guest) 계정이 구독 전체의 관리자 권한을 보유하여 발생하는 침해 및 권한 남용 위험을 차단합니다.",
            "`property.subscription.role_assignments`를 검사하여 고권한 역할을 보유한 외부 게스트 주체가 0명인지 확인합니다.",
        )),
        "subscription.role-assignment.no-standing-privileged-access" => Some((
            "구독 범위의 고권한 역할 할당이 시간 제한 없는 상시(Standing) 활성 권한으로 부여되어 있습니다.",
            "`remediate.right-size-role` 조치를 통해 상시 고권한 할당을 PIM 적격(Eligible) JIT 권한으로 전환합니다.",
            "상시 활성화된 영구 관리자 권한을 제거하고 시간 제한 및 승인 감사가 적용되는 PIM 적시(JIT) 활성화로 전환합니다.",
            "`property.subscription.role_assignments`의 모든 고권한 역할이 상시(Standing)가 아닌 JIT 적격 상태인지 검증합니다.",
        )),
        _ => None,
    }
}

// ============================================================================
// Security Governance: MSRC CSAF 9,058 CVEs + Proactive AI Security Checks
// LLM Lenses, Interprocedural Engines, Dynamic Proof & Live DB Crosswalk
// ============================================================================

#[derive(Clone, Debug)]
pub struct MsrcProductRef {
    pub product_id: String,
    pub product_name: String,
    pub canonical_resource_types: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct MsrcCveEntry {
    pub cve_id: String,
    pub tracking_id: String,
    pub title: String,
    pub severity: String,
    pub cvss_base_score: f64,
    pub cvss_temporal_score: f64,
    pub cvss_vector: String,
    pub exploit_status: String,
    pub publicly_disclosed: bool,
    pub priority_tier: String,
    pub release_date: String,
    pub source_url: String,
    pub signature_verified: bool,
    pub affected_product_ids: Vec<String>,
    pub primary_product_name: String,
    pub canonical_resource_types: Vec<String>,
    pub remediation_summary: String,
    pub kb_articles: Vec<String>,
    pub recommended_actions: Vec<String>,
    pub search_blob: String,
}

#[derive(Clone, Debug, Default)]
pub struct MsrcCsafCatalogCache {
    pub source_revision: String,
    pub advisories_digest: String,
    pub crosswalk_digest: String,
    pub total_advisories: usize,
    pub product_mapping_count: usize,
    pub exploited_count: usize,
    pub publicly_disclosed_count: usize,
    pub critical_count: usize,
    pub high_count: usize,
    pub medium_count: usize,
    pub low_count: usize,
    pub loaded_at_unix: u64,
    pub cves: Vec<MsrcCveEntry>,
}

#[derive(Clone, Debug)]
pub struct UnknownVulnLensEntry {
    pub id: String,
    pub title_ko: String,
    pub weakness_class: String,
    pub cwes: Vec<String>,
    pub languages: Vec<String>,
    pub sink_hint_count: usize,
    pub focus: String,
    pub quorum: u64,
    pub mode: String,
}

#[derive(Clone, Debug)]
pub struct AnalysisComponentEntry {
    pub id: String,
    pub version: String,
    pub purpose: String,
    pub status: String,
    pub license: String,
    pub integration: String,
}

#[derive(Clone, Debug)]
pub struct SecurityPolicyDocSummary {
    pub id: String,
    pub title_ko: String,
    pub file: String,
    pub version: String,
    pub item_count: usize,
    pub summary_ko: String,
}
