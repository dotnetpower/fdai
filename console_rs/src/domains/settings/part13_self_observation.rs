// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How the installation itself is doing: the addresses outside that it cannot reach, and the
//! operation log of its services.

use super::settings_json_response;
use crate::db::{cell_i64, cell_str, quote_like_contains};
use crate::AppState;
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::get,
    Router,
};
use fdai_adapter_postgres::pg_quote_literal;
use fdai_contracts::outbound_addresses::{CONSOLE, CORE, OUTBOUND_ADDRESSES};
use fdai_http_runtime::outbound_paths::{self, PathState};
use fdai_http_runtime::service_log::{self, RETENTION_DAYS};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

/// A result that is older than this says nothing about now, for example because Core stopped.
const PATHS_STALE_AFTER_SECS: u64 = 600;
const DEFAULT_LINES: usize = 50;
const MAX_LINES: usize = 200;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/settings/outbound-paths", get(api_outbound_paths))
        .route("/api/v1/settings/service-log", get(api_service_log))
}

pub(super) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/* ---------- Addresses outside ---------- */

async fn api_outbound_paths(State(state): State<AppState>) -> Response {
    settings_json_response(StatusCode::OK, outbound_paths_now(&state).await)
}

/// The addresses that the Console and Core test, with their state.
pub(super) async fn outbound_paths_now(state: &AppState) -> Value {
    let mut paths = outbound_paths::snapshot();
    let key = format!("{}{CORE}", outbound_paths::STATE_KEY_PREFIX);
    let sql = format!("SELECT value::text FROM state_kv WHERE key = {}", pg_quote_literal(&key));
    let core = state.db.query_single_readonly(&sql).await;
    let core_known = core.as_ref().is_ok_and(|result| !result.rows.is_empty());
    if let Ok(result) = core {
        paths.extend(result.rows.first().map(|row| outbound_paths::parse_saved(&cell_str(row, 0))).unwrap_or_default());
    }
    paths_json(&paths, core_known, now_ms() / 1_000)
}

fn paths_json(paths: &[PathState], core_known: bool, now: u64) -> Value {
    let items: Vec<Value> = OUTBOUND_ADDRESSES
        .iter()
        .filter_map(|address| Some((address, paths.iter().find(|path| path.id == address.id)?)))
        .map(|(address, path)| {
            let state = if now.saturating_sub(path.checked_at) > PATHS_STALE_AFTER_SECS {
                "unknown"
            } else if path.blocked {
                "blocked"
            } else if path.failing_since.is_some() {
                "checking"
            } else if path.remote_problem.is_some() {
                "remote_problem"
            } else {
                "open"
            };
            json!({
                "id": address.id,
                "service": address.service,
                "name": { "ko": address.name_ko, "en": address.name_en },
                "effect": { "ko": address.effect_ko, "en": address.effect_en },
                "host": path.host,
                "port": path.port,
                "firewall_name": address.firewall_name(&path.host),
                "state": state,
                "cause": path.cause.map(outbound_paths::Cause::code),
                "failing_since": path.failing_since,
                "last_reached_at": path.last_reached_at,
                "checked_at": path.checked_at,
                "private_address": path.private_address,
                "remote_problem": path.remote_problem,
            })
        })
        .collect();
    json!({ "items": items, "core_reported": core_known })
}

/* ---------- Operation log ---------- */

pub(super) struct Words {
    /// Every one of these is in the line.
    has: &'static [&'static str],
    pub(super) ko: &'static str,
    pub(super) en: &'static str,
}

const fn words(has: &'static [&'static str], ko: &'static str, en: &'static str) -> Words {
    Words { has, ko, en }
}

/// What a line means, in words. The first match wins; a line without a match is shown as it is.
const LINE_WORDS: &[Words] = &[
    words(&["blocked id="], "외부 주소에 연결하지 못합니다", "An address outside cannot be reached"),
    words(&["open id="], "외부 주소에 다시 연결됩니다", "An address outside can be reached again"),
    words(&["panicked at"], "예상하지 못한 오류로 작업 하나가 멈췄습니다", "One task stopped because of an unexpected error"),
    words(&["ARG policy_noncompliant query failed", "401"], "Azure Policy 위반 목록을 읽다가 Azure 로그인이 만료됐습니다. 다음 수집 때 다시 읽습니다", "The Azure sign-in ended while Azure Policy violations were read. The next collection reads them again"),
    words(&["ARG policy_noncompliant query failed"], "Azure Policy 위반 목록을 읽지 못했습니다", "Azure Policy violations could not be read"),
    words(&["ARG defender_assessments query failed", "401"], "Defender 권장 사항을 읽다가 Azure 로그인이 만료됐습니다. 다음 수집 때 다시 읽습니다", "The Azure sign-in ended while Defender recommendations were read. The next collection reads them again"),
    words(&["ARG defender_assessments query failed"], "Defender 권장 사항을 읽지 못했습니다", "Defender recommendations could not be read"),
    words(&["ARG recent_changes query failed", "401"], "최근 변경 목록을 읽다가 Azure 로그인이 만료됐습니다. 다음 수집 때 다시 읽습니다", "The Azure sign-in ended while recent changes were read. The next collection reads them again"),
    words(&["ARG recent_changes query failed"], "최근 변경 목록을 읽지 못했습니다", "Recent changes could not be read"),
    words(&["changes before", "no longer kept by Azure"], "14일보다 오래 멈춰 있어 그 이전의 변경 기록은 읽지 못했습니다. Azure가 14일치만 보관합니다", "The service was off for more than 14 days, so earlier changes could not be read. Azure keeps 14 days"),
    words(&["stored changes not read"], "저장된 변경 기록을 읽지 못했습니다. 다음 수집 때 다시 처리합니다", "The stored changes could not be read. The next collection handles them again"),
    words(&["the last read time of changes not stored"], "변경 기록을 어디까지 읽었는지 저장하지 못했습니다. 다음 수집 때 다시 읽습니다", "The point up to which changes were read could not be stored. The next collection reads them again"),
    words(&["activity events before", "no longer kept by Azure"], "90일보다 오래 멈춰 있어 그 이전의 활동 로그는 읽지 못했습니다. Azure가 90일치만 보관합니다", "The service was off for more than 90 days, so earlier activity events could not be read. Azure keeps 90 days"),
    words(&["the last read time of the activity log"], "활동 로그를 어디까지 읽었는지 읽거나 저장하지 못했습니다. 다음 수집 때 다시 읽습니다", "The point up to which the activity log was read could not be read or stored. The next collection reads it again"),
    words(&["one minute has more activity events"], "1분 동안의 활동 로그가 한 번에 읽을 수 있는 양보다 많아 일부를 읽지 못했습니다", "One minute has more activity events than one read returns, so some are missing"),
    words(&["activity events wait for the next cycle"], "활동 로그가 많아 나머지는 다음 수집 때 저장합니다", "There are many activity events, so the next collection stores the rest"),
    words(&["ARG role_assignments query failed", "401"], "권한 할당 목록을 읽다가 Azure 로그인이 만료됐습니다. 다음 수집 때 다시 읽습니다", "The Azure sign-in ended while role assignments were read. The next collection reads them again"),
    words(&["ARG role_assignments query failed"], "권한 할당 목록을 읽지 못했습니다", "Role assignments could not be read"),
    words(&["the finished files differ", "could not be hidden"], "가리지 못한 이름이 있어 보고서 파일을 만들지 않았습니다", "A name could not be hidden, so no report file was made"),
    words(&["the finished files differ"], "보고서 파일의 내용이 서로 달라 만들지 않았습니다", "The report files did not match each other, so none was made"),
    words(&["a query of the AI was not valid"], "AI가 쓴 조회문이 맞지 않아 고쳐서 다시 물었습니다", "A query of the AI was not valid, so it asked again"),
    words(&["a live read of kind"], "AI 채팅이 답에 쓸 Azure 자료를 읽지 못했습니다", "The AI chat could not read Azure data for an answer"),
    words(&[" status=501"], "이 버전에 없는 기능이라 답하지 않았습니다", "This version does not have it, so there was no answer"),
    words(&["/live/", " status=5"], "실시간 현황의 요청에 답하지 못했습니다", "A request of the live state could not be answered"),
    words(&["/agents/", " status=5"], "에이전트 화면의 요청에 답하지 못했습니다", "A request of the agent screens could not be answered"),
    words(&["/chat", " status=5"], "AI 채팅의 요청에 답하지 못했습니다", "A request of the AI chat could not be answered"),
    words(&["/settings/integrations", " status=5"], "외부 연동 설정의 요청에 답하지 못했습니다", "A request of the integrations could not be answered"),
    words(&["/settings/", " status=5"], "설정 화면의 요청에 답하지 못했습니다", "A request of the settings could not be answered"),
    words(&["/overview/", " status=5"], "대시보드의 요청에 답하지 못했습니다", "A request of the dashboard could not be answered"),
    words(&["/operations/", " status=5"], "운영 화면의 요청에 답하지 못했습니다", "A request of the operations screens could not be answered"),
    words(&["/governance/", " status=5"], "규칙과 구성 화면의 요청에 답하지 못했습니다", "A request of the rules and configuration screens could not be answered"),
    words(&["/evidence/", " status=5"], "원인과 감사 화면의 요청에 답하지 못했습니다", "A request of the evidence screens could not be answered"),
    words(&["/labs/", " status=5"], "실험실 화면의 요청에 답하지 못했습니다", "A request of the lab screens could not be answered"),
    words(&["/notifications/", " status=5"], "알림함의 요청에 답하지 못했습니다", "A request of the inbox could not be answered"),
    words(&["/internal/", " status=5"], "다른 서비스의 요청에 답하지 못했습니다", "A request of another service could not be answered"),
    words(&["status=5"], "요청에 답하지 못했습니다", "A request could not be answered"),
    words(&[" status=", " ms="], "요청을 처리했습니다", "A request was handled"),
    words(&["postgres_connect_slow"], "데이터베이스 연결이 느렸습니다", "Connecting to the database was slow"),
    words(&["saved settings are not loaded yet"], "저장한 설정을 아직 읽지 못해 배포 때의 값을 씁니다", "The saved settings are not read yet, so the values of the deployment are used"),
    words(&["resource_graph_timeout"], "Azure 자원 조회의 응답이 제때 오지 않았습니다", "Azure did not answer a resource query in time"),
    words(&["cycle=", "timed out"], "Azure 응답이 제때 오지 않아 일부만 수집했습니다", "Azure did not answer in time, so only a part was collected"),
    words(&["logs=ok"], "로그와 지표 수집을 마쳤습니다", "Logs and metrics were collected"),
    words(&["cycle=", "logs="], "로그와 지표를 일부만 수집했습니다", "Only a part of the logs and metrics was collected"),
    words(&["Rego cycle ok"], "규칙 점검을 마쳤습니다", "The rules were checked"),
    words(&["pairs=", "evidence="], "원인 후보 계산을 마쳤습니다", "Possible causes were calculated"),
    words(&["delta:", "subs="], "Azure 자원 목록을 갱신했습니다", "The list of Azure resources was updated"),
    words(&["identity_unavailable"], "Azure에 로그인하지 못해 자원을 읽지 못했습니다", "Azure sign-in failed, so no resources were read"),
    words(&["opa_binary_unavailable"], "규칙 점검 도구가 없어 점검하지 못했습니다", "The tool that checks the rules is missing, so nothing was checked"),
    words(&["CATALOG_BOOTSTRAP_CURRENT"], "규칙 목록이 최신입니다", "The rule catalog is up to date"),
    words(&["CATALOG_BOOTSTRAP_OK"], "규칙 목록을 준비했습니다", "The rule catalog is ready"),
    words(&["is unreachable"], "다른 서비스에 연결하지 못했습니다", "Another service could not be reached"),
    words(&["code_security_source_unavailable"], "코드 보안 검사의 대상 버전을 확인하지 못했습니다", "The version to check for code security was not found"),
    words(&["timed out"], "응답이 제때 오지 않았습니다", "There was no answer in time"),
    words(&["timeout"], "응답이 제때 오지 않았습니다", "There was no answer in time"),
    words(&["403"], "권한이 없어 거절됐습니다", "It was refused because a permission is missing"),
    words(&["not stored"], "결과를 저장하지 못했습니다", "A result could not be stored"),
];

/// Only for the area `service`, where the whole line is one word.
const SERVICE_WORDS: &[Words] = &[
    words(&["started"], "서비스를 시작했습니다", "The service started"),
    words(&["stopped"], "서비스를 정상 종료했습니다", "The service stopped normally"),
];

/// The parts of the services, by the beginning of the area or, without one, of the line.
const AREAS: &[(&str, &str, &str)] = &[
    ("azure-inventory-observer", "Azure 자원 수집", "Azure resource collection"),
    ("azure-log-observer", "Azure 로그와 지표 수집", "Azure log and metric collection"),
    ("observation-campaign", "Azure 상태와 비용 수집", "Azure health and cost collection"),
    ("pantheon", "에이전트", "Agents"),
    ("agents", "에이전트", "Agents"),
    ("temporal-causal", "원인 분석", "Root cause analysis"),
    ("operational-alert", "알림 전송", "Sending alerts"),
    ("alert", "알림 전송", "Sending alerts"),
    ("finding_delivery", "알림 전송", "Sending alerts"),
    ("aks", "Kubernetes 수집", "Kubernetes collection"),
    ("defender", "취약점 수집", "Vulnerability collection"),
    ("azure_p", "구성 점검", "Configuration checks"),
    ("OBSERVED_SUBSCRIPTIONS", "구독 확인", "Finding subscriptions"),
    ("CATALOG", "규칙 목록", "Rule catalog"),
    ("licensing", "라이선스", "Licensing"),
    ("code", "코드 보안", "Code security"),
    ("chat", "AI 채팅", "AI chat"),
    ("fdai-console", "AI 채팅", "AI chat"),
    ("service bridge", "서비스 사이 연결", "Connection between services"),
    ("service", "서비스 실행", "Service"),
    ("request", "요청 처리", "Requests"),
    ("outbound-path", "외부 연결", "Outside connections"),
    ("saved settings", "설정", "Settings"),
    ("settings", "설정", "Settings"),
    (r#"{"event":"postgres"#, "데이터베이스", "Database"),
];

pub(super) const SERVICES: &[(&str, &str, &str)] = &[
    (CONSOLE, "콘솔 웹", "Console Web"),
    (CORE, "핵심 제어 서비스", "Core control plane"),
    ("operator-service", "운영 API", "Operator API"),
];

fn is_service_word(area: &str, message: &str, rule: &Words) -> bool {
    area == "service" && rule.has.iter().all(|part| *part == message)
}

pub(super) fn line_words(area: &str, message: &str) -> Option<&'static Words> {
    SERVICE_WORDS
        .iter()
        .find(|rule| is_service_word(area, message, rule))
        .or_else(|| LINE_WORDS.iter().find(|rule| rule.has.iter().all(|part| message.contains(part))))
}

fn area_words(area: &str, message: &str) -> Option<(&'static str, &'static str)> {
    let text = if area.is_empty() { message } else { area };
    AREAS.iter().find(|(start, ..)| text.starts_with(start)).map(|(_, ko, en)| (*ko, *en))
}

#[derive(Deserialize, Default)]
struct LogQuery {
    service: Option<String>,
    level: Option<String>,
    q: Option<String>,
    hours: Option<u32>,
    limit: Option<usize>,
    before_ms: Option<i64>,
    before_id: Option<i64>,
}

struct Row {
    id: i64,
    at_ms: i64,
    service: String,
    level: String,
    area: String,
    message: String,
    times: i64,
}

impl Row {
    fn json(&self) -> Value {
        let two = |(ko, en): (&str, &str)| json!({ "ko": ko, "en": en });
        json!({
            "id": self.id,
            "at_ms": self.at_ms,
            "service": self.service,
            "level": self.level,
            "area": area_words(&self.area, &self.message).map(two),
            "area_code": self.area,
            "title": line_words(&self.area, &self.message).map(|w| two((w.ko, w.en))),
            "message": self.message,
            "times": self.times,
        })
    }
}

/// The reader searches for what the screen shows, so the words of the table count as well.
fn search_condition(q: &str) -> String {
    let raw = quote_like_contains(q);
    let low = q.trim().to_lowercase();
    let shows = |ko: &str, en: &str| ko.to_lowercase().contains(&low) || en.to_lowercase().contains(&low);
    let mut any = vec![format!("message ILIKE {raw}"), format!("area ILIKE {raw}")];
    for rule in LINE_WORDS.iter().filter(|rule| shows(rule.ko, rule.en)) {
        let all: Vec<String> =
            rule.has.iter().map(|part| format!("strpos(message, {}) > 0", pg_quote_literal(part))).collect();
        any.push(format!("({})", all.join(" AND ")));
    }
    for rule in SERVICE_WORDS.iter().filter(|rule| shows(rule.ko, rule.en)) {
        any.push(format!("(area = 'service' AND message = {})", pg_quote_literal(rule.has[0])));
    }
    for (start, ..) in AREAS.iter().filter(|(_, ko, en)| shows(ko, en)) {
        let start = pg_quote_literal(start);
        any.push(format!("starts_with(CASE WHEN area = '' THEN message ELSE area END, {start})"));
    }
    format!("({})", any.join(" OR "))
}

impl LogQuery {
    fn hours(&self) -> u32 {
        self.hours.unwrap_or(24).clamp(1, RETENTION_DAYS * 24)
    }

    fn limit(&self) -> usize {
        self.limit.unwrap_or(DEFAULT_LINES).clamp(1, MAX_LINES)
    }

    fn text(value: &Option<String>) -> Option<&str> {
        value.as_deref().map(str::trim).filter(|text| !text.is_empty())
    }

    fn rows_sql(&self) -> String {
        let mut all = vec![format!("logged_at >= NOW() - INTERVAL '{} hours'", self.hours())];
        if let Some(service) = Self::text(&self.service) {
            all.push(format!("service = {}", pg_quote_literal(service)));
        }
        if let Some(level) = Self::text(&self.level) {
            // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
            all.push(format!("level = {}", pg_quote_literal(level)));
        }
        if let Some(q) = Self::text(&self.q) {
            all.push(search_condition(q));
        }
        if let (Some(ms), Some(id)) = (self.before_ms, self.before_id) {
            all.push(format!("(logged_at, id) < (to_timestamp({ms}::numeric / 1000), {id})"));
        }
        // fdai-ignore: fdai-ql/rust-sqli-format reason=every inserted value is a quoted literal, a number or constant text
        format!(
            "SELECT id, (extract(epoch FROM logged_at) * 1000)::bigint, service, level, area, message, times \
             FROM service_log WHERE {} ORDER BY logged_at DESC, id DESC LIMIT {}",
            all.join(" AND "),
            self.limit() + 1
        )
    }

    fn counts_sql(&self) -> String {
        format!(
            "SELECT service, level, sum(times)::bigint, (extract(epoch FROM max(logged_at)) * 1000)::bigint \
             FROM service_log WHERE logged_at >= NOW() - INTERVAL '{} hours' GROUP BY 1, 2 ORDER BY 1, 2",
            self.hours()
        )
    }

    fn keeps(&self, row: &Row) -> bool {
        let q = Self::text(&self.q).map(str::to_lowercase);
        let shown = [
            row.message.as_str(),
            row.area.as_str(),
            line_words(&row.area, &row.message).map_or("", |w| w.ko),
            line_words(&row.area, &row.message).map_or("", |w| w.en),
            area_words(&row.area, &row.message).map_or("", |a| a.0),
            area_words(&row.area, &row.message).map_or("", |a| a.1),
        ];
        Self::text(&self.service).is_none_or(|service| service == row.service)
            && Self::text(&self.level).is_none_or(|level| level == row.level)
            && q.is_none_or(|q| shown.iter().any(|text| text.to_lowercase().contains(&q)))
    }
}

async fn api_service_log(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<LogQuery>,
) -> Response {
    // The lines carry resource names and errors of the whole installation.
    if !crate::access_gate::private_data_viewer(&state, &headers).await.is_owner_role() {
        return settings_json_response(StatusCode::FORBIDDEN, json!({ "error": "owner_role_required" }));
    }
    let services: Vec<Value> =
        SERVICES.iter().map(|(id, ko, en)| json!({ "id": id, "name": { "ko": ko, "en": en } })).collect();
    let (rows_sql, counts_sql) = (query.rows_sql(), query.counts_sql());
    let stored = tokio::join!(
        state.db.query_single_readonly(&rows_sql),
        state.db.query_single_readonly(&counts_sql)
    );
    let (mut rows, counts, is_stored) = match stored {
        (Ok(rows), Ok(counts)) => {
            let rows: Vec<Row> = rows.rows.iter().map(|row| stored_row(row)).collect();
            let counts: Vec<Value> = counts
                .rows
                .iter()
                .map(|row| {
                    json!({ "service": cell_str(row, 0), "level": cell_str(row, 1), "count": cell_i64(row, 2), "last_ms": cell_i64(row, 3) })
                })
                .collect();
            (rows, counts, true)
        }
        // An older database has no table for the log yet. This process still knows its own lines.
        _ => (rows_in_memory(&query), Vec::new(), false),
    };
    let more = rows.len() > query.limit();
    rows.truncate(query.limit());
    settings_json_response(
        StatusCode::OK,
        json!({
            "lines": rows.iter().map(Row::json).collect::<Vec<_>>(),
            "more": more,
            "counts": counts,
            "services": services,
            "stored": is_stored,
            "hours": query.hours(),
            "retention_days": RETENTION_DAYS,
        }),
    )
}

fn stored_row(row: &[Option<String>]) -> Row {
    Row {
        id: cell_i64(row, 0).unwrap_or_default(),
        at_ms: cell_i64(row, 1).unwrap_or_default(),
        service: cell_str(row, 2),
        level: cell_str(row, 3),
        area: cell_str(row, 4),
        message: cell_str(row, 5),
        times: cell_i64(row, 6).unwrap_or(1),
    }
}

fn rows_in_memory(query: &LogQuery) -> Vec<Row> {
    let (lines, _) = service_log::recent();
    lines
        .into_iter()
        .enumerate()
        .rev()
        .map(|(at, line)| Row {
            id: i64::try_from(at).unwrap_or_default(),
            at_ms: i64::try_from(line.at_ms).unwrap_or_default(),
            service: String::from(CONSOLE),
            level: String::from(line.level.code()),
            area: line.area,
            message: line.message,
            times: 1,
        })
        .filter(|row| query.keeps(row))
        .take(MAX_LINES)
        .collect()
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn path(id: &str, checked_at: u64) -> PathState {
        PathState { id: id.into(), host: "h.example.com".into(), port: 443, checked_at, ..PathState::default() }
    }

    #[test]
    fn only_a_fresh_and_lasting_failure_is_shown_as_blocked() {
        let blocked = PathState { blocked: true, failing_since: Some(100), ..path("azure-resources", 1_000) };
        let failing = PathState { failing_since: Some(900), ..path("azure-people", 1_000) };
        let trouble = PathState { remote_problem: Some("HTTP 503".into()), ..path("azure-prices", 1_000) };
        let states = |now| {
            let all = [blocked.clone(), failing.clone(), trouble.clone(), path("entra-sign-in", 1_000), path("gone", 1_000)];
            let json = paths_json(&all, true, now);
            let items = json["items"].as_array().expect("items").clone();
            items.iter().map(|i| (i["id"].to_string(), i["state"].to_string())).collect::<Vec<_>>()
        };
        let named = |id: &str, state: &str| (format!("\"{id}\""), format!("\"{state}\""));
        assert_eq!(
            states(1_060),
            [
                named("entra-sign-in", "open"),
                named("azure-resources", "blocked"),
                named("azure-people", "checking"),
                named("azure-prices", "remote_problem"),
            ]
        );
        assert!(states(9_000).iter().all(|(_, state)| state == "\"unknown\""));
    }

    #[test]
    fn known_lines_and_areas_have_words() {
        let title = |area, message| line_words(area, message).map(|w| w.en);
        assert_eq!(title("", "the finished files differ: 1 names could not be hidden"), Some("A name could not be hidden, so no report file was made"));
        assert_eq!(title("", "the finished files differ: page 2"), Some("The report files did not match each other, so none was made"));
        assert_eq!(title("service", "started"), Some("The service started"));
        assert_eq!(title("agents", "started"), None);
        assert_eq!(title("azure-log-observer", "cycle=1 logs=ok (rows=2)"), Some("Logs and metrics were collected"));
        assert_eq!(title("request", "GET /x status=503 ms=2"), Some("A request could not be answered"));
        assert_eq!(title("request", "POST /x status=200 ms=2"), Some("A request was handled"));
        assert_eq!(area_words("pantheon:Forseti", "x").map(|a| a.1), Some("Agents"));
        assert_eq!(area_words("", "code_security_source_unavailable").map(|a| a.1), Some("Code security"));
        assert_eq!(area_words("service bridge", "x").map(|a| a.1), Some("Connection between services"));
    }

    #[test]
    fn a_search_finds_the_words_that_the_screen_shows_and_cannot_leave_its_quotes() {
        let query = LogQuery {
            q: Some("제때 ' OR 1=1".into()),
            service: Some("x'; DROP".into()),
            hours: Some(9_999),
            limit: Some(0),
            ..LogQuery::default()
        };
        let sql = query.rows_sql();
        assert!(sql.contains("'%제때 '' OR 1=1%'") && sql.contains("service = 'x''; DROP'"));
        assert!(sql.contains("INTERVAL '168 hours'") && sql.ends_with("LIMIT 2"));
        assert!(search_condition("제때").contains("strpos(message, 'resource_graph_timeout') > 0"));
        assert!(search_condition("알림 전송").contains("starts_with("));
    }
}
