// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_answerverificationmetrics` split from `chat`.

#[allow(unused_imports)]
use super::*;

/// A look into Azure reads hundreds of names, and a name that is cut off here counts as invented.
pub(super) const MAX_VCLAIM_ALLOWED_IDENTIFIERS: usize = 4096;
pub(super) const VCLAIM_SLOT1_PRIMARY_CAP: usize = 384;
pub(super) const VCLAIM_SLOT2_DOMAIN_CAP: usize = 192;

pub(super) struct AnswerVerificationMetrics {
    pub(super) passed: AtomicU64,
    pub(super) soft_annotated: AtomicU64,
    pub(super) repaired_on_retry: AtomicU64,
    pub(super) safe_summary_fallback: AtomicU64,
    pub(super) hard_hallucination_blocked: AtomicU64,
    pub(super) numeric_mismatch_blocked: AtomicU64,
}

pub(super) static ANSWER_VERIFICATION_METRICS: AnswerVerificationMetrics =
    AnswerVerificationMetrics {
        passed: AtomicU64::new(0),
        soft_annotated: AtomicU64::new(0),
        repaired_on_retry: AtomicU64::new(0),
        safe_summary_fallback: AtomicU64::new(0),
        hard_hallucination_blocked: AtomicU64::new(0),
        numeric_mismatch_blocked: AtomicU64::new(0),
    };

pub(super) fn snapshot_answer_verification_metrics() -> Value {
    let passed = ANSWER_VERIFICATION_METRICS.passed.load(Ordering::Relaxed);
    let soft_annotated = ANSWER_VERIFICATION_METRICS
        .soft_annotated
        .load(Ordering::Relaxed);
    let repaired_on_retry = ANSWER_VERIFICATION_METRICS
        .repaired_on_retry
        .load(Ordering::Relaxed);
    let safe_summary_fallback = ANSWER_VERIFICATION_METRICS
        .safe_summary_fallback
        .load(Ordering::Relaxed);
    let hard_hallucination_blocked = ANSWER_VERIFICATION_METRICS
        .hard_hallucination_blocked
        .load(Ordering::Relaxed);
    let numeric_mismatch_blocked = ANSWER_VERIFICATION_METRICS
        .numeric_mismatch_blocked
        .load(Ordering::Relaxed);
    let total_verified = passed
        .saturating_add(soft_annotated)
        .saturating_add(repaired_on_retry)
        .saturating_add(safe_summary_fallback);
    let abstain_rate_pct = if total_verified == 0 {
        0.0
    } else {
        ((safe_summary_fallback as f64) * 100.0 / (total_verified as f64) * 100.0).round() / 100.0
    };
    json!({
        "passed": passed,
        "soft_annotated": soft_annotated,
        "repaired_on_retry": repaired_on_retry,
        "safe_summary_fallback": safe_summary_fallback,
        "hard_hallucination_blocked": hard_hallucination_blocked,
        "numeric_mismatch_blocked": numeric_mismatch_blocked,
        "total_verified": total_verified,
        "abstain_rate_pct": abstain_rate_pct,
        "abstain_rate_measured": total_verified > 0,
        "measurement_status": if total_verified == 0 { "not_measured" } else { "measured" },
    })
}

pub(super) fn merge_upstream_usage(base: Option<Value>, extra: Option<Value>) -> Option<Value> {
    match (base, extra) {
        (None, None) => None,
        (Some(b), None) => Some(b),
        (None, Some(e)) => Some(e),
        (Some(mut b), Some(e)) => {
            if let (Some(bo), Some(eo)) = (b.as_object_mut(), e.as_object()) {
                for key in [
                    "input_tokens",
                    "prompt_tokens",
                    "output_tokens",
                    "completion_tokens",
                    "cached_tokens",
                    "reasoning_tokens",
                    "total_tokens",
                ] {
                    let bv = bo.get(key).and_then(Value::as_u64);
                    let ev = eo.get(key).and_then(Value::as_u64);
                    if bv.is_some() || ev.is_some() {
                        bo.insert(
                            String::from(key),
                            json!(bv.unwrap_or(0).saturating_add(ev.unwrap_or(0))),
                        );
                    }
                }
                if let (Some(bc), Some(ec)) = (
                    bo.get("cost_usd").and_then(Value::as_f64),
                    eo.get("cost_usd").and_then(Value::as_f64),
                ) {
                    bo.insert(String::from("cost_usd"), json!(bc + ec));
                }
                if let Some(extra_calls) = eo.get("calls").and_then(Value::as_array) {
                    let mut merged_calls = bo
                        .get("calls")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    merged_calls.extend(extra_calls.iter().cloned());
                    bo.insert(String::from("calls"), Value::Array(merged_calls));
                }
            }
            Some(b)
        }
    }
}

pub(super) fn aggregate_turn_telemetry_from_trajectory(
    trajectory: &[Value],
) -> (Option<Value>, Vec<Value>) {
    let mut total_in: u64 = 0;
    let mut total_out: u64 = 0;
    let mut total_cached: u64 = 0;
    let mut total_reasoning: u64 = 0;
    let mut has_in = false;
    let mut has_out = false;
    let mut has_cached = false;
    let mut has_reasoning = false;
    let mut calls: Vec<Value> = Vec::new();

    for step in trajectory {
        let Some(obj) = step.as_object() else {
            continue;
        };
        let phase = obj.get("phase").and_then(Value::as_str).unwrap_or("");
        let title = obj.get("title").and_then(Value::as_str).unwrap_or(phase);
        let step_no = obj.get("step").and_then(Value::as_u64).unwrap_or(0);
        let dur_ms = obj.get("duration_ms").and_then(Value::as_u64);
        let model = obj
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let usage = obj.get("usage").and_then(Value::as_object);
        if let Some(u) = usage {
            let tin = u
                .get("input_tokens")
                .or_else(|| u.get("prompt_tokens"))
                .and_then(Value::as_u64);
            let tout = u
                .get("output_tokens")
                .or_else(|| u.get("completion_tokens"))
                .and_then(Value::as_u64);
            let tcached = u.get("cached_tokens").and_then(Value::as_u64);
            let treasoning = u.get("reasoning_tokens").and_then(Value::as_u64);
            if let Some(v) = tin {
                total_in = total_in.saturating_add(v);
                has_in = true;
            }
            if let Some(v) = tout {
                total_out = total_out.saturating_add(v);
                has_out = true;
            }
            if let Some(v) = tcached {
                total_cached = total_cached.saturating_add(v);
                has_cached = true;
            }
            if let Some(v) = treasoning {
                total_reasoning = total_reasoning.saturating_add(v);
                has_reasoning = true;
            }
            if let Some(sub_calls) = u.get("calls").and_then(Value::as_array) {
                if !sub_calls.is_empty() {
                    for sc in sub_calls {
                        let mut item = sc.clone();
                        if let Some(so) = item.as_object_mut() {
                            so.entry("step".to_string())
                                .or_insert_with(|| json!(step_no));
                            so.entry("phase".to_string())
                                .or_insert_with(|| json!(phase));
                            so.entry("title".to_string())
                                .or_insert_with(|| json!(title));
                        }
                        calls.push(item);
                    }
                    continue;
                }
            }
            if model.is_some() || tin.is_some() || tout.is_some() {
                calls.push(json!({
                    "step": step_no,
                    "phase": phase,
                    "title": title,
                    "model": model,
                    "duration_ms": dur_ms,
                    "input_tokens": tin,
                    "output_tokens": tout,
                    "cached_tokens": tcached,
                    "reasoning_tokens": treasoning,
                    "total_tokens": u.get("total_tokens").and_then(Value::as_u64).or_else(|| {
                        match (tin, tout) {
                            (Some(i), Some(o)) => Some(i.saturating_add(o)),
                            _ => None,
                        }
                    })
                }));
            }
        } else if let Some(m) = model {
            calls.push(json!({
                "step": step_no,
                "phase": phase,
                "title": title,
                "model": m,
                "duration_ms": dur_ms
            }));
        }
    }

    let agg_usage = if has_in || has_out {
        let mut map = serde_json::Map::new();
        map.insert(String::from("input_tokens"), json!(total_in));
        map.insert(String::from("output_tokens"), json!(total_out));
        if has_cached {
            map.insert(String::from("cached_tokens"), json!(total_cached));
        }
        if has_reasoning {
            map.insert(String::from("reasoning_tokens"), json!(total_reasoning));
        }
        map.insert(
            String::from("total_tokens"),
            json!(total_in.saturating_add(total_out)),
        );
        Some(Value::Object(map))
    } else {
        None
    };

    (agg_usage, calls)
}

#[cfg(test)]
pub(super) const TEMPLATE: &str = crate::template_loader::EMBEDDED_CHAT;
pub(super) const PANELS: [&str; 1] = ["command-deck-chat"];
pub(super) const MAX_CHAT_BODY_BYTES: usize = 64 * 1024;
pub(super) const MAX_UPSTREAM_SSE_BYTES: usize = 256 * 1024;
pub(super) const MAX_AUTH_HEADER_BYTES: usize = 4096;
pub(super) const MAX_CONCURRENT_CHAT_STREAMS: usize = 32;
pub(super) const LOCAL_SESSION_HEADER: &str = "x-fdai-local-session";

pub(super) const PANTHEON_AGENTS: [&str; 15] = [
    "Odin", "Huginn", "Heimdall", "Forseti", "Var", "Thor", "Vidar", "Bragi", "Njord", "Freyr",
    "Loki", "Mimir", "Muninn", "Saga", "Norns",
];

pub(super) const SEVEN_SAFEGUARDS: [&str; 7] = [
    "중단 조건",
    "롤백 검증",
    "영향 범위 제한",
    "드라이런 통과",
    "논리 타깃 잠금",
    "멱등성 키",
    "2단계 감사",
];

pub(super) static REQUEST_SEQ: AtomicU64 = AtomicU64::new(1);
pub(super) static ACTIVE_CHAT_STREAMS: AtomicUsize = AtomicUsize::new(0);
pub(super) static SHARED_HTTP_CLIENT: OnceLock<Client<ServiceHttpConnector, Full<Bytes>>> =
    OnceLock::new();

pub(super) type SharedChatStore = Arc<RwLock<ChatMemoryStore>>;

/// Turns that go to the model with their text.
const HISTORY_TURNS: usize = 10;
pub(super) const MAX_STORED_SESSIONS: usize = 64;
pub(super) const MAX_TURNS_PER_SESSION: usize = 200;

#[derive(Debug, Clone)]
pub(super) struct StoredChatTurn {
    pub(super) turn_index: usize,
    pub(super) request_id: String,
    pub(super) user_message: String,
    pub(super) assistant_answer: String,
    pub(super) context: String,
    pub(super) selected_node: String,
    pub(super) mode: String,
    pub(super) tier: String,
    pub(super) measurement_status: String,
    pub(super) source: String,
    pub(super) policy_guard: String,
    pub(super) model: Option<String>,
    pub(super) usage: Option<Value>,
    pub(super) model_calls: Vec<Value>,
    pub(super) elapsed_ms: u64,
    pub(super) recorded_at_iso: String,
    pub(super) recorded_at_kst: String,
    pub(super) trajectory: Vec<Value>,
    pub(super) citations: Vec<Value>,
    pub(super) proposal_draft: Option<Value>,
    pub(super) followups: Vec<String>,
    pub(super) session_insight: Option<Value>,
    pub(super) constitutional: Option<Value>,
    pub(super) surfaces: Vec<Value>,
    /// How the answer was checked. `None` for a turn saved before this was recorded.
    pub(super) verification: Option<Value>,
}

#[derive(Debug, Clone)]
pub(super) struct StoredChatSession {
    pub(super) id: String,
    /// Signed-in person who holds this conversation; empty on a local console.
    pub(super) owner: String,
    pub(super) title: String,
    pub(super) context: String,
    pub(super) selected_node: String,
    pub(super) created_at_iso: String,
    pub(super) updated_at_iso: String,
    pub(super) updated_at_kst: String,
    pub(super) turns: Vec<StoredChatTurn>,
}

#[derive(Debug, Default)]
pub(super) struct ChatMemoryStore {
    pub(super) sessions: VecDeque<StoredChatSession>,
}

pub(crate) fn now_utc_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // Civil date from Unix days (Howard Hinnant algorithm)
    let z = (secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    let rem = secs % 86_400;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    format!("{year:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

pub(super) fn make_session_title(prompt: &str) -> String {
    let clean = prompt.trim().replace('\n', " ");
    let mut out: String = clean.chars().take(42).collect();
    if clean.chars().count() > 42 {
        out.push('…');
    }
    if out.is_empty() {
        "새 운영 대화".to_string()
    } else {
        out
    }
}

pub(super) struct SessionHistoryContext {
    pub(super) turn_count: usize,
    pub(super) messages: Vec<Value>,
    pub(super) prior_identifiers: Vec<String>,
}

pub(super) fn extract_ascii_ident_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in
        text.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/')))
    {
        let t = word.trim_matches(|c: char| matches!(c, '.' | '-' | '_'));
        if t.len() >= 4
            && t.len() <= 96
            && t.contains('-')
            && t.bytes().any(|b| b.is_ascii_alphabetic())
            && !out.iter().any(|x: &String| x.eq_ignore_ascii_case(t))
        {
            out.push(t.to_string());
            if out.len() >= 48 {
                break;
            }
        }
    }
    out
}

pub(super) fn serialize_stored_session(sess: &StoredChatSession) -> Value {
    let turns: Vec<Value> = sess
        .turns
        .iter()
        .map(|t| {
            json!({
                "session_id": sess.id,
                "turn_index": t.turn_index,
                "request_id": t.request_id,
                "user_message": t.user_message,
                "assistant_answer": t.assistant_answer,
                "context": t.context,
                "selected_node": t.selected_node,
                "mode": t.mode,
                "tier": t.tier,
                "measurement_status": t.measurement_status,
                "source": t.source,
                "policy_guard": t.policy_guard,
                "model": t.model,
                "usage": t.usage,
                "model_calls": t.model_calls,
                "elapsed_ms": t.elapsed_ms,
                "recorded_at": t.recorded_at_iso,
                "recorded_at_kst": t.recorded_at_kst,
                "trajectory": t.trajectory,
                "citations": t.citations,
                "proposal_draft": t.proposal_draft,
                "followups": t.followups,
                "session_insight": t.session_insight,
                "constitutional": t.constitutional,
                "surfaces": t.surfaces,
                "verification": t.verification
            })
        })
        .collect();
    json!({
        "found": true,
        "session_id": sess.id,
        "owner": sess.owner,
        "title": sess.title,
        "context": sess.context,
        "selected_node": sess.selected_node,
        "updated_at": sess.updated_at_iso,
        "updated_at_kst": sess.updated_at_kst,
        "turns": turns
    })
}

pub(super) async fn load_session_history_context(
    store: &SharedChatStore,
    db: &crate::db::DbHandle,
    session_id: &str,
    viewer: &PrivateDataViewer,
) -> SessionHistoryContext {
    let clean = session_id.trim();
    if clean.is_empty() {
        return SessionHistoryContext {
            turn_count: 0,
            messages: Vec::new(),
            prior_identifiers: Vec::new(),
        };
    }

    // CHAT-W03: Resolve `"active"` sentinel to the most recently updated in-memory or persisted session
    let resolved_session_id: String = if clean == "active" {
        let mem_latest = {
            let guard = store.read().await;
            guard
                .sessions
                .iter()
                .find(|s| viewer.may_access(&s.owner))
                .map(|s| s.id.clone())
        };
        if let Some(id) = mem_latest {
            id
        } else if db.is_configured() {
            list_persisted_chat_sessions(db, viewer, "")
                .await
                .into_iter()
                .next()
                .and_then(|v| v.get("id").and_then(Value::as_str).map(String::from))
                .unwrap_or_default()
        } else {
            String::new()
        }
    } else {
        clean.to_string()
    };
    if resolved_session_id.is_empty() {
        return SessionHistoryContext {
            turn_count: 0,
            messages: Vec::new(),
            prior_identifiers: Vec::new(),
        };
    }

    drop_stale_session(store, db, &resolved_session_id).await;

    // 1. Try in-memory store first (keep (user, answer, verified_for_whitelist) triples)
    // CHAT-W26: Only promote identifiers from turns whose verification passed/repaired (never fail_closed/unverified)
    let mut triples: Vec<(String, String, bool)> = {
        let guard = store.read().await;
        guard
            .sessions
            .iter()
            .find(|s| s.id == resolved_session_id && viewer.may_access(&s.owner))
            .map(|s| {
                s.turns
                    .iter()
                    .map(|t| {
                        if t.model.as_deref().is_some_and(is_runtime_placeholder_model) {
                            return (t.user_message.clone(), String::new(), false);
                        }
                        let is_verified_turn_for_whitelist = t.measurement_status == "measured"
                            && t.policy_guard != "read_only_mutation_blocked"
                            && t.policy_guard != "fail_closed_verified_evidence"
                            && !t.source.contains("fallback");
                        (
                            t.user_message.clone(),
                            t.assistant_answer.clone(),
                            is_verified_turn_for_whitelist,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    };

    // 2. Fall back to PostgreSQL `state_kv` persisted session so refresh / restart keeps multi-turn context
    if triples.is_empty() && db.is_configured() {
        if let Some(persisted) = load_persisted_chat_session(db, &resolved_session_id)
            .await
            .filter(|v| viewer.may_access(persisted_session_owner(v)))
        {
            if let Some(turns) = persisted.get("turns").and_then(Value::as_array) {
                for t in turns {
                    let u = t
                        .get("user_message")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let is_placeholder = t
                        .get("model")
                        .and_then(Value::as_str)
                        .is_some_and(is_runtime_placeholder_model);
                    let a = t
                        .get("assistant_answer")
                        .and_then(Value::as_str)
                        .filter(|_| !is_placeholder)
                        .unwrap_or("")
                        .trim();
                    let ms = t
                        .get("measurement_status")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let pg = t.get("policy_guard").and_then(Value::as_str).unwrap_or("");
                    let src = t.get("source").and_then(Value::as_str).unwrap_or("");
                    let is_verified_turn_for_whitelist = ms == "measured"
                        && pg != "read_only_mutation_blocked"
                        && pg != "fail_closed_verified_evidence"
                        && !src.contains("fallback");
                    if !u.is_empty() || !a.is_empty() {
                        triples.push((
                            u.to_string(),
                            a.to_string(),
                            is_verified_turn_for_whitelist,
                        ));
                    }
                }
            }
        }
    }

    let turn_count = triples.len();
    let keep_start = turn_count.saturating_sub(HISTORY_TURNS);
    let recent = &triples[keep_start..];
    let mut messages = Vec::with_capacity(recent.len() * 2 + 1);
    if keep_start > 0 {
        // The model must not take the turns that it sees for the whole conversation.
        let asked: Vec<String> = triples[..keep_start]
            .iter()
            .rev()
            .take(20)
            .rev()
            .map(|(u, ..)| u.chars().take(80).collect())
            .collect();
        messages.push(json!({ "role": "user", "content": format!(
            "[{keep_start} earlier turns of this conversation are not included here. If the question needs one of them, say that it is too far back and ask for it again. Earlier questions: {}]",
            sanitize_prompt_contract_markers(&redact_sensitive_text(&asked.join(" / ")))
        ) }));
    }
    let mut prior_identifiers: Vec<String> = Vec::new();
    for (i, (u, a, verified_wl)) in recent.iter().enumerate() {
        // "The seventh one" mostly points at a list in one of the last two answers.
        let answer_chars = if i + 2 >= recent.len() { 6000 } else { 1600 };
        let u_trim: String = u.chars().take(2000).collect();
        let mut a_trim: String = a.chars().take(answer_chars).collect();
        if a.chars().count() > answer_chars {
            a_trim.push_str("\n[the rest of this answer is not included]");
        }
        let u_safe = sanitize_prompt_contract_markers(&redact_sensitive_text(&u_trim));
        let a_safe = sanitize_prompt_contract_markers(&redact_sensitive_text(&a_trim));
        if !u_safe.is_empty() {
            messages.push(json!({ "role": "user", "content": u_safe }));
            if *verified_wl {
                for id in extract_ascii_ident_tokens(&u_safe) {
                    if !prior_identifiers
                        .iter()
                        .any(|x| x.eq_ignore_ascii_case(&id))
                        && prior_identifiers.len() < 48
                    {
                        prior_identifiers.push(id);
                    }
                }
            }
        }
        if !a_safe.is_empty() {
            messages.push(json!({ "role": "assistant", "content": a_safe }));
            if *verified_wl {
                for id in extract_ascii_ident_tokens(&a_safe) {
                    if !prior_identifiers
                        .iter()
                        .any(|x| x.eq_ignore_ascii_case(&id))
                        && prior_identifiers.len() < 48
                    {
                        prior_identifiers.push(id);
                    }
                }
            }
        }
    }

    SessionHistoryContext {
        turn_count,
        messages,
        prior_identifiers,
    }
}

pub(super) fn persisted_session_owner(session: &Value) -> &str {
    session.get("owner").and_then(Value::as_str).unwrap_or("")
}

async fn may_write_session(
    store: &SharedChatStore,
    db: Option<&crate::db::DbHandle>,
    req: &ParsedStreamRequest,
) -> bool {
    let in_memory = {
        let guard = store.read().await;
        guard
            .sessions
            .iter()
            .find(|s| s.id == req.session_id)
            .map(|s| req.viewer.may_access(&s.owner))
    };
    if let Some(allowed) = in_memory {
        return allowed;
    }
    let Some(dbh) = db.filter(|d| d.is_configured()) else {
        return true;
    };
    load_persisted_chat_session(dbh, &req.session_id)
        .await
        .is_none_or(|v| req.viewer.may_access(persisted_session_owner(&v)))
}

#[allow(clippy::too_many_arguments)]
/// Another Console may have added turns to this conversation, or deleted it. Its record is newer than
/// the copy in memory then, and the copy goes, so that no turn is overwritten.
pub(super) async fn drop_stale_session(store: &SharedChatStore, db: &crate::db::DbHandle, session_id: &str) {
    let in_memory = {
        let guard = store.read().await;
        guard.sessions.iter().find(|s| s.id == session_id).map(|s| s.updated_at_iso.clone())
    };
    let Some(in_memory) = in_memory.filter(|_| db.is_configured()) else {
        return;
    };
    let stored = crate::repos::chat::persisted_chat_session_time(db, session_id).await;
    if stored.is_some_and(|at| at.is_none_or(|at| at > in_memory)) {
        store.write().await.sessions.retain(|s| s.id != session_id);
    }
}

pub(super) async fn persist_chat_turn(
    store: &SharedChatStore,
    db: Option<&crate::db::DbHandle>,
    req: &ParsedStreamRequest,
    answer: &str,
    measurement_status: &str,
    source: &str,
    policy_guard: &str,
    model: Option<&str>,
    elapsed_ms: u64,
    trajectory: &[Value],
    citations: &[Value],
    proposal_draft: &Option<Value>,
    followups: &[String],
    session_insight: Option<Value>,
    constitutional: Option<Value>,
    surfaces: Vec<Value>,
    verification: Option<Value>,
) -> (String, usize, bool) {
    let names_no_session = req.session_id.trim().is_empty() || req.session_id == "active";
    // Continuing a conversation that belongs to someone else starts a new one instead of adding to
    // or overwriting theirs.
    let sid = if names_no_session || !may_write_session(store, db, req).await {
        let seq = REQUEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let ts_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        format!("conv-{ts_ms}-{seq}")
    } else {
        req.session_id.clone()
    };
    let now_iso = now_utc_iso();
    let now_kst = format_iso_utc_to_kst(&now_iso);

    // If session is not in memory (e.g. after server restart), hydrate prior turns from PostgreSQL `state_kv`
    // before appending the new turn so multi-turn history on a resumed session URL is never overwritten.
    if let Some(dbh) = db {
        drop_stale_session(store, dbh, &sid).await;
    }
    let in_mem_exists = {
        let guard = store.read().await;
        guard.sessions.iter().any(|s| s.id == sid)
    };
    let persisted_seed: Option<StoredChatSession> = if !in_mem_exists {
        if let Some(dbh) = db.filter(|d| d.is_configured()) {
            load_persisted_chat_session(dbh, &sid).await.map(|v| {
                let title = v
                    .get("title")
                    .and_then(Value::as_str)
                    .map(String::from)
                    .unwrap_or_else(|| make_session_title(&req.raw_prompt));
                let ctx = v
                    .get("context")
                    .and_then(Value::as_str)
                    .unwrap_or(&req.context)
                    .to_string();
                let node = v
                    .get("selected_node")
                    .and_then(Value::as_str)
                    .unwrap_or(&req.selected_node)
                    .to_string();
                let turns: Vec<StoredChatTurn> = v
                    .get("turns")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .enumerate()
                            .map(|(i, t)| StoredChatTurn {
                                turn_index: t
                                    .get("turn_index")
                                    .and_then(Value::as_u64)
                                    .map(|n| n as usize)
                                    .unwrap_or(i),
                                request_id: t
                                    .get("request_id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                user_message: t
                                    .get("user_message")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                assistant_answer: t
                                    .get("assistant_answer")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                context: t
                                    .get("context")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                selected_node: t
                                    .get("selected_node")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                mode: t
                                    .get("mode")
                                    .and_then(Value::as_str)
                                    .unwrap_or("operator")
                                    .to_string(),
                                tier: t
                                    .get("tier")
                                    .and_then(Value::as_str)
                                    .unwrap_or("auto")
                                    .to_string(),
                                measurement_status: t
                                    .get("measurement_status")
                                    .and_then(Value::as_str)
                                    .unwrap_or("measured")
                                    .to_string(),
                                source: t
                                    .get("source")
                                    .and_then(Value::as_str)
                                    .unwrap_or("postgres-state-kv")
                                    .to_string(),
                                policy_guard: t
                                    .get("policy_guard")
                                    .and_then(Value::as_str)
                                    .unwrap_or("read_only_enforced")
                                    .to_string(),
                                model: t.get("model").and_then(Value::as_str).map(String::from),
                                usage: t.get("usage").filter(|v| v.is_object()).cloned(),
                                model_calls: t
                                    .get("model_calls")
                                    .and_then(Value::as_array)
                                    .cloned()
                                    .unwrap_or_default(),
                                elapsed_ms: t
                                    .get("elapsed_ms")
                                    .and_then(Value::as_u64)
                                    .unwrap_or(0),
                                recorded_at_iso: t
                                    .get("recorded_at")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                recorded_at_kst: t
                                    .get("recorded_at_kst")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                trajectory: t
                                    .get("trajectory")
                                    .and_then(Value::as_array)
                                    .cloned()
                                    .unwrap_or_default(),
                                citations: t
                                    .get("citations")
                                    .and_then(Value::as_array)
                                    .cloned()
                                    .unwrap_or_default(),
                                proposal_draft: t
                                    .get("proposal_draft")
                                    .filter(|p| !p.is_null())
                                    .cloned(),
                                followups: t
                                    .get("followups")
                                    .and_then(Value::as_array)
                                    .map(|f| {
                                        f.iter()
                                            .filter_map(|x| x.as_str().map(String::from))
                                            .collect()
                                    })
                                    .unwrap_or_default(),
                                session_insight: t
                                    .get("session_insight")
                                    .filter(|v| !v.is_null())
                                    .cloned(),
                                constitutional: t
                                    .get("constitutional")
                                    .filter(|v| !v.is_null())
                                    .cloned(),
                                surfaces: t
                                    .get("surfaces")
                                    .and_then(Value::as_array)
                                    .cloned()
                                    .unwrap_or_default(),
                                verification: t
                                    .get("verification")
                                    .filter(|v| !v.is_null())
                                    .cloned(),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                StoredChatSession {
                    id: sid.clone(),
                    owner: persisted_session_owner(&v).to_string(),
                    title,
                    context: ctx,
                    selected_node: node,
                    created_at_iso: v
                        .get("updated_at")
                        .and_then(Value::as_str)
                        .unwrap_or(&now_iso)
                        .to_string(),
                    updated_at_iso: now_iso.clone(),
                    updated_at_kst: now_kst.clone(),
                    turns,
                }
            })
        } else {
            None
        }
    } else {
        None
    };

    let display_user_msg = sanitize_prompt_contract_markers(&redact_sensitive_text(
        if req.raw_prompt.trim().is_empty() {
            &req.prompt
        } else {
            &req.raw_prompt
        },
    ));

    let (turn_index, snapshot_to_persist) = {
        let mut guard = store.write().await;
        let pos = guard.sessions.iter().position(|s| s.id == sid);
        let mut session = if let Some(idx) = pos {
            guard.sessions.remove(idx).unwrap_or(StoredChatSession {
                id: sid.clone(),
                owner: req.viewer.owner_id().to_string(),
                title: make_session_title(&display_user_msg),
                context: req.context.clone(),
                selected_node: req.selected_node.clone(),
                created_at_iso: now_iso.clone(),
                updated_at_iso: now_iso.clone(),
                updated_at_kst: now_kst.clone(),
                turns: Vec::new(),
            })
        } else if let Some(seed) = persisted_seed {
            seed
        } else {
            StoredChatSession {
                id: sid.clone(),
                owner: req.viewer.owner_id().to_string(),
                title: make_session_title(&display_user_msg),
                context: req.context.clone(),
                selected_node: req.selected_node.clone(),
                created_at_iso: now_iso.clone(),
                updated_at_iso: now_iso.clone(),
                updated_at_kst: now_kst.clone(),
                turns: Vec::new(),
            }
        };

        if session.owner.is_empty() {
            session.owner = req.viewer.owner_id().to_string();
        }
        let turn_index = session.turns.len();
        session.updated_at_iso = now_iso.clone();
        session.updated_at_kst = now_kst.clone();
        let focus_summary_for_history = req
            .focus_context
            .as_ref()
            .map(|fc| {
                let title = if !fc.display_title.is_empty() {
                    fc.display_title.as_str()
                } else {
                    fc.entity_id.as_str()
                };
                if title.is_empty() {
                    req.context.clone()
                } else {
                    format!("{} · [focus:{}:{}]", req.context, fc.entity_kind, title)
                        .chars()
                        .take(180)
                        .collect()
                }
            })
            .unwrap_or_else(|| req.context.clone());
        session.context = focus_summary_for_history.clone();
        session.selected_node = req.selected_node.clone();
        let (agg_usage, agg_model_calls) = aggregate_turn_telemetry_from_trajectory(trajectory);
        session.turns.push(StoredChatTurn {
            turn_index,
            request_id: req.request_id.clone(),
            user_message: display_user_msg,
            assistant_answer: answer.to_string(),
            context: focus_summary_for_history,
            selected_node: req.selected_node.clone(),
            mode: req.mode.clone(),
            tier: req.tier.clone(),
            measurement_status: measurement_status.to_string(),
            source: source.to_string(),
            policy_guard: policy_guard.to_string(),
            model: model.map(String::from),
            usage: agg_usage,
            model_calls: agg_model_calls,
            elapsed_ms,
            recorded_at_iso: now_iso,
            recorded_at_kst: now_kst,
            trajectory: trajectory.to_vec(),
            citations: citations.to_vec(),
            proposal_draft: proposal_draft.clone(),
            followups: followups.to_vec(),
            session_insight,
            constitutional,
            surfaces,
            verification,
        });
        if session.turns.len() > MAX_TURNS_PER_SESSION {
            let drop_cnt = session.turns.len() - MAX_TURNS_PER_SESSION;
            session.turns.drain(0..drop_cnt);
        }
        let snap = serialize_stored_session(&session);
        guard.sessions.push_front(session);
        while guard.sessions.len() > MAX_STORED_SESSIONS {
            guard.sessions.pop_back();
        }
        (turn_index, snap)
    };

    // The person is told when the turn is only in the memory of this Console, so the write is awaited.
    let saved = match db.filter(|d| d.is_configured()) {
        Some(dbh) => {
            let _lease = try_acquire_chat_write_lease();
            tokio::time::timeout(
                Duration::from_secs(5),
                upsert_persisted_chat_session(dbh, &sid, &snapshot_to_persist),
            )
            .await
            .unwrap_or(false)
        }
        None => false,
    };
    (sid, turn_index, saved)
}

pub(super) async fn list_stored_session_values(
    store: &SharedChatStore,
    filter_norm: &str,
    q_norm: &str,
    viewer: &PrivateDataViewer,
) -> Vec<Value> {
    if filter_norm == "incidents" || filter_norm == "unread" || filter_norm == "starred" {
        return Vec::new();
    }
    let guard = store.read().await;
    guard
        .sessions
        .iter()
        .filter(|s| viewer.may_access(&s.owner))
        .filter(|s| {
            if !q_norm.is_empty() {
                let has = |text: &str| text.to_lowercase().contains(q_norm);
                return has(&s.id)
                    || has(&s.title)
                    || has(&s.context)
                    || s.turns.iter().any(|t| has(&t.user_message) || has(&t.assistant_answer));
            }
            true
        })
        .map(|s| {
            let last_turn = s.turns.last();
            let last_summary = last_turn
                .map(|t| t.assistant_answer.chars().take(120).collect::<String>())
                .unwrap_or_default();
            json!({
                "id": s.id,
                "record_kind": "user_session",
                "category": "conversations",
                "title": s.title,
                "display_title": s.title,
                "subtitle": format!("대화 {}턴 · {}", s.turns.len(), s.updated_at_kst),
                "display_subtitle": format!("대화 {}턴", s.turns.len()),
                "context": s.context,
                "selected_node": s.selected_node,
                "summary": last_summary,
                "human_summary": last_summary,
                "turn_count": s.turns.len(),
                "created_at": s.created_at_iso,
                "updated_at": s.updated_at_iso,
                "updated_at_kst": s.updated_at_kst,
                "state": "active",
                "human_state": "활성",
                "unread": false,
                "starred": false,
                "measurement_status": last_turn.map(|t| t.measurement_status.as_str()).unwrap_or("measured"),
                "measurement_state": last_turn.map(|t| t.measurement_status.as_str()).unwrap_or("measured"),
                "source": last_turn.map(|t| t.source.as_str()).unwrap_or("console-v1-rust")
            })
        })
        .collect()
}

#[derive(Debug, Deserialize, Default)]
pub(super) struct SessionsQuery {
    #[serde(default)]
    pub(super) filter: Option<String>,
    #[serde(default)]
    pub(super) q: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
pub(super) struct ContextQuery {
    #[serde(default)]
    pub(super) panel: Option<String>,
    #[serde(default)]
    pub(super) node: Option<String>,
}

#[derive(Debug, Default)]
pub(super) struct SafeAuthHeaders {
    pub(super) authorization: Option<String>,
    pub(super) local_session: Option<String>,
    /// The Azure sign-in that the person lent to this one question. It goes to Core and nowhere else.
    pub(super) azure_once: Option<LentSignIn>,
    /// The lent sign-in belongs to somebody else than the person who is signed in to the Console.
    pub(super) lent_by_other: bool,
    /// FDAI repeats the question of a person by itself, so nobody is signed in.
    pub(super) repeated: bool,
}

impl SafeAuthHeaders {
    /// What tells the operator service who asks. A question that FDAI repeats has no sign-in: it comes with
    /// the service tokens of the installation and its purpose, which opens the chat and nothing else.
    pub(super) async fn to_operator(&self, upstream: &crate::upstream::UpstreamClient) -> Vec<(&'static str, String)> {
        let authorization = match &self.authorization {
            Some(own) => Some(own.clone()),
            None => upstream.resolve_effective_auth(None).await,
        };
        let mut headers: Vec<(&'static str, String)> = Vec::new();
        if let Some(own) = authorization {
            headers.push(("authorization", own));
        } else if self.repeated {
            let tokens = crate::domains::operations::mandatory_readiness_api::CoreServiceTokens::from_env();
            let (purpose, question) = fdai_http_runtime::SCHEDULED_QUESTION;
            headers.extend(tokens.headers().into_iter().filter(|(_, token)| !token.is_empty()).map(|(name, token)| (name, token.to_string())));
            headers.push((purpose, question.to_string()));
        }
        if let Some(session) = &self.local_session {
            headers.push((LOCAL_SESSION_HEADER, session.clone()));
        }
        headers
    }
}

/// Never shown, also not in a debug line.
pub(super) struct LentSignIn(pub(super) String);

impl std::fmt::Debug for LentSignIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LentSignIn")
    }
}

#[derive(Debug)]
pub(super) struct ParsedStreamRequest {
    pub(super) request_id: String,
    pub(super) session_id: String,
    pub(super) prompt: String,
    pub(super) raw_prompt: String,
    pub(super) typo_corrections: Vec<(String, String)>,
    pub(super) mode: String,
    pub(super) tier: String,
    pub(super) context: String,
    pub(super) selected_node: String,
    pub(super) busy_mode: String,
    pub(super) attachments: Vec<String>,
    /// The name of this answer while it runs, for words that are added to it.
    pub(super) run_id: Option<String>,
    pub(super) attachment_analysis_token: Option<String>,
    /// Token and name of the file that an earlier question of this conversation came with.
    pub(super) kept_attachment: Option<(String, String)>,
    pub(super) mutation_blocked: bool,
    pub(super) include_visuals: bool,
    pub(super) focus_context: Option<fdai_domain_core::chat_focus_grounding::ChatFocusContext>,
    pub(super) prior_user_prompt: Option<String>,
    /// FDAI agents that the operator named with `@`.
    pub(super) asked_agents: Vec<&'static str>,
    /// ID and name of the resources that the operator picked with `#`.
    pub(super) asked_resources: Vec<(String, String)>,
    /// What the operator had open when asking.
    pub(super) screen_text: super::screen_text::ScreenText,
    pub(super) viewer: PrivateDataViewer,
    /// The plan of the last time, when FDAI asks a question again.
    pub(super) plan_again: Option<Value>,
    /// The team procedures to follow instead of the saved ones, when somebody tries one.
    pub(super) trial_procedures: Option<Vec<crate::repos::chat::procedures::Procedure>>,
    /// Calls to outside tools that the person agreed to for this question.
    pub(super) agreed_calls: Vec<Value>,
    /// Virtual machines in which the person let the fixed commands run, each with `target` and `service`.
    pub(super) agreed_inside: Vec<Value>,
    /// The IDs of Azure for the subscriptions in stored IDs.
    pub(super) azure_ids: super::azure_ids::AzureIds,
}

#[derive(Debug)]
pub(super) struct UpstreamStreamResult {
    pub(super) reachable: bool,
    pub(super) status: u16,
    pub(super) answer: Option<String>,
    pub(super) model: Option<String>,
    pub(super) source: Option<String>,
    pub(super) usage: Option<Value>,
    pub(super) verification: Option<Value>,
    pub(super) prompt: Option<Value>,
    pub(super) elapsed_ms: u64,
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct ChatTurnTimings {
    pub(super) intent_ms: u64,
    pub(super) db_query_ms: Option<u64>,
    pub(super) prompt_assembly_ms: u64,
    pub(super) generation_ms: u64,
    pub(super) total_ms: u64,
}

pub(super) struct StreamLeaseGuard;

impl StreamLeaseGuard {
    pub(super) fn try_acquire(limit: usize) -> Option<Self> {
        let mut current = ACTIVE_CHAT_STREAMS.load(Ordering::Acquire);
        loop {
            if current >= limit {
                return None;
            }
            match ACTIVE_CHAT_STREAMS.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(Self),
                Err(observed) => current = observed,
            }
        }
    }
}

impl Drop for StreamLeaseGuard {
    fn drop(&mut self) {
        ACTIVE_CHAT_STREAMS.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(super) fn shared_http_client() -> &'static Client<ServiceHttpConnector, Full<Bytes>> {
    SHARED_HTTP_CLIENT.get_or_init(|| {
        build_service_http_client(
            Duration::from_millis(1_500),
            16,
            Duration::from_secs(60),
        )
    })
}

fn header_matches_request_host(candidate_host: &str, headers: &HeaderMap) -> bool {
    let mut allowed_hosts = Vec::with_capacity(2);
    if let Some(host_raw) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) {
        let host = host_raw.trim().to_ascii_lowercase();
        if !host.is_empty() {
            allowed_hosts.push(host);
        }
    }
    if let Some(xfh_raw) = headers
        .get("x-forwarded-host")
        .and_then(|v| v.to_str().ok())
    {
        if let Some(first) = xfh_raw.split(',').next() {
            let xfh = first.trim().to_ascii_lowercase();
            if !xfh.is_empty() && !xfh.chars().any(char::is_control) {
                allowed_hosts.push(xfh);
            }
        }
    }
    if allowed_hosts.is_empty() {
        return crate::mutation_auth::is_loopback_host_str(candidate_host);
    }
    allowed_hosts.iter().any(|h| {
        candidate_host == h
            || (crate::mutation_auth::is_loopback_host_str(candidate_host)
                && crate::mutation_auth::is_loopback_host_str(h))
    })
}

pub(super) fn validate_same_origin_write_request(headers: &HeaderMap) -> Result<(), &'static str> {
    if let Some(sfs) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
        if sfs.trim().eq_ignore_ascii_case("cross-site") {
            return Err("csrf_cross_site_blocked");
        }
    }
    if let Some(origin_raw) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        let origin = origin_raw.trim().to_ascii_lowercase();
        if origin.is_empty() || origin == "null" {
            return Err("csrf_invalid_origin");
        }
        let after_scheme = origin
            .strip_prefix("https://")
            .or_else(|| origin.strip_prefix("http://"))
            .unwrap_or("");
        if after_scheme.is_empty() || after_scheme.contains(['/', '?', '#']) {
            return Err("csrf_invalid_origin");
        }
        if !header_matches_request_host(after_scheme, headers) {
            return Err("csrf_origin_mismatch");
        }
    } else if let Some(ref_raw) = headers.get(header::REFERER).and_then(|v| v.to_str().ok()) {
        let trimmed = ref_raw.trim().to_ascii_lowercase();
        let ref_host = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
            .and_then(|rest| rest.split(['/', '?', '#']).next())
            .unwrap_or("");
        if ref_host.is_empty() {
            return Err("csrf_invalid_origin");
        }
        if !header_matches_request_host(ref_host, headers) {
            return Err("csrf_origin_mismatch");
        }
    }
    Ok(())
}

/// Chat itself is open to every role. A chat action that changes what other people see, or that
/// reaches Azure, also needs the role that the same change needs elsewhere.
pub(super) async fn require_chat_action_role(
    state: &AppState,
    headers: &HeaderMap,
    policy: crate::mutation_auth::MutationAuthPolicy,
) -> Result<(), Box<Response>> {
    crate::mutation_auth::verify_mutation_auth(headers, state.db.is_configured(), policy)
        .await
        .map(|_| ())
        .map_err(|(status, code)| {
            Box::new(secure_json_response(
                status,
                json!({ "ok": false, "error": code, "execution_authority": false }),
            ))
        })
}

pub(super) fn apply_security_headers(headers: &mut HeaderMap, request_id: Option<&str>) {
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static(
            "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
        ),
    );
    headers.insert(
        HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=(), payment=()"),
    );
    if let Some(req_id) = request_id {
        if let Ok(val) = HeaderValue::from_str(req_id) {
            headers.insert(HeaderName::from_static("x-request-id"), val);
        }
    }
}

pub(super) fn secure_json_response(status: StatusCode, payload: Value) -> Response {
    let mut resp = (status, Json(payload)).into_response();
    apply_security_headers(resp.headers_mut(), None);
    resp
}

pub fn panel_ids() -> &'static [&'static str] {
    &PANELS
}

pub fn router() -> Router<AppState> {
    let store: SharedChatStore = Arc::new(RwLock::new(ChatMemoryStore::default()));
    Router::new()
        .route("/chat", get(page_chat))
        .route("/chat/sessions/{id}", get(page_chat_session))
        .route("/api/v1/chat/health", get(api_chat_health))
        .route("/api/v1/chat/feedback", post(super::turn_record::api_chat_feedback))
        .route("/api/v1/chat/check-commands", post(super::az_commands::check))
        .route("/api/v1/chat/ratings", get(super::ratings::api_chat_ratings))
        .route("/api/v1/chat/usage", get(super::usage::api_usage))
        .route("/api/v1/incidents/studies", get(super::incident_studies::api_studies).post(super::incident_studies::api_study_start))
        .route("/api/v1/incidents/studies/settings", post(super::incident_studies::api_study_settings))
        .route("/api/v1/chat/sessions", get(api_chat_sessions))
        .route(
            "/api/v1/chat/sessions/{id}/turns",
            get(api_chat_session_turns),
        )
        .route(
            "/api/v1/chat/sessions/{id}",
            delete(api_chat_session_delete).patch(api_chat_session_rename),
        )
        .route("/api/v1/chat/context", get(api_chat_context))
        .route(
            "/api/v1/chat/memory",
            get(api_chat_memory_get).post(api_chat_memory_merge),
        )
        .route(
            "/api/v1/chat/reports",
            get(api_chat_reports_list).post(api_chat_reports_save),
        )
        .route("/api/v1/chat/reports/{id}", delete(super::living_reports::api_report_delete))
        .route("/api/v1/chat/reports/{id}/refresh", post(super::living_reports::api_report_refresh))
        .route("/api/v1/chat/reports/{id}/file", get(super::living_reports::api_report_file))
        .route("/api/v1/chat/answer-channels", get(super::answer_delivery::api_answer_channels))
        .route("/api/v1/chat/sessions/{id}/turns/{turn}/file", get(super::answer_delivery::api_answer_file))
        .route("/api/v1/chat/sessions/{id}/turns/{turn}/outside-forms", get(super::outside_writes::api_outside_forms))
        .route("/api/v1/chat/outside-writes", post(super::outside_writes::api_outside_write))
        .route("/api/v1/chat/outside-entries", get(super::outside_entries::api_entries))
        .route("/api/v1/chat/outside-entries/read", post(super::outside_entries::api_entries_read))
        .route("/api/v1/chat/sessions/{id}/turns/{turn}/send", post(super::answer_delivery::api_answer_send))
        .route(
            "/api/v1/chat/distill-rule",
            get(api_chat_distill_rules_list).post(api_chat_distill_rule_create),
        )
        .route("/api/v1/chat/ui-action", post(api_chat_ui_action))
        .route(
            "/api/v1/chat/support-tickets/preflight",
            get(api_chat_support_preflight),
        )
        .route(
            "/api/v1/chat/support-tickets/classifications",
            get(api_chat_support_classifications),
        )
        .route(
            "/api/v1/chat/support-tickets/draft",
            post(api_chat_support_draft),
        )
        .route(
            "/api/v1/chat/support-tickets/submit",
            post(api_chat_support_submit),
        )
        .route(
            "/api/v1/chat/self-knowledge",
            get(api_chat_self_knowledge_get),
        )
        .route(
            "/api/v1/chat/self-knowledge/refresh",
            post(api_chat_self_knowledge_refresh),
        )
        .route(
            "/api/v1/chat/analyze-attachment",
            post(api_chat_analyze_attachment).layer(axum::extract::DefaultBodyLimit::max(
                MAX_CHAT_ATTACHMENT_BYTES,
            )),
        )
        .route("/api/v1/chat/steer", post(super::steering::api_chat_steer))
        .route("/api/v1/chat/join-attachments", post(super::chat_attachment_together::api_chat_join_attachments))
        .route(
            "/api/v1/chat/attachments/{token}/export.xlsx",
            get(api_chat_attachment_export_xlsx),
        )
        .route(
            "/api/v1/chat/attachments/{token}/easm.html",
            get(api_chat_attachment_export_easm_html),
        )
        .route(
            "/api/v1/chat/attachments/{token}/easm.pdf",
            get(api_chat_attachment_export_easm_pdf),
        )
        .route(
            "/api/v1/chat/attachments/{token}/easm.xlsx",
            get(api_chat_attachment_export_easm_xlsx),
        )
        .route(
            "/api/v1/chat/cli-summary/export.xlsx",
            post(api_chat_cli_summary_post_export_xlsx).layer(
                axum::extract::DefaultBodyLimit::max(MAX_CHAT_ATTACHMENT_BYTES),
            ),
        )
        .route("/api/v1/chat/stream", post(api_chat_stream))
        .route("/api/v1/chat/messages", post(api_chat_messages))
        .route("/api/v1/chat/checks", get(super::regular_checks::api_checks).post(super::regular_checks::api_check_create))
        .route(
            "/api/v1/chat/checks/{id}",
            axum::routing::patch(super::regular_checks::api_check_change).delete(super::regular_checks::api_check_delete),
        )
        .route("/api/v1/chat/checks/{id}/run", post(super::regular_checks::api_check_run))
        .route("/api/v1/chat/checks/{id}/key", post(super::regular_checks::api_check_key))
        .route(super::outside_calls::PATH, post(super::outside_calls::api_outside_call))
        .route("/api/v1/chat/procedures", get(super::procedures::api_procedures).post(super::procedures::api_procedure_create))
        .route("/api/v1/chat/procedures/trials", post(super::procedure_trials::api_procedure_trial))
        .route("/api/v1/chat/procedures/trials/{id}", get(super::procedure_trials::api_procedure_trial_state))
        .route("/api/v1/chat/procedures/past-incidents", post(super::procedures::api_procedure_past))
        .route(
            "/api/v1/chat/procedures/{id}",
            axum::routing::patch(super::procedures::api_procedure_change).delete(super::procedures::api_procedure_delete),
        )
        .route("/api/v1/chat/queries", get(super::saved_queries::api_queries).post(super::saved_queries::api_query_create))
        .route(
            "/api/v1/chat/queries/{id}",
            axum::routing::patch(super::saved_queries::api_query_change).delete(super::saved_queries::api_query_delete),
        )
        .route(
            "/api/v1/operations/background-tasks",
            post(super::investigations::api_investigation_start),
        )
        .route(
            "/api/v1/operations/background-tasks/{id}/cancel",
            post(super::investigations::api_investigation_cancel),
        )
        .route(
            "/api/v1/chat/benchmark/health",
            get(api_chat_benchmark_health),
        )
        .route("/api/v1/chat/benchmark", post(api_chat_benchmark))
        .route(
            "/api/v1/chat/benchmark/outcome",
            post(api_chat_benchmark_outcome),
        )
        .route(
            "/api/v1/chat/benchmark/episode",
            post(api_chat_benchmark_episode),
        )
        .route(
            "/api/v1/chat/benchmark/rl-state",
            get(api_chat_benchmark_rl_state),
        )
        .route(
            "/api/v1/chat/benchmark/verify-submission",
            post(api_chat_benchmark_verify_submission),
        )
        .route(
            "/api/v1/chat/benchmark/topology-rca",
            post(api_chat_benchmark_topology_rca),
        )
        .route(
            "/api/v1/chat/benchmark/t1-case",
            post(api_chat_benchmark_t1_case),
        )
        .route(
            "/api/v1/chat/benchmark/v1/chat/completions",
            post(api_chat_benchmark_openai_compat),
        )
        .route(
            "/api/v1/chat/benchmark/judge/v1/chat/completions",
            post(api_chat_benchmark_judge_openai_compat),
        )
        .layer(Extension(store))
}

pub(super) const MAX_CHAT_WRITE_CONCURRENCY: usize = 8;
pub(super) static ACTIVE_CHAT_WRITES: AtomicUsize = AtomicUsize::new(0);

pub(super) struct ChatWriteLease;
impl Drop for ChatWriteLease {
    fn drop(&mut self) {
        ACTIVE_CHAT_WRITES.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(super) fn try_acquire_chat_write_lease() -> Option<ChatWriteLease> {
    if ACTIVE_CHAT_WRITES.fetch_add(1, Ordering::SeqCst) >= MAX_CHAT_WRITE_CONCURRENCY {
        ACTIVE_CHAT_WRITES.fetch_sub(1, Ordering::SeqCst);
        return None;
    }
    Some(ChatWriteLease)
}

/// Strip control chars, internal prompt-contract markers, and sensitive secrets from memory entries
/// to block persistent prompt poisoning through `/api/v1/chat/memory`.
pub(super) fn sanitize_memory_learning_text(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
        .take(600)
        .collect();
    let stripped = cleaned
        .replace("[EPISTEMIC CONTRACT", "[quoted-contract")
        .replace("[VERIFIED ABSENCE", "[quoted-absence")
        .replace("[AUTOMATIC V-CLAIM", "[quoted-vclaim")
        .replace("--- FDAI Measured Evidence", "--- quoted-evidence")
        .replace("<system>", "[system]")
        .replace("</system>", "[/system]");
    redact_sensitive_text(&stripped)
}

pub(super) fn redact_memory_payload(mem: &mut Value) {
    if let Some(entries) = mem.get_mut("entries").and_then(Value::as_array_mut) {
        for e in entries {
            if let Some(obj) = e.as_object_mut() {
                for key in ["topic", "content"] {
                    if let Some(raw) = obj.get(key).and_then(Value::as_str).map(String::from) {
                        obj.insert(
                            String::from(key),
                            Value::String(redact_sensitive_text(&raw)),
                        );
                    }
                }
                if let Some(revs) = obj.get_mut("prior_revisions").and_then(Value::as_array_mut) {
                    for rev in revs {
                        if let Some(robj) = rev.as_object_mut() {
                            if let Some(raw) = robj
                                .get("content")
                                .and_then(Value::as_str)
                                .map(String::from)
                            {
                                robj.insert(
                                    String::from("content"),
                                    Value::String(redact_sensitive_text(&raw)),
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn redact_live_report_entry(rep: &mut Value) {
    if let Some(obj) = rep.as_object_mut() {
        for key in ["title", "content"] {
            if let Some(raw) = obj.get(key).and_then(Value::as_str).map(String::from) {
                obj.insert(
                    String::from(key),
                    Value::String(redact_sensitive_text(&raw)),
                );
            }
        }
    }
}

pub(super) fn normalize_report_verification_status(raw: &str) -> &'static str {
    match raw.trim() {
        "v_claim_passed" => "v_claim_passed",
        "v_claim_retried_passed" => "v_claim_retried_passed",
        "fail_closed_verified_evidence" | "confirmed_summary" => "confirmed_summary",
        "verified" | "measured" => "verified",
        _ => "not-measured",
    }
}

pub(super) async fn api_chat_memory_get(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let viewer = private_data_viewer(&state, &headers).await;
    let loaded = load_safe_versioned_memory(&state.db, viewer.owner_id()).await;
    let measured = loaded.is_ok();
    let mut mem = loaded
        .unwrap_or_else(|_| json!({ "version": 0, "entries": [], "read_before_write": true }));
    redact_memory_payload(&mut mem);
    secure_json_response(
        StatusCode::OK,
        json!({
            "measurement_status": if measured { "measured" } else { "not-measured" },
            "read_only_boundary": true,
            "read_before_write": true,
            "overwritten_without_read": false,
            "memory": mem
        }),
    )
}

pub(super) async fn api_chat_memory_merge(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return secure_json_response(
            StatusCode::FORBIDDEN,
            json!({ "merged": false, "error": code }),
        );
    }
    if let Err(refused) = require_chat_action_role(
        &state,
        &headers,
        crate::mutation_auth::MutationAuthPolicy::operator_write(),
    )
    .await
    {
        return *refused;
    }
    let Some(_write_lease) = try_acquire_chat_write_lease() else {
        return secure_json_response(
            StatusCode::TOO_MANY_REQUESTS,
            json!({ "error": "memory write concurrency limit exceeded" }),
        );
    };
    let raw = match to_bytes(body, MAX_CHAT_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => {
            return secure_json_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                json!({ "error": "memory payload exceeds cap" }),
            );
        }
    };
    let parsed: Value = match serde_json::from_slice(&raw) {
        Ok(v) => v,
        Err(_) => {
            return secure_json_response(
                StatusCode::BAD_REQUEST,
                json!({ "error": "invalid JSON" }),
            );
        }
    };
    let raw_topic = parsed.get("topic").and_then(Value::as_str).unwrap_or("");
    let raw_learning = parsed
        .get("learning")
        .or_else(|| parsed.get("content"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if detect_mutation_intent(raw_topic)
        || detect_mutation_intent(raw_learning)
        || detect_sensitive_exfiltration_intent(raw_topic)
        || detect_sensitive_exfiltration_intent(raw_learning)
    {
        return secure_json_response(
            StatusCode::FORBIDDEN,
            json!({
                "merged": false,
                "error": "memory_poisoning_blocked",
                "message": "Memory entries cannot contain mutation commands or credential exfiltration payloads"
            }),
        );
    }
    let topic = sanitize_memory_learning_text(raw_topic);
    let learning = sanitize_memory_learning_text(raw_learning);
    let src_sid = sanitize_session_id(parsed.get("session_id").and_then(Value::as_str), "manual");
    let forget = parsed.get("forget").and_then(Value::as_bool) == Some(true);
    if topic.is_empty() || (learning.is_empty() && !forget) {
        return secure_json_response(
            StatusCode::BAD_REQUEST,
            json!({ "error": "topic and learning are required" }),
        );
    }
    let viewer = private_data_viewer(&state, &headers).await;
    let learning = if forget { "" } else { learning.as_str() };
    let mut updated =
        match merge_safe_versioned_memory(&state.db, viewer.owner_id(), &topic, learning, &src_sid).await {
            Ok(updated) => updated,
            Err(code) => {
                let status = match code.as_str() {
                    "note_not_found" => StatusCode::NOT_FOUND,
                    "too_many_notes" => StatusCode::CONFLICT,
                    _ => StatusCode::SERVICE_UNAVAILABLE,
                };
                return secure_json_response(status, json!({ "merged": false, "error": code }));
            }
        };
    redact_memory_payload(&mut updated);
    secure_json_response(
        StatusCode::OK,
        json!({
            "merged": true,
            "read_before_write": true,
            "overwritten_without_read": false,
            "memory": updated
        }),
    )
}

pub(super) async fn api_chat_reports_list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let viewer = private_data_viewer(&state, &headers).await;
    let mut reports = list_chat_live_reports(&state.db).await;
    // A saved answer may quote a private conversation. Older reports have no owner and stay visible
    // to the Owner role only, like older conversations.
    reports.retain(|r| viewer.may_access(persisted_session_owner(r)));
    let reports: Vec<Value> = reports.into_iter().map(super::living_reports::shown).collect();
    secure_json_response(
        StatusCode::OK,
        json!({
            "measurement_status": if state.db.is_configured() { "measured" } else { "not-measured" },
            "count": reports.len(),
            "can_save": state.db.mutations_allowed(),
            "reports": reports
        }),
    )
}

pub(super) async fn api_chat_reports_save(
    State(state): State<AppState>,
    Extension(store): Extension<SharedChatStore>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if let Err(code) = validate_same_origin_write_request(&headers) {
        return secure_json_response(
            StatusCode::FORBIDDEN,
            json!({ "saved": false, "error": code }),
        );
    }
    if let Err(refused) = require_chat_action_role(
        &state,
        &headers,
        crate::mutation_auth::MutationAuthPolicy::operator_write(),
    )
    .await
    {
        return *refused;
    }
    let Some(_write_lease) = try_acquire_chat_write_lease() else {
        return secure_json_response(
            StatusCode::TOO_MANY_REQUESTS,
            json!({ "error": "report write concurrency limit exceeded" }),
        );
    };
    let raw = match to_bytes(body, MAX_CHAT_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => {
            return secure_json_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                json!({ "error": "report payload exceeds cap" }),
            );
        }
    };
    let parsed: Value = match serde_json::from_slice(&raw) {
        Ok(v) => v,
        Err(_) => {
            return secure_json_response(
                StatusCode::BAD_REQUEST,
                json!({ "error": "invalid JSON" }),
            );
        }
    };
    let title = sanitize_prompt_contract_markers(&sanitize_live_stream_delta(
        parsed
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("채팅 실측 분석 리포트")
            .trim(),
    ));
    let content = sanitize_prompt_contract_markers(&sanitize_live_stream_delta(
        parsed
            .get("content")
            .or_else(|| parsed.get("answer"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim(),
    ));
    if content.is_empty() {
        return secure_json_response(
            StatusCode::BAD_REQUEST,
            json!({ "error": "report content is required" }),
        );
    }
    let session_id =
        sanitize_session_id(parsed.get("session_id").and_then(Value::as_str), "active");
    let turn_index = parsed
        .get("turn_index")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let v_status = normalize_report_verification_status(
        parsed
            .get("verification_status")
            .and_then(Value::as_str)
            .unwrap_or("unverified"),
    );
    let ts_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = REQUEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let report_id = format!("rep-{ts_ms}-{seq}");
    let now_iso = now_utc_iso();
    let payload = json!({
        "report_id": report_id,
        "title": title.chars().take(140).collect::<String>(),
        "content": content.chars().take(12_000).collect::<String>(),
        "session_id": session_id,
        "turn_index": turn_index,
        "source_url": format!("/chat/sessions/{session_id}#turn-{turn_index}"),
        "reports_href": "/chat?view=reports",
        "verification_status": v_status,
        "recorded_at": now_iso,
        "recorded_at_kst": format_iso_utc_to_kst(&now_iso),
        "owner": private_data_viewer(&state, &headers).await.owner_id(),
        "read_only_boundary": true
    });
    let payload = super::living_reports::with_question(&state, &store, &headers, payload, &parsed).await;
    match save_chat_live_report(&state.db, &report_id, &payload).await {
        Ok(saved) => secure_json_response(
            StatusCode::OK,
            json!({
                "saved": true,
                "report_id": report_id,
                "reports_href": "/chat?view=reports",
                "report": super::living_reports::shown(saved)
            }),
        ),
        Err(reason) => secure_json_response(
            StatusCode::OK,
            json!({
                "saved": false,
                "reason": reason,
                "reports_href": "/chat?view=reports"
            }),
        ),
    }
}
