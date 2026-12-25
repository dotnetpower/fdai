//! Submodule `exemptions_and_gates_p2` split from `repos::governance` for SRP compliance.

#[allow(unused_imports)]
use super::*;

pub async fn fetch_promotion_gates(
    db: &DbHandle,
    state_filter: Option<&str>,
    action_type_filter: Option<&str>,
) -> Value {
    let kv_sql = "SELECT value::text, to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                  FROM state_kv WHERE key = 'operator-projection:workflow:promotion-gate.list' LIMIT 1";
    let hist_sql = "SELECT seq, \
                    to_char(created_at AT TIME ZONE 'UTC', 'MM-DD HH24:MI'), \
                    action_kind, \
                    actor, \
                    COALESCE(NULLIF(entry->>'action_type_name', ''), NULLIF(entry->>'action_type', ''), NULLIF(entry->>'target', ''), \
                    NULLIF(entry->>'schedule_id', ''), NULLIF(entry->>'artifact_ref', ''), action_kind), \
                    COALESCE(NULLIF(entry->>'reason', ''), NULLIF(entry->>'outcome', ''), NULLIF(entry->>'mode', ''), ''), \
                    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                    FROM audit_log \
                    WHERE action_kind ILIKE '%promot%' OR action_kind ILIKE '%recall%' OR action_kind ILIKE '%demot%' \
                       OR action_kind IN ('governance.action_mode_enforce', 'governance.action_mode_shadow', \
                                          'governance.changes_stopped', 'governance.changes_allowed', \
                                          'governance.draft_used', 'governance.draft_discarded', \
                                          'governance.python_task_stored', 'governance.python_schedule_set', \
                                          'governance.python_schedule_stopped') \
                    ORDER BY seq DESC LIMIT 12";
    let (kv_res, hist_res) = tokio::join!(
        db.query_single_readonly(kv_sql),
        db.query_single_readonly(hist_sql),
    );
    let Ok(res) = kv_res else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/promotion-gates",
            "postgres_unreachable",
        );
    };

    let (parsed, updated_at) = res
        .rows
        .first()
        .map(|row| {
            let v = serde_json::from_str::<Value>(&cell_str(row, 0)).unwrap_or_else(|_| json!({}));
            (v, cell_str(row, 1))
        })
        .unwrap_or_else(|| (json!({}), String::new()));

    let raw_rows = parsed
        .get("rows")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let sf = clean_opt(state_filter).map(str::to_ascii_lowercase);
    let af = clean_opt(action_type_filter).map(str::to_ascii_lowercase);

    let rows: Vec<Value> = raw_rows
        .into_iter()
        .filter(|row| {
            let ready = row.get("ready").and_then(Value::as_bool).unwrap_or(false);
            if let Some(ref s) = sf {
                match s.as_str() {
                    "ready" if !ready => return false,
                    "blocked" | "shadow" if ready => return false,
                    _ => {}
                }
            }
            if let Some(ref a) = af {
                let name = row
                    .get("action_type_name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !name.contains(a) {
                    return false;
                }
            }
            true
        })
        .collect();

    let ready_count = parsed
        .get("ready_count")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| {
            rows.iter()
                .filter(|r| r.get("ready").and_then(Value::as_bool).unwrap_or(false))
                .count() as u64
        });
    let blocked_count = parsed
        .get("blocked_count")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| (rows.len() as u64).saturating_sub(ready_count));
    let recall_count = parsed.get("recall_count").and_then(Value::as_u64);
    let window_days = parsed
        .get("window_days")
        .and_then(Value::as_u64)
        .unwrap_or(14);

    let audit_history: Vec<Value> = hist_res
        .map(|h| {
            h.rows
                .iter()
                .map(|row| {
                    json!({
                        "seq": cell_i64(row, 0),
                        "time": cell_str(row, 1),
                        "created_at": cell_str(row, 6),
                        "action_kind": cell_str(row, 2),
                        "actor": cell_str(row, 3),
                        "target": cell_str(row, 4),
                        "detail": cell_str(row, 5)
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "updated_at": updated_at,
        "window_days": window_days,
        "ready_count": ready_count,
        "blocked_count": blocked_count,
        "recall_count": recall_count,
        "total": rows.len(),
        "rows": rows,
        "items": rows,
        "audit_history": audit_history
    })
}

pub(super) const WORKFLOW_DRAFTS_KV_KEY: &str = "operator-state:governance:workflow-drafts";
pub(super) const MAX_WORKFLOW_DRAFTS: usize = 128;
pub(super) const MAX_WORKFLOW_STEPS: usize = 16;

pub(super) static WORKFLOW_DRAFTS_WRITE_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

pub(super) fn is_valid_workflow_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !s.contains("..")
}

pub(super) fn is_valid_workflow_version(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 32
        && s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        && !s.contains("..")
}

pub(super) fn is_valid_workflow_step_kind(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "gate" | "approval" | "action" | "verify" | "audit"
    )
}

pub(super) fn is_safe_workflow_ref(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 200
        && !s.contains('*')
        && !s.contains("..")
        && !s.chars().any(|c| c.is_control())
}

pub(super) fn sanitize_workflow_trigger(raw: Option<&Value>) -> Value {
    let kind_raw = raw
        .and_then(|v| v.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("signal")
        .trim()
        .to_ascii_lowercase();
    let kind = match kind_raw.as_str() {
        "signal" | "schedule" | "metric" => kind_raw,
        _ => "signal".to_string(),
    };
    let sig_raw = raw
        .and_then(|v| {
            v.get("signal_type")
                .or_else(|| v.get("condition"))
                .or_else(|| v.get("schedule"))
        })
        .and_then(Value::as_str)
        .unwrap_or("change.request.submitted")
        .trim();
    let cleaned_sig: String = sig_raw.chars().filter(|c| !c.is_control()).collect();
    let (masked_sig, _) = mask_sensitive_text(&cleaned_sig);
    let final_sig = utf8_truncate(masked_sig.trim(), 240);
    json!({
        "kind": kind,
        "signal_type": if final_sig.is_empty() { "change.request.submitted" } else { final_sig.as_str() }
    })
}

pub(super) fn sanitize_workflow_promotion_gate(raw: Option<&Value>) -> Value {
    let min_shadow_days = raw
        .and_then(|v| v.get("min_shadow_days"))
        .and_then(Value::as_u64)
        .unwrap_or(21)
        .clamp(14, 365);
    let min_samples = raw
        .and_then(|v| v.get("min_samples"))
        .and_then(Value::as_u64)
        .unwrap_or(40)
        .clamp(20, 10_000);
    let acc_raw = raw
        .and_then(|v| v.get("min_accuracy"))
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .unwrap_or(0.98)
        .clamp(0.90, 1.0);
    let min_accuracy = (acc_raw * 1000.0).round() / 1000.0;
    json!({
        "min_shadow_days": min_shadow_days,
        "min_samples": min_samples,
        "min_accuracy": min_accuracy,
        "max_policy_escapes": 0
    })
}

pub async fn load_workflow_drafts_map(db: &DbHandle) -> Map<String, Value> {
    if !db.is_configured() {
        return Map::new();
    }
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(WORKFLOW_DRAFTS_KV_KEY)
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
        .and_then(|v| v.get("drafts").and_then(Value::as_object).cloned())
        .unwrap_or_default()
}

/// Deterministic static schema & 7-safeguard validator for workflow drafts.
/// Strictly read-only (`live_dry_run_executed: false`, `execution_authority: false`).
pub fn validate_workflow_draft_static(doc: &Value) -> Value {
    let mut checks: Vec<Value> = Vec::with_capacity(7);
    let mut errors: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    let mode = doc
        .get("default_mode")
        .or_else(|| doc.get("mode"))
        .and_then(Value::as_str)
        .unwrap_or("shadow")
        .trim()
        .to_ascii_lowercase();
    let mode_ok = mode == "shadow";
    if !mode_ok {
        errors.push("New and edited drafts must stay in 'shadow' mode under constitutional policy (direct enforce is disallowed).".to_string());
    }
    checks.push(json!({
        "id": "shadow_mode_lock",
        "title_ko": "1. 관찰 전용 기본 잠금",
        "title_en": "1. Shadow Mode Default Lock",
        "passed": mode_ok,
        "detail_ko": if mode_ok { "관찰 전용 잠금 확인됨" } else { "관찰 전용 이외 모드는 저장·승격 전 차단됩니다." },
        "detail_en": if mode_ok { "mode=shadow verified" } else { "Non-shadow modes are blocked prior to promotion." }
    }));

    let trig_kind = doc
        .pointer("/trigger/kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let trig_sig = doc
        .pointer("/trigger/signal_type")
        .or_else(|| doc.pointer("/trigger/condition"))
        .or_else(|| doc.get("trigger").filter(|v| v.is_string()))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let trigger_ok =
        !trig_sig.is_empty() && trig_sig.len() <= 240 && !trig_sig.chars().any(|c| c.is_control());
    if !trigger_ok {
        errors.push("Deterministic trigger signal (trigger.signal_type or condition) is empty or exceeds the maximum allowed length.".to_string());
    }
    let trig_kind_disp = if trig_kind.is_empty() {
        "signal"
    } else {
        trig_kind
    };
    checks.push(json!({
        "id": "deterministic_trigger",
        "title_ko": "2. 규칙 기반 트리거(Heimdall) 조건",
        "title_en": "2. Deterministic Trigger (Heimdall)",
        "passed": trigger_ok,
        "detail_ko": if trigger_ok { format!("{trig_sig} ({trig_kind_disp})") } else { "트리거 신호를 입력하세요.".to_string() },
        "detail_en": if trigger_ok { format!("{trig_sig} ({trig_kind_disp})") } else { "Provide a deterministic trigger signal.".to_string() }
    }));

    let raw_steps = doc
        .get("steps")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let steps_bounded = !raw_steps.is_empty() && raw_steps.len() <= MAX_WORKFLOW_STEPS;
    if raw_steps.len() > MAX_WORKFLOW_STEPS {
        errors.push(format!(
            "Workflow steps must not exceed the maximum of {MAX_WORKFLOW_STEPS}."
        ));
    }
    let steps: Vec<Value> = raw_steps.into_iter().take(MAX_WORKFLOW_STEPS).collect();

    let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut dup_ids: Vec<String> = Vec::new();
    let mut invalid_kinds: Vec<String> = Vec::new();
    let mut first_gate_idx: Option<usize> = None;
    let mut first_approval_idx: Option<usize> = None;
    let mut first_action_idx: Option<usize> = None;
    for (idx, s) in steps.iter().enumerate() {
        let sid = s.get("id").and_then(Value::as_str).unwrap_or("").trim();
        if sid.is_empty() || !seen_ids.insert(sid.to_ascii_lowercase()) {
            dup_ids.push(if sid.is_empty() {
                format!("step#{}", idx + 1)
            } else {
                sid.to_string()
            });
        }
        let kind = s.get("kind").and_then(Value::as_str).unwrap_or("").trim();
        if !is_valid_workflow_step_kind(kind) {
            invalid_kinds.push(kind.to_string());
        } else if kind.eq_ignore_ascii_case("gate") && first_gate_idx.is_none() {
            first_gate_idx = Some(idx);
        } else if kind.eq_ignore_ascii_case("approval") && first_approval_idx.is_none() {
            first_approval_idx = Some(idx);
        } else if kind.eq_ignore_ascii_case("action") && first_action_idx.is_none() {
            first_action_idx = Some(idx);
        }
    }
    if !dup_ids.is_empty() {
        errors.push(format!(
            "Duplicate or empty step ID (duplicate_step_id): {}",
            dup_ids.join(", ")
        ));
    }
    if !invalid_kinds.is_empty() {
        errors.push(format!(
            "Disallowed step kind: {}",
            invalid_kinds.join(", ")
        ));
    }

    let order_ok = match first_action_idx {
        Some(a_idx) => {
            first_gate_idx.is_some_and(|g_idx| g_idx < a_idx)
                && first_approval_idx.is_some_and(|p_idx| p_idx < a_idx)
        }
        None => false,
    };
    if first_action_idx.is_some() && !order_ok {
        errors.push("Guard/approval ordering violation (approval_before_action): policy gate and human approval steps must precede every action step.".to_string());
    }

    let has_gate = steps.iter().any(|s| {
        s.get("kind")
            .and_then(Value::as_str)
            .is_some_and(|k| k.eq_ignore_ascii_case("gate"))
            && s.get("gate_ref")
                .and_then(Value::as_str)
                .is_some_and(is_safe_workflow_ref)
    });
    let gate_ok = has_gate
        && steps_bounded
        && (first_action_idx.is_none()
            || first_gate_idx.is_some_and(|g| first_action_idx.is_some_and(|a| g < a)));
    if !gate_ok {
        errors.push("Stage 2 policy and blast-radius guard (Forseti gate step with safe gate_ref preceding action) is required.".to_string());
    }
    checks.push(json!({
        "id": "policy_risk_guard",
        "title_ko": "3. 정책·영향 반경 가드(Forseti)",
        "title_en": "3. Policy & Risk Guard (Forseti)",
        "passed": gate_ok,
        "detail_ko": if gate_ok { "정책·영향 반경 가드 선행 배치 확인됨" } else { "실행 단계 앞에 정책 가드 단계와 참조 기준을 배치하세요." },
        "detail_en": if gate_ok { "Policy/blast-radius gate precedes action" } else { "Place a valid gate step before action steps." }
    }));

    let approval_step = steps.iter().find(|s| {
        s.get("kind")
            .and_then(Value::as_str)
            .is_some_and(|k| k.eq_ignore_ascii_case("approval"))
    });
    let approval_ok = approval_step.is_some_and(|s| {
        let no_self = s
            .get("no_self_approval")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let quorum = s.get("quorum").and_then(Value::as_u64).unwrap_or(0);
        let timeout = s
            .get("timeout_seconds")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        no_self && quorum >= 1 && (60..=86_400).contains(&timeout)
    }) && (first_action_idx.is_none()
        || first_approval_idx.is_some_and(|p| first_action_idx.is_some_and(|a| p < a)));
    if !approval_ok {
        errors.push("Stage 3 Var human approval gate (preceding action, no_self_approval=true, quorum>=1, timeout 60..=86400s) is required.".to_string());
    }
    checks.push(json!({
        "id": "human_approval_gate",
        "title_ko": "4. 담당자 승인(Var) · 자가승인 금지",
        "title_en": "4. Human Approval (Var) · No Self-Approval",
        "passed": approval_ok,
        "detail_ko": if approval_ok { "실행 선행 · 자가승인 차단 · 정족수/제한시간 충족" } else { "실행 단계 앞에 담당자 승인(자가승인 차단·정족수·제한시간)을 배치하세요." },
        "detail_en": if approval_ok { "Precedes action · no_self_approval=true · quorum/timeout ok" } else { "Place approval step before action with no_self_approval & valid timeout." }
    }));

    let action_steps: Vec<&Value> = steps
        .iter()
        .filter(|s| {
            s.get("kind")
                .and_then(Value::as_str)
                .is_some_and(|k| k.eq_ignore_ascii_case("action"))
        })
        .collect();
    let action_ok = !action_steps.is_empty()
        && dup_ids.is_empty()
        && invalid_kinds.is_empty()
        && action_steps.iter().all(|s| {
            let aref = s
                .get("action_type_ref")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let tref = s
                .get("target_resource_ref")
                .and_then(Value::as_str)
                .unwrap_or("${event.resource_ref}")
                .trim();
            is_safe_workflow_ref(aref) && aref.len() <= 120 && is_safe_workflow_ref(tref)
        });
    if !action_ok {
        errors.push("Stage 4 isolated execution (Thor action step with safe action_type_ref without wildcards/traversal and unique step ID) is required.".to_string());
    }
    checks.push(json!({
        "id": "bounded_action_type",
        "title_ko": "5. 등록 조치 유형 경계(Thor)",
        "title_en": "5. Bounded ActionType (Thor)",
        "passed": action_ok,
        "detail_ko": if action_ok { format!("실행 단계 {}건 유효 · 고유 식별자 확인됨", action_steps.len()) } else { "등록된 조치 유형과 고유 단계 식별자를 지정하세요.".to_string() },
        "detail_en": if action_ok { format!("{} valid bounded action step(s)", action_steps.len()) } else { "Provide safe action_type_ref (no wildcards/traversal) and unique step IDs.".to_string() }
    }));

    let anti_scope = doc
        .get("anti_scope")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let pg_days = doc
        .pointer("/promotion_gate/min_shadow_days")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let pg_samples = doc
        .pointer("/promotion_gate/min_samples")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let pg_escapes = doc
        .pointer("/promotion_gate/max_policy_escapes")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    let stop_ok =
        anti_scope.chars().count() >= 12 && pg_days >= 14 && pg_samples >= 20 && pg_escapes == 0;
    if !stop_ok {
        errors.push("Stop condition / anti-scope (anti_scope >= 12 chars) and promotion gate floor (min_shadow_days>=14, min_samples>=20, max_policy_escapes=0) must be satisfied.".to_string());
    }
    checks.push(json!({
        "id": "stop_condition_and_promotion_gate",
        "title_ko": "6. 중지 조건 · 승격 최소 기준",
        "title_en": "6. Stop Condition (anti_scope) & Promotion Floor",
        "passed": stop_ok,
        "detail_ko": if stop_ok { format!("관찰 {}일 · 표본 {}건 · 위반 0건", pg_days, pg_samples) } else { "중지 조건(12자 이상)과 승격 최소 기준(14일·20건)을 보강하세요.".to_string() },
        "detail_en": if stop_ok { format!("Shadow {pg_days}d · {pg_samples} samples · 0 escapes") } else { "Strengthen anti_scope (12+ chars) and promotion floor.".to_string() }
    }));

    let has_verify = steps.iter().any(|s| {
        s.get("kind")
            .and_then(Value::as_str)
            .is_some_and(|k| matches!(k.to_ascii_lowercase().as_str(), "verify" | "audit"))
    });
    if !has_verify {
        warnings.push("Adding an explicit Stage 5 independent verification step (Vidar/Saga verify) is recommended.".to_string());
    }
    checks.push(json!({
        "id": "independent_verify_audit",
        "title_ko": "7. 독립 효과 검증(Vidar) · 2단계 운영 기록(Saga)",
        "title_en": "7. Independent Verify (Vidar) & Two-Phase Audit (Saga)",
        "passed": has_verify,
        "detail_ko": if has_verify { "독립 검증·운영 이력 기록 단계 포함됨" } else { "검증(verify) 단계를 추가해 독립 관측 확인을 명시하세요." },
        "detail_en": if has_verify { "Independent verify & audit seal included" } else { "Add a verify step to declare independent observation checks." }
    }));

    let passed_count = checks
        .iter()
        .filter(|c| c.get("passed").and_then(Value::as_bool) == Some(true))
        .count();
    let static_ok = errors.is_empty() && passed_count >= 6;
    json!({
        "schema_version": "1.0.0",
        "static_validation_passed": static_ok,
        "approval_before_action": order_ok,
        "duplicate_step_ids": dup_ids,
        "passed_count": passed_count,
        "total_checks": checks.len(),
        "checks": checks,
        "errors": errors,
        "warnings": warnings,
        "live_dry_run_executed": false,
        "execution_authority": false
    })
}
