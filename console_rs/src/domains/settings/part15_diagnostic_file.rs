// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The diagnostic file: the state of FDAI and its errors, without a name of the customer, for a
//! person who has to find a cause. An owner sees the whole text before it is downloaded, the
//! download is recorded, and nothing is sent anywhere.

use super::part13_self_observation::now_ms;
use super::part14_self_health::{health, owners_only, product_version};
use super::part15b_aliases::{Aliases, Kind};
use super::{settings_auth_error_response, settings_json_response, verify_settings_mutation_auth};
use crate::db::{cell_i64, cell_str, DbHandle};
use crate::repos::overview::subscription_scope_hash;
use crate::AppState;
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use fdai_contracts::outbound_addresses::OUTBOUND_ADDRESSES;
use fdai_http_runtime::service_log;
use serde::Deserialize;
use serde_json::{json, Value};

const PANEL: &str = "settings-diagnostics";
const SALT_KEY: &str = "settings:diagnostics:alias-key:v1";
const DOWNLOAD_KEY: &str = "settings:diagnostics:last-download:v1";
const MAX_LOG_KINDS: usize = 200;
const MAX_NAMES: usize = 100_000;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/settings/diagnostic-file", get(api_file))
        .route("/api/v1/settings/diagnostic-file/name", get(api_name))
        .route("/api/v1/settings/diagnostic-file/downloads", post(api_downloaded))
}

#[derive(Deserialize)]
struct FileQuery {
    hours: Option<u32>,
}

fn hours_of(asked: Option<u32>) -> u32 {
    asked.unwrap_or(24).clamp(1, service_log::RETENTION_DAYS * 24)
}

async fn api_file(State(state): State<AppState>, Query(query): Query<FileQuery>, headers: HeaderMap) -> Response {
    if !crate::access_gate::private_data_viewer(&state, &headers).await.is_owner_role() {
        return owners_only();
    }
    let hours = hours_of(query.hours);
    let (health, facts, mut aliases) =
        tokio::join!(health(&state, &headers, false), read_facts(&state.db, hours), read_aliases(&state.db));
    let file = compose(&health, facts, hours, now_ms() / 1_000, &mut aliases);
    settings_json_response(StatusCode::OK, file)
}

/* ---------- Contents ---------- */

fn rfc3339(secs: u64) -> String {
    crate::repos::evidence::report_schedules::format_utc_rfc3339(i64::try_from(secs).unwrap_or(0))
}

struct FileFacts {
    /// Grouped errors and warnings, and the starts of the services.
    log: Vec<Value>,
    /// Settings that changed, without who changed them and to what.
    changes: Vec<Value>,
    database: Value,
    log_from_memory: bool,
}

async fn read_facts(db: &DbHandle, hours: u32) -> FileFacts {
    let time = |expr: &str| format!("to_char({expr} AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')");
    // The numbers of a request differ in every line, so they do not make it another kind.
    let log_sql = format!(
        "SELECT service, area, level, (array_agg(message ORDER BY logged_at DESC))[1], sum(times)::text, {}, {} FROM service_log \
         WHERE logged_at > NOW() - INTERVAL '{hours} hours' AND (level <> 'info' OR area = 'service') \
         GROUP BY service, area, level, regexp_replace(message, '[0-9]+', '0', 'g') \
         ORDER BY level = 'error' DESC, max(logged_at) DESC LIMIT {MAX_LOG_KINDS}",
        time("min(logged_at)"),
        time("max(logged_at)"),
    );
    let changes_sql = format!(
        "SELECT value->>'action_kind', {}, count(*)::text FROM state_kv \
         WHERE key LIKE 'console-audit:settings.%' AND updated_at > NOW() - INTERVAL '{hours} hours' \
         GROUP BY 1 ORDER BY max(updated_at) DESC LIMIT 40",
        time("max(updated_at)"),
    );
    let database_sql = "SELECT split_part(version(), ' ', 2), \
         (SELECT jsonb_object_agg(name, setting) FROM pg_settings WHERE name IN \
            ('max_connections', 'shared_buffers', 'work_mem', 'maintenance_work_mem', 'autovacuum', 'default_transaction_read_only'))::text, \
         (SELECT jsonb_agg(t) FROM (SELECT relname AS name, pg_total_relation_size(relid) AS bytes, n_live_tup AS rows, n_dead_tup AS dead_rows, \
            to_char(GREATEST(last_vacuum, last_autovacuum) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS last_vacuum \
            FROM pg_stat_user_tables ORDER BY pg_total_relation_size(relid) DESC LIMIT 12) t)::text";
    let (log, changes, database) = tokio::join!(
        db.query_single_readonly(&log_sql),
        db.query_single_readonly(&changes_sql),
        db.query_single_readonly(database_sql),
    );
    let log_from_memory = log.is_err();
    let log = match log {
        Ok(found) => found
            .rows
            .iter()
            .map(|r| log_entry(&cell_str(r, 0), &cell_str(r, 1), &cell_str(r, 2), &cell_str(r, 3), cell_i64(r, 4).unwrap_or(1), &cell_str(r, 5), &cell_str(r, 6)))
            .collect(),
        Err(_) => lines_in_memory(hours),
    };
    let changes = changes.map(|found| {
        found.rows.iter().map(|r| json!({ "action": cell_str(r, 0), "last": cell_str(r, 1), "times": cell_i64(r, 2) })).collect()
    });
    let database = database.ok().and_then(|found| {
        let row = found.rows.first()?.clone();
        let parsed = |index: usize| serde_json::from_str::<Value>(&cell_str(&row, index)).unwrap_or(Value::Null);
        Some(json!({ "version": cell_str(&row, 0), "settings": parsed(1), "tables": parsed(2) }))
    });
    FileFacts { log, changes: changes.unwrap_or_default(), database: database.unwrap_or(Value::Null), log_from_memory }
}

fn log_entry(service: &str, area: &str, level: &str, message: &str, times: i64, first: &str, last: &str) -> Value {
    json!({ "service": service, "area": area, "level": level, "message": message, "times": times, "first": first, "last": last })
}

/// Without the database only the lines of this Console are known.
fn lines_in_memory(hours: u32) -> Vec<Value> {
    let oldest = now_ms().saturating_sub(u64::from(hours) * 3_600_000);
    let (lines, _) = service_log::recent();
    lines
        .iter()
        .rev()
        .filter(|line| line.at_ms >= oldest && (line.level != service_log::Level::Info || line.area == "service"))
        .take(MAX_LOG_KINDS)
        .map(|line| {
            let at = rfc3339(line.at_ms / 1_000);
            log_entry(fdai_contracts::outbound_addresses::CONSOLE, &line.area, line.level.code(), &line.message, i64::from(line.times), &at, &at)
        })
        .collect()
}

/// The checks as they are on the screen, in English and without the instructions for the customer.
fn check_entry(check: &Value) -> Value {
    let words = |v: &Value| v.get("en").cloned().unwrap_or_else(|| v.clone());
    let facts: serde_json::Map<String, Value> = check["facts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|fact| Some((fact[0]["en"].as_str()?.to_string(), words(&fact[1]))))
        .collect();
    let items: Vec<Value> = check["items"].as_array().into_iter().flatten().take(100).map(|i| json!([words(&i["name"]), words(&i["sub"])])).collect();
    let mut entry = json!({ "id": check["id"], "state": check["state"], "code": check["code"], "reason": words(&check["reason"]) });
    if check["state"] != "ok" || check["id"] == "database" {
        entry["facts"] = Value::Object(facts);
        entry["items"] = json!(items);
    }
    entry
}

fn compose(health: &Value, facts: FileFacts, hours: u32, now: u64, aliases: &mut Aliases) -> Value {
    let checks: Vec<Value> = health["checks"].as_array().into_iter().flatten().map(check_entry).collect();
    let made_at = rfc3339(now);
    let kinds = facts.log.iter().filter(|line| line["level"] != "info").count();
    let times: i64 = facts.log.iter().filter(|line| line["level"] != "info").filter_map(|line| line["times"].as_i64()).sum();
    let changes: i64 = facts.changes.iter().filter_map(|c| c["times"].as_i64()).sum();
    // Only these parts can hold a name. The code, the times and the settings of the database cannot.
    let mut open = json!({ "checks": checks, "log": facts.log });
    aliases.json(&mut open);
    let file = json!({
        "format": "fdai.diagnostic-file.v1",
        "made_at": made_at,
        "hours": hours,
        "version": product_version(),
        "status_code": health["code"]["text"],
        "console_uptime_seconds": crate::console_uptime_secs(),
        "checks": open["checks"],
        "log": open["log"],
        "log_note": if facts.log_from_memory { "The database did not answer. Only recent lines of the Console are here." } else { "" },
        "setting_changes": facts.changes,
        "database": facts.database,
    });
    let text = serde_json::to_string_pretty(&file).unwrap_or_default();
    let name_time: String = made_at.chars().filter(char::is_ascii_digit).take(12).collect();
    let words = |ko: String, en: String| json!({ "ko": ko, "en": en });
    let masked: Vec<Value> = aliases
        .counts()
        .map(|(kind, count)| {
            let (ko, en) = kind_words(kind);
            json!({ "name": { "ko": ko, "en": en }, "how": { "ko": "가명으로 바꿉니다", "en": "Replaced with an alias" }, "count": count })
        })
        .collect();
    json!({
        "hours": hours,
        "file_name": format!("fdai-diagnostics-{name_time}.json"),
        "bytes": text.len(),
        "sha256": crate::domains::agent_gateway::sha256_hex(&text),
        "contents": [
            { "name": words("상태 점검".into(), "Health check".into()), "value": words(format!("{}개 항목", checks.len()), format!("{} items", checks.len())) },
            { "name": words("오류와 주의 기록".into(), "Errors and warnings".into()), "value": words(format!("{kinds}종류, {times}번"), format!("{kinds} kinds, {times} times")) },
            { "name": words("설정 변경".into(), "Changed settings".into()), "value": words(format!("{changes}번"), format!("{changes} times")) },
        ],
        "masked": masked,
        "text": text,
    })
}

const fn kind_words(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Subscription => ("구독", "Subscriptions"),
        Kind::Group => ("리소스 그룹", "Resource groups"),
        Kind::Resource => ("리소스", "Resources"),
        Kind::Person => ("사람과 계정", "People and accounts"),
        Kind::Address => ("IP 주소", "IP addresses"),
        Kind::Host => ("서버 주소", "Host names"),
        Kind::Identifier => ("식별 번호", "Identifiers"),
        Kind::Other => ("이름처럼 보이는 단어", "Words that look like a name"),
    }
}

/* ---------- Aliases ---------- */

/// The key of the aliases. It stays the same, so that two files of one installation can be compared.
async fn alias_key(db: &DbHandle) -> Vec<u8> {
    use fdai_http_runtime::ring::rand::{SecureRandom, SystemRandom};
    static OF_THIS_PROCESS: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let read = || async {
        let sql = format!("SELECT value->>'key' FROM state_kv WHERE key = '{SALT_KEY}'");
        let found = db.query_single_readonly(&sql).await.ok()?;
        found.rows.first().map(|row| cell_str(row, 0)).filter(|key| key.len() == 64)
    };
    if let Some(key) = read().await {
        return key.into_bytes();
    }
    let mine = OF_THIS_PROCESS.get_or_init(|| {
        let mut bytes = [0_u8; 32];
        // Without random numbers the time still keeps the aliases from being the same everywhere.
        if SystemRandom::new().fill(&mut bytes).is_err() {
            return format!("{:064x}", now_ms()).into_bytes();
        }
        bytes.iter().map(|b| format!("{b:02x}")).collect::<String>().into_bytes()
    });
    let record = json!({ "key": String::from_utf8_lossy(mine) }).to_string();
    // The first one wins when two Consoles start together, so read again.
    let _ = db.record_first_audited_decision(SALT_KEY, &record, "fdai", "settings.diagnostics.alias_key", SALT_KEY).await;
    read().await.map_or_else(|| mine.clone(), String::into_bytes)
}

async fn read_aliases(db: &DbHandle) -> Aliases {
    let resources_sql = format!(
        "SELECT id, COALESCE(properties->>'name', ''), COALESCE(properties->>'type', '') FROM ontology_resource \
         WHERE object_type = 'Resource' LIMIT {MAX_NAMES}"
    );
    let people_sql = "SELECT DISTINCT COALESCE(value->>'display_name', '') FROM state_kv WHERE key LIKE 'settings:iam:user:%'";
    let (key, names, resources, people) = tokio::join!(
        alias_key(db),
        crate::repos::overview::fetch_subscription_names(db),
        db.query_single_readonly(&resources_sql),
        db.query_single_readonly(people_sql),
    );
    let mut aliases = Aliases::new(&key);
    for address in OUTBOUND_ADDRESSES {
        aliases.know(address.id);
        aliases.know(address.service);
    }
    for sub in names["subscriptions"].as_array().into_iter().flatten() {
        let id = sub["id"].as_str().unwrap_or_default();
        let scope = sub["scope"].as_str().filter(|s| !s.is_empty()).map_or_else(|| subscription_scope_hash(id), String::from);
        for name in [scope.as_str(), id.get(..8).unwrap_or_default(), sub["name"].as_str().unwrap_or_default()] {
            aliases.add(Kind::Subscription, name, &scope);
        }
    }
    for row in resources.map(|found| found.rows).unwrap_or_default() {
        let (id, name, kind) = (cell_str(&row, 0), cell_str(&row, 1), cell_str(&row, 2));
        // `network.load-balancer` is a type and names nobody.
        kind.split(['.', '/']).for_each(|part| aliases.know(part));
        let kind = if kind == "resource-group" { Kind::Group } else { Kind::Resource };
        aliases.add(kind, &name, &name);
        // `scope-…/resource-group/<name>/…`
        let mut parts = id.split('/');
        if let Some(group) = parts.by_ref().skip_while(|part| *part != "resource-group").nth(1) {
            aliases.add(Kind::Group, group, group);
        }
    }
    for row in people.map(|found| found.rows).unwrap_or_default() {
        let name = cell_str(&row, 0);
        aliases.add(Kind::Person, &name, &name);
    }
    aliases.ready();
    aliases
}

#[derive(Deserialize)]
struct NameQuery {
    alias: String,
}

async fn api_name(State(state): State<AppState>, Query(query): Query<NameQuery>, headers: HeaderMap) -> Response {
    if !crate::access_gate::private_data_viewer(&state, &headers).await.is_owner_role() {
        return owners_only();
    }
    let aliases = read_aliases(&state.db).await;
    settings_json_response(StatusCode::OK, json!({ "alias": query.alias, "name": aliases.names_of(&query.alias).join(", ") }))
}

/* ---------- Record of a download ---------- */

#[derive(Deserialize)]
struct Downloaded {
    hours: u32,
    sha256: String,
}

/// Records who downloaded which file. The file itself was already shown, so a database that does not
/// answer must not keep it from the person who has to repair that very database.
async fn api_downloaded(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Downloaded>) -> Response {
    if !crate::access_gate::private_data_viewer(&state, &headers).await.is_owner_role() {
        return owners_only();
    }
    let actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response(PANEL, status, code),
    };
    if body.sha256.len() != 64 || !body.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return settings_json_response(StatusCode::UNPROCESSABLE_ENTITY, json!({ "error": "invalid_sha256" }));
    }
    let at = now_ms();
    let record = json!({ "hours": hours_of(Some(body.hours)), "sha256": body.sha256, "at_ms": at }).to_string();
    let once = format!("diagnostic-file:{at}:{}", &body.sha256[..12]);
    let recorded = state.db.execute_audited_kv_mutation(DOWNLOAD_KEY, &record, &actor, "settings.diagnostics.download", &once).await.is_ok();
    // The operation log keeps it in memory until the database is back.
    service_log::record(service_log::Level::Info, "settings", &format!("diagnostic file downloaded hours={} recorded={recorded}", body.hours));
    settings_json_response(StatusCode::OK, json!({ "recorded": recorded }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_keeps_the_error_and_hides_the_names() {
        let mut aliases = Aliases::new(b"salt");
        aliases.add(Kind::Resource, "contoso-shop", "contoso-shop");
        aliases.ready();
        let health = json!({
            "code": { "text": "H1-0.7.5-1-R11-22" },
            "checks": [{ "id": "errors", "state": "attention", "code": "R11", "reason": { "ko": "오류", "en": "3 errors in the last day" },
                "facts": [[{ "ko": "이름", "en": "Name" }, "contoso-shop"]], "items": [{ "name": { "ko": "가", "en": "contoso-shop" }, "sub": { "ko": "", "en": "3 times" } }] }],
        });
        let facts = FileFacts {
            log: vec![log_entry("operator-service", "request", "error", "GET /api/v1/panel status=502 from 10.1.2.3 vm-a1", 3, "2026-12-29T01:00:00Z", "2026-12-29T01:12:04Z")],
            changes: vec![json!({ "action": "settings.general.patch", "last": "2026-12-29T01:00:00Z", "times": 2 })],
            database: json!({ "tables": [{ "name": "state_kv" }] }),
            log_from_memory: false,
        };
        let made = compose(&health, facts, 24, 1_766_970_000, &mut aliases);
        let text = made["text"].as_str().unwrap_or_default();
        for name in ["contoso", "10.1.2.3", "vm-a1"] {
            assert!(!text.contains(name), "{name} in {text}");
        }
        for kept in ["status=502", "2026-12-29T01:12:04Z", "H1-0.7.5-1-R11-22", "settings.general.patch", "state_kv"] {
            assert!(text.contains(kept), "{kept} not in {text}");
        }
        assert_eq!(made["masked"].as_array().map(Vec::len), Some(3));
        assert_eq!(made["bytes"], text.len());
        assert_eq!(made["contents"][1]["value"]["en"], "1 kinds, 3 times");
        assert!(serde_json::from_str::<Value>(text).is_ok());
    }
}
