// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Incident envelopes for the audit chain, and the end of incidents that only repeat a finding.
//!
//! A rule violation is a finding, not an incident: nothing has failed yet. An incident needs
//! service impact, evidence of a compromise ([`super::incident_promotion`]), or a person who opens
//! it. Earlier versions opened an incident for every violated rule. This pass closes those records
//! with a transition that says why, so that the audit chain keeps their history.
//!
//! `Forseti` publishes onto `object.verdict` for `Saga`, the only writer of `audit_log`. PostgreSQL
//! triggers (`0008`, `0012`, `0071`) project the entries into `operator_incident_projection`.

use super::*;

/// Correlation IDs of the incidents that earlier versions opened from rule violations.
pub const RULE_INCIDENT_PREFIX: &str = "inc-corr-";
/// Correlation IDs of the incidents that evidence opens without a person.
pub const EVIDENCE_INCIDENT_PREFIX: &str = "inc-evi-";
/// The reason on the transition that turns such an incident back into a finding.
pub const RECLASSIFIED_AS_FINDING: &str = "reclassified_as_finding";

/// Incidents that one pass moves. The next pass continues with the rest.
const MAX_MOVED_PER_PASS: usize = 200;

/// An incident that an earlier version opened from a rule violation and that is still open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuleIncident {
    pub correlation_id: String,
    pub state: String,
    pub incident_id: String,
    pub incident_number: String,
    pub rule_id: String,
    pub last_seq: String,
    /// A person worked on it, so it stays an incident.
    pub has_operator_work: bool,
    /// No open finding is left, and at least one was verified as resolved.
    pub is_verified_resolved: bool,
}

/// `(correlation_id, incident_id, incident_number)` for the `occurrence`th incident of a source.
#[must_use]
pub(super) fn evidence_incident_identity(source_key: &str, occurrence: usize) -> (String, String, String) {
    let source = evidence_source_hash(source_key);
    let digest = sha256_hex(format!("evidence-incident|v1|{source}|{occurrence}").as_bytes());
    let number = u32::from_str_radix(&digest[..6], 16).unwrap_or(0);
    (
        format!("{EVIDENCE_INCIDENT_PREFIX}{source}-{occurrence}"),
        format!("inc-{}", &digest[..12]),
        format!("INC-{:05}", 10_000 + (number % 90_000)),
    )
}

#[must_use]
pub(super) fn evidence_source_hash(source_key: &str) -> String {
    sha256_hex(source_key.trim().to_ascii_lowercase().as_bytes())[..16].to_string()
}

/// The state in which an incident ends, and why.
pub(super) struct IncidentEnd<'a> {
    pub to_state: &'a str,
    pub reason: &'a str,
    pub title: String,
    pub summary: String,
}

/// Moves one incident. `version` names the state that the decision was based on, so the same
/// decision is stored once, however many replicas make it.
pub(super) fn incident_transition_envelope(
    incident: &RuleIncident,
    end: &IncidentEnd<'_>,
    now_iso: &str,
) -> PantheonEnvelope {
    let key = format!(
        "incident:{}:{}:{}",
        end.reason, incident.incident_id, incident.last_seq
    );
    PantheonEnvelope {
        event_id: deterministic_uuid_v4(&key),
        correlation_id: incident.correlation_id.clone(),
        idempotency_key: key,
        topic: String::from(topic::VERDICT),
        publisher: String::from("Forseti"),
        emitted_at: now_iso.to_string(),
        payload: json!({
            "kind": "incident.transition",
            "action_kind": "incident.transition",
            "actor": "Forseti",
            "producer_principal": "Forseti",
            "incident_id": incident.incident_id,
            "incident_number": incident.incident_number,
            "from_state": incident.state,
            "to_state": end.to_state,
            "state": end.to_state,
            "outcome": end.reason,
            "reason": end.reason,
            "rule_id": incident.rule_id,
            "title": end.title,
            "summary": end.summary,
            "tier": "t0",
            "mode": "shadow",
            "execution_authority": false,
        }),
    }
}

/// Decides what happens to the incidents that earlier versions opened from rule violations.
#[must_use]
pub fn plan_rule_incidents(incidents: &[RuleIncident], now_iso: &str) -> Vec<PantheonEnvelope> {
    incidents
        .iter()
        .filter_map(|incident| {
            let end = if !incident.has_operator_work {
                IncidentEnd {
                    to_state: "closed",
                    reason: RECLASSIFIED_AS_FINDING,
                    title: format!("Reclassified as a finding: {}", incident.rule_id),
                    summary: String::from(
                        "A rule violation without service impact is a finding, not an incident. \
                         The finding stays open until the rule is met.",
                    ),
                }
            } else if incident.is_verified_resolved {
                IncidentEnd {
                    to_state: "resolved",
                    reason: "resolved",
                    title: format!("Resolved: {}", incident.rule_id),
                    summary: format!(
                        "Every finding of rule {} in this scope is verified as resolved.",
                        incident.rule_id
                    ),
                }
            } else {
                return None;
            };
            Some(incident_transition_envelope(incident, &end, now_iso))
        })
        .collect()
}

/// A query that returns a row when an event about an incident changes nothing any more.
/// Several replicas can detect the same incident before the first one is audited, and a person can
/// decide about it in the meantime.
pub(crate) fn already_done_sql(event: &AgentEvent) -> Option<String> {
    if event.text("kind") == "incident.transition" {
        return already_ended_sql(event);
    }
    if event.text("kind") != "incident.open"
        || ![RULE_INCIDENT_PREFIX, EVIDENCE_INCIDENT_PREFIX]
            .iter()
            .any(|prefix| event.correlation_id.starts_with(prefix))
    {
        return None;
    }
    let incident = pg_quote_literal(event.text("incident_id"));
    let correlation = pg_quote_literal(&event.correlation_id);
    let emitted = pg_quote_literal(&event.emitted_at);
    Some(format!(
        "SELECT 1 FROM operator_incident_projection \
         WHERE correlation_id = {correlation} AND canonical_incident_id = {incident} \
           AND valid_to_seq IS NULL AND has_canonical_incident AND (\
             projected_state NOT IN ('closed', 'resolved') OR EXISTS (SELECT 1 FROM audit_log \
               WHERE correlation_id = {correlation} AND action_kind = 'incident.transition' \
                 AND entry->>'incident_id' = {incident} \
                 AND entry->>'to_state' IN ('closed', 'resolved') \
                 AND (entry->>'recorded_at')::timestamptz >= {emitted}::timestamptz))"
    ))
}

/// The incident has ended already, or a person set its state after the evidence of this event.
fn already_ended_sql(event: &AgentEvent) -> Option<String> {
    if !event.correlation_id.starts_with(EVIDENCE_INCIDENT_PREFIX)
        || !matches!(event.text("to_state"), "closed" | "resolved")
    {
        return None;
    }
    let decided = event.payload["evidence_at_s"].as_i64().map_or_else(String::new, |at| {
        format!(
            " OR EXISTS (SELECT 1 FROM state_kv iv \
               WHERE iv.key LIKE 'console\\_v1:operations:intervention:%' \
                 AND iv.value->>'correlation_id' IN \
                   (correlation_id, canonical_incident_id, canonical_incident_number) \
                 AND COALESCE(iv.value->>'target_status', '') <> '' \
                 AND iv.updated_at >= to_timestamp({at}))"
        )
    });
    Some(format!(
        "SELECT 1 FROM operator_incident_projection \
         WHERE correlation_id = {correlation} AND canonical_incident_id = {incident} \
           AND valid_to_seq IS NULL AND ({state} IN ('closed', 'resolved'){decided})",
        correlation = pg_quote_literal(&event.correlation_id),
        incident = pg_quote_literal(event.text("incident_id")),
        state = fdai_http_runtime::incident_state_sql!(),
    ))
}

/// SQL that is true when a person worked on the incident of row `p`.
pub(super) const OPERATOR_WORK_SQL: &str =
    "EXISTS (SELECT 1 FROM state_kv iv WHERE iv.key LIKE 'console\\_v1:operations:intervention:%' \
       AND iv.value->>'correlation_id' IN \
         (p.correlation_id, p.canonical_incident_id, p.canonical_incident_number))";

/// Reads the open incidents that came from rule violations, and builds the transitions that end
/// them.
pub(super) async fn reclassify_rule_incidents(
    client: &mut PgWireClient,
    now_iso: &str,
) -> Result<Vec<PantheonEnvelope>, String> {
    let findings = |state: &str| {
        format!(
            "EXISTS (SELECT 1 FROM ontology_finding f WHERE f.rule_id = i.rule_id \
               AND f.state = '{state}' AND lower(split_part(f.resource_ref, '/', 1)) = i.scope_key)"
        )
    };
    let sql = format!(
        "SELECT i.correlation_id, i.projected_state, i.incident_id, i.incident_number, i.rule_id, \
                i.last_seq, i.has_operator_work, NOT {open} AND {resolved} \
         FROM (SELECT p.correlation_id, p.projected_state, p.last_seq, \
                      COALESCE(p.canonical_incident_id, '') AS incident_id, \
                      COALESCE(p.canonical_incident_number, '') AS incident_number, \
                      COALESCE(p.history->0->'entry'->>'rule_id', '') AS rule_id, \
                      COALESCE(p.history->0->'entry'->>'scope_key', '') AS scope_key, \
                      {OPERATOR_WORK_SQL} AS has_operator_work \
               FROM operator_incident_projection p \
               WHERE p.valid_to_seq IS NULL AND p.has_canonical_incident \
                 AND p.correlation_id LIKE '{RULE_INCIDENT_PREFIX}%' \
                 AND p.projected_state NOT IN ('resolved', 'closed') \
               ORDER BY p.last_seq LIMIT {MAX_MOVED_PER_PASS}) i",
        open = findings("open"),
        resolved = findings("resolved"),
    );
    let result = client
        .simple_query(&sql)
        .await
        .map_err(|_| String::from("canonical_incident_projection_read_failed"))?;
    let incidents: Vec<RuleIncident> = result
        .rows
        .iter()
        .map(|row| {
            let cell = |index: usize| {
                row.get(index).and_then(|v| v.as_deref()).unwrap_or("").trim().to_string()
            };
            RuleIncident {
                correlation_id: cell(0),
                state: cell(1),
                incident_id: cell(2),
                incident_number: cell(3),
                rule_id: cell(4),
                last_seq: cell(5),
                has_operator_work: cell(6) == "t",
                is_verified_resolved: cell(7) == "t",
            }
        })
        .collect();
    Ok(plan_rule_incidents(&incidents, now_iso))
}

/// Builds every incident envelope of one pass: evidence that opens or ends an incident, and
/// rule violations that stop being one.
pub async fn build_incident_envelopes_from_db(
    dsn: &str,
    now_iso: &str,
) -> Result<Vec<PantheonEnvelope>, String> {
    let config = PgConnectionConfig::from_dsn(dsn).map_err(|e| format!("invalid dsn: {e}"))?;
    let mut client = PgWireClient::connect(&config)
        .await
        .map_err(|e| format!("pg connect failed: {e}"))?;
    let mut envelopes = incident_promotion::promote_evidence(&mut client, now_iso).await?;
    envelopes.extend(reclassify_rule_incidents(&mut client, now_iso).await?);
    let _ = client.terminate().await;
    Ok(envelopes)
}
