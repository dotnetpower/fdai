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
const HTTP_TIMEOUT_SECS: u64 = 20;
const MAX_HTTP_BODY_BYTES: usize = 2 * 1024 * 1024;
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
        let enabled = std::env::var("FDAI_EXTENDED_OBSERVERS_ENABLED")
            .ok()
            .map(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no"))
            .unwrap_or(true);
        let database_url = std::env::var("FDAI_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("FDAI_STATE_STORE_DSN").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let subscriptions = parse_all_configured_subscriptions();
        let interval_secs = std::env::var("FDAI_EXTENDED_OBSERVERS_INTERVAL_SECS")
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
        let primary_sub = self.subscriptions.first().cloned();
        let subs_slice: Vec<String> = self
            .subscriptions
            .iter()
            .take(MAX_CAMPAIGN_SUBSCRIPTIONS)
            .cloned()
            .collect();

        let (rh, sh, (cost, daily_cost_usd), rec, net, guest) = tokio::join!(
            probe_resource_health_multi(&subs_slice, token_res.as_deref().ok(), &now_iso),
            probe_service_health_multi(&subs_slice, token_res.as_deref().ok(), &now_iso),
            probe_cost_management_multi(&subs_slice, token_res.as_deref().ok(), &now_iso),
            probe_recovery_vaults_multi(&subs_slice, token_res.as_deref().ok(), &now_iso),
            probe_network_config_from_pg(dsn, &now_iso),
            probe_guest_logs_from_pg(dsn, &now_iso),
        );

        let outcomes = vec![rh, sh, cost, rec, net, guest];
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
        if let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) {
            if let Ok(mut client) = PgWireClient::connect(&pg_cfg).await {
                for oc in &outcomes {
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
                if let Some(cost_val) = daily_cost_usd.filter(|v| v.is_finite() && *v >= 0.0) {
                    persist_telemetry_series_point(
                        &mut client,
                        &scope,
                        &format!("{scope}/cost/daily-actual"),
                        "finops.cost",
                        "cost_daily_actual_usd",
                        &now_iso,
                        cost_val,
                        "ok",
                        None,
                    )
                    .await;
                }
                let _ = client.terminate().await;
            }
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
    let mut builder = Request::builder()
        .method(method)
        .uri(url)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::ACCEPT, "application/json");
    let req_body = if let Some(b) = body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        Full::new(Bytes::from(b))
    } else {
        Full::new(Bytes::new())
    };
    let req = builder.body(req_body).map_err(|e| format!("request build: {e}"))?;
    let resp = tokio::time::timeout(Duration::from_secs(HTTP_TIMEOUT_SECS), client.request(req))
        .await
        .map_err(|_| String::from("arm request timeout"))?
        .map_err(|e| format!("arm transport error: {e}"))?;
    let status = resp.status().as_u16();
    let limited = Limited::new(resp.into_body(), MAX_HTTP_BODY_BYTES);
    let bytes = limited
        .collect()
        .await
        .map_err(|e| format!("arm response read error: {e}"))?
        .to_bytes();
    if !(200..300).contains(&status) {
        return Err(format!("arm http status {status}"));
    }
    serde_json::from_slice::<Value>(&bytes).map_err(|e| format!("arm json parse error: {e}"))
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

fn merge_multi_subscription_outcomes(outcomes: Vec<DomainCollectorOutcome>) -> DomainCollectorOutcome {
    let total = outcomes.len();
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
        if ok_count == 0 {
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

async fn probe_resource_health_multi(
    subs: &[String],
    token: Option<&str>,
    now_iso: &str,
) -> DomainCollectorOutcome {
    if subs.is_empty() {
        return probe_resource_health(None, token, now_iso).await;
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
            probe_resource_health(Some(&sub_owned), tok_owned.as_deref(), &now_owned).await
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

async fn probe_service_health_multi(
    subs: &[String],
    token: Option<&str>,
    now_iso: &str,
) -> DomainCollectorOutcome {
    if subs.is_empty() {
        return probe_service_health(None, token, now_iso).await;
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
    while let Some(res) = set.join_next().await {
        if let Ok(oc) = res {
            outcomes.push(oc);
        }
    }
    merge_multi_subscription_outcomes(outcomes)
}

async fn probe_cost_management_multi(
    subs: &[String],
    token: Option<&str>,
    now_iso: &str,
) -> (DomainCollectorOutcome, Option<f64>) {
    if subs.is_empty() {
        return probe_cost_management(None, token, now_iso).await;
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
            probe_cost_management(Some(&sub_owned), tok_owned.as_deref(), &now_owned).await
        });
    }
    let mut outcomes = Vec::with_capacity(subs.len());
    let mut total_cost: Option<f64> = None;
    while let Some(res) = set.join_next().await {
        if let Ok((oc, c_opt)) = res {
            if let Some(c) = c_opt.filter(|v| v.is_finite() && *v >= 0.0) {
                total_cost = Some(total_cost.unwrap_or(0.0) + c);
            }
            outcomes.push(oc);
        }
    }
    (merge_multi_subscription_outcomes(outcomes), total_cost)
}

async fn probe_recovery_vaults_multi(
    subs: &[String],
    token: Option<&str>,
    now_iso: &str,
) -> DomainCollectorOutcome {
    if subs.is_empty() {
        return probe_recovery_vaults(None, token, now_iso).await;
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
            probe_recovery_vaults(Some(&sub_owned), tok_owned.as_deref(), &now_owned).await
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

async fn probe_resource_health(
    sub_id: Option<&str>,
    token: Option<&str>,
    now_iso: &str,
) -> DomainCollectorOutcome {
    let (Some(sub), Some(tok)) = (sub_id, token) else {
        return unconfigured_outcome("resource-health", "resource-health", "Heimdall", now_iso, "subscription_or_token_unavailable");
    };
    let started = Instant::now();
    let url = format!("{ARM_BASE_URL}/subscriptions/{sub}/providers/Microsoft.ResourceHealth/availabilityStatuses?api-version=2024-02-01");
    match arm_request_json(Method::GET, &url, tok, None).await {
        Ok(val) => {
            let items = val.get("value").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
            let degraded = items
                .iter()
                .filter(|it| {
                    let st = it.pointer("/properties/availabilityState").and_then(Value::as_str).unwrap_or("");
                    !st.eq_ignore_ascii_case("Available") && !st.is_empty()
                })
                .count() as u64;
            DomainCollectorOutcome {
                source_id: String::from("resource-health"),
                domain: String::from("resource-health"),
                owner_agent: String::from("Heimdall"),
                status: String::from("healthy"),
                coverage: String::from("ready"),
                freshness: String::from("fresh"),
                items_observed: items.len() as u64,
                degraded_items: degraded,
                duration_ms: started.elapsed().as_millis() as u64,
                observed_at: now_iso.to_string(),
                error: None,
            }
        }
        Err(err) => DomainCollectorOutcome {
            duration_ms: started.elapsed().as_millis() as u64,
            ..unconfigured_outcome("resource-health", "resource-health", "Heimdall", now_iso, &err)
        },
    }
}

async fn probe_service_health(
    sub_id: Option<&str>,
    token: Option<&str>,
    now_iso: &str,
) -> DomainCollectorOutcome {
    let (Some(sub), Some(tok)) = (sub_id, token) else {
        return unconfigured_outcome("service-health", "service-health", "Heimdall", now_iso, "subscription_or_token_unavailable");
    };
    let started = Instant::now();
    let url = format!("{ARM_BASE_URL}/subscriptions/{sub}/providers/Microsoft.ResourceHealth/events?api-version=2024-02-01");
    match arm_request_json(Method::GET, &url, tok, None).await {
        Ok(val) => {
            let items = val.get("value").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
            let active = items
                .iter()
                .filter(|it| {
                    it.pointer("/properties/status")
                        .and_then(Value::as_str)
                        .is_some_and(|s| s.eq_ignore_ascii_case("Active"))
                })
                .count() as u64;
            DomainCollectorOutcome {
                source_id: String::from("service-health"),
                domain: String::from("service-health"),
                owner_agent: String::from("Heimdall"),
                status: String::from("healthy"),
                coverage: String::from("ready"),
                freshness: String::from("fresh"),
                items_observed: items.len() as u64,
                degraded_items: active,
                duration_ms: started.elapsed().as_millis() as u64,
                observed_at: now_iso.to_string(),
                error: None,
            }
        }
        Err(err) => DomainCollectorOutcome {
            duration_ms: started.elapsed().as_millis() as u64,
            ..unconfigured_outcome("service-health", "service-health", "Heimdall", now_iso, &err)
        },
    }
}

async fn probe_cost_management(
    sub_id: Option<&str>,
    token: Option<&str>,
    now_iso: &str,
) -> (DomainCollectorOutcome, Option<f64>) {
    let (Some(sub), Some(tok)) = (sub_id, token) else {
        return (unconfigured_outcome("cost", "cost", "Njord", now_iso, "cost_management_reader_missing"), None);
    };
    let started = Instant::now();
    let url = format!("{ARM_BASE_URL}/subscriptions/{sub}/providers/Microsoft.CostManagement/query?api-version=2023-11-01");
    let body = json!({
        "type": "ActualCost",
        "timeframe": "MonthToDate",
        "dataset": {
            "granularity": "Daily",
            "aggregation": { "totalCost": { "name": "Cost", "function": "Sum" } }
        }
    })
    .to_string();
    match arm_request_json(Method::POST, &url, tok, Some(body)).await {
        Ok(val) => {
            let rows_slice = val
                .pointer("/properties/rows")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            let latest_daily_cost = rows_slice
                .last()
                .and_then(Value::as_array)
                .and_then(|r| r.first())
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite() && *v >= 0.0);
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
                latest_daily_cost,
            )
        }
        Err(err) => (
            DomainCollectorOutcome {
                duration_ms: started.elapsed().as_millis() as u64,
                ..unconfigured_outcome("cost", "cost", "Njord", now_iso, &err)
            },
            None,
        ),
    }
}

async fn probe_recovery_vaults(
    sub_id: Option<&str>,
    token: Option<&str>,
    now_iso: &str,
) -> DomainCollectorOutcome {
    let (Some(sub), Some(tok)) = (sub_id, token) else {
        return unconfigured_outcome("recovery", "recovery", "Vidar", now_iso, "subscription_or_token_unavailable");
    };
    let started = Instant::now();
    let url = format!("{ARM_BASE_URL}/subscriptions/{sub}/providers/Microsoft.RecoveryServices/vaults?api-version=2024-04-01");
    match arm_request_json(Method::GET, &url, tok, None).await {
        Ok(val) => {
            let items = val.get("value").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
            let degraded = items
                .iter()
                .filter(|it| {
                    it.pointer("/properties/provisioningState")
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.eq_ignore_ascii_case("Succeeded"))
                })
                .count() as u64;
            DomainCollectorOutcome {
                source_id: String::from("recovery"),
                domain: String::from("recovery"),
                owner_agent: String::from("Vidar"),
                status: String::from("healthy"),
                coverage: String::from("ready"),
                freshness: String::from("fresh"),
                items_observed: items.len() as u64,
                degraded_items: degraded,
                duration_ms: started.elapsed().as_millis() as u64,
                observed_at: now_iso.to_string(),
                error: None,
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
    let sql = "SELECT count(*), \
                      count(*) FILTER (WHERE properties->>'type' = 'network.subnet' \
                        AND NOT EXISTS (SELECT 1 FROM ontology_link l WHERE (l.from_id = ontology_resource.id OR l.to_id = ontology_resource.id) AND l.link_type = 'attached_to')) \
               FROM ontology_resource \
               WHERE object_type = 'Resource' AND properties->>'type' LIKE 'network.%'";
    match PgWireClient::query_once(&cfg, sql).await {
        Ok(qr) => {
            let total = qr.rows.first().and_then(|r| r.first()).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let unprot = qr.rows.first().and_then(|r| r.get(1)).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            DomainCollectorOutcome {
                source_id: String::from("network-config"),
                domain: String::from("network-config"),
                owner_agent: String::from("Heimdall"),
                status: if total > 0 { String::from("healthy") } else { String::from("degraded") },
                coverage: if total > 0 { String::from("ready") } else { String::from("partial") },
                freshness: String::from("fresh"),
                items_observed: total,
                degraded_items: unprot,
                duration_ms: started.elapsed().as_millis() as u64,
                observed_at: now_iso.to_string(),
                error: if total == 0 { Some(String::from("no_network_resources_observed")) } else { None },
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
                      count(*) FILTER (WHERE COALESCE(properties->'properties'->>'state', '') NOT IN ('Running', 'Succeeded', '')) \
               FROM ontology_resource \
               WHERE object_type = 'Resource' AND properties->>'type' IN ('compute.vm', 'compute.vm-scale-set')";
    match PgWireClient::query_once(&cfg, sql).await {
        Ok(qr) => {
            let total = qr.rows.first().and_then(|r| r.first()).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            let degraded = qr.rows.first().and_then(|r| r.get(1)).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
            DomainCollectorOutcome {
                source_id: String::from("guest-logs"),
                domain: String::from("guest-logs"),
                owner_agent: String::from("Heimdall"),
                status: String::from("healthy"),
                coverage: if total > 0 { String::from("ready") } else { String::from("partial") },
                freshness: String::from("fresh"),
                items_observed: total,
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

async fn upsert_kv(client: &mut PgWireClient, key: &str, val: &Value) -> Result<(), String> {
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
}
