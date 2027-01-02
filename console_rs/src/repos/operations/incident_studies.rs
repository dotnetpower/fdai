// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The look for the cause of an incident that FDAI makes by itself (`incident:study:<correlation id>`).
//! Everybody who sees the incident may read it. A study only reads, and it never closes or changes an incident.

use super::*;
use crate::repos::chat::procedures::{self, Procedure};
use crate::repos::overview::{CURRENT_INCIDENT_PREDICATE_SQL, INCIDENT_STATE_SQL};
use fdai_adapter_postgres::pg_quote_literal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const KEY: &str = "incident:study:";
const SETTINGS: &str = "incident:study-settings";
/// An incident that is older was not new when FDAI saw it, so a person decides whether it is worth a look.
const NEW_FOR: &str = "60 minutes";
/// The same resource again soon after is the same fault in most cases.
const SAME_RESOURCE: &str = "6 hours";
/// Later than this, nobody works on it any more: the Console that did was stopped.
const LOST_AFTER_SECONDS: i64 = 15 * 60;
const MOST_TRIES: u32 = 2;
const MAX_ANSWER_CHARS: usize = 12_000;
pub(crate) const MOST_PER_DAY: u64 = 50;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    pub(crate) on: bool,
    /// How many studies may begin by themselves within 24 hours, because each one uses an AI model.
    pub(crate) per_day: u64,
    /// The language of the studies that begin by themselves.
    pub(crate) lang: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { on: true, per_day: 10, lang: String::from("ko") }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Study {
    /// The correlation id of the incident.
    pub(crate) incident: String,
    pub(crate) number: String,
    pub(crate) title: String,
    pub(crate) resource: String,
    pub(crate) opened_at: String,
    pub(crate) severity: String,
    pub(crate) lang: String,
    /// `queued`, `running`, `succeeded` or `failed`.
    pub(crate) status: String,
    pub(crate) reason: String,
    pub(crate) by_person: bool,
    pub(crate) tries: u32,
    pub(crate) asked_at: i64,
    pub(crate) started_at: i64,
    pub(crate) ended_at: i64,
    pub(crate) answer: String,
    /// The causes that were weighed, each with its verdict and the reason.
    pub(crate) causes: Vec<Value>,
    /// The names of the team procedures that it followed.
    pub(crate) procedures: Vec<String>,
    /// What the team could keep as a note, or null.
    pub(crate) lesson: Value,
}

impl Study {
    pub(crate) fn is_active(&self) -> bool {
        matches!(self.status.as_str(), "queued" | "running")
    }

    /// Each run asks in a conversation of its own, so that it does not see an earlier answer.
    pub(crate) fn session_id(&self) -> String {
        let end: Vec<char> = self.incident.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        format!("investigation-{}-{}", end[end.len().saturating_sub(24)..].iter().collect::<String>(), self.started_at)
    }

    pub(crate) fn start(&mut self, now: i64) {
        self.status = String::from("running");
        self.reason.clear();
        self.tries += 1;
        self.started_at = now;
    }

    pub(crate) fn end(&mut self, answer: Result<(String, Vec<Value>, Value), &str>, now: i64) {
        self.ended_at = now;
        match answer {
            Ok((answer, causes, lesson)) => {
                self.status = String::from("succeeded");
                self.answer = answer.chars().take(MAX_ANSWER_CHARS).collect();
                self.causes = causes;
                self.lesson = lesson;
            }
            Err(reason) => {
                self.status = String::from("failed");
                self.reason = reason.to_string();
            }
        }
    }

    /// Work of a Console that was stopped never ends by itself.
    fn seen_at(mut self, now: i64) -> Self {
        if self.status == "running" && now - self.started_at > LOST_AFTER_SECONDS {
            self.status = String::from("failed");
            self.reason = String::from("process_lost");
        }
        self
    }
}

pub(crate) fn is_incident(id: &str) -> bool {
    !id.is_empty() && id.len() <= 120 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
}

fn incident_sql(condition: &str) -> String {
    format!(
        "SELECT correlation_id, COALESCE(canonical_incident_number, ''), left(COALESCE(history->0->'entry'->>'title', ''), 200), \
           regexp_replace(COALESCE(NULLIF(history->0->'entry'->>'target_ref', ''), NULLIF(history->0->'entry'->>'resource_id', ''), history->0->'entry'->>'resource_ref', ''), '^.*/', ''), \
           COALESCE(canonical_opened_at, ''), lower(COALESCE(projected_severity, '')) \
         FROM operator_incident_projection WHERE {CURRENT_INCIDENT_PREDICATE_SQL} AND {condition}"
    )
}

fn study_of(row: &[Option<String>]) -> Study {
    let text = |at| cell_str(row, at);
    Study { incident: text(0), number: text(1), title: text(2), resource: text(3), opened_at: text(4), severity: text(5), ..Study::default() }
}

/// The incidents that opened within `days`, the newest first, with the columns of a study.
pub(crate) fn past_sql(days: u32, most: usize) -> String {
    incident_sql(&format!(
        "CASE WHEN canonical_opened_at ~ '^\\d{{4}}-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\d' THEN (left(canonical_opened_at, 19) || 'Z')::timestamptz >= now() - interval '{days} days' ELSE false END \
         ORDER BY canonical_opened_at DESC LIMIT {most}"
    ))
}

/// One incident as a study that has not begun.
pub(crate) async fn of_incident(db: &DbHandle, id: &str) -> Result<Option<Study>, String> {
    if !is_incident(id) {
        return Ok(None);
    }
    let found = db.query_single_readonly(&incident_sql(&format!("correlation_id = {} LIMIT 1", pg_quote_literal(id)))).await?;
    Ok(found.rows.first().map(|row| study_of(row)))
}

pub(crate) async fn settings(db: &DbHandle) -> Result<Settings, String> {
    let found = db.query_single_readonly(&format!("SELECT value::text FROM state_kv WHERE key = '{SETTINGS}'")).await?;
    Ok(found.rows.first().and_then(|row| serde_json::from_str(&cell_str(row, 0)).ok()).unwrap_or_default())
}

pub(crate) async fn save_settings(db: &DbHandle, settings: &Settings, by: &str) -> Result<(), String> {
    let value = serde_json::to_string(settings).map_err(|e| e.to_string())?;
    db.execute_audited_kv_mutation(SETTINGS, &value, by, "incident_study_settings", &format!("{value}:{}", super::investigations::new_id())).await.map(|_| ())
}

async fn stored(db: &DbHandle, condition: &str, now: i64) -> Result<Vec<Study>, String> {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=every condition is constant text with quoted literals
    let sql = format!("SELECT value::text FROM state_kv WHERE starts_with(key, '{KEY}') AND {condition} ORDER BY updated_at DESC LIMIT 200");
    Ok(db.query_single_readonly(&sql).await?.rows.iter().filter_map(|row| serde_json::from_str::<Study>(&cell_str(row, 0)).ok()).map(|study| study.seen_at(now)).collect())
}

pub(crate) async fn read(db: &DbHandle, incident: &str, now: i64) -> Result<Option<Study>, String> {
    if !is_incident(incident) {
        return Ok(None);
    }
    Ok(stored(db, &format!("key = {}", pg_quote_literal(&format!("{KEY}{incident}"))), now).await?.pop())
}

pub(crate) async fn listed(db: &DbHandle, now: i64) -> Result<Vec<Study>, String> {
    stored(db, "updated_at > now() - interval '90 days'", now).await
}

/// How many studies began by themselves within a day. A second try counts as well.
pub(crate) fn begun_today(studies: &[Study], now: i64) -> u64 {
    studies.iter().filter(|study| !study.by_person && now - study.started_at < 86_400).map(|study| u64::from(study.tries)).sum()
}

/// A serious incident is always worth a look, a smaller one when the team wrote down how to work it.
fn is_wanted(study: &Study, procedures: &[Procedure]) -> bool {
    matches!(study.severity.as_str(), "critical" | "high") || procedures.iter().any(|one| one.begins_for(&study.title, &study.resource, &study.severity))
}

/// What a person asked for, then the new serious incidents as far as the limit of the day allows.
pub(crate) async fn due(db: &DbHandle, now: i64) -> Result<Vec<Study>, String> {
    let (settings, studies) = tokio::try_join!(settings(db), listed(db, now))?;
    let mut due: Vec<Study> = studies.iter().filter(|study| study.status == "queued").cloned().collect();
    let left = settings.per_day.saturating_sub(begun_today(&studies, now));
    if !settings.on || left == 0 {
        return Ok(due);
    }
    let again = studies.iter().filter(|study| {
        !study.by_person && study.status == "failed" && study.tries < MOST_TRIES && now - study.asked_at < 3_600
    });
    let mut new: Vec<Study> = again.cloned().collect();
    let procedures: Vec<Procedure> = procedures::listed(db).await?.into_iter().filter(|one| one.on && one.incidents).collect();
    let found = db
        .query_single_readonly(&incident_sql(&format!(
            "lower(projected_severity) IN ('critical', 'high'{}) AND {INCIDENT_STATE_SQL} NOT IN ('resolved', 'closed') \
             AND CASE WHEN canonical_opened_at ~ '^\\d{{4}}-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\d' \
               THEN (left(canonical_opened_at, 19) || 'Z')::timestamptz BETWEEN now() - interval '{NEW_FOR}' AND now() - interval '1 minute' ELSE false END \
             AND NOT EXISTS (SELECT 1 FROM state_kv known WHERE known.key = '{KEY}' || correlation_id) \
             ORDER BY CASE lower(projected_severity) WHEN 'critical' THEN 0 WHEN 'high' THEN 1 ELSE 2 END, last_seq DESC LIMIT 50",
            if procedures.is_empty() { "" } else { ", 'medium', 'low'" }
        )))
        .await?;
    let soon: std::collections::BTreeSet<String> = db
        .query_single_readonly(&format!("SELECT DISTINCT value->>'resource' FROM state_kv WHERE starts_with(key, '{KEY}') AND updated_at > now() - interval '{SAME_RESOURCE}'"))
        .await?
        .rows
        .iter()
        .map(|row| cell_str(row, 0))
        .collect();
    let mut seen = soon;
    new.extend(found.rows.iter().map(|row| study_of(row)).filter(|study| is_wanted(study, &procedures)).filter(|study| is_incident(&study.incident) && !study.resource.is_empty() && seen.insert(study.resource.clone())).map(|study| {
        Study { lang: settings.lang.clone(), asked_at: now, status: String::from("queued"), ..study }
    }));
    due.extend(new.into_iter().take(usize::try_from(left).unwrap_or(0)));
    Ok(due)
}

pub(crate) async fn save(db: &DbHandle, study: &Study, by: &str) -> Result<(), String> {
    let value = serde_json::to_string(study).map_err(|e| e.to_string())?;
    let once = format!("{}:{}:{}:{}", study.incident, study.status, study.asked_at, study.tries);
    db.execute_audited_kv_mutation(&format!("{KEY}{}", study.incident), &value, by, "incident_study", &once).await.map(|_| ())
}

/// How long incidents of the last 30 days took until they were over, apart for those where FDAI found the
/// cause or acted before the end. It compares, and it proves no effect: the incidents differ.
pub(crate) async fn recovery(db: &DbHandle) -> Result<Value, String> {
    let sql = format!(
        "WITH known AS (SELECT DISTINCT ON (correlation_id) correlation_id, opened, recovered FROM ( \
           SELECT correlation_id, last_seq, CASE WHEN canonical_opened_at ~ '^\\d{{4}}-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\d' \
               THEN (left(canonical_opened_at, 19) || 'Z')::timestamptz END AS opened, \
             (SELECT max((step->>'created_at')::timestamptz) FROM jsonb_array_elements(history) step WHERE step->'entry'->>'to_state' = 'resolved') AS recovered \
           FROM operator_incident_projection WHERE valid_to_seq IS NULL AND projected_state IN ('resolved', 'closed')) ended \
           WHERE recovered >= opened AND recovered >= now() - interval '30 days' ORDER BY correlation_id, last_seq DESC), \
         helped AS (SELECT *, EXISTS (SELECT 1 FROM state_kv study WHERE study.key = '{KEY}' || correlation_id \
               AND study.value->>'status' = 'succeeded' AND study.value->'causes' @> '[{{\"verdict\": \"yes\"}}]' \
               AND to_timestamp((study.value->>'ended_at')::bigint) <= recovered) \
             OR EXISTS (SELECT 1 FROM audit_log act WHERE act.correlation_id = known.correlation_id AND act.mode = 'enforce' AND act.created_at <= recovered) AS helped FROM known) \
         SELECT helped, count(*), extract(epoch FROM avg(recovered - opened))::bigint FROM helped GROUP BY 1"
    );
    let found = db.query_single_readonly(&sql).await?;
    let part = |flag: &str| {
        let row = found.rows.iter().find(|row| cell_str(row, 0) == flag);
        json!({ "count": row.and_then(|row| cell_i64(row, 1)).unwrap_or(0), "seconds": row.and_then(|row| cell_i64(row, 2)) })
    };
    Ok(json!({ "days": 30, "helped": part("t"), "others": part("f") }))
}

/// How many studied incidents of the last 30 days had a confirmed cause of each kind, the most frequent first.
pub(crate) fn cause_kinds(studies: &[Study], now: i64) -> Vec<Value> {
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for study in studies.iter().filter(|study| study.status == "succeeded" && now - study.ended_at < 30 * 86_400) {
        if let Some(cause) = study.causes.iter().find(|cause| cause["verdict"] == "yes") {
            let kind = cause["kind"].as_str().filter(|kind| !kind.is_empty()).unwrap_or("other");
            *counts.entry(kind.to_string()).or_default() += 1;
        }
    }
    let mut kinds: Vec<(String, u64)> = counts.into_iter().collect();
    kinds.sort_by(|a, b| b.1.cmp(&a.1));
    kinds.into_iter().map(|(kind, count)| json!({ "kind": kind, "count": count })).collect()
}

#[cfg(test)]
#[path = "incident_studies_tests.rs"]
mod tests;
