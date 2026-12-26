//! Pure-Rust Observation Campaign Extended Collectors (`Heimdall`, `Njord`, `Vidar`).
//!
//! Closes the 6 previously unimplemented required observation-campaign domains from
//! `config/observation-sources.yaml` (`resource-health`, `service-health`, `cost`, `recovery`,
//! `network-config`, `guest-logs`) plus background `pg-direct-access` health sweeps:
//! - Strictly read-only (`execution_authority = false`).
//! - Persists live status to `state_kv` (`observation-campaign:source:<id>`) with real `observed_at`.
//! - Persists numerical signals into `azure_telemetry_series` and cost signals into `cost_observation`.
//! - Never fabricates `"healthy"` or `"fresh"` when credentials or upstream APIs are unavailable.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::azure_log_observer_telemetry::{
    parse_all_configured_subscriptions, persist_telemetry_series_point,
};
use crate::observation_campaign_service_health::{
    latest_by_tracking_id, parse_service_health_event, EventStatus, ServiceHealthRead,
};
use fdai_http_runtime::axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Router,
};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, header, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};

use fdai_http_runtime::serde::Serialize;
use fdai_http_runtime::serde_json::{self, json, Value};
use fdai_http_runtime::{format_utc_rfc3339_now, KeylessAzureAdapter};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

const ARM_BASE_URL: &str = "https://management.azure.com";
const ARM_SCOPE: &str = "https://management.azure.com/";
const DEFAULT_CAMPAIGN_INTERVAL_SECS: u64 = 300;
const MIN_CAMPAIGN_INTERVAL_SECS: u64 = 60;
const HTTP_TIMEOUT_SECS: u64 = 45;
const MAX_HTTP_BODY_BYTES: usize = 16 * 1024 * 1024;
const MAX_ARM_HTTP_ATTEMPTS: usize = 3;
const DEFAULT_COST_MIN_REFRESH_SECS: u64 = 1_800;
const MAX_CAMPAIGN_SUBSCRIPTIONS: usize = 256;
const CAMPAIGN_PROBE_CONCURRENCY: usize = 8;

#[derive(Clone, Debug, Serialize, Default)]
pub struct DomainCollectorOutcome {
    pub source_id: String,
    pub domain: String,
    pub owner_agent: String,
    pub status: String,
    pub coverage: String,
    pub freshness: String,
    pub items_observed: u64,
    pub degraded_items: u64,
    pub duration_ms: u64,
    pub observed_at: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct ExtendedCollectorsSnapshot {
    pub enabled: bool,
    pub running: bool,
    pub execution_authority: bool,
    pub interval_secs: u64,
    pub subscriptions_configured: usize,
    pub last_synced_at: Option<String>,
    pub total_cycles: u64,
    pub domains: Vec<DomainCollectorOutcome>,
}

#[derive(Clone)]
pub struct ObservationCampaignCollectorsState {
    enabled: bool,
    database_url: Option<String>,
    subscriptions: Vec<String>,
    interval_secs: u64,
    service_health_signals: bool,
    in_flight: Arc<AtomicBool>,
    snapshot: Arc<RwLock<ExtendedCollectorsSnapshot>>,
}

struct FlagResetGuard<'a>(&'a AtomicBool);
impl Drop for FlagResetGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl ObservationCampaignCollectorsState {
    #[must_use]
    pub fn from_env() -> Self {
        let enabled = fdai_contracts::runtime_settings::var("FDAI_EXTENDED_OBSERVERS_ENABLED")
            .ok()
            .map(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no"))
            .unwrap_or(true);
        let database_url = std::env::var("FDAI_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("FDAI_STATE_STORE_DSN").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let subscriptions = parse_all_configured_subscriptions();
        let interval_secs = fdai_contracts::runtime_settings::var("FDAI_EXTENDED_OBSERVERS_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_CAMPAIGN_INTERVAL_SECS)
            .max(MIN_CAMPAIGN_INTERVAL_SECS);
        let snap = ExtendedCollectorsSnapshot {
            enabled: enabled && database_url.is_some(),
            running: false,
            execution_authority: false,
            interval_secs,
            subscriptions_configured: subscriptions.len(),
            last_synced_at: None,
            total_cycles: 0,
            domains: Vec::new(),
        };
        Self {
            enabled,
            database_url,
            subscriptions,
            interval_secs,
            service_health_signals: crate::service_health_report_signals::signals_enabled(
                std::env::var(crate::service_health_report_signals::ENABLE_ENV)
                    .ok()
                    .as_deref(),
            ),
            in_flight: Arc::new(AtomicBool::new(false)),
            snapshot: Arc::new(RwLock::new(snap)),
        }
    }

    pub fn spawn_background_loop(&self) {
        if !self.enabled
            || self.database_url.is_none()
            || tokio::runtime::Handle::try_current().is_err()
        {
            return;
        }
        let state = self.clone();
        let interval = Duration::from_secs(self.interval_secs);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(12)).await;
            let _ = state.run_cycle_once().await;
            let mut ticker = tokio::time::interval(interval);
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let _ = state.run_cycle_once().await;
            }
        });
    }

    pub async fn run_cycle_once(&self) -> ExtendedCollectorsSnapshot {
        if self
            .in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return self.snapshot.read().await.clone();
        }
        let _guard = FlagResetGuard(&self.in_flight);
        {
            let mut s = self.snapshot.write().await;
            s.running = true;
        }

        let Some(dsn) = self.database_url.as_deref() else {
            let mut s = self.snapshot.write().await;
            s.running = false;
            return s.clone();
        };
        let now_iso = format_utc_rfc3339_now();
        let token_res = acquire_arm_token().await;
        let effective_subs = load_effective_subscriptions(dsn, &self.subscriptions).await;
        let rg_allow_map =
            crate::azure_log_observer_telemetry::load_saved_scope_rg_map_from_pg(dsn).await;
        let primary_sub = effective_subs.first().cloned();
        let subs_slice: Vec<String> = effective_subs
            .into_iter()
            .take(MAX_CAMPAIGN_SUBSCRIPTIONS)
            .collect();
        let cost_min_refresh_secs = fdai_contracts::runtime_settings::var("FDAI_COST_PROBE_MIN_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_COST_MIN_REFRESH_SECS)
            .clamp(300, 14_400);
        let cached_cost = load_fresh_cost_outcome_if_within_cooldown(dsn, cost_min_refresh_secs).await;
        let cost_reused_from_cooldown = cached_cost.is_some();

        let ((rh, rh_degraded_rids), (sh, sh_reads), (cost, cost_rows), rec, net, guest) = tokio::join!(
            probe_resource_health_multi(&subs_slice, &rg_allow_map, token_res.as_deref().ok(), &now_iso),
            probe_service_health_multi(&subs_slice, token_res.as_deref().ok(), &now_iso),
            async {
                if let Some(existing) = cached_cost {
                    (existing, Vec::new())
                } else {
                    probe_cost_management_multi(&subs_slice, &rg_allow_map, token_res.as_deref().ok(), &now_iso).await
                }
            },
            probe_recovery_vaults_multi(&subs_slice, &rg_allow_map, token_res.as_deref().ok(), &now_iso),
            probe_network_config_from_pg(dsn, &now_iso),
            probe_guest_logs_from_pg(dsn, &now_iso),
        );

        let mut outcomes = vec![rh, sh, cost, rec, net, guest];
        let scope = primary_sub
            .as_deref()
            .map(|s| format!("scope-{}", &sha256_hex(s.as_bytes())[..16]))
            .unwrap_or_else(|| String::from("scope-local"));
        let alert_signals =
            build_admin_alerts_from_campaign_outcomes(&outcomes, &scope, subs_slice.len());
        if !alert_signals.is_empty() {
            let _ = crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(
                &alert_signals,
            );
        }
        let mut service_health_tracked = false;
        if let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) {
            if let Ok(mut client) = PgWireClient::connect(&pg_cfg).await {
                service_health_tracked = true;
                // Runs before the source rows are written so that a write failure degrades them.
                for read in &sh_reads {
                    if let Err(reason) =
                        crate::observation_campaign_service_health::apply_service_health_read(
                            &mut client,
                            read,
                            &now_iso,
                        )
                        .await
                    {
                        eprintln!("[observation-campaign] source=service-health reason={reason}");
                        mark_service_health_degraded(&mut outcomes, &reason);
                    }
                }
                // A separate pass: every scope's alerts are handled before any signal write.
                if self.service_health_signals {
                    for read in &sh_reads {
                        if let Err(reason) =
                            crate::service_health_report_signals::record_service_health_signals(
                                &mut client,
                                read,
                                &now_iso,
                            )
                            .await
                        {
                            eprintln!("[observation-campaign] source=service-health reason={reason}");
                            mark_service_health_degraded(&mut outcomes, &reason);
                        }
                    }
                }
                for oc in &outcomes {
                    // When Cost Management was served from its verified cooldown window, preserve
                    // the authentic `state_kv` row & `updated_at` timestamp instead of re-stamping it.
                    if cost_reused_from_cooldown && oc.source_id == "cost" {
                        continue;
                    }
                    let kv_key = format!("observation-campaign:source:{}", oc.source_id);
                    let kv_val = json!({
                        "source_id": oc.source_id,
                        "domain": oc.domain,
                        "owner_agent": oc.owner_agent,
                        "status": oc.status,
                        "coverage": oc.coverage,
                        "freshness": oc.freshness,
                        "items_observed": oc.items_observed,
                        "degraded_items": oc.degraded_items,
                        "duration_ms": oc.duration_ms,
                        "observed_at": oc.observed_at,
                        "error": oc.error,
                        "reason_codes": oc.error.as_ref().map(|_| vec!["collector_degraded"]).unwrap_or_default(),
                    });
                    let _ = upsert_kv(&mut client, &kv_key, &kv_val).await;
                    if should_persist_campaign_telemetry(oc) {
                        persist_telemetry_series_point(
                            &mut client,
                            &scope,
                            &format!("{scope}/observation/{}", oc.source_id),
                            &format!("observability.{}", oc.domain),
                            &format!("domain_{}_degraded_count", oc.source_id),
                            &now_iso,
                            oc.degraded_items as f64,
                            if oc.degraded_items > 0 { "warning" } else { "ok" },
                            None,
                        )
                        .await;
                    }
                }
                for (sub_s, arm_id, avail_state) in rh_degraded_rids.iter().take(64) {
                    let sub_scope = format!("scope-{}", &sha256_hex(sub_s.as_bytes())[..16]);
                    let neutral = crate::azure_inventory_observer::to_neutral_id(arm_id);
                    let eff_rid = if neutral.is_empty() {
                        format!("{sub_scope}/resource-health/{}", &sha256_hex(arm_id.as_bytes())[..12])
                    } else {
                        neutral
                    };
                    let is_unavail = avail_state.eq_ignore_ascii_case("Unavailable");
                    persist_telemetry_series_point(
                        &mut client,
                        &sub_scope,
                        &eff_rid,
                        "observability.resource-health",
                        "resource_health_availability",
                        &now_iso,
                        if is_unavail { 0.0 } else { 50.0 },
                        if is_unavail { "critical" } else { "warning" },
                        None,
                    )
                    .await;
                    if is_unavail {
                        let _ = crate::operational_alert_dispatcher::dispatch_operational_alert(
                            Some(&mut client),
                            crate::operational_alert_dispatcher::OperationalAlertEvent {
                                source: String::from("observation_campaign_collectors"),
                                alert_kind: String::from("resource_health_unavailable"),
                                severity: crate::operational_alert_dispatcher::AlertSeverity::High,
                                subscription_id: sub_scope,
                                resource_id: eff_rid,
                                title: format!("Azure ResourceHealth Unavailable ({avail_state})"),
                                summary: format!("Resource reported {avail_state} from Microsoft.ResourceHealth"),
                                recommended_guard: Some(String::from("azure_health_probe_and_availability_alert")),
                                evidence_digest: format!("rh:{}", &sha256_hex(arm_id.as_bytes())[..16]),
                                observed_at: now_iso.clone(),
                            },
                        )
                        .await;
                    }
                }
                for row in cost_rows.iter().take(64) {
                    let sub_scope = format!("scope-{}", &sha256_hex(row.subscription_id.as_bytes())[..16]);
                    let neutral_rid = if !row.resource_arm_id.is_empty() {
                        crate::azure_inventory_observer::to_neutral_id(&row.resource_arm_id)
                    } else {
                        String::new()
                    };
                    let eff_rid = if !neutral_rid.is_empty() {
                        neutral_rid.clone()
                    } else {
                        format!("{sub_scope}/cost/daily-actual")
                    };
                    let concept = if !neutral_rid.is_empty() {
                        "cost_resource_daily_usd"
                    } else {
                        "cost_daily_actual_usd"
                    };
                    persist_telemetry_series_point(
                        &mut client,
                        &sub_scope,
                        &eff_rid,
                        "finops.cost",
                        concept,
                        &now_iso,
                        row.cost_usd,
                        "ok",
                        None,
                    )
                    .await;
                    // 7-day baseline cost spike anomaly detection (+50% and >= $25 delta)
                    if neutral_rid.is_empty() && row.cost_usd >= 25.0 {
                        let sc_q = pg_quote_literal(&sub_scope);
                        let avg_sql = format!(
                            "SELECT AVG(value)::text FROM azure_telemetry_series \
                             WHERE subscription_id = {sc_q} \
                               AND metric_or_change_concept = 'cost_daily_actual_usd' \
                               AND valid_at >= NOW() - INTERVAL '7 days' \
                               AND valid_at < NOW() - INTERVAL '1 hour'"
                        );
                        if let Ok(aqr) = client.simple_query(&avg_sql).await {
                            if let Some(avg_7d) = aqr.rows.first()
                                .and_then(|r| r.first())
                                .and_then(|c| c.as_deref())
                                .and_then(|s| s.parse::<f64>().ok())
                                .filter(|v| v.is_finite() && *v > 0.0)
                            {
                                if row.cost_usd >= avg_7d * 1.50 && (row.cost_usd - avg_7d) >= 25.0 {
                                    let ratio = row.cost_usd / avg_7d;
                                    persist_telemetry_series_point(
                                        &mut client,
                                        &sub_scope,
                                        &eff_rid,
                                        "finops.cost",
                                        "cost_anomaly_spike",
                                        &now_iso,
                                        ratio,
                                        "warning",
                                        None,
                                    )
                                    .await;
                                    let _ = crate::operational_alert_dispatcher::dispatch_operational_alert(
                                        Some(&mut client),
                                        crate::operational_alert_dispatcher::OperationalAlertEvent {
                                            source: String::from("observation_campaign_collectors"),
                                            alert_kind: String::from("cost_anomaly_spike"),
                                            severity: crate::operational_alert_dispatcher::AlertSeverity::High,
                                            subscription_id: sub_scope.clone(),
                                            resource_id: eff_rid.clone(),
                                            title: format!("Daily Azure Cost Spike ({ratio:.2}x 7d baseline)"),
                                            summary: format!(
                                                "Observed daily cost ${:.2} vs 7d average ${:.2} (+${:.2})",
                                                row.cost_usd, avg_7d, row.cost_usd - avg_7d
                                            ),
                                            recommended_guard: Some(String::from("azure_budget_anomaly_alert")),
                                            evidence_digest: format!("cost-spike:{}:{:.2}", sub_scope, row.cost_usd),
                                            observed_at: now_iso.clone(),
                                        },
                                    )
                                    .await;
                                }
                            }
                        }
                    }
                    if !neutral_rid.is_empty() {
                        let obs_id = format!(
                            "cost-obs:{}:{}",
                            &sha256_hex(neutral_rid.as_bytes())[..12],
                            now_iso.get(..10).unwrap_or("daily")
                        );
                        let day = now_iso.get(..10).unwrap_or("1970-01-01");
                        let cprops = json!({
                            "id": obs_id,
                            "name": format!("Daily Cost ({})", row.service_name),
                            "target_ref": neutral_rid,
                            "metric": "daily_cost",
                            "value": row.cost_usd,
                            "currency": "USD",
                            "period_start": format!("{day}T00:00:00Z"),
                            "period_end": now_iso,
                            "evidence_ref": obs_id,
                            "source_revision": now_iso,
                            "source_authority_ref": "azure.cost-management",
                            "complete": false,
                            "synthetic": false,
                            "service_name": row.service_name,
                            "cost_usd": row.cost_usd,
                            "target_resource_id": neutral_rid,
                            "observed_at": now_iso,
                            "source": "fdai.delivery.observation_campaign_collectors",
                        });
                        let oid_q = pg_quote_literal(&obs_id);
                        let cprops_q = pg_quote_literal(&cprops.to_string());
                        let rid_q = pg_quote_literal(&neutral_rid);
                        let cost_ont_sql = format!(
                            "INSERT INTO ontology_resource (id, object_type, properties, created_at, updated_at) \
                             SELECT {oid_q}, 'CostObservation', {cprops_q}::jsonb, NOW(), NOW() \
                             WHERE EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = {rid_q}) \
                             ON CONFLICT (id) DO UPDATE SET properties = EXCLUDED.properties, updated_at = NOW(); \
                             INSERT INTO ontology_link (link_type, from_id, to_id, properties) \
                             SELECT 'cost_observation_targets_resource', {oid_q}, r.id, '{{}}'::jsonb \
                             FROM ontology_resource r WHERE r.id = {rid_q} \
                               AND EXISTS (SELECT 1 FROM ontology_resource c WHERE c.id = {oid_q}) \
                             ON CONFLICT (from_id, link_type, to_id) DO NOTHING;"
                        );
                        if let Err(err) = client.simple_query(&cost_ont_sql).await {
                            eprintln!("[observation-campaign] cost observation not stored: {err}");
                        }
                        let co_sql = build_cost_observation_insert_sql(
                            &sub_scope,
                            &neutral_rid,
                            &row.service_name,
                            row.cost_usd,
                            &now_iso,
                        );
                        let _ = client.simple_query(&co_sql).await;
                    }
                }
                let _ = client.terminate().await;
            }
        }
        if !service_health_tracked && !sh_reads.is_empty() {
            mark_service_health_degraded(&mut outcomes, "state_store_unavailable");
        }

        let mut s = self.snapshot.write().await;
        s.running = false;
        s.last_synced_at = Some(now_iso);
        s.total_cycles = s.total_cycles.saturating_add(1);
        s.domains = outcomes;
        s.clone()
    }
}

pub fn build_extended_collectors_routes(state: ObservationCampaignCollectorsState) -> Router {
    Router::new()
        .route(
            "/internal/observation-campaign/collectors/status",
            get(|State(st): State<ObservationCampaignCollectorsState>| async move {
                let snap = st.snapshot.read().await.clone();
                fdai_http_runtime::json_no_store(StatusCode::OK, json!(snap))
            }),
        )
        .route(
            "/internal/observation-campaign/collectors/sync",
            post(
                |State(st): State<ObservationCampaignCollectorsState>,
                 headers: fdai_http_runtime::axum::http::HeaderMap| async move {
                    if let Err(resp) =
                        crate::effect_observation_gateway::require_internal_control_operator(
                            &headers,
                        )
                        .await
                    {
                        return resp;
                    }
                    let snap = st.run_cycle_once().await;
                    fdai_http_runtime::json_no_store(StatusCode::OK, json!(snap))
                },
            ),
        )
        .layer(fdai_http_runtime::axum::extract::DefaultBodyLimit::max(64 * 1024))
        .with_state(state)
}

async fn acquire_arm_token() -> Result<String, String> {
    let adapter = KeylessAzureAdapter::try_new(None).map_err(String::from)?;
    let imds_override = std::env::var("FDAI_AZURE_IMDS_ENDPOINT").ok();
    adapter
        .acquire_bearer_token(ARM_SCOPE, imds_override.as_deref())
        .await
}

async fn load_effective_subscriptions(dsn: &str, env_subs: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    if let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) {
        if let Ok(qr) = PgWireClient::query_once(
            &pg_cfg,
            "SELECT value::text FROM state_kv WHERE key = 'settings:onboarding:azure-scope:v1' LIMIT 1",
        )
        .await
        {
            if let Some(raw) = qr.rows.first().and_then(|r| r.first()).and_then(|v| v.as_deref()) {
                for sub in crate::azure_inventory_observer::parse_saved_azure_scope_subscription_ids(raw) {
                    let key = sub.to_ascii_lowercase();
                    if seen.insert(key) {
                        out.push(sub);
                    }
                }
            }
        }
    }
    for sub in env_subs {
        let trimmed = sub.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_ascii_lowercase()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

async fn load_fresh_cost_outcome_if_within_cooldown(
    dsn: &str,
    min_refresh_secs: u64,
) -> Option<DomainCollectorOutcome> {
    let pg_cfg = PgConnectionConfig::from_dsn(dsn).ok()?;
    let qr = PgWireClient::query_once(
        &pg_cfg,
        "SELECT value::text, GREATEST(0, EXTRACT(EPOCH FROM (NOW() - updated_at))::bigint) \
         FROM state_kv WHERE key = 'observation-campaign:source:cost' LIMIT 1",
    )
    .await
    .ok()?;
    let row = qr.rows.first()?;
    let raw = row.first()?.as_deref()?;
    let age_secs = row
        .get(1)
        .and_then(|c| c.as_deref())
        .and_then(|s| s.parse::<u64>().ok())?;
    if age_secs >= min_refresh_secs {
        return None;
    }
    let val: Value = serde_json::from_str(raw).ok()?;
    let status = val.get("status").and_then(Value::as_str)?;
    let has_err = val.get("error").is_some_and(|e| !e.is_null());
    if !status.eq_ignore_ascii_case("healthy") || has_err {
        return None;
    }
    Some(DomainCollectorOutcome {
        source_id: String::from("cost"),
        domain: String::from("cost"),
        owner_agent: String::from("Njord"),
        status: String::from("healthy"),
        coverage: val
            .get("coverage")
            .and_then(Value::as_str)
            .unwrap_or("ready")
            .to_string(),
        freshness: val
            .get("freshness")
            .and_then(Value::as_str)
            .unwrap_or("fresh")
            .to_string(),
        items_observed: val.get("items_observed").and_then(Value::as_u64).unwrap_or(0),
        degraded_items: val.get("degraded_items").and_then(Value::as_u64).unwrap_or(0),
        duration_ms: val.get("duration_ms").and_then(Value::as_u64).unwrap_or(0),
        observed_at: val
            .get("observed_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        error: None,
    })
}

/// Format UTC timestamp `days_ago` days prior to now as `YYYY-MM-DDT00:00:00Z` for Azure
/// Service Health `queryStartTime` filtering.
#[must_use]
fn utc_date_days_ago_iso(days_ago: u64) -> String {
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let target_secs = now_secs.saturating_sub(days_ago.saturating_mul(86_400));
    let z = (target_secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}T00:00:00Z")
}

async fn arm_request_json(
    method: Method,
    url: &str,
    token: &str,
    body: Option<String>,
) -> Result<Value, String> {
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_only()
        .enable_http1()
        .build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Full<Bytes>>(https);
    let mut last_err = String::from("arm request failed");
    for attempt in 0..MAX_ARM_HTTP_ATTEMPTS {
        let mut builder = Request::builder()
            .method(method.clone())
            .uri(url)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::ACCEPT, "application/json");
        let req_body = if let Some(ref b) = body {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Full::new(Bytes::from(b.clone()))
        } else {
            Full::new(Bytes::new())
        };
        let req = builder.body(req_body).map_err(|e| format!("request build: {e}"))?;
        let resp = match tokio::time::timeout(Duration::from_secs(HTTP_TIMEOUT_SECS), client.request(req)).await {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => {
                last_err = format!("arm transport error: {e}");
                if attempt + 1 < MAX_ARM_HTTP_ATTEMPTS {
                    tokio::time::sleep(Duration::from_secs(1u64 << attempt)).await;
                    continue;
                }
                return Err(last_err);
            }
            Err(_) => {
                last_err = String::from("arm request timeout");
                if attempt + 1 < MAX_ARM_HTTP_ATTEMPTS {
                    tokio::time::sleep(Duration::from_secs(1u64 << attempt)).await;
                    continue;
                }
                return Err(last_err);
            }
        };
        let status = resp.status().as_u16();
        let retry_after = resp
            .headers()
            .get(header::RETRY_AFTER)
            .or_else(|| resp.headers().get("x-ms-ratelimit-microsoft.costmanagement-entity-retry-after"))
            .or_else(|| resp.headers().get("x-ms-ratelimit-microsoft.costmanagement-clienttype-retry-after"))
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let limited = Limited::new(resp.into_body(), MAX_HTTP_BODY_BYTES);
        let bytes = limited
            .collect()
            .await
            .map_err(|e| format!("arm response read error: {e}"))?
            .to_bytes();
        if (200..300).contains(&status) {
            return serde_json::from_slice::<Value>(&bytes)
                .map_err(|e| format!("arm json parse error: {e}"));
        }
        last_err = format_arm_http_error(status, &bytes);
        if crate::azure_log_observer_telemetry::is_retryable_azure_status(status)
            && attempt + 1 < MAX_ARM_HTTP_ATTEMPTS
        {
            let delay = crate::azure_log_observer_telemetry::parse_retry_after_secs(
                retry_after.as_deref(),
                None,
                attempt,
            )
            .min(15);
            tokio::time::sleep(Duration::from_secs(delay)).await;
            continue;
        }
        return Err(last_err);
    }
    Err(last_err)
}

/// Formats a non-2xx Azure ARM HTTP error preserving structured `error.code` and a bounded,
/// sanitized message snippet (<=240 chars) so RBAC/RP/policy blocks remain actionable.
#[must_use]
pub fn format_arm_http_error(status: u16, body: &[u8]) -> String {
    let snippet = if let Ok(val) = serde_json::from_slice::<Value>(body) {
        let err_obj = val.get("error").unwrap_or(&val);
        let code = err_obj
            .get("code")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let msg = err_obj
            .get("message")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        match (code.is_empty(), msg.is_empty()) {
            (false, false) => format!("{code}: {msg}"),
            (false, true) => code.to_string(),
            (true, false) => msg.to_string(),
            (true, true) => String::new(),
        }
    } else {
        String::from_utf8_lossy(body).trim().to_string()
    };
    let clean: String = snippet
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(240)
        .collect();
    if clean.trim().is_empty() {
        format!("arm http status {status}")
    } else {
        format!("arm http status {status}: {}", clean.trim())
    }
}

#[must_use]
pub fn should_persist_campaign_telemetry(oc: &DomainCollectorOutcome) -> bool {
    oc.error.is_none()
        || oc.status == "partial_degraded"
        || oc.items_observed > 0
        || oc.degraded_items > 0
}

#[must_use]
pub fn build_admin_alerts_from_campaign_outcomes(
    outcomes: &[DomainCollectorOutcome],
    scope: &str,
    subscriptions_configured: usize,
) -> Vec<crate::realtime_admin_alert_bridge::AdminAlertSignal> {
    let mut alerts = Vec::new();
    for oc in outcomes {
        if oc.degraded_items == 0 {
            continue;
        }
        let (severity, recommended_action) = match oc.source_id.as_str() {
            "service-health" => (
                "critical",
                "inspect_azure_service_health_outage_and_prepare_failover",
            ),
            "resource-health" => (
                if oc.degraded_items >= 3 {
                    "critical"
                } else {
                    "high"
                },
                "inspect_unhealthy_azure_resources_and_mitigate_blast_radius",
            ),
            "recovery" => (
                if oc.degraded_items >= 5 {
                    "critical"
                } else {
                    "high"
                },
                "verify_recovery_vault_backup_jobs_and_restore_rpo_compliance",
            ),
            _ => continue,
        };
        alerts.push(crate::realtime_admin_alert_bridge::AdminAlertSignal {
            dedup_key: format!("campaign:{}:{}:{}", oc.source_id, scope, oc.degraded_items),
            source: format!("observation_campaign:{}", oc.source_id),
            severity: String::from(severity),
            scope: scope.to_string(),
            title: format!(
                "Azure {} degradation detected ({} degraded across {} subscriptions)",
                oc.source_id,
                oc.degraded_items,
                subscriptions_configured.max(1)
            ),
            body: format!(
                "Collector {} ({}) observed {} items with {} degraded (status={}, coverage={}).",
                oc.source_id,
                oc.owner_agent,
                oc.items_observed,
                oc.degraded_items,
                oc.status,
                oc.coverage
            ),
            recommended_action: String::from(recommended_action),
            requires_hil_approval: false,
        });
    }
    alerts
}

fn unconfigured_outcome(
    source_id: &str,
    domain: &str,
    owner: &str,
    now_iso: &str,
    reason: &str,
) -> DomainCollectorOutcome {
    DomainCollectorOutcome {
        source_id: source_id.to_string(),
        domain: domain.to_string(),
        owner_agent: owner.to_string(),
        status: String::from("degraded"),
        coverage: String::from("unavailable"),
        freshness: String::from("unavailable"),
        items_observed: 0,
        degraded_items: 0,
        duration_ms: 0,
        observed_at: now_iso.to_string(),
        error: Some(reason.to_string()),
    }
}

fn mark_service_health_degraded(outcomes: &mut [DomainCollectorOutcome], reason: &str) {
    for oc in outcomes.iter_mut().filter(|oc| oc.source_id == "service-health") {
        if oc.status == "healthy" {
            oc.status = String::from("partial_degraded");
            oc.coverage = String::from("partial");
        }
        oc.error = Some(match oc.error.take() {
            Some(existing) if existing.contains(reason) => existing,
            Some(existing) => format!("{existing}; {reason}").chars().take(512).collect(),
            None => reason.to_string(),
        });
    }
}

fn merge_multi_subscription_outcomes(outcomes: Vec<DomainCollectorOutcome>) -> DomainCollectorOutcome {
    let total = outcomes.len();
    let any_partial = outcomes.iter().any(|oc| oc.coverage == "partial");
    let mut iter = outcomes.into_iter();
    let Some(mut agg) = iter.next() else {
        return DomainCollectorOutcome::default();
    };
    let mut ok_count = usize::from(agg.error.is_none());
    let mut err_count = usize::from(agg.error.is_some());
    let mut first_err = agg.error.clone();
    for next in iter {
        agg.items_observed = agg.items_observed.saturating_add(next.items_observed);
        agg.degraded_items = agg.degraded_items.saturating_add(next.degraded_items);
        agg.duration_ms = agg.duration_ms.saturating_add(next.duration_ms);
        if let Some(err) = next.error {
            err_count += 1;
            if first_err.is_none() {
                first_err = Some(err);
            }
        } else {
            ok_count += 1;
        }
    }
    if err_count > 0 {
        let summary = format!(
            "{err_count}/{total} subscriptions degraded: {}",
            first_err.unwrap_or_else(|| String::from("probe_failed"))
        );
        agg.error = Some(summary);
        if ok_count == 0 && !any_partial {
            agg.status = String::from("degraded");
            agg.coverage = String::from("unavailable");
            agg.freshness = String::from("unavailable");
        } else {
            agg.status = String::from("partial_degraded");
            agg.coverage = String::from("partial");
            agg.freshness = String::from("fresh");
        }
    }
    agg
}

const MAX_ARM_PAGES: usize = 10;

#[derive(Clone, Debug)]
struct ObservedCostRow {
    subscription_id: String,
    resource_arm_id: String,
    service_name: String,
    cost_usd: f64,
}

async fn arm_get_paginated_values(initial_url: &str, token: &str) -> Result<Vec<Value>, String> {
    arm_get_paginated_values_bounded(initial_url, token)
        .await
        .map(|(items, _)| items)
}

/// Returns the collected items and whether the listing is incomplete.
async fn arm_get_paginated_values_bounded(
    initial_url: &str,
    token: &str,
) -> Result<(Vec<Value>, bool), String> {
    let mut items = Vec::new();
    let mut next_url = Some(initial_url.to_string());
    let mut pages = 0usize;
    let mut truncated = false;
    while let Some(url) = next_url.take() {
        if pages >= MAX_ARM_PAGES {
            truncated = true;
            break;
        }
        pages += 1;
        let val = arm_request_json(Method::GET, &url, token, None).await?;
        let (next, incomplete) = arm_next_page(&val);
        truncated |= incomplete;
        next_url = next;
        if let Some(arr) = val.get("value").and_then(Value::as_array) {
            items.extend(arr.iter().cloned());
        }
    }
    Ok((items, truncated))
}

/// A page without a `value` list, or with a next link that cannot be followed, is incomplete.
fn arm_next_page(val: &Value) -> (Option<String>, bool) {
    let next = crate::azure_log_observer_telemetry::extract_safe_arm_next_link(val, ARM_BASE_URL);
    let unfollowed = next.is_none()
        && val
            .get("nextLink")
            .and_then(Value::as_str)
            .is_some_and(|link| !link.trim().is_empty());
    let malformed = val.get("value").and_then(Value::as_array).is_none();
    (next, unfollowed || malformed)
}

async fn probe_resource_health_multi(
    subs: &[String],
    rg_allow_map: &std::collections::BTreeMap<String, Vec<String>>,
    token: Option<&str>,
    now_iso: &str,
) -> (DomainCollectorOutcome, Vec<(String, String, String)>) {
    if subs.is_empty() {
        return probe_resource_health(None, None, token, now_iso).await;
    }
    let sem = Arc::new(tokio::sync::Semaphore::new(CAMPAIGN_PROBE_CONCURRENCY));
    let mut set = tokio::task::JoinSet::new();
    for sub in subs {
        let permit_sem = Arc::clone(&sem);
        let sub_owned = sub.clone();
        let rgs_owned = rg_allow_map.get(&sub.to_ascii_lowercase()).cloned();
        let tok_owned = token.map(String::from);
        let now_owned = now_iso.to_string();
        set.spawn(async move {
            let _permit = permit_sem.acquire_owned().await;
            probe_resource_health(Some(&sub_owned), rgs_owned.as_deref(), tok_owned.as_deref(), &now_owned).await
        });
    }
    let mut outcomes = Vec::with_capacity(subs.len());
    let mut degraded_list = Vec::new();
    while let Some(res) = set.join_next().await {
        if let Ok((oc, mut more)) = res {
            outcomes.push(oc);
            degraded_list.append(&mut more);
        }
    }
    (merge_multi_subscription_outcomes(outcomes), degraded_list)
}

async fn probe_service_health_multi(
    subs: &[String],
    token: Option<&str>,
    now_iso: &str,
) -> (DomainCollectorOutcome, Vec<ServiceHealthRead>) {
    if subs.is_empty() {
        let (outcome, read) = probe_service_health(None, token, now_iso).await;
        return (outcome, read.into_iter().collect());
    }
    let sem = Arc::new(tokio::sync::Semaphore::new(CAMPAIGN_PROBE_CONCURRENCY));
    let mut set = tokio::task::JoinSet::new();
    for sub in subs {
        let permit_sem = Arc::clone(&sem);
        let sub_owned = sub.clone();
        let tok_owned = token.map(String::from);
        let now_owned = now_iso.to_string();
        set.spawn(async move {
            let _permit = permit_sem.acquire_owned().await;
            probe_service_health(Some(&sub_owned), tok_owned.as_deref(), &now_owned).await
        });
    }
    let mut outcomes = Vec::with_capacity(subs.len());
    let mut reads = Vec::with_capacity(subs.len());
    while let Some(res) = set.join_next().await {
        if let Ok((oc, read)) = res {
            outcomes.push(oc);
            reads.extend(read);
        }
    }
    (merge_multi_subscription_outcomes(outcomes), reads)
}

async fn probe_cost_management_multi(
    subs: &[String],
    rg_allow_map: &std::collections::BTreeMap<String, Vec<String>>,
    token: Option<&str>,
    now_iso: &str,
) -> (DomainCollectorOutcome, Vec<ObservedCostRow>) {
    if subs.is_empty() {
        return probe_cost_management(None, None, token, now_iso).await;
    }
    let sem = Arc::new(tokio::sync::Semaphore::new(CAMPAIGN_PROBE_CONCURRENCY));
    let mut set = tokio::task::JoinSet::new();
    for sub in subs {
        let permit_sem = Arc::clone(&sem);
        let sub_owned = sub.clone();
        let rgs_owned = rg_allow_map.get(&sub.to_ascii_lowercase()).cloned();
        let tok_owned = token.map(String::from);
        let now_owned = now_iso.to_string();
        set.spawn(async move {
            let _permit = permit_sem.acquire_owned().await;
            probe_cost_management(Some(&sub_owned), rgs_owned.as_deref(), tok_owned.as_deref(), &now_owned).await
        });
    }
    let mut outcomes = Vec::with_capacity(subs.len());
    let mut rows = Vec::new();
    while let Some(res) = set.join_next().await {
        if let Ok((oc, mut more)) = res {
            outcomes.push(oc);
            rows.append(&mut more);
        }
    }
    (merge_multi_subscription_outcomes(outcomes), rows)
}

async fn probe_recovery_vaults_multi(
    subs: &[String],
    rg_allow_map: &std::collections::BTreeMap<String, Vec<String>>,
    token: Option<&str>,
    now_iso: &str,
) -> DomainCollectorOutcome {
    if subs.is_empty() {
        return probe_recovery_vaults(None, None, token, now_iso).await;
    }
    let sem = Arc::new(tokio::sync::Semaphore::new(CAMPAIGN_PROBE_CONCURRENCY));
    let mut set = tokio::task::JoinSet::new();
    for sub in subs {
        let permit_sem = Arc::clone(&sem);
        let sub_owned = sub.clone();
        let rgs_owned = rg_allow_map.get(&sub.to_ascii_lowercase()).cloned();
        let tok_owned = token.map(String::from);
        let now_owned = now_iso.to_string();
        set.spawn(async move {
            let _permit = permit_sem.acquire_owned().await;
            probe_recovery_vaults(Some(&sub_owned), rgs_owned.as_deref(), tok_owned.as_deref(), &now_owned).await
        });
    }
    let mut outcomes = Vec::with_capacity(subs.len());
    while let Some(res) = set.join_next().await {
        if let Ok(oc) = res {
            outcomes.push(oc);
        }
    }
    merge_multi_subscription_outcomes(outcomes)
}

async fn probe_resource_health_via_arg(sub: &str, token: &str) -> Result<Vec<Value>, String> {
    let url = format!("{ARM_BASE_URL}/providers/Microsoft.ResourceGraph/resources?api-version=2022-10-01");
    let body = json!({
        "subscriptions": [sub],
        "query": "healthresources | where type =~ 'microsoft.resourcehealth/availabilitystatuses' | project id, properties",
        "options": { "resultFormat": "objectArray", "$top": 1000 }
    })
    .to_string();
    let val = arm_request_json(Method::POST, &url, token, Some(body)).await?;
    Ok(val
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

async fn probe_resource_health(
    sub_id: Option<&str>,
    rg_allowlist: Option<&[String]>,
    token: Option<&str>,
    now_iso: &str,
) -> (DomainCollectorOutcome, Vec<(String, String, String)>) {
    let (Some(sub), Some(tok)) = (sub_id, token) else {
        return (
            unconfigured_outcome("resource-health", "resource-health", "Heimdall", now_iso, "subscription_or_token_unavailable"),
            Vec::new(),
        );
    };
    let started = Instant::now();
    let res = if let Some(rgs) = rg_allowlist.filter(|r| !r.is_empty()) {
        // C2: RG-scoped Resource Health collection
        let mut combined = Vec::new();
        let mut any_ok = false;
        let mut last_err = None;
        for rg in rgs {
            let rg_url = format!(
                "{ARM_BASE_URL}/subscriptions/{sub}/resourceGroups/{rg}/providers/Microsoft.ResourceHealth/availabilityStatuses?api-version=2024-02-01"
            );
            match arm_get_paginated_values(&rg_url, tok).await {
                Ok(mut items) => {
                    any_ok = true;
                    combined.append(&mut items);
                }
                Err(err) => last_err = Some(err),
            }
        }
        if any_ok {
            Ok(combined)
        } else {
            Err(last_err.unwrap_or_else(|| String::from("rg_resource_health_failed")))
        }
    } else {
        let url = format!("{ARM_BASE_URL}/subscriptions/{sub}/providers/Microsoft.ResourceHealth/availabilityStatuses?api-version=2024-02-01");
        match arm_get_paginated_values(&url, tok).await {
            Ok(items) => Ok(items),
            Err(arm_err) => match probe_resource_health_via_arg(sub, tok).await {
                Ok(arg_items) => Ok(arg_items),
                Err(_) => Err(arm_err),
            },
        }
    };
    match res {
        Ok(items) => {
            let mut degraded_list = Vec::new();
            for it in &items {
                let st = it.pointer("/properties/availabilityState").and_then(Value::as_str).unwrap_or("");
                if !st.eq_ignore_ascii_case("Available") && !st.is_empty() {
                    let raw_id = it.get("id").and_then(Value::as_str).unwrap_or("");
                    let target_arm = raw_id
                        .split("/providers/Microsoft.ResourceHealth/availabilityStatuses")
                        .next()
                        .unwrap_or(raw_id)
                        .to_string();
                    if !target_arm.is_empty() {
                        degraded_list.push((sub.to_string(), target_arm, st.to_string()));
                    }
                }
            }
            (
                DomainCollectorOutcome {
                    source_id: String::from("resource-health"),
                    domain: String::from("resource-health"),
                    owner_agent: String::from("Heimdall"),
                    status: String::from("healthy"),
                    coverage: String::from("ready"),
                    freshness: String::from("fresh"),
                    items_observed: items.len() as u64,
                    degraded_items: degraded_list.len() as u64,
                    duration_ms: started.elapsed().as_millis() as u64,
                    observed_at: now_iso.to_string(),
                    error: None,
                },
                degraded_list,
            )
        }
        Err(err) => (
            DomainCollectorOutcome {
                duration_ms: started.elapsed().as_millis() as u64,
                ..unconfigured_outcome("resource-health", "resource-health", "Heimdall", now_iso, &err)
            },
            Vec::new(),
        ),
    }
}

async fn probe_service_health(
    sub_id: Option<&str>,
    token: Option<&str>,
    now_iso: &str,
) -> (DomainCollectorOutcome, Option<ServiceHealthRead>) {
    let failed_read = |sub: &str, gap| ServiceHealthRead {
        subscription_id: sub.to_string(),
        events: Vec::new(),
        gap: Some(gap),
        unparsed_events: 0,
    };
    let (Some(sub), Some(tok)) = (sub_id, token) else {
        return (
            unconfigured_outcome("service-health", "service-health", "Heimdall", now_iso, "subscription_or_token_unavailable"),
            sub_id.map(|sub| failed_read(sub, "subscription_or_token_unavailable")),
        );
    };
    let started = Instant::now();
    let start_iso = utc_date_days_ago_iso(30);
    let url = format!(
        "{ARM_BASE_URL}/subscriptions/{sub}/providers/Microsoft.ResourceHealth/events?api-version=2024-02-01&queryStartTime={start_iso}"
    );
    match arm_get_paginated_values_bounded(&url, tok).await {
        Ok((items, truncated)) => {
            let (mut outcome, read) = service_health_read_outcome(sub, &items, truncated, now_iso);
            outcome.duration_ms = started.elapsed().as_millis() as u64;
            (outcome, Some(read))
        }
        Err(err) => (
            DomainCollectorOutcome {
                duration_ms: started.elapsed().as_millis() as u64,
                ..unconfigured_outcome("service-health", "service-health", "Heimdall", now_iso, &err)
            },
            Some(failed_read(sub, "read_failed")),
        ),
    }
}

/// Only active `ServiceIssue` events count as degraded items.
fn service_health_read_outcome(
    sub: &str,
    items: &[Value],
    truncated: bool,
    now_iso: &str,
) -> (DomainCollectorOutcome, ServiceHealthRead) {
    let events: Vec<_> = items.iter().filter_map(parse_service_health_event).collect();
    let active_outages = latest_by_tracking_id(&events)
        .values()
        .filter(|e| {
            e.status == EventStatus::Active && e.event_type.eq_ignore_ascii_case("ServiceIssue")
        })
        .count();
    let error = if truncated {
        Some("service_health_read_truncated")
    } else if events.len() < items.len() {
        Some("service_health_unparseable_events")
    } else {
        None
    };
    let (status, coverage) = if error.is_some() {
        ("partial_degraded", "partial")
    } else {
        ("healthy", "ready")
    };
    (
        DomainCollectorOutcome {
            source_id: String::from("service-health"),
            domain: String::from("service-health"),
            owner_agent: String::from("Heimdall"),
            status: String::from(status),
            coverage: String::from(coverage),
            freshness: String::from("fresh"),
            items_observed: items.len() as u64,
            degraded_items: active_outages as u64,
            duration_ms: 0,
            observed_at: now_iso.to_string(),
            error: error.map(String::from),
        },
        ServiceHealthRead {
            subscription_id: sub.to_string(),
            unparsed_events: items.len().saturating_sub(events.len()),
            events,
            gap: truncated.then_some("read_truncated"),
        },
    )
}

async fn probe_cost_management(
    sub_id: Option<&str>,
    rg_allowlist: Option<&[String]>,
    token: Option<&str>,
    now_iso: &str,
) -> (DomainCollectorOutcome, Vec<ObservedCostRow>) {
    let (Some(sub), Some(tok)) = (sub_id, token) else {
        return (
            unconfigured_outcome("cost", "cost", "Njord", now_iso, "cost_management_reader_missing"),
            Vec::new(),
        );
    };
    let started = Instant::now();
    let body = json!({
        "type": "ActualCost",
        "timeframe": "MonthToDate",
        "dataset": {
            "granularity": "Daily",
            "aggregation": { "totalCost": { "name": "Cost", "function": "Sum" } },
            "grouping": [
                { "type": "Dimension", "name": "ResourceId" },
                { "type": "Dimension", "name": "ServiceName" }
            ]
        }
    })
    .to_string();
    let cost_res: Result<Vec<Value>, String> = if let Some(rgs) = rg_allowlist.filter(|r| !r.is_empty()) {
        // C2: RG-scoped Cost Management query (works without subscription-level Cost Management Reader).
        let mut combined_rows = Vec::new();
        let mut any_ok = false;
        let mut last_err = None;
        for rg in rgs.iter().take(16) {
            let rg_url = format!("{ARM_BASE_URL}/subscriptions/{sub}/resourceGroups/{rg}/providers/Microsoft.CostManagement/query?api-version=2023-11-01");
            match arm_request_json(Method::POST, &rg_url, tok, Some(body.clone())).await {
                Ok(val) => {
                    any_ok = true;
                    if let Some(arr) = val.pointer("/properties/rows").and_then(Value::as_array) {
                        combined_rows.extend(arr.iter().cloned());
                    }
                }
                Err(err) => last_err = Some(err),
            }
        }
        if any_ok {
            Ok(combined_rows)
        } else {
            Err(last_err.unwrap_or_else(|| String::from("rg_cost_query_failed")))
        }
    } else {
        let url = format!("{ARM_BASE_URL}/subscriptions/{sub}/providers/Microsoft.CostManagement/query?api-version=2023-11-01");
        arm_request_json(Method::POST, &url, tok, Some(body))
            .await
            .map(|val| {
                val.pointer("/properties/rows")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
            })
    };
    match cost_res {
        Ok(rows_vec) => {
            let rows_slice = rows_vec.as_slice();
            let mut out = Vec::new();
            let mut sub_total = 0.0_f64;
            for r in rows_slice.iter().take(64) {
                let Some(arr) = r.as_array() else { continue; };
                let Some(cost) = arr.first().and_then(Value::as_f64).filter(|v| v.is_finite() && *v >= 0.0) else {
                    continue;
                };
                sub_total += cost;
                let rid = arr.get(2).and_then(Value::as_str).unwrap_or("").trim().to_string();
                let svc = arr.get(3).and_then(Value::as_str).unwrap_or("Azure").trim().to_string();
                if !rid.is_empty() {
                    out.push(ObservedCostRow {
                        subscription_id: sub.to_string(),
                        resource_arm_id: rid,
                        service_name: if svc.is_empty() { String::from("Azure") } else { svc },
                        cost_usd: cost,
                    });
                }
            }
            if sub_total.is_finite() && sub_total > 0.0 {
                out.push(ObservedCostRow {
                    subscription_id: sub.to_string(),
                    resource_arm_id: String::new(),
                    service_name: String::from("SubscriptionTotal"),
                    cost_usd: sub_total,
                });
            }
            (
                DomainCollectorOutcome {
                    source_id: String::from("cost"),
                    domain: String::from("cost"),
                    owner_agent: String::from("Njord"),
                    status: String::from("healthy"),
                    coverage: String::from("ready"),
                    freshness: String::from("fresh"),
                    items_observed: rows_slice.len() as u64,
                    degraded_items: 0,
                    duration_ms: started.elapsed().as_millis() as u64,
                    observed_at: now_iso.to_string(),
                    error: None,
                },
                out,
            )
        }
        Err(err) => (
            DomainCollectorOutcome {
                duration_ms: started.elapsed().as_millis() as u64,
                ..unconfigured_outcome("cost", "cost", "Njord", now_iso, &err)
            },
            Vec::new(),
        ),
    }
}

async fn probe_recovery_vaults(
    sub_id: Option<&str>,
    rg_allowlist: Option<&[String]>,
    token: Option<&str>,
    now_iso: &str,
) -> DomainCollectorOutcome {
    let (Some(sub), Some(tok)) = (sub_id, token) else {
        return unconfigured_outcome("recovery", "recovery", "Vidar", now_iso, "subscription_or_token_unavailable");
    };
    let started = Instant::now();
    let vaults_res = if let Some(rgs) = rg_allowlist.filter(|r| !r.is_empty()) {
        let mut combined = Vec::new();
        let mut any_ok = false;
        let mut last_err = None;
        for rg in rgs {
            let rg_url = format!("{ARM_BASE_URL}/subscriptions/{sub}/resourceGroups/{rg}/providers/Microsoft.RecoveryServices/vaults?api-version=2024-04-01");
            match arm_get_paginated_values(&rg_url, tok).await {
                Ok(mut items) => {
                    any_ok = true;
                    combined.append(&mut items);
                }
                Err(err) => last_err = Some(err),
            }
        }
        if any_ok {
            Ok(combined)
        } else {
            Err(last_err.unwrap_or_else(|| String::from("rg_recovery_vaults_failed")))
        }
    } else {
        let url = format!("{ARM_BASE_URL}/subscriptions/{sub}/providers/Microsoft.RecoveryServices/vaults?api-version=2024-04-01");
        arm_get_paginated_values(&url, tok).await
    };
    match vaults_res {
        Ok(items) => {
            let mut degraded = items
                .iter()
                .filter(|it| {
                    it.pointer("/properties/provisioningState")
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.eq_ignore_ascii_case("Succeeded"))
                })
                .count() as u64;
            // Also probe recent Failed Backup Jobs inside up to 8 vaults (vault provisioningState alone misses backup failures!)
            let mut failed_backup_jobs = 0u64;
            let mut backup_job_probe_err: Option<String> = None;
            for vault in items.iter().take(8) {
                if let Some(vid) = vault.get("id").and_then(Value::as_str).filter(|s| s.starts_with("/subscriptions/")) {
                    let jobs_url = format!(
                        "{ARM_BASE_URL}{vid}/backupJobs?api-version=2024-04-01&$filter=status%20eq%20'Failed'"
                    );
                    match arm_request_json(Method::GET, &jobs_url, tok, None).await {
                        Ok(jobs_val) => {
                            let cnt = jobs_val.get("value").and_then(Value::as_array).map_or(0, Vec::len) as u64;
                            failed_backup_jobs = failed_backup_jobs.saturating_add(cnt);
                        }
                        Err(err) => {
                            if backup_job_probe_err.is_none() {
                                backup_job_probe_err = Some(format!("backup_jobs_probe_failed: {err}"));
                            }
                        }
                    }
                }
            }
            degraded = degraded.saturating_add(failed_backup_jobs);
            let sub_scope = format!("scope-{}", &sha256_hex(sub.as_bytes())[..16]);
            let backup_rid = format!("{sub_scope}/recovery/backup-jobs");
            if failed_backup_jobs > 0 {
                let _ = crate::operational_alert_dispatcher::dispatch_operational_alert(
                    None,
                    crate::operational_alert_dispatcher::OperationalAlertEvent {
                        source: String::from("observation_campaign_collectors"),
                        alert_kind: String::from("backup_job_failure"),
                        severity: crate::operational_alert_dispatcher::AlertSeverity::High,
                        subscription_id: sub_scope.clone(),
                        resource_id: backup_rid,
                        title: format!("Recovery Vault Backup Jobs Failed ({failed_backup_jobs})"),
                        summary: format!("Detected {failed_backup_jobs} failed Azure Backup job(s) across {} vaults", items.len()),
                        recommended_guard: Some(String::from("azure_backup_job_failure_alert")),
                        evidence_digest: format!("backup-fail:{sub_scope}:{failed_backup_jobs}"),
                        observed_at: now_iso.to_string(),
                    },
                )
                .await;
            } else {
                let _ = crate::operational_alert_dispatcher::resolve_operational_alert(
                    None,
                    "observation_campaign_collectors",
                    "backup_job_failure",
                    &backup_rid,
                )
                .await;
            }
            DomainCollectorOutcome {
                source_id: String::from("recovery"),
                domain: String::from("recovery"),
                owner_agent: String::from("Vidar"),
                status: if failed_backup_jobs > 0 {
                    String::from("degraded")
                } else if backup_job_probe_err.is_some() {
                    String::from("partial_degraded")
                } else {
                    String::from("healthy")
                },
                coverage: if backup_job_probe_err.is_some() {
                    String::from("partial")
                } else {
                    String::from("ready")
                },
                freshness: String::from("fresh"),
                items_observed: items.len() as u64,
                degraded_items: degraded,
                duration_ms: started.elapsed().as_millis() as u64,
                observed_at: now_iso.to_string(),
                error: backup_job_probe_err,
            }
        }
        Err(err) => DomainCollectorOutcome {
            duration_ms: started.elapsed().as_millis() as u64,
            ..unconfigured_outcome("recovery", "recovery", "Vidar", now_iso, &err)
        },
    }
}

async fn probe_network_config_from_pg(dsn: &str, now_iso: &str) -> DomainCollectorOutcome {
    let started = Instant::now();
    let Ok(cfg) = PgConnectionConfig::from_dsn(dsn) else {
        return unconfigured_outcome("network-config", "network-config", "Heimdall", now_iso, "pg_unconfigured");
    };
    // Inspect real ARM network properties (`properties->'properties'->'properties'` as projected by
    // `azure_inventory_observer`, with flat `properties->'properties'` fallback). Freshness holds when
    // either the resource row updated within 6h OR the live inventory campaign completed healthily
    // within 6h (unchanged resources retain their original `updated_at` by design).
    let sql = "WITH inv_fresh AS ( \
                   SELECT EXISTS ( \
                       SELECT 1 FROM state_kv \
                       WHERE key = 'observation-campaign:source:inventory' \
                         AND updated_at >= NOW() - INTERVAL '6 hours' \
                         AND COALESCE(value->>'status', '') = 'healthy' \
                   ) AS ok \
               ) \
               SELECT count(*), \
                      count(*) FILTER (WHERE (updated_at >= NOW() - INTERVAL '6 hours' OR (SELECT ok FROM inv_fresh)) \
                        AND ( \
                            COALESCE(properties->'properties'->'properties', '{}'::jsonb) ?| ARRAY[ \
                                'securityRules', 'defaultSecurityRules', 'routes', 'addressSpace', 'subnets', \
                                'ipConfigurations', 'publicIPAllocationMethod', 'privateLinkServiceConnections', \
                                'virtualNetwork', 'privateDnsZoneConfigs', 'dnsZoneConfigs', 'numberOfRecordSets', \
                                'maxNumberOfRecordSets', 'frontendIPConfigurations', 'addressPrefix', 'provisioningState' \
                            ] \
                            OR COALESCE(properties->'properties', '{}'::jsonb) ?| ARRAY[ \
                                'securityRules', 'security_rules', 'routes', 'addressSpace', 'subnets' \
                            ] \
                        )), \
                      count(*) FILTER (WHERE properties->>'type' = 'network.subnet' \
                        AND NOT EXISTS (SELECT 1 FROM ontology_link l WHERE (l.from_id = ontology_resource.id OR l.to_id = ontology_resource.id) AND l.link_type = 'attached_to' \
                                          AND NOT jsonb_exists(l.properties, 'mapping_id'))), \
                      count(*) FILTER (WHERE properties->>'type' = 'network.nsg' \
                        AND EXISTS ( \
                            SELECT 1 FROM jsonb_array_elements(COALESCE(properties->'properties'->'properties'->'securityRules', properties->'properties'->'securityRules', '[]'::jsonb)) sr \
                            WHERE LOWER(COALESCE(sr->'properties'->>'access', '')) = 'allow' \
                              AND LOWER(COALESCE(sr->'properties'->>'direction', '')) = 'inbound' \
                              AND COALESCE(sr->'properties'->>'sourceAddressPrefix', '') IN ('*', '0.0.0.0/0', 'Internet') \
                              AND COALESCE(sr->'properties'->>'destinationPortRange', '') IN ('*', '22', '3389', '5432', '1433', '6379') \
                        )) \
               FROM ontology_resource \
               WHERE object_type = 'Resource' AND properties->>'type' LIKE 'network.%'";
    match PgWireClient::query_once(&cfg, sql).await {
        Ok(qr) => {
            let total = qr.rows.first().and_then(|r| r.first()).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let measured = qr.rows.first().and_then(|r| r.get(1)).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let unprot_subnets = qr.rows.first().and_then(|r| r.get(2)).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let risky_nsgs = qr.rows.first().and_then(|r| r.get(3)).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let unprot = unprot_subnets.saturating_add(risky_nsgs);
            if risky_nsgs > 0 {
                let _ = crate::operational_alert_dispatcher::dispatch_operational_alert(
                    None,
                    crate::operational_alert_dispatcher::OperationalAlertEvent {
                        source: String::from("observation_campaign_collectors"),
                        alert_kind: String::from("nsg_risky_port"),
                        severity: crate::operational_alert_dispatcher::AlertSeverity::High,
                        subscription_id: String::from("scope-network"),
                        resource_id: String::from("scope-network/nsg-risky-inbound"),
                        title: format!("Risky Inbound NSG Rules Open to Internet ({risky_nsgs} NSG)"),
                        summary: format!("Detected {risky_nsgs} NSG(s) allowing inbound */0.0.0.0/0/Internet to sensitive ports (22/3389/5432/1433/6379/*)"),
                        recommended_guard: Some(String::from("zero_trust_nsg_guard")),
                        evidence_digest: format!("nsg-risky:{risky_nsgs}"),
                        observed_at: now_iso.to_string(),
                    },
                )
                .await;
            } else if measured > 0 {
                let _ = crate::operational_alert_dispatcher::resolve_operational_alert(
                    None,
                    "observation_campaign_collectors",
                    "nsg_risky_port",
                    "scope-network/nsg-risky-inbound",
                )
                .await;
            }
            if measured == 0 {
                return DomainCollectorOutcome {
                    source_id: String::from("network-config"),
                    domain: String::from("network-config"),
                    owner_agent: String::from("Heimdall"),
                    status: String::from("unmeasured"),
                    coverage: String::from("unmeasured"),
                    freshness: String::from("unavailable"),
                    items_observed: total,
                    degraded_items: unprot,
                    duration_ms: started.elapsed().as_millis() as u64,
                    observed_at: String::new(),
                    error: Some(String::from("network_config_rules_or_routes_unmeasured")),
                };
            }
            DomainCollectorOutcome {
                source_id: String::from("network-config"),
                domain: String::from("network-config"),
                owner_agent: String::from("Heimdall"),
                status: if measured == total { String::from("healthy") } else { String::from("partial") },
                coverage: if measured == total { String::from("ready") } else { String::from("partial") },
                freshness: String::from("fresh"),
                items_observed: measured,
                degraded_items: unprot,
                duration_ms: started.elapsed().as_millis() as u64,
                observed_at: now_iso.to_string(),
                error: None,
            }
        }
        Err(err) => DomainCollectorOutcome {
            duration_ms: started.elapsed().as_millis() as u64,
            ..unconfigured_outcome("network-config", "network-config", "Heimdall", now_iso, &err)
        },
    }
}

async fn probe_guest_logs_from_pg(dsn: &str, now_iso: &str) -> DomainCollectorOutcome {
    let started = Instant::now();
    let Ok(cfg) = PgConnectionConfig::from_dsn(dsn) else {
        return unconfigured_outcome("guest-logs", "guest-logs", "Heimdall", now_iso, "pg_unconfigured");
    };
    let sql = "SELECT count(*), \
                      count(*) FILTER (WHERE status_tag IN ('warning', 'error', 'critical') OR value > 0.05) \
               FROM azure_telemetry_series \
               WHERE valid_at >= NOW() - INTERVAL '2 hours' \
                 AND (metric_or_change_concept ILIKE '%syslog%' \
                      OR metric_or_change_concept ILIKE '%heartbeat%' \
                      OR metric_or_change_concept ILIKE '%guest%' \
                      OR metric_or_change_concept ILIKE '%event%')";
    match PgWireClient::query_once(&cfg, sql).await {
        Ok(qr) => {
            let observed_pts = qr.rows.first().and_then(|r| r.first()).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let degraded = qr.rows.first().and_then(|r| r.get(1)).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            if observed_pts == 0 {
                return DomainCollectorOutcome {
                    source_id: String::from("guest-logs"),
                    domain: String::from("guest-logs"),
                    owner_agent: String::from("Heimdall"),
                    status: String::from("unmeasured"),
                    coverage: String::from("unmeasured"),
                    freshness: String::from("unavailable"),
                    items_observed: 0,
                    degraded_items: 0,
                    duration_ms: started.elapsed().as_millis() as u64,
                    observed_at: String::new(),
                    error: Some(String::from("guest_os_logs_unobserved_no_ama_or_syslog_rows")),
                };
            }
            DomainCollectorOutcome {
                source_id: String::from("guest-logs"),
                domain: String::from("guest-logs"),
                owner_agent: String::from("Heimdall"),
                status: String::from("healthy"),
                coverage: String::from("ready"),
                freshness: String::from("fresh"),
                items_observed: observed_pts,
                degraded_items: degraded,
                duration_ms: started.elapsed().as_millis() as u64,
                observed_at: now_iso.to_string(),
                error: None,
            }
        }
        Err(err) => DomainCollectorOutcome {
            duration_ms: started.elapsed().as_millis() as u64,
            ..unconfigured_outcome("guest-logs", "guest-logs", "Heimdall", now_iso, &err)
        },
    }
}

pub(crate) async fn upsert_kv(client: &mut PgWireClient, key: &str, val: &Value) -> Result<(), String> {
    let k = pg_quote_literal(key);
    let v = pg_quote_literal(&val.to_string());
    client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({k}, {v}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
        ))
        .await
        .map(|_| ())
}

/// Builds a schema-exact transactional insert for `vertical_package_activation` ->
/// `cost_collection_cursor` -> `cost_observation` satisfying all `0023_core_cost_governance_runtime`
/// CHECK constraints (`^costobs:[0-9a-f]{64}$`, `^sha256:[0-9a-f]{64}$`, time ordering, append-only).
#[must_use]
pub fn build_cost_observation_insert_sql(
    scope_id: &str,
    neutral_resource_id: &str,
    service_name: &str,
    amount_usd: f64,
    observed_at_iso: &str,
) -> String {
    let day_slice = observed_at_iso.get(..10).unwrap_or("daily");
    let obs_hash = sha256_hex(format!("{scope_id}|{neutral_resource_id}|{service_name}|{day_slice}").as_bytes());
    let obs_id = format!("costobs:{obs_hash}");
    let ev_digest = format!(
        "sha256:{}",
        sha256_hex(format!("{obs_id}|{:.6}|{observed_at_iso}", amount_usd.max(0.0)).as_bytes())
    );
    let rel_digest = format!("sha256:{}", sha256_hex(b"fdai_cost_governance:live-collector-v1"));
    let scope_q = pg_quote_literal(scope_id);
    let svc_q = pg_quote_literal(&service_name.chars().take(250).collect::<String>());
    let oid_q = pg_quote_literal(&obs_id);
    let uri_q = pg_quote_literal(&format!("azure://cost-management/{}", neutral_resource_id.chars().take(1800).collect::<String>()));
    let ev_q = pg_quote_literal(&ev_digest);
    let rel_q = pg_quote_literal(&rel_digest);
    let ts_q = pg_quote_literal(observed_at_iso);
    format!(
        "INSERT INTO vertical_package_activation ( \
             package_id, vertical_id, available, enabled, previously_enabled, availability_reasons, \
             package_version, image_digest, asset_manifest_digest, semantic_profile_digest, revision, \
             effective_at, ontology_release_id, ontology_release_digest, source_authority, updated_at \
         ) VALUES ( \
             'fdai_cost_governance', 'cost_governance', TRUE, TRUE, TRUE, '[]'::jsonb, \
             '1.0.0', {rel_q}, {rel_q}, {rel_q}, 1, \
             LEAST({ts_q}::timestamptz, NOW()), 'ontology-live-v1', {rel_q}, 'fdai.delivery.observation_campaign_collectors', NOW() \
         ) ON CONFLICT (package_id) DO NOTHING; \
         INSERT INTO cost_collection_cursor ( \
             package_id, scope_id, revision, analysis_revision, coverage_through_at, retention_floor_at, updated_at \
         ) VALUES ( \
             'fdai_cost_governance', {scope_q}, 1, 0, LEAST({ts_q}::timestamptz, NOW()), LEAST({ts_q}::timestamptz, NOW()) - INTERVAL '30 days', NOW() \
         ) ON CONFLICT (package_id, scope_id) DO UPDATE SET \
             revision = cost_collection_cursor.revision + 1, \
             coverage_through_at = GREATEST(cost_collection_cursor.coverage_through_at, LEAST({ts_q}::timestamptz, NOW())), \
             updated_at = NOW(); \
         INSERT INTO cost_observation ( \
             observation_id, package_id, scope_id, service_id, amount, currency, \
             event_start_at, event_end_at, observed_at, recorded_at, \
             source_authority, source_uri, completeness, \
             ontology_release_id, ontology_release_digest, evidence_digest, retention_until \
         ) VALUES ( \
             {oid_q}, 'fdai_cost_governance', {scope_q}, {svc_q}, {:.6}, 'USD', \
             LEAST({ts_q}::timestamptz, NOW()) - INTERVAL '24 hours', \
             LEAST({ts_q}::timestamptz, NOW()), \
             LEAST({ts_q}::timestamptz, NOW()), \
             NOW(), \
             'fdai.delivery.observation_campaign_collectors', {uri_q}, 1.0000, \
             'ontology-live-v1', {rel_q}, {ev_q}, NOW() + INTERVAL '90 days' \
         ) ON CONFLICT (observation_id) DO NOTHING;",
        amount_usd.max(0.0)
    )
}

fn sha256_hex(bytes: &[u8]) -> String {
    fdai_contracts::digest::sha256_hex_raw(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unconfigured_collector_never_fabricates_healthy_status() {
        let oc = unconfigured_outcome(
            "cost",
            "cost",
            "Njord",
            "2026-12-09T00:00:00Z",
            "cost_management_reader_missing",
        );
        assert_eq!(oc.status, "degraded");
        assert_eq!(oc.freshness, "unavailable");
        assert!(!oc.observed_at.is_empty());
    }

    #[test]
    fn extended_collectors_snapshot_enforces_zero_execution_authority() -> Result<(), String> {
        let st = ObservationCampaignCollectorsState::from_env();
        let snap = st.snapshot.try_read().map_err(|e| e.to_string())?;
        assert!(!snap.execution_authority);
        Ok(())
    }

    #[test]
    fn multi_subscription_aggregation_scales_beyond_50_and_never_hides_partial_failures() {
        const _: () = assert!(MAX_CAMPAIGN_SUBSCRIPTIONS >= 50);
        let mut outcomes = Vec::new();
        for idx in 0..60_usize {
            if idx == 12 || idx == 55 {
                outcomes.push(unconfigured_outcome(
                    "resource-health",
                    "resource-health",
                    "Heimdall",
                    "2026-12-13T00:00:00Z",
                    "arm http status 403",
                ));
            } else {
                outcomes.push(DomainCollectorOutcome {
                    source_id: String::from("resource-health"),
                    domain: String::from("resource-health"),
                    owner_agent: String::from("Heimdall"),
                    status: String::from("healthy"),
                    coverage: String::from("ready"),
                    freshness: String::from("fresh"),
                    items_observed: 10,
                    degraded_items: u64::from(idx == 59),
                    duration_ms: 5,
                    observed_at: String::from("2026-12-13T00:00:00Z"),
                    error: None,
                });
            }
        }
        let merged = merge_multi_subscription_outcomes(outcomes);
        assert_eq!(merged.items_observed, 580);
        assert_eq!(merged.degraded_items, 1);
        assert_eq!(merged.status, "partial_degraded");
        assert_eq!(merged.coverage, "partial");
        assert!(merged.error.as_deref().unwrap_or("").contains("2/60 subscriptions degraded"));
        assert!(should_persist_campaign_telemetry(&merged));

        let fully_failed = unconfigured_outcome(
            "service-health",
            "service-health",
            "Heimdall",
            "2026-12-13T00:00:00Z",
            "token_missing",
        );
        assert!(!should_persist_campaign_telemetry(&fully_failed));

        let sh_degraded = DomainCollectorOutcome {
            source_id: String::from("service-health"),
            domain: String::from("service-health"),
            owner_agent: String::from("Heimdall"),
            status: String::from("healthy"),
            coverage: String::from("ready"),
            freshness: String::from("fresh"),
            items_observed: 4,
            degraded_items: 1,
            duration_ms: 8,
            observed_at: String::from("2026-12-13T00:00:00Z"),
            error: None,
        };
        let alerts = build_admin_alerts_from_campaign_outcomes(
            &[merged, sh_degraded, fully_failed],
            "scope-fleet-60",
            60,
        );
        assert_eq!(alerts.len(), 2);
        assert_eq!(alerts[0].source, "observation_campaign:resource-health");
        assert_eq!(alerts[0].severity, "high");
        assert_eq!(alerts[1].source, "observation_campaign:service-health");
        assert_eq!(alerts[1].severity, "critical");
    }

    #[test]
    fn cost_observation_sql_satisfies_fk_regex_and_append_only_constraints() {
        let sql = build_cost_observation_insert_sql(
            "scope-0123456789abcdef",
            "scope-0123456789abcdef/resource-group/rg-app/vm-1",
            "Virtual Machines",
            12.345,
            "2026-12-09T01:00:00Z",
        );
        assert!(sql.contains("INSERT INTO vertical_package_activation"));
        assert!(sql.contains("INSERT INTO cost_collection_cursor"));
        assert!(sql.contains("INSERT INTO cost_observation"));
        assert!(sql.contains("'costobs:"));
        assert!(sql.contains("'sha256:"));
        assert!(sql.contains("ON CONFLICT (observation_id) DO NOTHING"));
    }

    #[test]
    fn service_health_body_bound_and_query_start_time_support_large_arm_responses() {
        assert!(MAX_HTTP_BODY_BYTES >= 16 * 1024 * 1024);
        assert!(HTTP_TIMEOUT_SECS >= 45);
        let iso = utc_date_days_ago_iso(30);
        assert_eq!(iso.len(), 20);
        assert!(iso.ends_with("T00:00:00Z"));
        assert!(iso.starts_with("20"));
    }

    #[test]
    fn truncated_service_health_read_is_partial_and_counts_only_active_outages() {
        let items = vec![
            json!({"name": "AAA-1", "properties": {"status": "Active", "eventType": "ServiceIssue"}}),
            json!({"name": "BBB-2", "properties": {"status": "Active", "eventType": "PlannedMaintenance"}}),
        ];
        let now = "2026-12-25T00:00:00Z";
        let (complete, read) = service_health_read_outcome("sub", &items, false, now);
        assert_eq!((complete.status.as_str(), complete.degraded_items), ("healthy", 1));
        assert!(read.gap.is_none());

        let (truncated, read) = service_health_read_outcome("sub", &items, true, now);
        assert_eq!(read.gap, Some("read_truncated"));
        let merged = merge_multi_subscription_outcomes(vec![truncated]);
        assert_eq!((merged.status.as_str(), merged.coverage.as_str()), ("partial_degraded", "partial"));

        let (unparseable, _) =
            service_health_read_outcome("sub", &[json!({"name": "CCC-3"})], false, now);
        assert_eq!(unparseable.status, "partial_degraded");

        let mut outcomes = vec![complete];
        mark_service_health_degraded(&mut outcomes, "ontology_write_failed:sqlstate_23503");
        assert_eq!(outcomes[0].status, "partial_degraded");
        assert_eq!(outcomes[0].error.as_deref(), Some("ontology_write_failed:sqlstate_23503"));
    }

    #[test]
    fn arm_listing_that_cannot_be_followed_is_incomplete() {
        let follow = json!({"value": [], "nextLink": "https://management.azure.com/next"});
        assert!(arm_next_page(&follow).0.is_some());
        assert!(!arm_next_page(&follow).1);
        assert!(!arm_next_page(&json!({"value": []})).1);
        assert!(arm_next_page(&json!({"value": [], "nextLink": "https://example.com/next"})).1);
        assert!(arm_next_page(&json!({"unexpected": true})).1);
    }

    #[test]
    fn format_arm_http_error_extracts_azure_code_and_sanitizes_body() {
        let body = br#"{"error":{"code":"AuthorizationFailed","message":"The client does not have authorization to perform action 'Microsoft.CostManagement/query/action'.\nDenied."}}"#;
        let formatted = format_arm_http_error(403, body);
        assert!(formatted.starts_with("arm http status 403: AuthorizationFailed:"));
        assert!(!formatted.contains('\n'));
        assert!(formatted.len() <= 270);
        assert_eq!(format_arm_http_error(500, b""), "arm http status 500");
    }
}
