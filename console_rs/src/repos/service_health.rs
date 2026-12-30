// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Read-only view of the Azure Service Health events that Core tracks.
//!
//! The `state_kv` row of each scope is authoritative for status and completeness. The
//! `ServiceHealthEvent` ontology row only adds display text and may be missing. The alert of an event
//! adds the resources that Azure named.

use crate::db::DbHandle;
use crate::repos::operations::{compute_dynamic_source_freshness, parse_utc_iso_epoch_secs};
use fdai_adapter_cloud::alert_mail::{affected_rows, MailLang};
use fdai_adapter_postgres::pg_quote_literal;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

const STATE_KEY_PREFIX: &str = "observation-campaign:service-health:scope-";
const SOURCE_KEY: &str = "observation-campaign:source:service-health";
/// Same bound as the subscriptions that Core reads in one cycle.
const MAX_SCOPES: usize = 256;
const MAX_ONTOLOGY_ROWS: usize = 2048;
const MAX_LISTED_EVENTS: usize = 100;
const MAX_CHAT_EVENTS: usize = 12;
const MAX_TEXT_CHARS: usize = 256;
/// Core reads every configured scope in each cycle, so a scope this far behind the newest one is
/// no longer configured. Its row stays in `state_kv` and must not hold the view back.
const ABANDONED_SCOPE_SECS: i64 = 86_400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceHealthReadState {
    Measured,
    Stale,
    Degraded,
    NotMeasured,
}

impl ServiceHealthReadState {
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::Measured => "measured",
            Self::Stale => "stale",
            Self::Degraded => "degraded",
            Self::NotMeasured => "not-measured",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ServiceHealthEvent {
    pub event_id: String,
    pub event_type: String,
    pub type_label_en: &'static str,
    pub type_label_ko: &'static str,
    /// Empty when the ontology row is missing.
    pub title: String,
    pub event_level: Option<String>,
    pub status: &'static str,
    pub impact_start_time: Option<String>,
    pub last_update_time: Option<String>,
    pub observed_at: String,
    /// Scopes of the subscriptions in which the event is active.
    pub subscriptions: BTreeSet<String>,
    /// Services, regions and resources as Core stored them with the alert. `null` when it has none.
    pub affected: Value,
    /// Title and text of that alert, for the chat.
    #[serde(skip)]
    alert_text: (String, String),
}

#[derive(Clone, Debug)]
pub struct ServiceHealthSnapshot {
    pub state: ServiceHealthReadState,
    pub reason: &'static str,
    /// Oldest complete read across the tracked scopes.
    pub last_complete_read_at: Option<String>,
    pub events: Vec<ServiceHealthEvent>,
    pub active_count: usize,
}

/// English and Korean display labels for the provider `eventType`.
#[must_use]
pub fn service_health_type_label(event_type: &str) -> (&'static str, &'static str) {
    match event_type.trim().to_ascii_lowercase().as_str() {
        "serviceissue" => ("Service issue", "서비스 문제"),
        "plannedmaintenance" => ("Planned maintenance", "계획된 유지 관리"),
        "healthadvisory" => ("Health advisory", "상태 공지"),
        "securityadvisory" => ("Security advisory", "보안 공지"),
        "billing" => ("Billing", "청구"),
        _ => ("Unclassified", "미분류"),
    }
}

fn type_rank(event_type: &str) -> u8 {
    match event_type.trim().to_ascii_lowercase().as_str() {
        "serviceissue" | "securityadvisory" => 0,
        "plannedmaintenance" => 1,
        "healthadvisory" => 2,
        "billing" => 3,
        _ => 4,
    }
}

pub async fn fetch_service_health(db: &DbHandle) -> ServiceHealthSnapshot {
    if !db.is_configured() {
        return ServiceHealthSnapshot::unread("database_unavailable");
    }
    let prefix = pg_quote_literal(&format!("{STATE_KEY_PREFIX}%"));
    let source_key = pg_quote_literal(SOURCE_KEY);
    let state_sql = format!(
        "SELECT key, value::text FROM state_kv WHERE key LIKE {prefix} ORDER BY key LIMIT {}",
        MAX_SCOPES + 1
    );
    let source_sql =
        format!("SELECT key, value::text FROM state_kv WHERE key = {source_key} LIMIT 1");
    let event_sql = format!(
        "SELECT id, properties::text FROM ontology_resource \
         WHERE object_type = 'ServiceHealthEvent' AND properties->>'event_id' IN ( \
             SELECT e.key FROM (SELECT value FROM state_kv WHERE key LIKE {prefix} \
                 ORDER BY key LIMIT {MAX_SCOPES}) s, \
             jsonb_each(CASE WHEN jsonb_typeof(s.value->'events') = 'object' \
                 THEN s.value->'events' ELSE '{{}}'::jsonb END) e \
             WHERE e.value->>'status' = 'active') \
         ORDER BY updated_at DESC LIMIT {MAX_ONTOLOGY_ROWS}"
    );
    let alert_sql = format!(
        "SELECT key, value::text FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' \
           AND value->>'category' LIKE 'service\\_health\\_%' AND jsonb_typeof(value->'affected') = 'object' \
           AND COALESCE(value->>'state', 'open') <> 'resolved' ORDER BY updated_at DESC LIMIT {MAX_ONTOLOGY_ROWS}"
    );
    let Ok(results) = db
        .query_many_readonly(&[&state_sql, &source_sql, &event_sql, &alert_sql])
        .await
    else {
        return ServiceHealthSnapshot::unread("service_health_query_failed");
    };
    let [states, source, events, alerts] = results.as_slice() else {
        return ServiceHealthSnapshot::unread("service_health_query_failed");
    };
    let now = i64::try_from(crate::repos::advisor::now_epoch_s()).unwrap_or(i64::MAX);
    derive_service_health(&states.rows, &source.rows, &events.rows, &alerts.rows, now)
}

fn json_cell(row: &[Option<String>]) -> Option<Value> {
    serde_json::from_str(row.get(1)?.as_deref()?).ok()
}

fn text(value: &Value, field: &str) -> Option<String> {
    let raw = value.get(field)?.as_str()?.trim();
    (!raw.is_empty()).then(|| {
        raw.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(MAX_TEXT_CHARS)
            .collect()
    })
}

/// When Core last worked on the scope: a complete read or a recorded gap.
fn last_touched(state: &Value) -> Option<i64> {
    let gap = state.get("source_gap").and_then(|gap| text(gap, "last_seen_at"));
    [text(state, "last_complete_read_at"), gap]
        .into_iter()
        .flatten()
        .filter_map(|at| parse_utc_iso_epoch_secs(&at))
        .max()
}

/// Rows are `(key, value)`, `(key, value)`, `(id, properties)` and `(key, value)` with JSON text values.
#[must_use]
pub fn derive_service_health(
    state_rows: &[Vec<Option<String>>],
    source_rows: &[Vec<Option<String>>],
    ontology_rows: &[Vec<Option<String>>],
    alert_rows: &[Vec<Option<String>>],
    now_epoch_s: i64,
) -> ServiceHealthSnapshot {
    if state_rows.is_empty() {
        return ServiceHealthSnapshot::unread("service_health_state_absent");
    }
    let mut nodes: HashMap<String, Value> = HashMap::new();
    for props in ontology_rows.iter().filter_map(|row| json_cell(row)) {
        if let Some(id) = text(&props, "event_id") {
            nodes.entry(id).or_insert(props);
        }
    }
    let mut alerts: HashMap<String, Value> = HashMap::new();
    for alert in alert_rows.iter().filter_map(|row| json_cell(row)) {
        if let Some(id) = text(&alert["affected"], "event_id") {
            alerts.entry(id).or_insert(alert);
        }
    }

    let newest = state_rows
        .iter()
        .filter_map(|row| json_cell(row).as_ref().and_then(last_touched))
        .max();

    let mut has_gap = false;
    let mut unreadable = false;
    let mut incomplete = false;
    let mut oldest: Option<(i64, String)> = None;
    // One Azure event reaches every affected subscription; list it once.
    let mut active: BTreeMap<String, (String, String, BTreeSet<String>)> = BTreeMap::new();
    for row in state_rows.iter().take(MAX_SCOPES) {
        let Some(state) = json_cell(row) else {
            unreadable = true;
            continue;
        };
        let Some(events) = state.get("events").and_then(Value::as_object) else {
            unreadable = true;
            continue;
        };
        if let (Some(newest), Some(touched)) = (newest, last_touched(&state)) {
            if newest.saturating_sub(touched) > ABANDONED_SCOPE_SECS {
                continue;
            }
        }
        has_gap |= state.get("source_gap").is_some_and(|gap| !gap.is_null());
        let complete = text(&state, "last_complete_read_at")
            .and_then(|at| parse_utc_iso_epoch_secs(&at).map(|epoch| (epoch, at)));
        match complete {
            Some(read) if oldest.as_ref().is_none_or(|old| read.0 < old.0) => oldest = Some(read),
            Some(_) => {}
            None => incomplete = true,
        }
        for (id, record) in events {
            if record.get("status").and_then(Value::as_str) != Some("active") {
                continue;
            }
            let event_type = text(record, "event_type").unwrap_or_else(|| String::from("Unknown"));
            let seen = text(record, "last_seen_at").unwrap_or_default();
            let slot = active
                .entry(id.clone())
                .or_insert_with(|| (seen.clone(), event_type.clone(), BTreeSet::new()));
            if seen > slot.0 {
                (slot.0, slot.1) = (seen, event_type);
            }
            let key = row.first().and_then(Option::as_deref).unwrap_or_default();
            slot.2.extend(key.rsplit(':').next().map(String::from));
        }
    }

    let source_degraded = source_rows
        .first()
        .and_then(|row| json_cell(row))
        .and_then(|source| text(&source, "status"))
        .is_some_and(|status| status != "healthy");
    let (state, reason) = if has_gap {
        (ServiceHealthReadState::Degraded, "service_health_source_gap")
    } else if unreadable {
        (ServiceHealthReadState::Degraded, "service_health_state_unreadable")
    } else if state_rows.len() > MAX_SCOPES {
        (ServiceHealthReadState::Degraded, "service_health_scope_limit")
    } else if source_degraded {
        (ServiceHealthReadState::Degraded, "service_health_source_degraded")
    } else {
        match oldest.as_ref().filter(|_| !incomplete) {
            None => (
                ServiceHealthReadState::NotMeasured,
                "service_health_no_complete_read",
            ),
            Some((epoch, at)) => {
                let age = now_epoch_s.saturating_sub(*epoch);
                if compute_dynamic_source_freshness("service-health", at, age).0 == "fresh" {
                    (ServiceHealthReadState::Measured, "service_health_complete_read")
                } else {
                    (ServiceHealthReadState::Stale, "service_health_last_read_stale")
                }
            }
        }
    };

    let mut events: Vec<ServiceHealthEvent> = active
        .into_iter()
        .map(|(event_id, (observed_at, event_type, subscriptions))| {
            let node = nodes.get(&event_id).unwrap_or(&Value::Null);
            let mut alert = alerts.remove(&event_id).unwrap_or(Value::Null);
            let said = |key: &str| alert[key].as_str().unwrap_or_default().to_string();
            let alert_text = (said("vector"), said("observation"));
            let (type_label_en, type_label_ko) = service_health_type_label(&event_type);
            ServiceHealthEvent {
                title: text(node, "name").unwrap_or_default(),
                event_level: text(node, "event_level"),
                status: "Active",
                impact_start_time: text(node, "impact_start_time"),
                last_update_time: text(node, "last_update_time"),
                event_id,
                event_type,
                type_label_en,
                type_label_ko,
                observed_at,
                subscriptions,
                affected: alert["affected"].take(),
                alert_text,
            }
        })
        .collect();
    events.sort_by(|a, b| {
        let recency = |e: &ServiceHealthEvent| {
            e.last_update_time
                .clone()
                .unwrap_or_else(|| e.observed_at.clone())
        };
        type_rank(&a.event_type)
            .cmp(&type_rank(&b.event_type))
            .then_with(|| recency(b).cmp(&recency(a)))
            .then_with(|| a.event_id.cmp(&b.event_id))
    });
    let active_count = events.len();
    events.truncate(MAX_LISTED_EVENTS);
    ServiceHealthSnapshot {
        state,
        reason,
        last_complete_read_at: oldest.map(|(_, at)| at),
        events,
        active_count,
    }
}

/// Provider text is untrusted: it must not open markdown, HTML, or a new evidence section.
fn inline_text(raw: &str) -> String {
    raw.chars()
        .map(|c| match c {
            '<' | '>' | '`' | '[' | ']' | '|' | '*' | '#' | '\u{2028}' | '\u{2029}' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

impl ServiceHealthSnapshot {
    fn unread(reason: &'static str) -> Self {
        Self {
            state: ServiceHealthReadState::NotMeasured,
            reason,
            last_complete_read_at: None,
            events: Vec::new(),
            active_count: 0,
        }
    }

    /// Only a measured state may say that there are no active events.
    #[must_use]
    pub fn message(&self, english: bool) -> String {
        let n = self.active_count;
        let pick = |en: String, ko: String| if english { en } else { ko };
        let base = match self.state {
            ServiceHealthReadState::Measured if n == 0 => pick(
                String::from("No active Azure Service Health events as of the last complete read."),
                String::from("마지막 전체 조회 기준으로 진행 중인 Azure Service Health 이벤트가 없습니다."),
            ),
            ServiceHealthReadState::Measured => pick(
                format!("Active Azure Service Health events as of the last complete read: {n}."),
                format!("마지막 전체 조회 기준으로 진행 중인 Azure Service Health 이벤트는 {n}건입니다."),
            ),
            ServiceHealthReadState::Stale => pick(
                String::from("The last complete Azure Service Health read is out of date, so current events are unknown."),
                String::from("마지막 Azure Service Health 전체 조회가 오래되어 현재 이벤트는 알 수 없습니다."),
            ),
            ServiceHealthReadState::Degraded => pick(
                String::from("Azure Service Health reads are incomplete, so current events may be missing."),
                String::from("Azure Service Health 조회가 완전하지 않아 현재 이벤트가 누락되었을 수 있습니다."),
            ),
            ServiceHealthReadState::NotMeasured => pick(
                String::from("No complete Azure Service Health read is available, so current events are unknown."),
                String::from("사용할 수 있는 Azure Service Health 전체 조회 기록이 없어 현재 이벤트는 알 수 없습니다."),
            ),
        };
        if self.state == ServiceHealthReadState::Measured || n == 0 {
            return base;
        }
        let recorded = pick(
            format!("Last recorded as active: {n}."),
            format!("마지막으로 진행 중이라고 기록된 이벤트는 {n}건입니다."),
        );
        format!("{base} {recorded}")
    }

    #[must_use]
    pub fn status_json(&self) -> Value {
        json!({
            "state": self.state.slug(),
            "reason": self.reason,
            "message": self.message(true),
            "message_ko": self.message(false),
            "last_complete_read_at": self.last_complete_read_at,
            "active_count": self.active_count,
        })
    }

    /// Evidence block for chat; also shown as is when no model answers.
    #[must_use]
    pub fn chat_section(&self, english: bool) -> String {
        let pick = |en: &'static str, ko: &'static str| if english { en } else { ko };
        let state = match self.state {
            ServiceHealthReadState::Measured => pick("measured", "측정됨"),
            ServiceHealthReadState::Stale => pick("stale", "갱신 지연"),
            ServiceHealthReadState::Degraded => pick("degraded", "일부 누락"),
            ServiceHealthReadState::NotMeasured => pick("not measured", "미측정"),
        };
        let read_at = self
            .last_complete_read_at
            .as_deref()
            .map_or_else(|| pick("none", "없음").to_string(), inline_text);
        let mut lines = vec![
            String::from("### Azure Service Health"),
            format!(
                "- {}: {state} ({}) · {}: {read_at}",
                pick("State", "상태"),
                self.state.slug(),
                pick("last complete read", "마지막 전체 조회")
            ),
            format!("- {}", self.message(english)),
        ];
        for event in self.events.iter().take(MAX_CHAT_EVENTS) {
            let title = inline_text(&event.title);
            let title = if title.is_empty() {
                pick("title not recorded", "제목 기록 없음").to_string()
            } else {
                title
            };
            let level = event.event_level.as_deref().map_or_else(String::new, |level| {
                format!(", {} {}", pick("level", "수준"), inline_text(level))
            });
            lines.push(format!(
                "- {}: {title} (ID {}{level}, {} {})",
                pick(event.type_label_en, event.type_label_ko),
                inline_text(&event.event_id),
                pick("observed", "관측"),
                inline_text(&event.observed_at)
            ));
            let lang = if english { MailLang::En } else { MailLang::Ko };
            let mut rows = affected_rows(&event.alert_text.0, &event.alert_text.1, lang);
            if rows.is_empty() {
                let count = event.subscriptions.len();
                rows = vec![(pick("Affected subscriptions", "영향받는 구독"), if english { count.to_string() } else { format!("{count}개") })];
            }
            lines.extend(rows.iter().map(|(label, value)| format!("  - {label}: {}", inline_text(value))));
        }
        let hidden = self.active_count.saturating_sub(MAX_CHAT_EVENTS);
        if hidden > 0 {
            lines.push(format!("- {}: {hidden}", pick("Not listed", "표시하지 않은 이벤트")));
        }
        lines.push(format!(
            "- {}",
            pick(
                "Source is Azure Service Health only. Resource Health and MSRC/CVE results are not Service Health events.",
                "출처는 Azure Service Health뿐입니다. Resource Health와 MSRC/CVE 결과는 Service Health 이벤트가 아닙니다."
            )
        ));
        lines.join("\n")
    }
}

#[cfg(test)]
#[path = "service_health_tests.rs"]
mod tests;
