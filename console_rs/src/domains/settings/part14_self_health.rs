// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Health check of FDAI itself (`GET /api/v1/settings/health`): reads the facts, and
//! `part14b_self_health_checks` judges them. A source that does not answer leaves its fact empty.

use super::part10_discovery_readiness::build_discovery_readiness_matrix;
use super::part13_self_observation::{line_words, now_ms, outbound_paths_now, SERVICES};
use super::part14b_self_health_checks::{
    assess, code_of, report, text, AiUse, Alerts, Channel, Database, ErrorKind, Facts, Job, Migrations, Monitoring, Scope, Service, Text, Work,
};
use super::part4_settings_diagnostics::diagnostics_payload;
use super::settings_json_response;
use crate::db::{cell_i64, cell_str, DbHandle};
use crate::domains::operations::mandatory_readiness_api::{console_summary, core_client, fetch_core_readiness, watch_of, CoreServiceTokens, Watch};
use crate::repos::operations::regular_jobs::fetch_regular_jobs;
use crate::repos::overview::subscription_scope_hash;
use crate::AppState;
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::get,
    Router,
};
use fdai_http_runtime::health_code::HealthCode;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

const CACHED_FOR: Duration = Duration::from_secs(30);
pub(super) const CORE_TIMEOUT: Duration = Duration::from_secs(8);
/// Areas of the operation log that call the AI model.
const AI_AREAS: &str = "(area LIKE 'chat%' OR area LIKE 'fdai-console%' OR area LIKE 'llm%' OR area LIKE 'pantheon%') \
     AND (message ILIKE '%openai%' OR message ILIKE '%model%' OR message ILIKE '%llm%')";

pub(super) fn router() -> Router<AppState> {
    Router::new().route("/api/v1/settings/health", get(api_health))
}

#[derive(Deserialize)]
struct HealthQuery {
    #[serde(default)]
    fresh: bool,
}

pub(super) fn owners_only() -> Response {
    settings_json_response(
        StatusCode::FORBIDDEN,
        json!({ "error": "owner_role_required", "message": "Only an owner can see the state of the whole installation." }),
    )
}

async fn api_health(State(state): State<AppState>, Query(query): Query<HealthQuery>, headers: HeaderMap) -> Response {
    if !crate::access_gate::private_data_viewer(&state, &headers).await.is_owner_role() {
        return owners_only();
    }
    settings_json_response(StatusCode::OK, health(&state, &headers, query.fresh).await)
}

/// The result is the same for every owner, so one check serves them all for a short time.
pub(super) async fn health(state: &AppState, headers: &HeaderMap, fresh: bool) -> Value {
    static CACHE: std::sync::OnceLock<crate::perf_http::SingleflightTtlCache<String, Value>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(|| crate::perf_http::SingleflightTtlCache::new(CACHED_FOR, 4));
    let key = format!("{}::{}", state.db.cache_scope_key(), state.operator_url);
    cache
        .get_or_try_load(key, fresh, || async { Ok::<_, Value>(report(&gather(state, headers).await)) })
        .await
        .unwrap_or_else(|value| value)
}

/// Writes the status code to the log of the container. An updater reads it there through Azure before it
/// asks the Release Hub for the list, so nothing new goes out from the Console itself. The line skips the
/// operation log of the Console, which already shows the health.
pub fn spawn_status_code_log(state: AppState) {
    const FIRST_AFTER: Duration = Duration::from_secs(120);
    const EVERY: Duration = Duration::from_secs(900);
    tokio::spawn(async move {
        tokio::time::sleep(FIRST_AFTER).await;
        loop {
            // Without a signed-in person some checks have no result. They count as unchecked, and this
            // result stays out of the cache that the owners read.
            let facts = gather(&state, &HeaderMap::new()).await;
            std::eprintln!("{}", status_line(&code_of(&facts, &assess(&facts))));
            tokio::time::sleep(EVERY).await;
        }
    });
}

/// `_fdai_status_code_in` in `scripts/deployment/azure/lib/az-common.sh` looks for this text.
fn status_line(code: &HealthCode) -> String {
    format!("FDAI_STATUS_CODE={}", code.text())
}

/// The installed version, written into the image when the release is published. Empty when the image states none.
pub fn product_version() -> String {
    stated_version(&std::env::var("FDAI_PRODUCT_VERSION").unwrap_or_default())
}

/// `0.0.0` stands for a build outside a release. It is no version, so it is shown as not recorded.
pub(super) fn stated_version(raw: &str) -> String {
    let version = raw.trim().trim_start_matches('v');
    if version.split(['-', '+']).next() == Some("0.0.0") { String::new() } else { version.to_string() }
}

async fn gather(state: &AppState, headers: &HeaderMap) -> Facts {
    let db = &state.db;
    let now = now_ms() / 1_000;
    let (payload, database, scopes, jobs, permissions, monitoring, ai, alerts, outside, migrations, work, errors, backup) = tokio::join!(
        diagnostics_payload(state, headers),
        database(db),
        scopes(db),
        jobs(db, now),
        permissions(db),
        monitoring(state, headers),
        ai_use(db),
        alerts(db),
        outbound_paths_now(state),
        migrations(db),
        work(db),
        errors(db),
        super::part14e_own_backup::read(db),
    );
    let (errors, starts) = errors.unzip();
    let (scopes, scope_interval) = scopes.map_or((None, 0), |(scopes, interval)| (Some(scopes), interval));
    let services = payload.as_ref().and_then(|p| p["services"].as_array()).into_iter().flatten().map(|s| service(s, starts.as_ref())).collect();
    let ai_address = outside["items"].as_array().into_iter().flatten().any(|p| p["id"] == "ai-model");
    let ai = ai.map(|ai| AiUse { configured: ai_address, ..ai });
    Facts { now, version: product_version(), services, database, scopes, scope_interval, jobs, permissions, monitoring, ai, alerts, outside: blocked(&outside), migrations, work, errors, backup }
}

async fn rows(db: &DbHandle, sql: &str) -> Option<Vec<Vec<Option<String>>>> {
    db.query_single_readonly(sql).await.ok().map(|result| result.rows)
}

fn number(row: &[Option<String>], index: usize) -> u64 {
    cell_i64(row, index).and_then(|n| u64::try_from(n).ok()).unwrap_or(0)
}

fn service(found: &Value, starts: Option<&HashMap<String, u64>>) -> Service {
    let id = found["service"].as_str().unwrap_or_default().to_string();
    let name = match id.as_str() {
        "fdai-operator-service" => text("운영 API", "Operator API"),
        "fdai-core-control-plane" => text("핵심 제어 서비스", "Core control plane"),
        "fdai-document-ingestion-api" => text("문서 접수 API", "Document intake API"),
        "fdai-document-processing-worker" => text("문서 처리", "Document processing"),
        "fdai-isolated-executor" => text("격리 실행기", "Isolated executor"),
        "fdai-system-knowledge-service" => text("시스템 지식 서비스", "System knowledge service"),
        other => text(other, other),
    };
    Service {
        name,
        expected: found["expected"] == true,
        answers: found["status"] == "healthy",
        latency_ms: found["latency_ms"].as_u64(),
        starts: starts.and_then(|s| s.get(id.trim_start_matches("fdai-"))).copied().unwrap_or(0),
        id,
    }
}

async fn database(db: &DbHandle) -> Option<Database> {
    let asked = Instant::now();
    rows(db, "SELECT 1").await?;
    let answer_ms = u64::try_from(asked.elapsed().as_millis()).unwrap_or(u64::MAX);
    // `read_only` counts only the setting of the server: this connection is read-only by itself.
    let facts_sql = "SELECT pg_database_size(current_database())::text, \
         (SELECT count(*) FROM pg_stat_activity)::text, current_setting('max_connections'), \
         (SELECT count(*) FROM pg_settings WHERE name = 'default_transaction_read_only' AND setting = 'on' \
            AND source NOT IN ('client', 'session', 'user', 'database', 'database user'))::text, \
         (SELECT COALESCE(max(EXTRACT(EPOCH FROM now() - query_start)), 0)::bigint FROM pg_stat_activity \
            WHERE state = 'active' AND backend_type = 'client backend' AND pid <> pg_backend_pid() \
              AND query NOT ILIKE 'START_REPLICATION%')::text, \
         (SELECT count(*) FROM pg_stat_activity WHERE wait_event_type = 'Lock' AND query_start < now() - INTERVAL '30 seconds')::text";
    let tables_sql = "SELECT c.relname, pg_total_relation_size(c.oid)::text FROM pg_class c \
         JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = 'public' AND c.relkind = 'r' \
         ORDER BY pg_total_relation_size(c.oid) DESC LIMIT 5";
    let sizes_sql = format!("SELECT value::text FROM state_kv WHERE key = '{}'", crate::db_size_history::KEY);
    let (facts, tables, sizes) = tokio::join!(rows(db, facts_sql), rows(db, tables_sql), rows(db, &sizes_sql));
    let facts = facts.unwrap_or_default();
    let row = facts.first().map(Vec::as_slice).unwrap_or_default();
    Some(Database {
        answer_ms,
        size: number(row, 0),
        connections: number(row, 1),
        max_connections: number(row, 2),
        read_only: number(row, 3) > 0,
        longest_query_secs: number(row, 4),
        waiting_for_lock: number(row, 5),
        tables: tables.unwrap_or_default().iter().map(|r| (cell_str(r, 0), number(r, 1))).collect(),
        sizes: sizes.unwrap_or_default().first().and_then(|r| serde_json::from_str(&cell_str(r, 0)).ok()).unwrap_or_default(),
    })
}

pub(super) async fn scopes(db: &DbHandle) -> Option<(Vec<Scope>, u64)> {
    let read_sql = "SELECT s.key, (s.value::bigint / 1000)::text, COALESCE(k.value->>'interval_secs', '60') FROM state_kv k, \
         jsonb_each_text(k.value->'scopes_read') s WHERE k.key = 'inventory-observer:latest-status'";
    let (read, saved, names) = tokio::join!(
        rows(db, read_sql),
        rows(db, crate::db::EFFECTIVE_AZURE_SCOPE_SELECT),
        crate::repos::overview::fetch_subscription_names(db),
    );
    let read = read?;
    let interval = read.first().map_or(60, |row| number(row, 2));
    let times: HashMap<String, u64> = read.iter().map(|row| (cell_str(row, 0), number(row, 1))).collect();
    let mut wanted: Vec<String> = crate::repos::governance::cross_subscription_graph::parse_saved_scope_sub_uuids(
        &saved?.first().map(|row| cell_str(row, 0)).unwrap_or_default(),
    )
    .iter()
    .map(|id| subscription_scope_hash(id))
    .collect();
    wanted.sort_unstable();
    wanted.dedup();
    let name_of = |scope: &str| {
        let known = names["subscriptions"].as_array().into_iter().flatten().find(|s| s["scope"] == scope);
        ["name", "id", "scope"].iter().filter_map(|key| known?[*key].as_str()).find(|n| !n.is_empty()).unwrap_or(scope).to_string()
    };
    Some((wanted.iter().map(|scope| Scope { name: name_of(scope), read_at: times.get(scope).copied() }).collect(), interval))
}

async fn jobs(db: &DbHandle, now: u64) -> Option<Vec<Job>> {
    let root = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    let ((found, _), lists) = tokio::join!(fetch_regular_jobs(db), crate::repos::governance::load_live_cve_sync_history(db, &root));
    let list = lists.first().map(|run| list_job(run, now));
    Some(found.as_array()?.iter().map(|job| job_of(job, now)).chain(list).collect())
}

/// The vulnerability list is received by a job of its own record, and the screen of the regular jobs
/// counts it too. It has no fixed interval, so it can fail but not be late.
fn list_job(run: &Value, now: u64) -> Job {
    let mut job = job_of(&json!({"id": "cve-feed-sync", "last_run": run["completed_at"]}), now);
    job.failed = !matches!(run["status"].as_str(), Some("synced" | "partial"));
    job
}

fn job_of(job: &Value, now: u64) -> Job {
    let last_run = job["last_run"].as_str().and_then(crate::repos::operations::parse_utc_iso_epoch_secs).and_then(|at| u64::try_from(at).ok());
    Job {
        id: job["id"].as_str().unwrap_or_default().to_string(),
        interval: job["interval_seconds"].as_u64().unwrap_or(0),
        last_run: last_run.map(|at| at.min(now)),
        failed: matches!(job["status"].as_str(), Some("failed" | "error" | "unreachable")),
    }
}

/// Areas whose collection fails. An area that nobody switched on is no missing permission.
async fn permissions(db: &DbHandle) -> Option<(Vec<Text>, bool)> {
    let found = rows(db, "SELECT key, value::text FROM state_kv WHERE key LIKE 'observation-campaign:source:%'").await?;
    let entries: BTreeMap<String, Value> =
        found.iter().filter_map(|row| Some((cell_str(row, 0), serde_json::from_str(&cell_str(row, 1)).ok()?))).collect();
    let matrix = build_discovery_readiness_matrix(&entries, &[], 0);
    let missing: Vec<&Value> = matrix["domains"].as_array().into_iter().flatten().filter(|d| d["status"] == "degraded").collect();
    let names = missing.iter().map(|d| text(d["labelKo"].as_str().unwrap_or_default(), d["label"].as_str().unwrap_or_default())).collect();
    Some((names, missing.iter().any(|d| d["domain"] == "inventory")))
}

async fn monitoring(state: &AppState, headers: &HeaderMap) -> Option<Monitoring> {
    let core = core_client(&state.operator_url)?;
    let tokens = CoreServiceTokens::from_env();
    let asked = fetch_core_readiness(core, super::extract_auth(headers), &tokens);
    let found = tokio::time::timeout(CORE_TIMEOUT, asked).await.ok()?.ok()?;
    Some(monitoring_of(&found))
}

/// What waits for its first check or is switched off on purpose is no fault. A control with an empty
/// setting still detects, so it is none either.
fn monitoring_of(found: &Value) -> Monitoring {
    let controls = found["controls"].as_array().map(Vec::as_slice).unwrap_or_default();
    let stopped: Vec<&str> = controls
        .iter()
        .filter(|c| c["operational_state"] != "disabled_by_policy" && watch_of(found, c) == Watch::Gap)
        .filter_map(|c| c["control_id"].as_str())
        .collect();
    let causes = console_summary(found)["causes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|cause| {
            let affected = cause["gaps"].as_array()?.iter().filter(|id| id.as_str().is_some_and(|id| stopped.contains(&id))).count();
            let title = text(cause["title_ko"].as_str()?, cause["title_en"].as_str()?);
            (affected > 0).then_some((title, u64::try_from(affected).unwrap_or(u64::MAX)))
        })
        .collect();
    let count = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    Monitoring { total: count(controls.len()), without_data: count(stopped.len()), causes }
}

async fn ai_use(db: &DbHandle) -> Option<AiUse> {
    let failures = format!(
        "SELECT COALESCE(sum(times), 0)::text FROM service_log \
         WHERE logged_at > NOW() - INTERVAL '24 hours' AND level = 'error' AND {AI_AREAS}"
    );
    let calls = "SELECT COALESCE(EXTRACT(EPOCH FROM max(occurred_at))::bigint, 0)::text, \
         count(*) FILTER (WHERE occurred_at > NOW() - INTERVAL '24 hours')::text FROM llm_invocation";
    let (calls, failures) = tokio::join!(rows(db, calls), rows(db, &failures));
    let calls = calls?;
    let row = calls.first()?;
    let last = number(row, 0);
    Some(AiUse {
        configured: false,
        last_use: (last > 0).then_some(last),
        calls: number(row, 1),
        failures: failures.unwrap_or_default().first().map_or(0, |row| number(row, 0)),
    })
}

async fn alerts(db: &DbHandle) -> Option<Alerts> {
    let channels_sql = "SELECT COALESCE(value->>'channel_kind', substr(key, 31)), COALESCE(value->>'mode', ''), \
         EXTRACT(EPOCH FROM updated_at)::bigint::text, COALESCE(value->>'reason', '') \
         FROM state_kv WHERE key LIKE 'runtime:alert-channel-breaker:%' ORDER BY key";
    let deliveries_sql = "SELECT count(*) FILTER (WHERE value->>'state' = 'failed')::text, \
         count(*) FILTER (WHERE value->>'state' IN ('delivered', 'sent', 'accepted'))::text \
         FROM state_kv WHERE key LIKE 'runtime:alert-delivery:%' AND updated_at > NOW() - INTERVAL '24 hours'";
    let (channels, deliveries) = tokio::join!(rows(db, channels_sql), rows(db, deliveries_sql));
    let deliveries = deliveries?;
    let row = deliveries.first()?;
    let channels = channels?
        .iter()
        .map(|r| Channel { kind: cell_str(r, 0), stopped: cell_str(r, 1) == "open", since: Some(number(r, 2)), reason: cell_str(r, 3) })
        .collect();
    Some(Alerts { channels, failed: number(row, 0), sent: number(row, 1) })
}

/// `None` when no address has a recent result.
fn blocked(paths: &Value) -> Option<(Vec<(Text, String, Text)>, usize)> {
    let known: Vec<&Value> = paths["items"].as_array()?.iter().filter(|p| p["state"] != "unknown").collect();
    let words = |v: &Value| text(v["ko"].as_str().unwrap_or_default(), v["en"].as_str().unwrap_or_default());
    let blocked = known
        .iter()
        .filter(|p| p["state"] == "blocked")
        .map(|p| (words(&p["name"]), format!("{}:{}", p["host"].as_str().unwrap_or_default(), p["port"]), words(&p["effect"])))
        .collect();
    (!known.is_empty()).then_some((blocked, known.len()))
}

/// The images carry the list of their database changes, and the installer keeps what it applied.
async fn migrations(db: &DbHandle) -> Option<Migrations> {
    let root = std::env::var("FDAI_REPO_ROOT").unwrap_or_else(|_| String::from("."));
    let raw = tokio::fs::read(std::path::Path::new(&root).join("migrations/0000_execution_order.json")).await.ok()?;
    let order: Value = serde_json::from_slice(&raw).ok()?;
    let expected: Vec<&str> = order["files"].as_array()?.iter().filter_map(Value::as_str).collect();
    let has_record = rows(db, "SELECT (to_regclass('public.fdai_schema_migrations') IS NOT NULL)::text").await?;
    if has_record.first().is_some_and(|row| cell_str(row, 0) == "false") {
        return Some(Migrations { no_record: true, ..Migrations::default() });
    }
    let applied: std::collections::HashSet<String> =
        rows(db, "SELECT name FROM public.fdai_schema_migrations").await?.iter().map(|row| cell_str(row, 0)).collect();
    Some(Migrations {
        no_record: false,
        expected: u64::try_from(expected.len()).unwrap_or(u64::MAX),
        missing: expected.iter().filter(|name| !applied.contains(**name)).map(|name| (*name).to_string()).collect(),
    })
}

async fn work(db: &DbHandle) -> Option<Work> {
    let found = rows(
        db,
        "SELECT count(*) FILTER (WHERE state = 'pending' AND next_attempt_at < NOW() - INTERVAL '10 minutes')::text, \
         count(*) FILTER (WHERE state = 'dead')::text FROM agent_event_delivery WHERE state <> 'done'",
    )
    .await?;
    found.first().map(|row| Work { waiting: number(row, 0), set_aside: number(row, 1) })
}

/// Kinds of errors of the last day, and how often each service started in the last hour.
async fn errors(db: &DbHandle) -> Option<(Vec<ErrorKind>, HashMap<String, u64>)> {
    // The duration of a request differs in every line, so it does not make it another kind.
    let errors_sql = "WITH moves AS MATERIALIZED (SELECT service, message, logged_at AS at FROM service_log \
             WHERE area = 'service' AND (message LIKE 'started%' OR message LIKE 'stopped%') AND logged_at > NOW() - INTERVAL '25 hours'), \
         lines AS (SELECT service, area, regexp_replace(message, ' ms=[0-9]+$', '') AS message, times, logged_at, \
             EXISTS (SELECT 1 FROM moves WHERE at BETWEEN logged_at - INTERVAL '3 minutes' AND logged_at + INTERVAL '3 minutes') AS moving \
             FROM service_log WHERE level = 'error' AND logged_at > NOW() - INTERVAL '24 hours') \
         SELECT service, area, message, sum(times)::text, COALESCE(sum(times) FILTER (WHERE moving), 0)::text, \
             EXTRACT(EPOCH FROM min(logged_at))::bigint::text, EXTRACT(EPOCH FROM max(logged_at))::bigint::text, \
             count(DISTINCT date_trunc('hour', logged_at))::text, \
             COALESCE((SELECT EXTRACT(EPOCH FROM max(at))::bigint FROM moves WHERE moves.service = lines.service AND moves.message LIKE 'started%'), 0)::text \
         FROM lines GROUP BY 1, 2, 3 ORDER BY sum(times) DESC LIMIT 500";
    let starts_sql = "SELECT service, count(*)::text FROM service_log \
         WHERE area = 'service' AND message LIKE 'started%' AND logged_at > NOW() - INTERVAL '1 hour' GROUP BY 1";
    let (errors, starts) = tokio::join!(rows(db, errors_sql), rows(db, starts_sql));
    let starts = starts?.iter().map(|row| (cell_str(row, 0), number(row, 1))).collect();
    let mut kinds: Vec<ErrorKind> = Vec::new();
    for row in &errors? {
        let (area, message, times) = (cell_str(row, 1), cell_str(row, 2), number(row, 3));
        let id = cell_str(row, 0);
        let service = SERVICES.iter().find(|s| s.0 == id).map_or_else(|| text(&id, &id), |s| text(s.1, s.2));
        let title = line_words(&area, &message).map_or_else(|| text(&message, &message), |w| text(w.ko, w.en));
        match kinds.iter_mut().find(|k| k.service == service && k.title == title) {
            Some(kind) => {
                kind.times += times;
                kind.around_restart += number(row, 4);
                kind.first = kind.first.min(number(row, 5));
                kind.last = kind.last.max(number(row, 6));
                kind.hours = kind.hours.max(number(row, 7));
            }
            None => kinds.push(ErrorKind {
                service,
                title,
                times,
                crash: message.starts_with("panicked at"),
                around_restart: number(row, 4),
                first: number(row, 5),
                last: number(row, 6),
                hours: number(row, 7),
                started: number(row, 8),
            }),
        }
    }
    Some((kinds, starts))
}
