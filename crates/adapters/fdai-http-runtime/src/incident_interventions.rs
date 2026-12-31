// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What an operator asked for on an incident, stored in PostgreSQL before anyone gets an answer.
//!
//! The record goes to `state_kv` under `console_v1:operations:intervention:`. Three readers act on it:
//! the incident screens (timeline, owner, and the state from [`crate::incident_state_sql`]), for a
//! requested action the agents, which adopt a decided `hil_park:` request from the incident page, and
//! for an incident that somebody shares the alert channels.
//! A kind of intervention without a reader is stored and reported as `no_consumer`, never as done.

use crate::format_utc_rfc3339;
use fdai_adapter_postgres::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_contracts::digest::sha256_prefixed_hex;
use serde_json::{json, Map, Value};
use std::time::Duration;

/// Origin of the approval requests that the agents adopt after a decision.
pub const LAUNCHPAD_ORIGIN: &str = "incident-action-launchpad";
/// The key of a stored request is this and a hexadecimal digest.
pub const KEY_PREFIX: &str = "console_v1:operations:intervention:request:";
const APPROVAL_LIFETIME_S: u64 = 86_400;
const MAX_TEXT_CHARS: usize = 2_000;
const STORE_TIMEOUT: Duration = Duration::from_secs(8);

/// A change on a resource that the operator asks for. It waits for another person in the approval
/// queue, and the agents carry it out only after that person approved it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RequestedAction {
    pub action_type: String,
    pub target_resource_ref: String,
    pub parameters: Value,
    pub enforce: bool,
    pub severity: Option<String>,
    pub rule_id: Option<String>,
    pub category: Option<String>,
    pub title: Option<String>,
    pub rollback_ref: Option<String>,
    pub stop_condition: Option<String>,
    pub blast_radius: Option<String>,
    pub dry_run_summary: Option<String>,
    /// The same text for an approver who reads English.
    pub dry_run_summary_en: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Intervention {
    pub correlation_id: String,
    pub action: String,
    pub reason: String,
    /// Object id of the verified person. The agents compare it with the person who decides, so
    /// that nobody approves an own request.
    pub actor: String,
    pub idempotency_key: String,
    pub target_status: Option<String>,
    pub owner: Option<String>,
    pub ttl_days: Option<u32>,
    pub channel: Option<String>,
    pub linked_hil_id: Option<String>,
    pub duration: Option<String>,
    pub exception_id: Option<String>,
    pub requested: Option<RequestedAction>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum InterventionOutcome {
    /// Stored now. The value is the receipt.
    Recorded(Value),
    /// The same request was stored before. The value is the first receipt.
    Replayed(Value),
    /// The key belongs to another request.
    Conflict,
    UnknownIncident,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InterventionError {
    Invalid(&'static str),
    /// No kind of intervention has this name, so nothing would ever act on it.
    Unsupported,
    /// Nothing is known to be stored.
    Storage(String),
}

/// One name for each kind. The two consoles use different names for the same request.
fn known_action(raw: &str) -> Option<&'static str> {
    Some(match raw {
        "guidance" | "operator_guidance" => "guidance",
        "close" | "close_as_development" => "close",
        "dev_exception" | "create_development_exception" => "dev_exception",
        "revoke_development_exception" => "revoke_dev_exception",
        "triage_status" => "triage_status",
        "assign_owner" => "assign_owner",
        "exempt_ttl" => "exempt_ttl",
        "escalate" => "escalate",
        "hil_request" => "hil_request",
        _ => return None,
    })
}

/// `(dispatch_status, where it takes effect)` of a stored intervention.
fn effect_of(action: &str, channel: Option<&str>) -> (&'static str, &'static str) {
    match action {
        "close" | "triage_status" => ("applied", "incident_state"),
        "assign_owner" => ("applied", "incident_owner"),
        "hil_request" => ("awaiting_approval", "approval_queue"),
        // The Core sends it to the configured alert channels and writes the result to the request.
        "escalate" if channel == Some("ops-channel") => ("queued", "alert_channels"),
        // No agent and no rule reads a development exception.
        "dev_exception" | "revoke_dev_exception" => ("no_consumer", "none"),
        _ => ("recorded", "incident_timeline"),
    }
}

fn valid_text(value: &str, max_chars: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= max_chars
        && !value.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}

impl Intervention {
    /// Reads the request body of `POST /incidents/{correlation_id}/interventions`.
    pub fn from_body(
        correlation_id: &str,
        actor: &str,
        idempotency_key: &str,
        body: &Value,
    ) -> Result<Self, InterventionError> {
        let field = |name: &str| {
            body.get(name)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(String::from)
        };
        let action = field("action_kind").or_else(|| field("action")).unwrap_or_default();
        let requested = (action == "hil_request").then(|| RequestedAction {
            action_type: field("action_type").unwrap_or_default(),
            target_resource_ref: field("target_resource_ref").unwrap_or_default(),
            parameters: body.get("parameters").cloned().unwrap_or(Value::Null),
            enforce: field("mode").as_deref() == Some("enforce"),
            severity: field("severity"),
            rule_id: field("rule_id"),
            category: field("category"),
            title: field("title"),
            rollback_ref: field("rollback_ref"),
            stop_condition: field("stop_condition"),
            blast_radius: field("blast_radius"),
            dry_run_summary: field("dry_run_summary"),
            dry_run_summary_en: field("dry_run_summary_en"),
        });
        let ttl_days = match body.get("ttl_days") {
            None | Some(Value::Null) => None,
            Some(days) => Some(
                days.as_u64()
                    .and_then(|days| u32::try_from(days).ok())
                    .ok_or(InterventionError::Invalid("invalid_ttl_days"))?,
            ),
        };
        Ok(Self {
            correlation_id: correlation_id.to_string(),
            action,
            reason: field("reason").or_else(|| field("comment")).unwrap_or_default(),
            actor: actor.to_string(),
            idempotency_key: idempotency_key.to_string(),
            target_status: field("target_status"),
            owner: field("owner"),
            ttl_days,
            channel: field("channel"),
            linked_hil_id: field("linked_hil_id"),
            duration: field("duration"),
            exception_id: field("exception_id"),
            requested,
        })
    }

    fn validate(&self) -> Result<&'static str, InterventionError> {
        use InterventionError::Invalid;
        let action = known_action(self.action.trim()).ok_or(InterventionError::Unsupported)?;
        if !valid_text(&self.correlation_id, 256) {
            return Err(Invalid("invalid_correlation_id"));
        }
        if !valid_text(&self.idempotency_key, 256) {
            return Err(Invalid("invalid_idempotency_key"));
        }
        if !valid_text(&self.reason, MAX_TEXT_CHARS) {
            return Err(Invalid("invalid_reason"));
        }
        // Without a known person nobody could be kept from approving an own request.
        if !valid_text(&self.actor, 256) {
            return Err(Invalid("invalid_actor"));
        }
        let status = self.target_status.as_deref();
        if status.is_some_and(|status| {
            !matches!(status, "investigating" | "review" | "responding" | "verifying" | "resolved")
        }) || (action == "triage_status") != status.is_some()
        {
            return Err(Invalid("invalid_target_status"));
        }
        if self.owner.as_deref().is_some_and(|owner| !valid_text(owner, 120))
            || (action == "assign_owner" && self.owner.is_none())
        {
            return Err(Invalid("invalid_owner"));
        }
        if self.ttl_days.is_some_and(|days| !(1..=365).contains(&days)) {
            return Err(Invalid("invalid_ttl_days"));
        }
        for value in [&self.channel, &self.linked_hil_id, &self.duration, &self.exception_id] {
            if value.as_deref().is_some_and(|value| !valid_text(value, 256)) {
                return Err(Invalid("invalid_intervention_field"));
            }
        }
        match &self.requested {
            Some(requested) if action == "hil_request" => requested.validate()?,
            None if action != "hil_request" => {}
            _ => return Err(Invalid("invalid_requested_action")),
        }
        Ok(action)
    }

    /// The statement that stores everything at once, and the statement that reads it back.
    fn plan(&self, now_unix_ms: u64) -> Result<Plan, InterventionError> {
        let action = self.validate()?;
        let hash = sha256_prefixed_hex(self.idempotency_key.as_bytes());
        let hash = hash.trim_start_matches("sha256:");
        let key = format!("{KEY_PREFIX}{hash}");
        let approval_id =
            self.requested.as_ref().map(|_| format!("HIL-INC-{}", &hash[..16]));
        let linked = approval_id.clone().or_else(|| self.linked_hil_id.clone());
        let target_status =
            if action == "close" { Some("resolved") } else { self.target_status.as_deref() };
        let mut record = json!({
            "correlation_id": self.correlation_id,
            "action": action,
            "reason": match &approval_id {
                Some(id) => format!("[{id}] {}", self.reason.trim()),
                None => self.reason.trim().to_string(),
            },
            "actor": self.actor,
            "idempotency_key": self.idempotency_key,
            "target_status": target_status,
            "owner": self.owner,
            "ttl_days": self.ttl_days,
            "channel": self.channel,
            "linked_hil_id": linked,
            "duration": self.duration,
            "exception_id": self.exception_id,
        });
        // The content without any time: a repeat has the same digest, and another incident, person,
        // or request under the same key has not.
        let content = json!([record, self.requested.as_ref().map(RequestedAction::content)]);
        let digest = sha256_prefixed_hex(content.to_string().as_bytes());

        let now_s = now_unix_ms / 1000;
        let (dispatch_status, effect) = effect_of(action, self.channel.as_deref());
        let receipt = json!({
            "request_id": format!("intervention-{}", &hash[..32]),
            "correlation_id": self.correlation_id,
            "action_kind": action,
            "actor_subject_id": self.actor,
            "accepted_at": format_utc_rfc3339(now_s),
            "recorded": true,
            "dispatch_status": dispatch_status,
            "effect": effect,
            "durably_queued": dispatch_status != "no_consumer",
            "approval_id": approval_id,
            "idempotent_replay": false,
        });
        if let Some(record) = record.as_object_mut() {
            record.insert(String::from("observed_unix_ms"), json!(now_unix_ms));
            record.insert(String::from("request_digest"), json!(digest));
            record.insert(String::from("receipt"), receipt.clone());
        }
        let audit = json!({
            "schema_version": "1.0.0",
            "key": key,
            "actor": self.actor,
            "action_kind": "operations.incident.intervention",
            "idempotency_key": self.idempotency_key,
            "recorded_epoch_s": now_s,
        });
        let audit_key = format!("console-audit:operations.incident.intervention:{key}");
        let (incident, park) = match (&self.requested, &approval_id) {
            // The agents act on the resource, so this request does not need a recorded incident.
            (Some(requested), Some(id)) => (
                String::from("SELECT 1"),
                insert_once(
                    &format!("hil_park:{id}"),
                    &self.park_record(requested, id, now_s),
                    "recorded",
                ),
            ),
            _ => (incident_exists_sql(&self.correlation_id), String::from("SELECT 1")),
        };
        // fdai-ignore: fdai.rust.sql-format-string reason=every value is quoted by pg_quote_literal
        let store = format!(
            "WITH known AS ({incident}), \
             recorded AS ({record} RETURNING key), \
             parked AS ({park}), \
             audited AS ({audit}) \
             SELECT (SELECT count(*) FROM known), (SELECT count(*) FROM recorded)",
            record = insert_once(&key, &record, "known"),
            park = if approval_id.is_some() { park + " RETURNING key" } else { park },
            audit = insert_once(&audit_key, &audit, "recorded"),
        );
        let read = format!(
            "SELECT value->>'request_digest', (value->'receipt')::text FROM state_kv WHERE key = {}",
            pg_quote_literal(&key)
        );
        Ok(Plan { store, read, digest, receipt })
    }

    /// The approval request in the shape that the approval queue and the agents read.
    fn park_record(&self, requested: &RequestedAction, id: &str, now_s: u64) -> Value {
        let or = |value: &Option<String>, fallback: &str| {
            value.clone().unwrap_or_else(|| fallback.to_string())
        };
        let expires = now_s.saturating_add(APPROVAL_LIFETIME_S);
        let summary = |value: &Option<String>| match value {
            Some(text) => json!({"summary": text}),
            None => Value::Null,
        };
        json!({
            "approval_id": id,
            "correlation_id": self.correlation_id,
            "status": "pending",
            "severity": or(&requested.severity, "high"),
            "rule_id": or(&requested.rule_id, &requested.action_type),
            "category": or(&requested.category, "change_safety"),
            "action_type": requested.action_type,
            "submitter_oid": self.actor,
            "parked_at": format_utc_rfc3339(now_s),
            "effective_quorum_required": "1",
            "idempotency_key": self.idempotency_key,
            "action": {
                "mode": if requested.enforce { "enforce" } else { "shadow" },
                "target_resource_ref": requested.target_resource_ref,
                "parameters": requested.parameters,
                "rollback_ref": requested.rollback_ref,
                "stop_condition": summary(&requested.stop_condition),
                "blast_radius": summary(&requested.blast_radius),
            },
            "approval_context": {
                "title": or(&requested.title, &requested.action_type),
                "reason": self.reason.trim(),
                "dry_run_summary": requested.dry_run_summary,
                "dry_run_summary_en": requested.dry_run_summary_en,
                "expires_at": format_utc_rfc3339(expires),
                "expires_unix": expires,
                "origin": LAUNCHPAD_ORIGIN,
            },
        })
    }
}

impl RequestedAction {
    fn validate(&self) -> Result<(), InterventionError> {
        let optional = [
            &self.severity, &self.rule_id, &self.category, &self.title, &self.rollback_ref,
            &self.stop_condition, &self.blast_radius, &self.dry_run_summary, &self.dry_run_summary_en,
        ];
        let valid = valid_text(&self.action_type, 160)
            && valid_text(&self.target_resource_ref, 512)
            && matches!(self.parameters, Value::Null | Value::Object(_))
            && !self.parameters.to_string().contains("\\u0000")
            && optional
                .iter()
                .all(|value| value.as_deref().is_none_or(|value| valid_text(value, MAX_TEXT_CHARS)));
        if !valid {
            return Err(InterventionError::Invalid("invalid_requested_action"));
        }
        // Nobody should approve a change that the executor cannot carry out.
        // The agents write the real time of the request into it when they take it over.
        let parameters = fdai_agents::change::dated(&self.action_type, &self.parameters, 1);
        match fdai_agents::change::plan(&self.action_type, &self.target_resource_ref, &parameters) {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err(InterventionError::Invalid("action_not_executable")),
            Err(code) => Err(InterventionError::Invalid(code)),
        }
    }

    /// What makes two requests the same. The English text only repeats the Korean one.
    fn content(&self) -> Value {
        json!([
            self.action_type, self.target_resource_ref, sorted(&self.parameters), self.enforce,
            self.severity, self.rule_id, self.category, self.title, self.rollback_ref,
            self.stop_condition, self.blast_radius, self.dry_run_summary,
        ])
    }
}

/// The same JSON with sorted object keys, whatever order the caller sent.
fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            Value::Object(entries.into_iter().map(|(k, v)| (k.clone(), sorted(v))).collect::<Map<_, _>>())
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

struct Plan {
    store: String,
    read: String,
    digest: String,
    receipt: Value,
}

/// One row if the incident exists as a detected incident or as one that a person opened.
fn incident_exists_sql(correlation_id: &str) -> String {
    let id = pg_quote_literal(correlation_id);
    let manual = pg_quote_literal(&format!("console_v1:operations:incident:{correlation_id}"));
    format!(
        "SELECT 1 WHERE EXISTS (SELECT 1 FROM operator_incident_projection \
           WHERE {id} IN (correlation_id, canonical_incident_id, canonical_incident_number)) \
         OR EXISTS (SELECT 1 FROM state_kv WHERE key = {manual})"
    )
}

/// Inserts a row for each row of `source`, and leaves an existing row as it is.
fn insert_once(key: &str, value: &Value, source: &str) -> String {
    format!(
        "INSERT INTO state_kv (key, value, updated_at) \
         SELECT {}, {}::jsonb, clock_timestamp() FROM {source} ON CONFLICT (key) DO NOTHING",
        pg_quote_literal(key),
        pg_quote_literal(&value.to_string()),
    )
}

/// Stores an intervention once and returns its receipt. The first request with a key wins.
pub async fn record_intervention(
    cfg: &PgConnectionConfig,
    intervention: &Intervention,
    now_unix_ms: u64,
) -> Result<InterventionOutcome, InterventionError> {
    let plan = intervention.plan(now_unix_ms)?;
    let run = |sql: String| async move {
        // fdai-ignore: fdai-ql/hot-causal-zero-shot-sqli reason=the plan quotes every value of its statements with pg_quote_literal
        tokio::time::timeout(STORE_TIMEOUT, PgWireClient::query_once(cfg, &sql))
            .await
            .map_err(|_| InterventionError::Storage(String::from("pg_mutation_timeout")))?
            .map_err(InterventionError::Storage)
    };
    let cell = |rows: &[Vec<Option<String>>], index: usize| {
        rows.first().and_then(|row| row.get(index)).cloned().flatten().unwrap_or_default()
    };
    let stored = run(plan.store).await?.rows;
    if cell(&stored, 1) == "1" {
        return Ok(InterventionOutcome::Recorded(plan.receipt));
    }
    let first = run(plan.read).await?.rows;
    if first.is_empty() && cell(&stored, 0) == "0" {
        return Ok(InterventionOutcome::UnknownIncident);
    }
    if first.is_empty() {
        return Err(InterventionError::Storage(String::from("first_request_not_found")));
    }
    if cell(&first, 0) != plan.digest {
        return Ok(InterventionOutcome::Conflict);
    }
    let mut receipt: Value = serde_json::from_str(&cell(&first, 1))
        .map_err(|_| InterventionError::Storage(String::from("stored_receipt_invalid")))?;
    if let Some(receipt) = receipt.as_object_mut() {
        receipt.insert(String::from("idempotent_replay"), json!(true));
    }
    Ok(InterventionOutcome::Replayed(receipt))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]
    use super::*;

    fn close() -> Intervention {
        Intervention {
            correlation_id: String::from("corr-1"),
            action: String::from("close"),
            reason: String::from("handled by hand"),
            actor: String::from("person-1"),
            idempotency_key: String::from("key-1"),
            ..Default::default()
        }
    }

    #[test]
    fn a_receipt_never_claims_more_than_its_reader_does() {
        let receipt = |action: &str| {
            let plan = Intervention { action: action.to_string(), ..close() }.plan(1_000).expect("plan");
            (plan.receipt["dispatch_status"].clone(), plan.receipt["durably_queued"].clone())
        };
        assert_eq!(receipt("close"), (json!("applied"), json!(true)));
        assert_eq!(receipt("operator_guidance"), (json!("recorded"), json!(true)));
        assert_eq!(receipt("create_development_exception"), (json!("no_consumer"), json!(false)));
        let share = |channel: &str| {
            let request = Intervention { action: "escalate".into(), channel: Some(channel.into()), ..close() };
            request.plan(1_000).expect("plan").receipt["dispatch_status"].clone()
        };
        assert_eq!((share("ops-channel"), share("slack")), (json!("queued"), json!("recorded")));
        for action in ["incident.approve", "incident.enforce", "incident.intervene", ""] {
            let refused = Intervention { action: action.to_string(), ..close() }.plan(1_000).err();
            assert_eq!(refused, Some(InterventionError::Unsupported), "{action}");
        }
    }

    #[test]
    fn the_digest_covers_the_content_and_not_the_time() {
        let digest = |change: fn(&mut Intervention), now| {
            let mut request = close();
            change(&mut request);
            request.plan(now).expect("plan").digest
        };
        let first = digest(|_| {}, 1_000);
        assert_eq!(first, digest(|_| {}, 9_000));
        assert_ne!(first, digest(|r| r.reason.push('!'), 1_000));
        assert_ne!(first, digest(|r| r.actor = String::from("person-2"), 1_000));
        assert_ne!(first, digest(|r| r.correlation_id = String::from("corr-2"), 1_000));
        assert_ne!(first, digest(|r| r.action = String::from("guidance"), 1_000));
    }

    #[test]
    fn incomplete_requests_are_refused() {
        let error = |request: Intervention| request.plan(1_000).err();
        let invalid = |code| Some(InterventionError::Invalid(code));
        assert_eq!(error(Intervention { actor: String::new(), ..close() }), invalid("invalid_actor"));
        assert_eq!(error(Intervention { reason: String::from("a\0b"), ..close() }), invalid("invalid_reason"));
        let action = |name: &str| Intervention { action: name.to_string(), ..close() };
        assert_eq!(error(action("triage_status")), invalid("invalid_target_status"));
        assert_eq!(error(action("assign_owner")), invalid("invalid_owner"));
        assert_eq!(error(action("hil_request")), invalid("invalid_requested_action"));
        let body = json!({"action": "hil_request", "reason": "please", "action_type": "ops.start-vm"});
        let request = Intervention::from_body("corr-1", "person-1", "key-1", &body).expect("body");
        assert_eq!(error(request), invalid("invalid_requested_action"), "the resource is missing");
    }

    #[test]
    fn values_reach_the_statement_only_as_quoted_literals() {
        let plan = Intervention { reason: String::from("it's '; DROP TABLE x; --"), ..close() }
            .plan(1_000)
            .expect("plan");
        assert!(plan.store.contains("it''s ''; DROP TABLE x; --"));
    }
}
