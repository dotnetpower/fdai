// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Registered change requests and calendar entries: what a person enters, the steps that follow, and
//! who did each of them when.
//!
//! A request only says that people plan a change. The Console and the Core never carry it out.
//! Every write stores the record of the person in the same statement, so none is saved without it.

use std::collections::{BTreeMap, HashMap};

use fdai_contracts::change_management::{ChangeRequestContract, ChangeWindowContract};
use fdai_contracts::digest::sha256_hex_raw;
use fdai_domain_core::change_alerts::{
    ChangeAlertMode, CHANGE_ALERT_SETTINGS_KEY, CHANGE_ALERT_STATE_KEY,
};
use fdai_domain_core::change_management::{
    detect_change_conflicts, evaluate_five_change_gates, find_blocking_freeze_windows,
    is_valid_change_transition, ChangeGateInputs,
};
use fdai_http_runtime::pg_adapter::pg_quote_literal;
use serde::Deserialize;
use serde_json::{json, Value};

use super::changes::{default_standard_templates, fetch_change_calendar, fetch_change_requests};
use crate::db::{cell_i64, cell_str, DbHandle};
use crate::mutation_auth::MutationActor;

const RECORD_KEY_PREFIX: &str = "change-record:";
const MAX_RECORDS: usize = 2000;
const DAY_MS: i64 = 86_400_000;
const MAX_REQUEST_DAYS: i64 = 30;
const MAX_WINDOW_DAYS: i64 = 366;

/// Why nothing was saved: a code that the screen explains in words.
pub type Refusal = (u16, &'static str);
const NOT_SAVED: Refusal = (503, "change_not_saved");

#[derive(Debug, Deserialize)]
pub struct NewChangeRequest {
    /// Chosen once by the form, so that a repeated answer does not register the request twice.
    pub form_id: String,
    pub change_model: String,
    pub risk_tier: String,
    pub target_scope: String,
    pub summary: String,
    pub start_ms: i64,
    pub end_ms: i64,
    #[serde(default)]
    pub way_back: String,
    /// The prepared procedure of a standard change.
    #[serde(default)]
    pub template_id: String,
    #[serde(default)]
    pub ticket: String,
}

#[derive(Debug, Deserialize)]
pub struct NewChangeWindow {
    pub form_id: String,
    pub window_kind: String,
    pub title: String,
    /// Empty for every target.
    #[serde(default)]
    pub target_scope: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub timezone: String,
    #[serde(default)]
    pub emergency_allowed: bool,
}

/// What a person does with a registered request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Approve,
    Reject,
    Withdraw,
    Start,
    Finish,
    Confirm,
    Undo,
}

impl Step {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        Some(match raw {
            "approve" => Self::Approve,
            "reject" => Self::Reject,
            "withdraw" => Self::Withdraw,
            "start" => Self::Start,
            "finish" => Self::Finish,
            "confirm" => Self::Confirm,
            "undo" => Self::Undo,
            _ => return None,
        })
    }

    /// An approval or a refusal needs an Approver or an Owner.
    #[must_use]
    pub const fn is_decision(self) -> bool {
        matches!(self, Self::Approve | Self::Reject)
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Reject => "reject",
            Self::Withdraw => "withdraw",
            Self::Start => "start",
            Self::Finish => "finish",
            Self::Confirm => "confirm",
            Self::Undo => "undo",
        }
    }

    const fn target_state(self) -> &'static str {
        match self {
            Self::Approve => "approved",
            Self::Reject | Self::Withdraw => "rejected",
            Self::Start => "implementing",
            Self::Finish => "verifying",
            Self::Confirm => "closed",
            Self::Undo => "rolled_back",
        }
    }

    const fn needs_reason(self) -> bool {
        matches!(self, Self::Reject | Self::Undo)
    }
}

fn written(raw: &str, min: usize, max: usize, code: &'static str) -> Result<String, Refusal> {
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().any(char::is_control) || !(min..=max).contains(&text.chars().count()) {
        return Err((422, code));
    }
    if crate::domains::settings::contains_secret_pattern(&text) {
        return Err((422, "secret_in_text"));
    }
    Ok(text)
}

fn form_id(raw: &str) -> Result<&str, Refusal> {
    let ok = (8..=64).contains(&raw.len()) && raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    ok.then_some(raw).ok_or((400, "form_id_invalid"))
}

fn period(start_ms: i64, end_ms: i64, now_ms: i64, max_days: i64) -> Result<(), Refusal> {
    if start_ms <= 0 || end_ms <= start_ms {
        return Err((422, "end_before_start"));
    }
    if end_ms <= now_ms {
        return Err((422, "period_is_over"));
    }
    if end_ms - start_ms > max_days * DAY_MS || start_ms > now_ms + 2 * 366 * DAY_MS {
        return Err((422, "period_too_long"));
    }
    Ok(())
}

/// The stored ID of a target, which must be in the inventory.
async fn known_target(db: &DbHandle, raw: &str) -> Result<String, Refusal> {
    let id = raw.trim().trim_end_matches('/').to_ascii_lowercase();
    if id.is_empty() || id.len() > 500 || id.chars().any(|c| c.is_control() || c == '*') {
        return Err((422, "target_unknown"));
    }
    let q_id = pg_quote_literal(&id);
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=the only value is a quoted literal
    let sql = format!("SELECT 1 FROM ontology_resource WHERE object_type = 'Resource' AND lower(id) = {q_id} LIMIT 1");
    match db.query_readonly(&sql).await {
        Ok(found) if found.rows.is_empty() => Err((422, "target_unknown")),
        Ok(_) => Ok(id),
        Err(_) => Err((503, "inventory_not_read")),
    }
}

fn short_id(prefix: &str, actor: &MutationActor, form_id: &str) -> String {
    let digest = sha256_hex_raw(format!("{}|{form_id}", actor.id).as_bytes());
    format!("{prefix}-{}", digest[..10].to_ascii_uppercase())
}

/// The key and the content of the record that says who did what.
fn record_of(subject: &str, action: &str, actor: &MutationActor, now_ms: i64, more: Value) -> (String, String) {
    let nonce = sha256_hex_raw(format!("{subject}|{action}|{}|{now_ms}", actor.id).as_bytes());
    let mut record = json!({
        "subject_id": subject, "action": action, "actor_id": actor.id, "actor_name": actor.name, "at_ms": now_ms,
    });
    if let (Some(all), Some(extra)) = (record.as_object_mut(), more.as_object()) {
        all.extend(extra.clone());
    }
    (format!("{RECORD_KEY_PREFIX}{subject}:{now_ms:013}:{}", &nonce[..8]), record.to_string())
}

/// Runs `change`, a statement that returns the changed rows as `id`, and stores the record with it.
async fn save(db: &DbHandle, change: &str, record: &(String, String)) -> Result<bool, Refusal> {
    let (key, value) = (pg_quote_literal(&record.0), pg_quote_literal(&record.1));
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=the callers build the statement from quoted literals and numbers
    let sql = format!(
        "WITH changed AS ({change}), noted AS ( \
             INSERT INTO state_kv (key, value, updated_at) SELECT {key}, {value}::jsonb, NOW() FROM changed \
         ) SELECT count(*) FROM changed"
    );
    if db.save_change_record(&sql).await.map_err(|error| {
        eprintln!("change registration: {error}");
        if matches!(error.as_str(), "db_writes_disabled" | "runtime_5432_write_guard") {
            (503, "console_may_not_write")
        } else {
            NOT_SAVED
        }
    })? {
        return Ok(true);
    }
    // A statement that was sent twice over a broken connection finds its own work done.
    let sql = format!("SELECT 1 FROM state_kv WHERE key = {key}");
    Ok(db.query_readonly(&sql).await.is_ok_and(|found| !found.rows.is_empty()))
}

/// Whether the same form was saved before, with the same content.
async fn replayed(db: &DbHandle, id: &str, digest: &str) -> Result<Value, Refusal> {
    let records = fetch_records(db).await.ok_or(NOT_SAVED)?;
    let first = records.get(id).and_then(|all| all.iter().find(|r| r["action"] == "register"));
    match first {
        Some(record) if record["digest"] == digest => Ok(json!({ "id": id, "replayed": true })),
        _ => Err((409, "form_already_used")),
    }
}

/// How many people must approve, by the rule of the change checks.
fn approvals_needed(request: &ChangeRequestContract) -> u8 {
    let clear = ChangeGateInputs {
        policy_what_if_passed: true,
        policy_what_if_fresh: true,
        baseline_drift_clear: true,
        blast_radius_limit: 1,
        all_seven_safeguards_ready: true,
        ..ChangeGateInputs::default()
    };
    let asked = ChangeRequestContract { promotion_mode: String::from("enforce"), ..request.clone() };
    evaluate_five_change_gates(&asked, &clear, None, None).0.quorum_required.max(1)
}

pub async fn register_request(
    db: &DbHandle,
    form: &NewChangeRequest,
    actor: &MutationActor,
    now_ms: i64,
) -> Result<Value, Refusal> {
    let form_id = form_id(&form.form_id)?;
    if !matches!(form.change_model.as_str(), "standard" | "normal" | "emergency") {
        return Err((422, "type_invalid"));
    }
    if form.risk_tier == "A4" {
        return Err((422, "risk_always_denied"));
    }
    if !matches!(form.risk_tier.as_str(), "A1" | "A2" | "A3") {
        return Err((422, "risk_invalid"));
    }
    let summary = written(&form.summary, 5, 300, "summary_length")?;
    let ticket = written(&form.ticket, 0, 120, "ticket_length")?;
    period(form.start_ms, form.end_ms, now_ms, MAX_REQUEST_DAYS)?;
    let way_back = if form.change_model == "standard" {
        let template = default_standard_templates()
            .into_iter()
            .find(|t| t.template_id == form.template_id)
            .ok_or((422, "procedure_unknown"))?;
        if form.risk_tier > template.max_risk_tier {
            return Err((422, "risk_above_procedure"));
        }
        template.rollback_contract_id
    } else {
        written(&form.way_back, 5, 500, "way_back_length")?
    };
    let target = known_target(db, &form.target_scope).await?;
    let id = short_id("CHG", actor, form_id);
    let digest = sha256_hex_raw(
        json!([form.change_model, form.risk_tier, target, summary, form.start_ms, form.end_ms, way_back, ticket])
            .to_string()
            .as_bytes(),
    );
    let requested_by: String = actor.name.as_deref().unwrap_or(&actor.id).chars().take(256).collect();
    let request = ChangeRequestContract {
        change_id: id.clone(),
        change_model: form.change_model.clone(),
        state: String::from("pending_approval"),
        risk_tier: form.risk_tier.clone(),
        promotion_mode: String::from("shadow"),
        target_scope: target.clone(),
        affected_resources: vec![target.clone()],
        summary: summary.clone(),
        requested_by: requested_by.clone(),
        rollback_ref: way_back.clone(),
        idempotency_key: format!("console:{id}"),
        evidence_digest: digest.clone(),
        ..ChangeRequestContract::default()
    };
    request.validate().map_err(|_| (422, "request_invalid"))?;
    let needed = approvals_needed(&request);
    let q = pg_quote_literal;
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=every text is a quoted literal, the rest are numbers
    let change = format!(
        "INSERT INTO change_request (change_id, change_model, state, risk_tier, promotion_mode, target_scope, \
           affected_resources, summary, requested_by, planned_start_utc, planned_end_utc, rollback_ref, \
           idempotency_key, evidence_digest, quorum_required, quorum_approved, external_ticket_ref) \
         VALUES ({}, {}, 'pending_approval', {}, 'shadow', {}, {}::jsonb, {}, {}, to_timestamp({} / 1000.0), \
           to_timestamp({} / 1000.0), {}, {}, {}, {needed}, 0, NULLIF({}, '')) \
         ON CONFLICT DO NOTHING RETURNING change_id",
        q(&id), q(&form.change_model), q(&form.risk_tier), q(&target), q(&json!([target]).to_string()), q(&summary),
        q(&requested_by), form.start_ms, form.end_ms, q(&way_back), q(&request.idempotency_key), q(&digest), q(&ticket),
    );
    let record = record_of(&id, "register", actor, now_ms, json!({ "digest": digest, "template_id": form.template_id }));
    if save(db, &change, &record).await? {
        return Ok(json!({ "id": id, "approvals_needed": needed }));
    }
    replayed(db, &id, &digest).await
}

pub async fn register_window(
    db: &DbHandle,
    form: &NewChangeWindow,
    actor: &MutationActor,
    now_ms: i64,
) -> Result<Value, Refusal> {
    let form_id = form_id(&form.form_id)?;
    let title = written(&form.title, 2, 120, "title_length")?;
    period(form.start_ms, form.end_ms, now_ms, MAX_WINDOW_DAYS)?;
    let zone_ok = (1..=64).contains(&form.timezone.len())
        && form.timezone.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_+-".contains(&b));
    if !zone_ok {
        return Err((422, "timezone_invalid"));
    }
    let pattern = if form.target_scope.trim().is_empty() {
        String::from("*")
    } else {
        format!("{}/*", known_target(db, &form.target_scope).await?)
    };
    let id = short_id("WIN", actor, form_id);
    let window = ChangeWindowContract {
        window_id: id.clone(),
        window_kind: form.window_kind.clone(),
        title: title.clone(),
        scope_pattern: pattern.clone(),
        start_utc: format!("{:013}", form.start_ms),
        end_utc: format!("{:013}", form.end_ms),
        timezone: form.timezone.clone(),
        emergency_override_allowed: form.emergency_allowed,
        active: true,
    };
    window.validate().map_err(|_| (422, "window_invalid"))?;
    let digest = sha256_hex_raw(
        json!([form.window_kind, title, pattern, form.start_ms, form.end_ms, form.emergency_allowed])
            .to_string()
            .as_bytes(),
    );
    let q = pg_quote_literal;
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=every text is a quoted literal, the rest are numbers
    let change = format!(
        "INSERT INTO change_window (window_id, window_kind, title, scope_pattern, start_utc, end_utc, timezone, \
           emergency_override_allowed, active) \
         VALUES ({}, {}, {}, {}, to_timestamp({} / 1000.0), to_timestamp({} / 1000.0), {}, {}, TRUE) \
         ON CONFLICT DO NOTHING RETURNING window_id",
        q(&id), q(&form.window_kind), q(&title), q(&pattern), form.start_ms, form.end_ms, q(&form.timezone),
        form.emergency_allowed,
    );
    let record = record_of(&id, "register", actor, now_ms, json!({ "digest": digest }));
    if save(db, &change, &record).await? {
        return Ok(json!({ "id": id }));
    }
    replayed(db, &id, &digest).await
}

/// The kind of a calendar entry, or `None` when there is none with this ID.
pub async fn window_kind(db: &DbHandle, id: &str) -> Result<Option<String>, Refusal> {
    let sql = format!("SELECT window_kind FROM change_window WHERE window_id = {}", pg_quote_literal(id));
    let found = db.query_readonly(&sql).await.map_err(|_| NOT_SAVED)?;
    Ok(found.rows.first().map(|row| cell_str(row, 0)))
}

/// Ending a freeze lets every change through, so only an owner may do it, as for a single change.
/// A maintenance entry protects nothing.
pub fn may_switch_off(kind: &str, actor: &MutationActor) -> Result<(), Refusal> {
    if kind == "maintenance" || actor.owner { Ok(()) } else { Err((403, "freeze_off_needs_owner")) }
}

/// Ends a calendar entry early. It stays in the list as switched off.
pub async fn switch_window_off(
    db: &DbHandle,
    id: &str,
    reason: &str,
    actor: &MutationActor,
    now_ms: i64,
) -> Result<Value, Refusal> {
    let reason = written(reason, 2, 300, "reason_length")?;
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=the only value is a quoted literal
    let change = format!(
        "UPDATE change_window SET active = FALSE WHERE window_id = {} AND active AND end_utc > NOW() RETURNING window_id",
        pg_quote_literal(id)
    );
    let record = record_of(id, "switch_off", actor, now_ms, json!({ "reason": reason }));
    if save(db, &change, &record).await? {
        return Ok(json!({ "id": id }));
    }
    Err((409, "window_already_over"))
}

struct Stored {
    request: ChangeRequestContract,
    start_ms: i64,
    end_ms: i64,
}

async fn stored_request(db: &DbHandle, id: &str) -> Result<Stored, Refusal> {
    let sql = format!(
        "SELECT change_model, state, risk_tier, target_scope, requested_by, quorum_required, quorum_approved, \
           COALESCE(floor(extract(epoch FROM planned_start_utc) * 1000)::bigint, 0), \
           COALESCE(floor(extract(epoch FROM planned_end_utc) * 1000)::bigint, 0), affected_resources::text \
         FROM change_request WHERE change_id = {}",
        pg_quote_literal(id)
    );
    let found = db.query_readonly(&sql).await.map_err(|_| NOT_SAVED)?;
    let row = found.rows.first().ok_or((404, "request_unknown"))?;
    let number = |at: usize| cell_i64(row, at).unwrap_or(0);
    let (start_ms, end_ms) = (number(7), number(8));
    Ok(Stored {
        request: ChangeRequestContract {
            change_id: id.to_string(),
            change_model: cell_str(row, 0),
            state: cell_str(row, 1),
            risk_tier: cell_str(row, 2),
            target_scope: cell_str(row, 3),
            requested_by: cell_str(row, 4),
            quorum_required: u8::try_from(number(5)).unwrap_or(u8::MAX),
            quorum_approved: u8::try_from(number(6)).unwrap_or(0),
            planned_start_utc: if start_ms > 0 { format!("{start_ms:013}") } else { String::new() },
            planned_end_utc: if end_ms > 0 { format!("{end_ms:013}") } else { String::new() },
            affected_resources: serde_json::from_str(&cell_str(row, 9)).unwrap_or_default(),
            ..ChangeRequestContract::default()
        },
        start_ms,
        end_ms,
    })
}

/// The freezes that a request runs into.
struct FreezesHit {
    /// All of them.
    all: Vec<String>,
    /// Without the ones that let an emergency pass with its usual approvals.
    holding: Vec<String>,
}

async fn freezes_hit(db: &DbHandle, request: &ChangeRequestContract) -> Result<FreezesHit, Refusal> {
    let sql = "SELECT window_id, window_kind, scope_pattern, emergency_override_allowed, \
                 floor(extract(epoch FROM start_utc) * 1000)::bigint, floor(extract(epoch FROM end_utc) * 1000)::bigint \
               FROM change_window WHERE active AND end_utc > NOW() AND window_kind IN ('freeze', 'blackout')";
    let found = db.query_readonly(sql).await.map_err(|_| (503, "calendar_not_read"))?;
    let windows: Vec<ChangeWindowContract> = found
        .rows
        .iter()
        .map(|row| ChangeWindowContract {
            window_id: cell_str(row, 0),
            window_kind: cell_str(row, 1),
            scope_pattern: cell_str(row, 2),
            emergency_override_allowed: cell_str(row, 3) == "t",
            start_utc: format!("{:013}", cell_i64(row, 4).unwrap_or(0)),
            end_utc: format!("{:013}", cell_i64(row, 5).unwrap_or(0)),
            active: true,
            ..ChangeWindowContract::default()
        })
        .collect();
    let planned = ChangeRequestContract { change_model: String::from("normal"), ..request.clone() };
    Ok(FreezesHit {
        all: find_blocking_freeze_windows(&planned, &windows),
        holding: find_blocking_freeze_windows(request, &windows),
    })
}

/// Refuses a change that runs into another change of the same target.
async fn no_other_change(db: &DbHandle, request: &ChangeRequestContract) -> Result<(), Refusal> {
    let sql = "SELECT change_id, floor(extract(epoch FROM planned_start_utc) * 1000)::bigint, \
                 floor(extract(epoch FROM planned_end_utc) * 1000)::bigint, affected_resources::text \
               FROM change_request WHERE state IN ('approved', 'implementing', 'verifying') \
                 AND planned_start_utc IS NOT NULL AND planned_end_utc IS NOT NULL";
    let found = db.query_readonly(sql).await.map_err(|_| (503, "calendar_not_read"))?;
    let peers: Vec<ChangeRequestContract> = found
        .rows
        .iter()
        .map(|row| ChangeRequestContract {
            change_id: cell_str(row, 0),
            planned_start_utc: format!("{:013}", cell_i64(row, 1).unwrap_or(0)),
            planned_end_utc: format!("{:013}", cell_i64(row, 2).unwrap_or(0)),
            affected_resources: serde_json::from_str(&cell_str(row, 3)).unwrap_or_default(),
            state: String::from("approved"),
            ..ChangeRequestContract::default()
        })
        .collect();
    if detect_change_conflicts(request, &peers, &BTreeMap::new()).iter().any(|c| c.blocking) {
        return Err((409, "other_change_in_the_way"));
    }
    Ok(())
}

pub async fn take_step(
    db: &DbHandle,
    id: &str,
    step: Step,
    reason: &str,
    actor: &MutationActor,
    now_ms: i64,
) -> Result<Value, Refusal> {
    let reason = written(reason, if step.needs_reason() { 2 } else { 0 }, 300, "reason_length")?;
    let Stored { request, start_ms, end_ms } = stored_request(db, id).await?;
    let records = fetch_records(db).await.ok_or(NOT_SAVED)?.remove(id).unwrap_or_default();
    let did = |action: &str| records.iter().any(|r| r["action"] == action && r["actor_id"] == actor.id.as_str());
    let is_requester = did("register")
        || request.requested_by == actor.id
        || actor.name.as_deref().is_some_and(|name| name.eq_ignore_ascii_case(&request.requested_by));
    if !is_valid_change_transition(&request.state, step.target_state())
        || (step == Step::Approve && request.state != "pending_approval")
    {
        return Err((409, "state_moved_on"));
    }
    // The freezes that an owner let this request through, from the stored approvals.
    let mut let_through: Vec<String> = records
        .iter()
        .filter(|r| r["action"] == "approve")
        .flat_map(|r| r["let_through"].as_array().into_iter().flatten())
        .filter_map(|id| id.as_str().map(String::from))
        .collect();
    let mut let_through_now: Vec<String> = Vec::new();
    match step {
        Step::Approve => {
            if is_requester {
                return Err((403, "own_request"));
            }
            if did("approve") {
                return Err((409, "already_approved_by_you"));
            }
            if request.risk_tier == "A4" {
                return Err((422, "risk_always_denied"));
            }
            if end_ms <= now_ms {
                return Err((409, "period_is_over"));
            }
            let freezes = freezes_hit(db, &request).await?;
            if actor.owner {
                let_through_now.clone_from(&freezes.all);
                let_through.extend(freezes.all);
            }
            if freezes.holding.iter().any(|id| !let_through.contains(id)) {
                return Err((403, "freeze_needs_owner"));
            }
            no_other_change(db, &request).await?;
        }
        Step::Withdraw if !is_requester => return Err((403, "not_your_request")),
        Step::Start => {
            if now_ms < start_ms {
                return Err((409, "too_early"));
            }
            if end_ms <= now_ms {
                return Err((409, "period_is_over"));
            }
            if freezes_hit(db, &request).await?.holding.iter().any(|id| !let_through.contains(id)) {
                return Err((409, "freeze_in_the_way"));
            }
            no_other_change(db, &request).await?;
        }
        _ => {}
    }
    let seen = request.quorum_approved;
    let approved = seen.saturating_add(u8::from(step == Step::Approve));
    // In a freeze the approval of one owner is enough for every type of change.
    let needed = if let_through_now.is_empty() { request.quorum_required } else { 1 };
    let state = if step == Step::Approve && approved < needed.max(1) {
        "pending_approval"
    } else {
        step.target_state()
    };
    // The state and the count are the ones that were judged above. If they moved, nothing is saved.
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=the ID is a quoted literal, the states are fixed words and the rest are numbers
    let change = format!(
        "UPDATE change_request SET state = '{state}', quorum_approved = {approved}, quorum_required = {needed}, updated_at = NOW() \
         WHERE change_id = {} AND state = {} AND quorum_approved = {seen} RETURNING change_id",
        pg_quote_literal(id),
        pg_quote_literal(&request.state),
    );
    let mut more = json!({ "reason": reason, "state": state });
    if !let_through_now.is_empty() {
        more["let_through"] = json!(let_through_now);
    }
    let record = record_of(id, step.name(), actor, now_ms, more);
    if save(db, &change, &record).await? {
        return Ok(json!({ "id": id, "state": state, "approved": approved, "approvals_needed": needed }));
    }
    Err((409, "state_moved_on"))
}

/// Chooses how people are told about changes without a request. Finding and recording them goes on.
pub async fn choose_change_alerts(
    db: &DbHandle,
    mode: &str,
    actor: &MutationActor,
    now_ms: i64,
) -> Result<Value, Refusal> {
    let mode = ChangeAlertMode::parse(mode).ok_or((400, "alert_mode_invalid"))?.code();
    let choice = json!({ "mode": mode, "by": actor.name.as_deref().unwrap_or(&actor.id), "at_ms": now_ms });
    // fdai-ignore: fdai-ql/rust-sql-unquoted-value reason=the only values are a constant and a quoted literal
    let change = format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ('{CHANGE_ALERT_SETTINGS_KEY}', {}::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW() RETURNING key",
        pg_quote_literal(&choice.to_string())
    );
    let record = record_of("change-alerts", "choose_alerts", actor, now_ms, json!({ "mode": mode }));
    if save(db, &change, &record).await? {
        return Ok(choice);
    }
    Err(NOT_SAVED)
}

/// How people are told, who chose it, and when the last message left. `Null` when it could not be read.
pub async fn change_alerts(db: &DbHandle) -> Value {
    let sql = format!(
        "SELECT key, value::text FROM state_kv WHERE key IN ('{CHANGE_ALERT_SETTINGS_KEY}', '{CHANGE_ALERT_STATE_KEY}')"
    );
    let Ok(found) = db.query_readonly(&sql).await else { return Value::Null };
    let read = |key: &str| {
        let row = found.rows.iter().find(|row| cell_str(row, 0) == key);
        row.and_then(|row| serde_json::from_str::<Value>(&cell_str(row, 1)).ok()).unwrap_or_default()
    };
    let (choice, told) = (read(CHANGE_ALERT_SETTINGS_KEY), read(CHANGE_ALERT_STATE_KEY));
    json!({
        "mode": ChangeAlertMode::from_settings(&choice).code(),
        "by": choice["by"], "at_ms": choice["at_ms"], "last_sent_at": told["last_sent_at"],
    })
}

/// Who did what, for each request and calendar entry, oldest first. `None` when it could not be read.
async fn fetch_records(db: &DbHandle) -> Option<HashMap<String, Vec<Value>>> {
    let prefix = pg_quote_literal(RECORD_KEY_PREFIX);
    let sql = format!(
        "SELECT value::text FROM state_kv WHERE starts_with(key, {prefix}) \
         ORDER BY (value->>'at_ms')::bigint DESC, key DESC LIMIT {MAX_RECORDS}"
    );
    let found = db.query_readonly(&sql).await.ok()?;
    let mut all: HashMap<String, Vec<Value>> = HashMap::new();
    for row in found.rows.iter().rev() {
        let Ok(record) = serde_json::from_str::<Value>(&cell_str(row, 0)) else { continue };
        let subject = record["subject_id"].as_str().unwrap_or_default().to_string();
        all.entry(subject).or_default().push(record);
    }
    Some(all)
}

async fn with_records(db: &DbHandle, mut payload: Value, list: &str, id_field: &str) -> Value {
    if payload["measurement_status"] != "measured" {
        return payload;
    }
    let records = fetch_records(db).await;
    payload["records_measured"] = json!(records.is_some());
    let records = records.unwrap_or_default();
    for item in payload[list].as_array_mut().into_iter().flatten() {
        let of_item = item[id_field].as_str().and_then(|id| records.get(id));
        let shown: Vec<Value> = of_item
            .into_iter()
            .flatten()
            .map(|r| {
                json!({
                    "action": r["action"], "at_ms": r["at_ms"], "reason": r["reason"],
                    "let_through": r["let_through"],
                    "actor": r["actor_name"].as_str().or_else(|| r["actor_id"].as_str()),
                })
            })
            .collect();
        item["records"] = json!(shown);
    }
    payload
}

/// The change requests, each with what people did with it.
pub async fn requests_with_records(db: &DbHandle) -> Value {
    with_records(db, fetch_change_requests(db).await, "items", "change_id").await
}

/// The calendar, each entry with who registered it.
pub async fn calendar_with_records(db: &DbHandle) -> Value {
    let mut payload = with_records(db, fetch_change_calendar(db).await, "windows", "window_id").await;
    if payload["measurement_status"] == "measured" {
        payload["let_through"] = let_through(db).await;
    }
    payload
}

/// The changes of FDAI that an administrator let through a freeze. `Null` when they are not readable.
async fn let_through(db: &DbHandle) -> Value {
    let sql = "SELECT value->>'approval_id', value->'action'->>'target_resource_ref', value->>'action_type', \
                 COALESCE(value->>'administrator_name', value->>'administrator'), \
                 floor(extract(epoch FROM updated_at) * 1000)::bigint, \
                 (SELECT string_agg(period->>'window_id', ' ') FROM jsonb_array_elements(value->'during_freeze') period) \
               FROM state_kv WHERE starts_with(key, 'hil_park:') \
                 AND jsonb_typeof(value->'during_freeze') = 'array' ORDER BY updated_at DESC LIMIT 200";
    let Ok(found) = db.query_readonly(sql).await else { return Value::Null };
    let of_row = |row: &Vec<Option<String>>| {
        json!({
            "approval_id": cell_str(row, 0), "resource_id": cell_str(row, 1), "action_type": cell_str(row, 2),
            "by": cell_str(row, 3), "at_ms": cell_str(row, 4).parse::<i64>().ok(),
            "window_ids": cell_str(row, 5).split(' ').collect::<Vec<_>>(),
        })
    };
    json!(found.rows.iter().map(of_row).collect::<Vec<_>>())
}

#[cfg(test)]
#[path = "change_registration_pg_tests.rs"]
mod pg_tests;
