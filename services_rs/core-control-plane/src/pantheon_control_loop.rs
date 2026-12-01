//! Constitutional Pure-Rust Pantheon Event-Driven Control Loop.
//!
//! Enforces FDAI Constitution & Agent Pantheon invariants:
//! - Event choreography ONLY via typed pub/sub (`PantheonEventBus` + Redpanda Kafka bridge);
//!   zero direct agent-to-agent calls or shared mutable workflow state.
//! - Single-writer topic ownership enforced at runtime (`assert_can_publish`):
//!   - `Huginn`   -> `object.event`, `object.change` (ingress, normalize, dedup, correlate)
//!   - `Heimdall` -> `object.drift`, `object.anomaly` (observation & drift detection)
//!   - `Forseti`  -> `object.verdict`, `object.security-event` (T0 Policy-as-Code OPA/Rego
//!                   + T1 abstain + Risk Gate in Shadow mode; NEVER executes)
//!   - `Saga`     -> `object.audit-entry` (SOLE writer of PostgreSQL `audit_log` hash chain
//!                   + `fdai.pipeline.stages` broadcast; hard dependency)
//! - Policy-as-Code SSOT: evaluates real `policies/**/*.rego` via OPA (`opa eval`), honoring
//!   `operator-state:governance:rule-activations` overrides (never mutating `.rego` files) and
//!   honestly abstaining whenever required ARM properties are unmeasured.

#![deny(clippy::all)]

use fdai_adapter_kafka::{KafkaBrokerConfig, KafkaWireClient};
use fdai_http_runtime::axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use fdai_http_runtime::format_utc_rfc3339_now;
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::ring::digest::{digest, SHA256};
use fdai_http_runtime::serde::Serialize;
use fdai_http_runtime::serde_json::{self, json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::{broadcast, mpsc, RwLock};

pub const TOPIC_OBJECT_EVENT: &str = "object.event";
pub const TOPIC_OBJECT_CHANGE: &str = "object.change";
pub const TOPIC_OBJECT_DRIFT: &str = "object.drift";
pub const TOPIC_OBJECT_VERDICT: &str = "object.verdict";
pub const TOPIC_OBJECT_AUDIT: &str = "object.audit-entry";
pub const RULE_ACTIVATIONS_KV_KEY: &str = "operator-state:governance:rule-activations";
pub const PANTHEON_EVALUATOR_IDENTITY: &str = "fdai.pantheon.forseti.t0_opa";
const SAGA_AUDIT_ADVISORY_LOCK_KEY: i64 = 7_301_948_102;
const DEFAULT_SCAN_INTERVAL_SECS: u64 = 120;
const MIN_SCAN_INTERVAL_SECS: u64 = 30;
const MAX_SCAN_INTERVAL_SECS: u64 = 600;
const MAX_STATE_KV_FINDINGS: usize = 40;
const MAX_SAGA_VERDICT_AUDITS_PER_SCAN: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PantheonAgent {
    Huginn,
    Heimdall,
    Forseti,
    Saga,
}

impl PantheonAgent {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Huginn => "Huginn",
            Self::Heimdall => "Heimdall",
            Self::Forseti => "Forseti",
            Self::Saga => "Saga",
        }
    }
}

/// Runtime enforcement of single-writer topic ownership (agent-pantheon.instructions.md §3.1).
pub fn assert_can_publish(agent: PantheonAgent, topic: &str) -> Result<(), String> {
    let allowed = matches!(
        (agent, topic),
        (PantheonAgent::Huginn, TOPIC_OBJECT_EVENT | TOPIC_OBJECT_CHANGE)
            | (PantheonAgent::Heimdall, TOPIC_OBJECT_DRIFT)
            | (PantheonAgent::Forseti, TOPIC_OBJECT_VERDICT)
            | (PantheonAgent::Saga, TOPIC_OBJECT_AUDIT)
    );
    if allowed {
        Ok(())
    } else {
        Err(format!(
            "pantheon single-writer violation: {} cannot publish to {topic}",
            agent.as_str()
        ))
    }
}

#[derive(Debug, Clone)]
pub struct RelayChangeNotification {
    pub resource_id: String,
    pub resource_type: String,
    pub change_kind: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PantheonEnvelope {
    pub event_id: String,
    pub correlation_id: String,
    pub idempotency_key: String,
    pub topic: String,
    pub publisher: String,
    pub emitted_at: String,
    pub payload: Value,
}

#[derive(Clone)]
pub struct PantheonEventBus {
    change_tx: broadcast::Sender<PantheonEnvelope>,
    verdict_tx: broadcast::Sender<PantheonEnvelope>,
    audit_tx: broadcast::Sender<PantheonEnvelope>,
    kafka_bootstrap: Option<String>,
    objects_topic: String,
    stages_topic: String,
}

impl PantheonEventBus {
    #[must_use]
    pub fn from_env() -> Self {
        let (change_tx, _) = broadcast::channel(512);
        let (verdict_tx, _) = broadcast::channel(512);
        let (audit_tx, _) = broadcast::channel(256);
        let kafka_bootstrap = std::env::var("FDAI_KAFKA_BOOTSTRAP_SERVERS")
            .ok()
            .or_else(|| std::env::var("KAFKA_BOOTSTRAP_SERVERS").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let objects_topic = std::env::var("FDAI_PANTHEON_OBJECT_TOPIC")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| String::from("fdai.pantheon.objects"));
        let stages_topic = std::env::var("FDAI_STAGE_TOPIC")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| String::from("fdai.pipeline.stages"));
        Self {
            change_tx,
            verdict_tx,
            audit_tx,
            kafka_bootstrap,
            objects_topic,
            stages_topic,
        }
    }

    pub fn publish(
        &self,
        agent: PantheonAgent,
        topic: &str,
        envelope: PantheonEnvelope,
    ) -> Result<(), String> {
        assert_can_publish(agent, topic)?;
        match topic {
            TOPIC_OBJECT_CHANGE | TOPIC_OBJECT_EVENT => {
                let _ = self.change_tx.send(envelope.clone());
            }
            TOPIC_OBJECT_VERDICT => {
                let _ = self.verdict_tx.send(envelope.clone());
            }
            TOPIC_OBJECT_AUDIT => {
                let _ = self.audit_tx.send(envelope.clone());
            }
            _ => {}
        }
        if let Some(ref broker) = self.kafka_bootstrap {
            let broker_addr = broker.clone();
            let kafka_topic = if topic == TOPIC_OBJECT_AUDIT {
                self.stages_topic.clone()
            } else {
                self.objects_topic.clone()
            };
            let key = envelope.correlation_id.clone();
            let payload_bytes = serde_json::to_vec(&envelope).unwrap_or_default();
            tokio::spawn(async move {
                let cfg = KafkaBrokerConfig {
                    broker_addr,
                    client_id: String::from("fdai-core-pantheon"),
                    dlq_topic: String::from("fdai.dlq"),
                    use_tls: false,
                };
                if let Ok(mut client) = KafkaWireClient::connect(&cfg).await {
                    let _ = client
                        .produce_v0(&kafka_topic, 0, key.as_bytes(), &payload_bytes)
                        .await;
                }
            });
        }
        Ok(())
    }

    pub fn subscribe_changes(&self) -> broadcast::Receiver<PantheonEnvelope> {
        self.change_tx.subscribe()
    }

    pub fn subscribe_verdicts(&self) -> broadcast::Receiver<PantheonEnvelope> {
        self.verdict_tx.subscribe()
    }
}

#[derive(Debug, Clone)]
pub struct PantheonLoopConfig {
    pub enabled: bool,
    pub database_url: Option<String>,
    pub policies_dir: PathBuf,
    pub opa_bin: Option<PathBuf>,
    pub scan_interval_secs: u64,
}

impl PantheonLoopConfig {
    #[must_use]
    pub fn from_env() -> Self {
        let enabled = std::env::var("FDAI_PANTHEON_LOOP_ENABLED")
            .ok()
            .or_else(|| std::env::var("FDAI_RULE_EVALUATOR_ENABLED").ok())
            .map(|v| {
                let low = v.trim().to_ascii_lowercase();
                !matches!(low.as_str(), "0" | "false" | "off" | "no" | "disabled")
            })
            .unwrap_or(true);

        let database_url = std::env::var("FDAI_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("FDAI_STATE_STORE_DSN").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let policies_dir = std::env::var("FDAI_POLICIES_DIR")
            .ok()
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .or_else(|| {
                let cwd = PathBuf::from("policies");
                if cwd.is_dir() {
                    Some(cwd)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| PathBuf::from("policies"));

        let opa_bin = resolve_opa_binary();

        let scan_interval_secs = std::env::var("FDAI_PANTHEON_SCAN_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_SCAN_INTERVAL_SECS)
            .clamp(MIN_SCAN_INTERVAL_SECS, MAX_SCAN_INTERVAL_SECS);

        Self {
            enabled,
            database_url,
            policies_dir,
            opa_bin,
            scan_interval_secs,
        }
    }
}

fn resolve_opa_binary() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("FDAI_OPA_BIN") {
        let p = PathBuf::from(explicit.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let local_opa = PathBuf::from(home).join(".local/bin/opa");
        if local_opa.is_file() {
            return Some(local_opa);
        }
    }
    for cand in ["/usr/local/bin/opa", "/usr/bin/opa"] {
        let p = PathBuf::from(cand);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct PantheonControlLoopSnapshot {
    pub enabled: bool,
    pub running: bool,
    pub execution_authority: bool,
    pub policy_engine: String,
    pub opa_available: bool,
    pub kafka_configured: bool,
    pub mode: String,
    pub scan_interval_secs: u64,
    pub last_cycle_at: Option<String>,
    pub last_duration_ms: Option<u64>,
    pub last_status: String,
    pub last_error: Option<String>,
    pub huginn_events_published: u64,
    pub forseti_t0_evaluated_resources: usize,
    pub forseti_t0_violations: usize,
    pub forseti_t0_compliant: usize,
    pub forseti_t0_abstained: usize,
    pub saga_audit_entries_written: u64,
    pub saga_last_seq: Option<i64>,
    pub total_cycles: u64,
}

#[derive(Clone)]
pub struct PantheonControlLoopState {
    config: Arc<PantheonLoopConfig>,
    bus: PantheonEventBus,
    relay_tx: mpsc::Sender<RelayChangeNotification>,
    relay_rx: Arc<tokio::sync::Mutex<Option<mpsc::Receiver<RelayChangeNotification>>>>,
    snapshot: Arc<RwLock<PantheonControlLoopSnapshot>>,
    cycle_in_flight: Arc<AtomicBool>,
    hot_calibration: Arc<
        RwLock<BTreeMap<String, fdai_domain_core::higher_order_monitor::HotDomainCalibrationState>>,
    >,
    hot_seq: Arc<AtomicU64>,
}

struct InFlightGuard<'a>(&'a AtomicBool);
impl Drop for InFlightGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl PantheonControlLoopState {
    #[must_use]
    pub fn from_env() -> Self {
        let cfg = PantheonLoopConfig::from_env();
        let bus = PantheonEventBus::from_env();
        let (relay_tx, relay_rx) = mpsc::channel(256);
        let opa_available = cfg.opa_bin.is_some() && cfg.policies_dir.is_dir();
        let snap = PantheonControlLoopSnapshot {
            enabled: cfg.enabled && cfg.database_url.is_some(),
            running: false,
            execution_authority: false,
            policy_engine: if opa_available {
                String::from("opa-rego:policies/**/*.rego")
            } else {
                String::from("opa-unavailable:fail-closed-abstain")
            },
            opa_available,
            kafka_configured: bus.kafka_bootstrap.is_some(),
            mode: String::from("shadow"),
            scan_interval_secs: cfg.scan_interval_secs,
            last_status: String::from("pending"),
            ..PantheonControlLoopSnapshot::default()
        };
        Self {
            config: Arc::new(cfg),
            bus,
            relay_tx,
            relay_rx: Arc::new(tokio::sync::Mutex::new(Some(relay_rx))),
            snapshot: Arc::new(RwLock::new(snap)),
            cycle_in_flight: Arc::new(AtomicBool::new(false)),
            hot_calibration: Arc::new(RwLock::new(BTreeMap::new())),
            hot_seq: Arc::new(AtomicU64::new(1)),
        }
    }

    #[must_use]
    pub fn relay_sender(&self) -> mpsc::Sender<RelayChangeNotification> {
        self.relay_tx.clone()
    }

    /// Spawns the independent Pantheon agent tasks (Huginn, Forseti, Saga) communicating
    /// exclusively over `PantheonEventBus` + Redpanda Kafka.
    pub fn spawn_pantheon_agents(&self) {
        if !self.config.enabled || self.config.database_url.is_none() {
            return;
        }
        self.spawn_saga_agent();
        self.spawn_forseti_agent();
        self.spawn_huginn_agent();
    }

    fn spawn_saga_agent(&self) {
        let bus = self.bus.clone();
        let cfg = Arc::clone(&self.config);
        let snapshot = Arc::clone(&self.snapshot);
        let mut rx = bus.subscribe_verdicts();
        tokio::spawn(async move {
            let mut last_verdict_sig: BTreeMap<String, String> = BTreeMap::new();
            loop {
                let env = match rx.recv().await {
                    Ok(e) => e,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                let Some(dsn) = cfg.database_url.as_deref() else {
                    continue;
                };
                let resource_ref = env
                    .payload
                    .get("resource_ref")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let verdict_sig = format!(
                    "{}|{}|{}",
                    env.payload.get("tier").and_then(Value::as_str).unwrap_or("t0"),
                    env.payload.get("gate_route").and_then(Value::as_str).unwrap_or("abstain"),
                    env.payload.get("rule_id").and_then(Value::as_str).unwrap_or("")
                );
                let is_cycle_summary = env
                    .payload
                    .get("kind")
                    .and_then(Value::as_str)
                    .is_some_and(|k| k == "cycle_summary");
                if !is_cycle_summary && !resource_ref.is_empty() {
                    if last_verdict_sig.get(&resource_ref) == Some(&verdict_sig) {
                        continue;
                    }
                    last_verdict_sig.insert(resource_ref.clone(), verdict_sig);
                }

                match saga_append_audit_entry(dsn, &env).await {
                    Ok((seq, entry_hash)) => {
                        {
                            let mut s = snapshot.write().await;
                            s.saga_audit_entries_written += 1;
                            s.saga_last_seq = Some(seq);
                        }
                        let audit_env = PantheonEnvelope {
                            event_id: env.event_id.clone(),
                            correlation_id: env.correlation_id.clone(),
                            idempotency_key: format!("saga-audit:{seq}"),
                            topic: String::from(TOPIC_OBJECT_AUDIT),
                            publisher: String::from(PantheonAgent::Saga.as_str()),
                            emitted_at: format_utc_rfc3339_now(),
                            payload: json!({
                                "seq": seq,
                                "entry_hash": entry_hash,
                                "verdict_event_id": env.event_id,
                                "action_kind": env.payload.get("action_kind").cloned().unwrap_or_else(|| json!("control_loop.t0_evaluate")),
                                "resource_ref": env.payload.get("resource_ref").cloned().unwrap_or(Value::Null),
                                "resource_type": env.payload.get("resource_type").cloned().unwrap_or(Value::Null),
                                "gate_route": env.payload.get("gate_route").cloned().unwrap_or_else(|| json!("abstain")),
                                "tier": env.payload.get("tier").cloned().unwrap_or_else(|| json!("t0")),
                                "mode": "shadow",
                            }),
                        };
                        let _ = bus.publish(PantheonAgent::Saga, TOPIC_OBJECT_AUDIT, audit_env);
                    }
                    Err(err) => {
                        eprintln!("[pantheon:Saga] audit_log append failed (fail-safe shadow maintained): {err}");
                    }
                }
            }
        });
    }

    fn spawn_forseti_agent(&self) {
        let state = self.clone();
        let mut rx = self.bus.subscribe_changes();
        tokio::spawn(async move {
            loop {
                let env = match rx.recv().await {
                    Ok(e) => e,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                // Batch-drain queued Huginn change envelopes (short coalesce window) so
                // Forseti runs one bounded OPA evaluation pass per burst.
                let mut changed_ids: BTreeSet<String> = BTreeSet::new();
                if let Some(rid) = env.payload.get("resource_id").and_then(Value::as_str) {
                    if !rid.is_empty() && rid != "*" {
                        changed_ids.insert(rid.to_string());
                    }
                }
                let is_full_reconcile = env
                    .payload
                    .get("reconcile_all")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                while let Ok(next_env) = rx.try_recv() {
                    if let Some(rid) = next_env.payload.get("resource_id").and_then(Value::as_str) {
                        if !rid.is_empty() && rid != "*" {
                            changed_ids.insert(rid.to_string());
                        }
                    }
                }
                let filter_ids = if is_full_reconcile || changed_ids.is_empty() {
                    None
                } else {
                    Some(changed_ids)
                };
                let _ = state.run_forseti_t0_pass(filter_ids, &env.correlation_id).await;
            }
        });
    }

    fn spawn_huginn_agent(&self) {
        let bus = self.bus.clone();
        let cfg = Arc::clone(&self.config);
        let snapshot = Arc::clone(&self.snapshot);
        let relay_rx_holder = Arc::clone(&self.relay_rx);
        tokio::spawn(async move {
            let mut relay_rx = relay_rx_holder.lock().await.take();
            let interval = Duration::from_secs(cfg.scan_interval_secs);
            let mut ticker = tokio::time::interval(interval);
            // Allow observer & server startup before first Huginn reconciliation tick.
            tokio::time::sleep(Duration::from_secs(4)).await;

            loop {
                let relay_item: Option<RelayChangeNotification> = if let Some(ref mut rx) = relay_rx {
                    tokio::select! {
                        biased;
                        maybe = rx.recv() => maybe,
                        _ = ticker.tick() => None,
                    }
                } else {
                    ticker.tick().await;
                    None
                };

                let now_iso = format_utc_rfc3339_now();
                let (resource_id, resource_type, change_kind, source, reconcile_all) =
                    if let Some(n) = relay_item {
                        (n.resource_id, n.resource_type, n.change_kind, n.source, false)
                    } else {
                        (
                            String::from("*"),
                            String::from("inventory.reconcile"),
                            String::from("reconcile"),
                            String::from("fdai.pantheon.huginn.periodic"),
                            true,
                        )
                    };
                let corr_seed = format!("huginn:{resource_id}:{change_kind}:{now_iso}");
                let event_id = deterministic_uuid_v4(&corr_seed);
                let idem_key = format!("huginn:{change_kind}:{resource_id}:{}", current_unix_secs() / 30);
                let env = PantheonEnvelope {
                    event_id: event_id.clone(),
                    correlation_id: event_id,
                    idempotency_key: idem_key,
                    topic: String::from(TOPIC_OBJECT_CHANGE),
                    publisher: String::from(PantheonAgent::Huginn.as_str()),
                    emitted_at: now_iso,
                    payload: json!({
                        "resource_id": resource_id,
                        "resource_type": resource_type,
                        "change_kind": change_kind,
                        "source": source,
                        "reconcile_all": reconcile_all,
                    }),
                };
                if bus.publish(PantheonAgent::Huginn, TOPIC_OBJECT_CHANGE, env).is_ok() {
                    let mut s = snapshot.write().await;
                    s.huginn_events_published += 1;
                }
            }
        });
    }

    pub async fn trigger_reconcile_now(&self) -> PantheonControlLoopSnapshot {
        let now_iso = format_utc_rfc3339_now();
        let event_id = deterministic_uuid_v4(&format!("manual-reconcile:{now_iso}"));
        let _ = self.run_forseti_t0_pass(None, &event_id).await;
        self.snapshot.read().await.clone()
    }

    async fn run_forseti_t0_pass(
        &self,
        filter_ids: Option<BTreeSet<String>>,
        correlation_id: &str,
    ) -> Result<(), String> {
        if self
            .cycle_in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok(());
        }
        let _guard = InFlightGuard(&self.cycle_in_flight);
        {
            let mut s = self.snapshot.write().await;
            s.running = true;
        }

        let started = Instant::now();
        let now_iso = format_utc_rfc3339_now();
        let dsn = self
            .config
            .database_url
            .as_deref()
            .ok_or_else(|| String::from("database_url_unconfigured"))?;

        let result = forseti_evaluate_with_opa(
            dsn,
            self.config.opa_bin.as_deref(),
            &self.config.policies_dir,
            filter_ids.as_ref(),
            &now_iso,
        )
        .await;

        let duration_ms = started.elapsed().as_millis() as u64;
        match result {
            Ok(report) => {
                // Publish typed `object.verdict` envelopes onto PantheonEventBus so Saga
                // records them in the canonical `audit_log` hash chain.
                for verdict_ev in report.verdict_events.iter().take(MAX_SAGA_VERDICT_AUDITS_PER_SCAN) {
                    let ev_id = deterministic_uuid_v4(&format!(
                        "verdict:{}:{}:{}:{}",
                        verdict_ev.resource_ref,
                        verdict_ev.rule_id,
                        verdict_ev.gate_route,
                        current_unix_secs() / 300
                    ));
                    let observed_fields = usize::from(!verdict_ev.observation.trim().is_empty())
                        + usize::from(!verdict_ev.reason.trim().is_empty())
                        + usize::from(!verdict_ev.resource_type.trim().is_empty());
                    let domain_brier_ema = {
                        let mut cal_map = self.hot_calibration.write().await;
                        let cal = cal_map
                            .entry(verdict_ev.rule_id.clone())
                            .or_insert_with(|| {
                                fdai_domain_core::higher_order_monitor::HotDomainCalibrationState::new(
                                    &verdict_ev.rule_id,
                                )
                            });
                        cal.rolling_brier_ema
                    };
                    let hot_seq = self.hot_seq.fetch_add(1, Ordering::Relaxed);
                    let (hot_gate_route, hot_binding, hot_adj) = evaluate_forseti_verdict_hot(
                        &verdict_ev.rule_id,
                        &verdict_ev.resource_ref,
                        &verdict_ev.gate_route,
                        observed_fields,
                        domain_brier_ema,
                        hot_seq,
                    );
                    let env = PantheonEnvelope {
                        event_id: ev_id,
                        correlation_id: correlation_id.to_string(),
                        idempotency_key: format!(
                            "forseti:t0:{}:{}:{}",
                            verdict_ev.rule_id,
                            verdict_ev.resource_ref,
                            verdict_ev.gate_route
                        ),
                        topic: String::from(TOPIC_OBJECT_VERDICT),
                        publisher: String::from(PantheonAgent::Forseti.as_str()),
                        emitted_at: now_iso.clone(),
                        payload: json!({
                            "kind": "resource_verdict",
                            "action_kind": verdict_ev.action_kind,
                            "actor": "fdai.pantheon.forseti",
                            "producer_principal": "Forseti",
                            "tier": verdict_ev.tier,
                            "gate_route": hot_gate_route,
                            "base_gate_route": verdict_ev.gate_route,
                            "mode": "shadow",
                            "rule_id": verdict_ev.rule_id,
                            "severity": verdict_ev.severity,
                            "resource_id": verdict_ev.resource_ref,
                            "target_resource_ref": verdict_ev.resource_ref,
                            "resource_ref": verdict_ev.resource_ref,
                            "resource_name": verdict_ev.resource_name,
                            "resource_type": verdict_ev.resource_type,
                            "reason": verdict_ev.reason,
                            "observation": verdict_ev.observation,
                            "policy_engine": "opa-rego",
                            "hot_meta": {
                                "s1_state_id": hot_binding.s1_state_id,
                                "h2_observation_id": hot_binding.h2_observation_id,
                                "fok_score": hot_binding.fok_score,
                                "edge_completeness": hot_binding.edge_completeness,
                                "tot_active": hot_binding.tot_active,
                                "recommended_sweeps": hot_binding.recommended_sweeps,
                                "recurrent_convergence": hot_binding.recurrent_convergence,
                                "live_state_drift_linf": hot_binding.live_state_drift_linf,
                                "misrepresentation_blocked": hot_binding.misrepresentation_blocked,
                                "calibrated_confidence": hot_adj.folded_confidence,
                                "downgraded": hot_adj.downgraded,
                                "receipt_digest": hot_binding.receipt_digest,
                                "phenomenal_consciousness_proven": false,
                                "execution_authority": false,
                            },
                            "execution_authority": false,
                        }),
                    };
                    let _ = self
                        .bus
                        .publish(PantheonAgent::Forseti, TOPIC_OBJECT_VERDICT, env);
                }

                // Publish bounded cycle measurement summary to Saga when any change or first cycle ran.
                let is_first_cycle = self.snapshot.read().await.total_cycles == 0;
                if is_first_cycle || report.newly_opened > 0 || report.newly_resolved > 0 || filter_ids.is_some() {
                    let sum_id = deterministic_uuid_v4(&format!("cycle-summary:{now_iso}"));
                    let sum_env = PantheonEnvelope {
                        event_id: sum_id,
                        correlation_id: correlation_id.to_string(),
                        idempotency_key: format!("forseti:cycle:{}", current_unix_secs() / 60),
                        topic: String::from(TOPIC_OBJECT_VERDICT),
                        publisher: String::from(PantheonAgent::Forseti.as_str()),
                        emitted_at: now_iso.clone(),
                        payload: json!({
                            "kind": "cycle_summary",
                            "action_kind": "measurement.control_loop.v1",
                            "actor": "fdai.pantheon.forseti",
                            "producer_principal": "Forseti",
                            "owner_agent": "Forseti",
                            "tier": "t0",
                            "gate_route": if report.open_findings > 0 { "hil" } else { "compliant" },
                            "mode": "shadow",
                            "event_type": "pantheon.t0_rego_evaluation",
                            "resource_type": "governance.policy-bundle",
                            "resource_id": "policies/**/*.rego",
                            "target_resource_ref": "policies/**/*.rego",
                            "resource_ref": "policies/**/*.rego",
                            "resources_evaluated": report.resources_evaluated,
                            "open_findings": report.open_findings,
                            "newly_opened": report.newly_opened,
                            "newly_resolved": report.newly_resolved,
                            "compliant_checks": report.compliant_checks,
                            "abstained_checks": report.abstained_checks,
                            "duration_ms": duration_ms,
                            "reason": format!(
                                "t0_opa_eval:resources={},open={},+{},-{},compliant={},abstained={}",
                                report.resources_evaluated,
                                report.open_findings,
                                report.newly_opened,
                                report.newly_resolved,
                                report.compliant_checks,
                                report.abstained_checks,
                            ),
                            "policy_engine": "opa-rego",
                            "execution_authority": false,
                        }),
                    };
                    let _ = self
                        .bus
                        .publish(PantheonAgent::Forseti, TOPIC_OBJECT_VERDICT, sum_env);
                }

                eprintln!(
                    "[pantheon:Forseti] T0 OPA/Rego cycle ok: resources={} open={} (+{} -{}) compliant={} abstained={} verdicts_emitted={} ({}ms)",
                    report.resources_evaluated,
                    report.open_findings,
                    report.newly_opened,
                    report.newly_resolved,
                    report.compliant_checks,
                    report.abstained_checks,
                    report.verdict_events.len(),
                    duration_ms,
                );

                let mut s = self.snapshot.write().await;
                s.running = false;
                s.last_cycle_at = Some(now_iso);
                s.last_duration_ms = Some(duration_ms);
                s.last_status = String::from("ok");
                s.last_error = None;
                s.forseti_t0_evaluated_resources = report.resources_evaluated;
                s.forseti_t0_violations = report.open_findings;
                s.forseti_t0_compliant = report.compliant_checks;
                s.forseti_t0_abstained = report.abstained_checks;
                s.total_cycles += 1;
                Ok(())
            }
            Err(err) => {
                eprintln!("[pantheon:Forseti] T0 OPA/Rego cycle error: {err}");
                let mut s = self.snapshot.write().await;
                s.running = false;
                s.last_cycle_at = Some(now_iso);
                s.last_duration_ms = Some(duration_ms);
                s.last_status = String::from("abstained");
                s.last_error = Some(err.clone());
                s.total_cycles += 1;
                Err(err)
            }
        }
    }
}

pub fn build_pantheon_control_loop_routes(state: PantheonControlLoopState) -> Router {
    Router::new()
        .route("/internal/pantheon/control-loop/status", get(handle_pantheon_status))
        .route("/internal/pantheon/control-loop/run", post(handle_pantheon_run))
        .route("/internal/rules/evaluator/status", get(handle_pantheon_status))
        .route("/internal/rules/evaluator/run", post(handle_pantheon_run))
        .with_state(state)
}

async fn handle_pantheon_status(State(state): State<PantheonControlLoopState>) -> impl IntoResponse {
    let snap = state.snapshot.read().await.clone();
    (StatusCode::OK, Json(snap))
}

async fn handle_pantheon_run(State(state): State<PantheonControlLoopState>) -> impl IntoResponse {
    let snap = state.trigger_reconcile_now().await;
    (StatusCode::OK, Json(json!({ "ok": snap.last_error.is_none(), "snapshot": snap })))
}

#[derive(Debug, Clone)]
struct RuleMeta {
    rule_id: String,
    pkg_key: (String, String),
    severity: String,
    category: String,
    title: String,
    enabled: bool,
}

#[derive(Debug, Clone)]
struct ProjectedRegoInput {
    resource_ref: String,
    resource_name: String,
    resource_type: String,
    rego_input: Value,
    observed_props: BTreeSet<String>,
}

#[derive(Debug, Clone)]
struct VerdictEvent {
    action_kind: String,
    tier: String,
    gate_route: String,
    rule_id: String,
    severity: String,
    resource_ref: String,
    resource_name: String,
    resource_type: String,
    reason: String,
    observation: String,
}

struct ForsetiEvalReport {
    resources_evaluated: usize,
    open_findings: usize,
    newly_opened: usize,
    newly_resolved: usize,
    compliant_checks: usize,
    abstained_checks: usize,
    verdict_events: Vec<VerdictEvent>,
}

/// Maps `policies/<dir>/<file>.rego` reference to `(dir, file_stem)` matching `data.fdai.<dir>.<stem>`.
fn policy_ref_to_package_key(reference: &str) -> Option<(String, String)> {
    let trimmed = reference.trim().trim_start_matches("policies/");
    let (dir, file) = trimmed.split_once('/')?;
    let stem = file.strip_suffix(".rego")?;
    if dir.is_empty() || stem.is_empty() {
        return None;
    }
    Some((dir.to_string(), stem.to_string()))
}

/// Required observed property keys per Rego rule so Forseti abstains honestly when an ARM
/// property was not projected (prevents `!= true` false positives on unmeasured fields).
fn required_observed_prop_for_rule(rule_id: &str) -> Option<&'static str> {
    match rule_id {
        "compute.vm.environment-tag.required"
        | "resource-group.environment-tag.required"
        | "resource-group.owner-tag.required"
        | "resource-group.cost-center-tag.required"
        | "object-storage.owner-tag.required"
        | "object-storage.cost-center-tag.required" => Some("tags"),
        "compute.vm.managed-identity.assigned" => Some("identity_type"),
        "object-storage.https-only.required" => Some("enable_https_traffic_only"),
        "object-storage.public-access.deny" => Some("public_access"),
        "object-storage.shared-key-access.disabled" => Some("allow_shared_key_access"),
        "object-storage.min-tls-version" => Some("min_tls_version"),
        "object-storage.private-endpoint.required" => Some("public_network_access_enabled"),
        "object-storage.encryption-at-rest.required" => Some("infrastructure_encryption_enabled"),
        "object-storage.soft-delete-blob" => Some("blob_soft_delete_enabled"),
        "object-storage.versioning-enabled" => Some("blob_versioning_enabled"),
        "secret-store.public-network-access.disabled" => Some("public_network_access_enabled"),
        "secret-store.purge-protection.enabled" => Some("purge_protection_enabled"),
        "secret-store.rbac-authorization.enabled" => Some("rbac_authorization_enabled"),
        "secret-store.soft-delete.enabled" => Some("soft_delete_enabled"),
        "secret-store.rotation-overdue" => Some("age_days"),
        "kubernetes-cluster.rbac-enabled" => Some("azure_rbac_enabled"),
        "kubernetes-cluster.private-cluster" => Some("private_cluster_enabled"),
        "kubernetes-cluster.network-policy" => Some("network_policy"),
        "kubernetes-node-pool.multi-zone" => Some("availability_zones"),
        "compute.vm-scale-set.zone-redundancy" | "cache.zone-redundant" => Some("zones"),
        "network.nsg.no-internet-inbound-rdp" | "network.nsg.no-internet-inbound-ssh" => {
            Some("inbound_security_rules")
        }
        "network.nsg.no-inbound-any-rdp" | "network.nsg.no-inbound-any-ssh" => Some("security_rules"),
        "network.vnet.ddos-plan.required" => Some("ddos_protection_plan_id"),
        "postgresql-server.high-availability" => Some("ha_mode"),
        "postgresql-server.ssl-enforcement" => Some("ssl_enforcement"),
        "postgresql-server.encryption-at-rest" => Some("encryption_at_rest_enabled"),
        "postgresql-server.point-in-time-restore" => Some("backup_retention_days"),
        "sql-database.tde-required" => Some("tde_enabled"),
        "sql-database.audit-enabled" => Some("audit_enabled"),
        "sql-database.zone-redundant" => Some("zone_redundant"),
        "sql-database.geo-redundant-backup" => Some("geo_redundant_backup_enabled"),
        "disk.snapshot-policy.required" => Some("snapshot_policy_present"),
        r if r.ends_with(".diagnostic-settings-required") => Some("diagnostic_settings"),
        r if r.contains("role-assignment") => Some("role_assignments"),
        "llm-endpoint.t2-proposer-unavailable" => Some("event_type"),
        "ops.change-summary" => Some("request_kind"),
        _ => None,
    }
}

/// Projects an `ontology_resource` JSON envelope into canonical Rego `input.resource`
/// and returns the exact set of genuinely observed property keys.
fn project_resource_for_rego(id: &str, envelope: &Value) -> Option<ProjectedRegoInput> {
    let rt = envelope
        .get("type")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())?;
    let name = envelope
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(id)
        .to_string();
    let inner = envelope.get("properties").unwrap_or(&Value::Null);
    let arm = inner.get("properties").unwrap_or(&Value::Null);

    let mut props = Map::new();
    let mut observed = BTreeSet::new();

    // Tags are always observed for ARM resources (an absent tag map means no tags on the resource).
    let tags_val = inner
        .get("tags")
        .filter(|v| v.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}));
    props.insert(String::from("tags"), tags_val);
    observed.insert(String::from("tags"));

    // Identity type on VMs
    if rt == "compute.vm" {
        let id_type = inner
            .get("identity_type")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("None");
        props.insert(String::from("identity_type"), Value::String(id_type.to_string()));
        observed.insert(String::from("identity_type"));
    }

    // Object Storage ARM properties
    if let Some(b) = arm.get("supportsHttpsTrafficOnly").and_then(Value::as_bool) {
        props.insert(String::from("enable_https_traffic_only"), Value::Bool(b));
        observed.insert(String::from("enable_https_traffic_only"));
    }
    if let Some(b) = arm.get("allowBlobPublicAccess").and_then(Value::as_bool) {
        props.insert(
            String::from("public_access"),
            Value::String(if b { "enabled" } else { "disabled" }.to_string()),
        );
        observed.insert(String::from("public_access"));
    }
    if let Some(b) = arm.get("allowSharedKeyAccess").and_then(Value::as_bool) {
        props.insert(String::from("allow_shared_key_access"), Value::Bool(b));
        observed.insert(String::from("allow_shared_key_access"));
    }
    if let Some(v) = arm.get("minimumTlsVersion").and_then(Value::as_str) {
        props.insert(String::from("min_tls_version"), Value::String(v.to_string()));
        observed.insert(String::from("min_tls_version"));
    }
    if let Some(v) = arm.get("publicNetworkAccess").and_then(Value::as_str) {
        let enabled = v.eq_ignore_ascii_case("Enabled");
        props.insert(String::from("public_network_access_enabled"), Value::Bool(enabled));
        observed.insert(String::from("public_network_access_enabled"));
    }
    if let Some(arr) = arm.get("privateEndpointConnections").and_then(Value::as_array) {
        props.insert(String::from("private_endpoints"), Value::Array(arr.clone()));
        observed.insert(String::from("private_endpoints"));
    }

    // Secret Store (Key Vault) ARM properties
    if let Some(b) = arm.get("enablePurgeProtection").and_then(Value::as_bool) {
        props.insert(String::from("purge_protection_enabled"), Value::Bool(b));
        observed.insert(String::from("purge_protection_enabled"));
    } else if rt == "secret-store"
        && arm
            .as_object()
            .is_some_and(|m| m.contains_key("vaultUri") || m.contains_key("enableSoftDelete"))
    {
        props.insert(String::from("purge_protection_enabled"), Value::Bool(false));
        observed.insert(String::from("purge_protection_enabled"));
    }
    if let Some(b) = arm.get("enableRbacAuthorization").and_then(Value::as_bool) {
        props.insert(String::from("rbac_authorization_enabled"), Value::Bool(b));
        observed.insert(String::from("rbac_authorization_enabled"));
    }
    if let Some(b) = arm.get("enableSoftDelete").and_then(Value::as_bool) {
        props.insert(String::from("soft_delete_enabled"), Value::Bool(b));
        observed.insert(String::from("soft_delete_enabled"));
    }

    // Kubernetes Cluster (AKS) ARM properties
    if let Some(b) = arm.get("enableRBAC").and_then(Value::as_bool) {
        props.insert(String::from("azure_rbac_enabled"), Value::Bool(b));
        observed.insert(String::from("azure_rbac_enabled"));
    }
    if let Some(b) = arm
        .get("apiServerAccessProfile")
        .and_then(|p| p.get("enablePrivateCluster"))
        .and_then(Value::as_bool)
    {
        props.insert(String::from("private_cluster_enabled"), Value::Bool(b));
        observed.insert(String::from("private_cluster_enabled"));
    } else if rt == "kubernetes-cluster"
        && arm
            .as_object()
            .is_some_and(|m| m.contains_key("fqdn") || m.contains_key("kubernetesVersion"))
    {
        props.insert(String::from("private_cluster_enabled"), Value::Bool(false));
        observed.insert(String::from("private_cluster_enabled"));
    }
    if let Some(net_prof) = arm.get("networkProfile").and_then(Value::as_object) {
        if let Some(np) = net_prof.get("networkPolicy").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            props.insert(String::from("network_policy"), Value::String(np.to_string()));
        }
        observed.insert(String::from("network_policy"));
    }

    // PostgreSQL Server ARM properties
    if let Some(m) = arm
        .get("highAvailability")
        .and_then(|v| v.get("mode"))
        .and_then(Value::as_str)
    {
        props.insert(String::from("ha_mode"), Value::String(m.to_string()));
        observed.insert(String::from("ha_mode"));
    }
    if let Some(v) = arm.get("sslEnforcement").and_then(Value::as_str) {
        props.insert(
            String::from("ssl_enforcement"),
            Value::String(v.to_ascii_lowercase()),
        );
        observed.insert(String::from("ssl_enforcement"));
    }

    // Network NSG security rules
    if let Some(rules) = arm.get("securityRules").and_then(Value::as_array) {
        let mut norm_all = Vec::new();
        let mut norm_in = Vec::new();
        for r in rules {
            let rp = r.get("properties").unwrap_or(r);
            let dir = rp.get("direction").and_then(Value::as_str).unwrap_or("");
            let acc = rp.get("access").and_then(Value::as_str).unwrap_or("");
            let src = rp.get("sourceAddressPrefix").and_then(Value::as_str).unwrap_or("");
            let port = rp.get("destinationPortRange").and_then(Value::as_str).unwrap_or("");
            let item = json!({
                "direction": dir,
                "access": acc,
                "source_address_prefix": src,
                "destination_port_range": port,
            });
            norm_all.push(item.clone());
            if dir.eq_ignore_ascii_case("Inbound") {
                norm_in.push(item);
            }
        }
        props.insert(String::from("security_rules"), Value::Array(norm_all));
        props.insert(String::from("inbound_security_rules"), Value::Array(norm_in));
        observed.insert(String::from("security_rules"));
        observed.insert(String::from("inbound_security_rules"));
    }

    // Observed Diagnostic Settings (only projected when explicitly observed, never fabricated).
    if let Some(diag) = inner
        .get("diagnostic_settings")
        .or_else(|| arm.get("diagnosticSettings"))
        .filter(|v| v.is_array())
    {
        props.insert(String::from("diagnostic_settings"), diag.clone());
        observed.insert(String::from("diagnostic_settings"));
    }

    let rego_input = json!({
        "resource": {
            "id": id,
            "name": name,
            "type": rt,
            "props": Value::Object(props),
        }
    });

    Some(ProjectedRegoInput {
        resource_ref: id.to_string(),
        resource_name: name,
        resource_type: rt,
        rego_input,
        observed_props: observed,
    })
}

/// Evaluates a batch of resources against `policies/**/*.rego` in a single OPA process call.
async fn run_opa_batch_eval(
    opa_bin: &Path,
    policies_dir: &Path,
    items: &[ProjectedRegoInput],
) -> Result<Vec<Value>, String> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let batch_input = Value::Array(items.iter().map(|it| it.rego_input.clone()).collect());
    let input_bytes = serde_json::to_vec(&batch_input)
        .map_err(|e| format!("opa batch serialize failed: {e}"))?;

    // Single OPA evaluation of all items using Rego comprehension over `input[i]`:
    // evaluates all 52 policies against every resource in one subprocess invocation!
    let query = "[r | some i; inp := input[i]; r := data.fdai with input as inp]";
    let mut child = Command::new(opa_bin)
        .arg("eval")
        .arg("-d")
        .arg(policies_dir)
        .arg("-I")
        .arg("-f")
        .arg("json")
        .arg(query)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn opa: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(&input_bytes)
            .await
            .map_err(|e| format!("failed writing opa stdin: {e}"))?;
        drop(stdin);
    }

    let output = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output())
        .await
        .map_err(|_| String::from("opa eval timed out (30s)"))?
        .map_err(|e| format!("opa wait failed: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let preview: String = stderr.chars().take(280).collect();
        return Err(format!("opa eval failed ({}): {preview}", output.status));
    }

    let parsed: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("opa json parse failed: {e}"))?;
    let arr = parsed
        .get("result")
        .and_then(Value::as_array)
        .and_then(|r| r.first())
        .and_then(|r| r.get("expressions"))
        .and_then(Value::as_array)
        .and_then(|e| e.first())
        .and_then(|e| e.get("value"))
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| String::from("unexpected opa output envelope"))?;
    Ok(arr)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RawRegoRuleRow {
    id: String,
    resource_type: String,
    severity: String,
    category: String,
    title: String,
    origin: String,
    pkg_key: (String, String),
}

#[derive(Clone, Debug)]
struct CachedRegoCatalog {
    version_key: String,
    rows: Arc<Vec<RawRegoRuleRow>>,
}

static REGO_RULE_CATALOG_CACHE: OnceLock<Mutex<Option<CachedRegoCatalog>>> = OnceLock::new();
static REGO_RULE_CATALOG_REFRESH_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

fn parse_rego_rules_from_rules_json(raw_rules_json: &str) -> Vec<RawRegoRuleRow> {
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(raw_rules_json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for r in arr {
        let kind = r
            .pointer("/check_logic/kind")
            .and_then(Value::as_str)
            .unwrap_or("");
        if kind != "rego" {
            continue;
        }
        let id = r.get("id").and_then(Value::as_str).unwrap_or("").trim();
        let rt = r
            .get("resource_type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let sev = r
            .get("severity")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("medium");
        let cat = r
            .get("category")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("security");
        let title = r
            .get("title_ko")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                r.get("title")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or(id);
        let origin = r.get("origin").and_then(Value::as_str).unwrap_or("").trim();
        let policy_ref = r
            .pointer("/check_logic/reference")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let Some(pkg_key) = policy_ref_to_package_key(policy_ref) else {
            continue;
        };
        if id.is_empty() || rt.is_empty() {
            continue;
        }
        out.push(RawRegoRuleRow {
            id: id.to_string(),
            resource_type: rt,
            severity: sev.to_string(),
            category: cat.to_string(),
            title: title.to_string(),
            origin: origin.to_string(),
            pkg_key,
        });
        if out.len() >= 300 {
            break;
        }
    }
    out
}

async fn load_rego_rules_cached(client: &mut PgWireClient) -> Result<Arc<Vec<RawRegoRuleRow>>, String> {
    // Heap-only tuple version probe (no TOAST read, zero PostgreSQL temp spill).
    let version_sql = "SELECT current_database()::text, COALESCE(updated_at::text, ''), xmin::text \
                       FROM state_kv \
                       WHERE key = 'operator-projection:workflow:rule.list' \
                       LIMIT 1";
    let vres = client
        .simple_query(version_sql)
        .await
        .map_err(|e| format!("probe rego rules version failed: {e}"))?;
    let Some(vrow) = vres.rows.first() else {
        return Ok(Arc::new(Vec::new()));
    };
    let version_key = format!(
        "{}|{}|{}",
        vrow.first().and_then(|v| v.as_deref()).unwrap_or(""),
        vrow.get(1).and_then(|v| v.as_deref()).unwrap_or(""),
        vrow.get(2).and_then(|v| v.as_deref()).unwrap_or("")
    );

    let cache = REGO_RULE_CATALOG_CACHE.get_or_init(|| Mutex::new(None));
    {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref cached) = *guard {
            if cached.version_key == version_key {
                return Ok(Arc::clone(&cached.rows));
            }
        }
    }

    let refresh_lock = REGO_RULE_CATALOG_REFRESH_LOCK.get_or_init(|| tokio::sync::Mutex::new(()));
    let _refresh_guard = refresh_lock.lock().await;
    {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref cached) = *guard {
            if cached.version_key == version_key {
                return Ok(Arc::clone(&cached.rows));
            }
        }
    }

    // Single-row fetch avoids jsonb_array_elements SRF temp-file spill on the 26MB state_kv row.
    let fetch_sql = "SELECT current_database()::text, COALESCE(updated_at::text, ''), xmin::text, \
                            COALESCE((value->'rules')::text, '[]') \
                     FROM state_kv \
                     WHERE key = 'operator-projection:workflow:rule.list' \
                     LIMIT 1";
    let fres = client
        .simple_query(fetch_sql)
        .await
        .map_err(|e| format!("load rego rules failed: {e}"))?;
    let Some(frow) = fres.rows.first() else {
        return Ok(Arc::new(Vec::new()));
    };
    let loaded_ver = format!(
        "{}|{}|{}",
        frow.first().and_then(|v| v.as_deref()).unwrap_or(""),
        frow.get(1).and_then(|v| v.as_deref()).unwrap_or(""),
        frow.get(2).and_then(|v| v.as_deref()).unwrap_or("")
    );
    let raw_rules = frow.get(3).and_then(|v| v.as_deref()).unwrap_or("[]");
    let rows = Arc::new(parse_rego_rules_from_rules_json(raw_rules));
    {
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(CachedRegoCatalog {
            version_key: loaded_ver,
            rows: Arc::clone(&rows),
        });
    }
    Ok(rows)
}

async fn forseti_evaluate_with_opa(
    dsn: &str,
    opa_bin_opt: Option<&Path>,
    policies_dir: &Path,
    filter_ids: Option<&BTreeSet<String>>,
    now_iso: &str,
) -> Result<ForsetiEvalReport, String> {
    let opa_bin = opa_bin_opt.ok_or_else(|| String::from("opa_binary_unavailable_abstain"))?;
    if !policies_dir.is_dir() {
        return Err(String::from("policies_dir_missing_abstain"));
    }

    let started = Instant::now();
    let pg_cfg = PgConnectionConfig::from_dsn(dsn).map_err(|e| format!("invalid dsn: {e}"))?;
    let mut client = PgWireClient::connect(&pg_cfg)
        .await
        .map_err(|e| format!("pg connect failed: {e}"))?;

    // 1. Load operator rule activation overrides (never mutates .rego policy files).
    let mut disabled_overrides: BTreeSet<String> = BTreeSet::new();
    let mut enabled_overrides: BTreeSet<String> = BTreeSet::new();
    let act_sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(RULE_ACTIVATIONS_KV_KEY)
    );
    if let Ok(act_res) = client.simple_query(&act_sql).await {
        if let Some(raw) = act_res
            .rows
            .first()
            .and_then(|r| r.first())
            .and_then(|v| v.as_deref())
        {
            if let Ok(parsed) = serde_json::from_str::<Value>(raw) {
                if let Some(map) = parsed.get("activations").and_then(Value::as_object) {
                    for (rid, rec) in map {
                        if let Some(en) = rec.get("enabled").and_then(Value::as_bool) {
                            if en {
                                enabled_overrides.insert(rid.clone());
                            } else {
                                disabled_overrides.insert(rid.clone());
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Load Rego-backed rules from `operator-projection:workflow:rule.list` (cached by heap version).
    let raw_rego_rules = load_rego_rules_cached(&mut client).await?;

    let mut rules_by_type: BTreeMap<String, Vec<RuleMeta>> = BTreeMap::new();
    let mut active_rules_count = 0usize;
    for row in raw_rego_rules.iter() {
        let mandatory = matches!(
            row.severity.to_ascii_lowercase().as_str(),
            "critical" | "high" | "sev1" | "sev2" | "p0" | "p1"
        );
        let enabled = if mandatory {
            true
        } else if disabled_overrides.contains(&row.id) {
            false
        } else {
            row.origin == "active" || enabled_overrides.contains(&row.id)
        };
        if enabled {
            active_rules_count += 1;
        }
        rules_by_type
            .entry(row.resource_type.clone())
            .or_default()
            .push(RuleMeta {
                rule_id: row.id.clone(),
                pkg_key: row.pkg_key.clone(),
                severity: normalize_severity(&row.severity),
                category: row.category.clone(),
                title: row.title.clone(),
                enabled,
            });
    }

    // 3. Load live `ontology_resource` rows whose `type` has at least one active Rego rule.
    // Push down incremental `filter_ids` via indexed `AND id IN (...)` to avoid scanning 2000 rows.
    let res_sql = if let Some(fids) = filter_ids.filter(|s| !s.is_empty() && s.len() <= 500) {
        let quoted_ids: Vec<String> = fids.iter().map(|id| pg_quote_literal(id)).collect();
        format!(
            "SELECT id, properties::text FROM ontology_resource \
             WHERE object_type = 'Resource' AND id IN ({}) \
             ORDER BY updated_at DESC LIMIT 2000",
            quoted_ids.join(", ")
        )
    } else {
        String::from(
            "SELECT id, properties::text FROM ontology_resource \
             WHERE object_type = 'Resource' \
             ORDER BY updated_at DESC LIMIT 2000",
        )
    };
    let res_rows = client
        .simple_query(&res_sql)
        .await
        .map_err(|e| format!("load ontology_resource failed: {e}"))?;

    let mut candidates: Vec<ProjectedRegoInput> = Vec::new();
    for row in &res_rows.rows {
        let id = row.first().and_then(|v| v.as_deref()).unwrap_or("").trim();
        let raw_props = row.get(1).and_then(|v| v.as_deref()).unwrap_or("{}");
        if id.is_empty() {
            continue;
        }
        if let Some(fids) = filter_ids {
            if !fids.contains(id) {
                continue;
            }
        }
        let Ok(envelope) = serde_json::from_str::<Value>(raw_props) else {
            continue;
        };
        let Some(proj) = project_resource_for_rego(id, &envelope) else {
            continue;
        };
        if rules_by_type
            .get(&proj.resource_type)
            .is_some_and(|rs| rs.iter().any(|r| r.enabled))
        {
            candidates.push(proj);
        }
    }

    // 4. Evaluate ALL candidate resources in bounded chunks of 120 via real OPA (`opa eval`).
    let mut opa_results: Vec<Value> = Vec::with_capacity(candidates.len());
    for chunk in candidates.chunks(120) {
        let mut res_chunk = run_opa_batch_eval(opa_bin, policies_dir, chunk).await?;
        opa_results.append(&mut res_chunk);
    }

    // 5. Interpret OPA Policy-as-Code verdicts with Evidence-Governed Abstention.
    let mut current_open: Vec<(RuleMeta, &ProjectedRegoInput, String)> = Vec::new();
    let mut compliant_checks = 0usize;
    let mut abstained_checks = 0usize;
    let mut verdict_events: Vec<VerdictEvent> = Vec::new();

    for (proj, eval_val) in candidates.iter().zip(opa_results.iter()) {
        let Some(rules) = rules_by_type.get(&proj.resource_type) else {
            continue;
        };
        let mut resource_violated = false;
        let mut resource_compliant = 0usize;
        for rule in rules {
            if !rule.enabled {
                continue;
            }
            if let Some(req_prop) = required_observed_prop_for_rule(&rule.rule_id) {
                if !proj.observed_props.contains(req_prop) {
                    abstained_checks += 1;
                    continue;
                }
            }
            let pkg_obj = eval_val
                .get(&rule.pkg_key.0)
                .and_then(|d| d.get(&rule.pkg_key.1));
            let denied = pkg_obj
                .and_then(|o| o.get("deny"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if denied {
                resource_violated = true;
                let reason = pkg_obj
                    .and_then(|o| o.get("deny_reason"))
                    .and_then(Value::as_str)
                    .unwrap_or("policy_violation")
                    .to_string();
                current_open.push((rule.clone(), proj, reason));
            } else {
                compliant_checks += 1;
                resource_compliant += 1;
            }
        }
        if !resource_violated && resource_compliant > 0 && filter_ids.is_some() {
            verdict_events.push(VerdictEvent {
                action_kind: String::from("control_loop.compliant"),
                tier: String::from("t0"),
                gate_route: String::from("compliant"),
                rule_id: String::new(),
                severity: String::from("low"),
                resource_ref: proj.resource_ref.clone(),
                resource_name: proj.resource_name.clone(),
                resource_type: proj.resource_type.clone(),
                reason: format!("opa_t0_compliant:{resource_compliant}_rules_passed"),
                observation: format!(
                    "{} ({}) 대상 T0 OPA/Rego {}개 규칙 준수 확인",
                    proj.resource_name, proj.resource_type, resource_compliant
                ),
            });
        }
    }

    current_open.sort_by(|a, b| {
        severity_rank(&a.0.severity)
            .cmp(&severity_rank(&b.0.severity))
            .then_with(|| a.0.rule_id.cmp(&b.0.rule_id))
            .then_with(|| a.1.resource_ref.cmp(&b.1.resource_ref))
    });

    // 6. Reconcile `ontology_finding` & emit `object.verdict` ONLY for transitions (new/resolved).
    let existing_sql = "SELECT id::text, rule_id, resource_ref FROM ontology_finding \
                        WHERE state = 'open' \
                          AND details->>'evaluator' IN ('fdai.pantheon.forseti.t0_opa', 'fdai.delivery.rule_evaluator')";
    let mut existing_open: BTreeMap<(String, String), String> = BTreeMap::new();
    if let Ok(erows) = client.simple_query(existing_sql).await {
        for r in &erows.rows {
            let fid = r.first().and_then(|v| v.as_deref()).unwrap_or("").to_string();
            let rid = r.get(1).and_then(|v| v.as_deref()).unwrap_or("").to_string();
            let rref = r.get(2).and_then(|v| v.as_deref()).unwrap_or("").to_string();
            if !fid.is_empty() && !rid.is_empty() && !rref.is_empty() {
                existing_open.insert((rid, rref), fid);
            }
        }
    }

    let mut current_pairs: BTreeSet<(String, String)> = BTreeSet::new();
    let mut newly_opened = 0usize;
    let mut newly_resolved = 0usize;

    for (rule, proj, reason) in &current_open {
        let pair = (rule.rule_id.clone(), proj.resource_ref.clone());
        current_pairs.insert(pair.clone());
        let observation = format!("{} — {} ({})", rule.title, proj.resource_name, reason);
        if !existing_open.contains_key(&pair) {
            newly_opened += 1;
            let details = json!({
                "evaluator": PANTHEON_EVALUATOR_IDENTITY,
                "policy_engine": "opa-rego",
                "reason": reason,
                "observation": observation,
                "resource_name": proj.resource_name,
                "resource_type": proj.resource_type,
                "category": rule.category,
                "execution_authority": false,
            });
            let ins_sql = format!(
                "INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, details, detected_at) \
                 VALUES ({}, {}, {}, 'open', {}::jsonb, {}::timestamptz)",
                pg_quote_literal(&rule.rule_id),
                pg_quote_literal(&proj.resource_ref),
                pg_quote_literal(&rule.severity),
                pg_quote_literal(&details.to_string()),
                pg_quote_literal(now_iso),
            );
            let _ = client.simple_query(&ins_sql).await;
            verdict_events.push(VerdictEvent {
                action_kind: String::from("control_loop.t0_evaluate"),
                tier: String::from("t0"),
                gate_route: String::from("hil"),
                rule_id: rule.rule_id.clone(),
                severity: rule.severity.clone(),
                resource_ref: proj.resource_ref.clone(),
                resource_name: proj.resource_name.clone(),
                resource_type: proj.resource_type.clone(),
                reason: reason.clone(),
                observation,
            });
        }
    }

    // Resolve findings that are no longer violated (scoped to filter_ids when incremental).
    for (pair, fid) in &existing_open {
        if let Some(fids) = filter_ids {
            if !fids.contains(&pair.1) {
                continue;
            }
        }
        if !current_pairs.contains(pair) {
            newly_resolved += 1;
            let upd_sql = format!(
                "UPDATE ontology_finding SET state = 'resolved', resolved_at = {}::timestamptz WHERE id = {}::uuid",
                pg_quote_literal(now_iso),
                pg_quote_literal(fid),
            );
            let _ = client.simple_query(&upd_sql).await;
            verdict_events.push(VerdictEvent {
                action_kind: String::from("control_loop.compliant"),
                tier: String::from("t0"),
                gate_route: String::from("compliant"),
                rule_id: pair.0.clone(),
                severity: String::from("low"),
                resource_ref: pair.1.clone(),
                resource_name: pair.1.rsplit('/').next().unwrap_or(&pair.1).to_string(),
                resource_type: String::from("resource"),
                reason: format!("resolved:{}", pair.0),
                observation: format!("규칙 '{}' 위반 해소 확인 (OPA/Rego T0 검증)", pair.0),
            });
        }
    }

    // If this was a full reconcile with existing open findings and zero transitions, emit up to
    // 3 representative top-severity T0 OPA verdicts so Saga's live ledger reflects the active
    // OPA evaluation pass (Saga deduplicates by resource_ref+verdict_sig so repeated cycles
    // never duplicate rows).
    if verdict_events.is_empty() && !current_open.is_empty() {
        for (rule, proj, reason) in current_open.iter().take(3) {
            verdict_events.push(VerdictEvent {
                action_kind: String::from("control_loop.t0_evaluate"),
                tier: String::from("t0"),
                gate_route: String::from("hil"),
                rule_id: rule.rule_id.clone(),
                severity: rule.severity.clone(),
                resource_ref: proj.resource_ref.clone(),
                resource_name: proj.resource_name.clone(),
                resource_type: proj.resource_type.clone(),
                reason: reason.clone(),
                observation: format!("{} — {} ({})", rule.title, proj.resource_name, reason),
            });
        }
    }

    // 7. Reconcile top bounded findings into `state_kv('runtime:analyzer-finding-current:rule:*')`
    //    and update `observation-campaign:source:rules` health (full reconcile only for cleanup).
    if filter_ids.is_none() {
        let mut desired_kv: BTreeSet<String> = BTreeSet::new();
        for (rule, proj, reason) in current_open.iter().take(MAX_STATE_KV_FINDINGS) {
            let key_hash = &sha256_hex(format!("{}|{}", rule.rule_id, proj.resource_ref).as_bytes())[..16];
            let kv_key = format!("runtime:analyzer-finding-current:rule:{key_hash}");
            desired_kv.insert(kv_key.clone());
            let finding_id = sha256_hex(format!("opa-t0|{}|{}", rule.rule_id, proj.resource_ref).as_bytes());
            let obs_digest = format!(
                "sha256:{}",
                sha256_hex(format!("{}|{}|{}", rule.rule_id, proj.resource_ref, reason).as_bytes())
            );
            let kv_val = json!({
                "schema_version": "1.0.0",
                "finding_id": finding_id,
                "assessed_by": "Forseti",
                "rule_id": rule.rule_id,
                "signal": rule.rule_id,
                "severity": rule.severity,
                "status": "active",
                "current_state": "degraded",
                "resource_kind": proj.resource_type,
                "resource_ref": proj.resource_ref,
                "observation": format!("{} — {} ({})", rule.title, proj.resource_name, reason),
                "observation_key": format!("{}:{}", proj.resource_ref, rule.rule_id),
                "observation_digest": obs_digest,
                "evidence_state": "complete",
                "evidence_complete": true,
                "evidence_gaps": [],
                "evidence_refs": [format!("ontology_resource:{}", proj.resource_ref)],
                "cause_claim_supported": false,
                "execution_authority": false,
                "publication": "published",
                "recovery_closed": false,
                "revision": 1,
                "first_seen_at": now_iso,
                "occurred_at": now_iso,
                "recorded_at": now_iso,
                "notification_changed_at": now_iso,
                "notification_reason": "opened",
                "notification_version": 1,
                "source": PANTHEON_EVALUATOR_IDENTITY,
            });
            let _ = upsert_state_kv(&mut client, &kv_key, &kv_val).await;
        }
        if let Ok(existing_kv) = client
            .simple_query(
                "SELECT key FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:rule:%' LIMIT 200",
            )
            .await
        {
            for row in &existing_kv.rows {
                if let Some(k) = row.first().and_then(|v| v.as_deref()) {
                    if !desired_kv.contains(k) {
                        let del_sql = format!("DELETE FROM state_kv WHERE key = {}", pg_quote_literal(k));
                        let _ = client.simple_query(&del_sql).await;
                    }
                }
            }
        }
    }

    let duration_ms = started.elapsed().as_millis() as u64;
    let health_val = json!({
        "source_id": "rules",
        "domain": "rules",
        "status": "healthy",
        "coverage": "ready",
        "freshness": "fresh",
        "owner_agent": "Forseti",
        "policy_engine": "opa-rego",
        "duration_ms": duration_ms,
        "active_rules_loaded": active_rules_count,
        "resources_scanned": candidates.len(),
        "open_findings": current_open.len(),
        "compliant_checks": compliant_checks,
        "abstained_checks": abstained_checks,
        "reason_codes": [],
        "observed_at": now_iso,
    });
    let _ = upsert_state_kv(&mut client, "observation-campaign:source:rules", &health_val).await;
    let _ = client.terminate().await;

    Ok(ForsetiEvalReport {
        resources_evaluated: candidates.len(),
        open_findings: current_open.len(),
        newly_opened,
        newly_resolved,
        compliant_checks,
        abstained_checks,
        verdict_events,
    })
}

/// Saga single-writer append-only `audit_log` writer preserving cryptographic hash chain integrity.
async fn saga_append_audit_entry(dsn: &str, env: &PantheonEnvelope) -> Result<(i64, String), String> {
    let pg_cfg = PgConnectionConfig::from_dsn(dsn).map_err(|e| format!("invalid dsn: {e}"))?;
    let mut client = PgWireClient::connect(&pg_cfg)
        .await
        .map_err(|e| format!("pg connect failed: {e}"))?;

    let action_kind = env
        .payload
        .get("action_kind")
        .and_then(Value::as_str)
        .unwrap_or("control_loop.t0_evaluate");
    let actor = env
        .payload
        .get("actor")
        .and_then(Value::as_str)
        .unwrap_or("fdai.pantheon.forseti");
    let mode = "shadow";
    let mut entry = env.payload.clone();
    if let Some(obj) = entry.as_object_mut() {
        obj.insert(String::from("event_id"), Value::String(env.event_id.clone()));
        obj.insert(
            String::from("correlation_id"),
            Value::String(env.correlation_id.clone()),
        );
        obj.insert(
            String::from("idempotency_key"),
            Value::String(env.idempotency_key.clone()),
        );
        obj.insert(String::from("action_kind"), Value::String(action_kind.to_string()));
        obj.insert(String::from("actor"), Value::String(actor.to_string()));
        obj.insert(String::from("mode"), Value::String(String::from(mode)));
        obj.insert(String::from("recorded_at"), Value::String(env.emitted_at.clone()));
        obj.insert(String::from("audit_writer"), Value::String(String::from("Saga")));
    }
    let entry_json = serde_json::to_string(&entry).map_err(|e| format!("entry json: {e}"))?;

    client.simple_query("BEGIN").await.map_err(|e| e.to_string())?;
    let tx_res: Result<(i64, String), String> = async {
        client
            .simple_query(&format!(
                "SELECT pg_advisory_xact_lock({SAGA_AUDIT_ADVISORY_LOCK_KEY})"
            ))
            .await
            .map_err(|e| format!("advisory lock failed: {e}"))?;

        let prev_res = client
            .simple_query("SELECT entry_hash FROM audit_log ORDER BY seq DESC LIMIT 1")
            .await
            .map_err(|e| format!("read head hash failed: {e}"))?;
        let previous_hash = prev_res
            .rows
            .first()
            .and_then(|r| r.first())
            .and_then(|v| v.as_deref())
            .filter(|s| !s.is_empty())
            .unwrap_or("0000000000000000000000000000000000000000000000000000000000000000")
            .to_string();

        let hash_preimage = format!(
            "{previous_hash}|{}|{}|{actor}|{action_kind}|{mode}|{entry_json}",
            env.event_id, env.correlation_id
        );
        let entry_hash = sha256_hex(hash_preimage.as_bytes());

        let ins_sql = format!(
            "INSERT INTO audit_log \
             (event_id, correlation_id, actor, action_kind, mode, entry, previous_hash, entry_hash, created_at) \
             VALUES ({}::uuid, {}, {}, {}, {}, {}::jsonb, {}, {}, NOW()) \
             RETURNING seq",
            pg_quote_literal(&env.event_id),
            pg_quote_literal(&env.correlation_id),
            pg_quote_literal(actor),
            pg_quote_literal(action_kind),
            pg_quote_literal(mode),
            pg_quote_literal(&entry_json),
            pg_quote_literal(&previous_hash),
            pg_quote_literal(&entry_hash),
        );
        let ins_res = client
            .simple_query(&ins_sql)
            .await
            .map_err(|e| format!("audit_log insert failed: {e}"))?;
        let seq = ins_res
            .rows
            .first()
            .and_then(|r| r.first())
            .and_then(|v| v.as_deref())
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        Ok((seq, entry_hash))
    }
    .await;

    match tx_res {
        Ok(pair) => {
            client.simple_query("COMMIT").await.map_err(|e| e.to_string())?;
            let _ = client.terminate().await;
            Ok(pair)
        }
        Err(err) => {
            let _ = client.simple_query("ROLLBACK").await;
            let _ = client.terminate().await;
            Err(err)
        }
    }
}

async fn upsert_state_kv(client: &mut PgWireClient, key: &str, value: &Value) -> Result<(), String> {
    let key_lit = pg_quote_literal(key);
    let val_lit = pg_quote_literal(&value.to_string());
    client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({key_lit}, {val_lit}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
        ))
        .await
        .map(|_| ())
        .map_err(|e| format!("state_kv upsert failed: {e}"))
}

fn normalize_severity(sev: &str) -> String {
    match sev.trim().to_ascii_lowercase().as_str() {
        "critical" | "sev1" | "p0" => String::from("critical"),
        "high" | "sev2" | "p1" => String::from("high"),
        "low" | "info" | "sev4" | "p3" => String::from("low"),
        _ => String::from("medium"),
    }
}

fn severity_rank(sev: &str) -> u8 {
    match sev {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        _ => 3,
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let d = digest(&SHA256, bytes);
    let mut out = String::with_capacity(64);
    for b in d.as_ref() {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn deterministic_uuid_v4(seed: &str) -> String {
    let h = sha256_hex(seed.as_bytes());
    format!(
        "{}-{}-4{}-a{}-{}",
        &h[0..8],
        &h[8..12],
        &h[13..16],
        &h[17..20],
        &h[20..32]
    )
}

fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Evaluate Forseti's T0/T1 verdict through the Zero-I/O HOT subtractive risk gate.
/// Strictly subtractive: may only downgrade `auto -> hil -> abstain`, never upgrades or grants authority.
#[must_use]
pub fn evaluate_forseti_verdict_hot(
    rule_id: &str,
    resource_ref: &str,
    base_gate_route: &str,
    observed_fields: usize,
    domain_brier_ema: f64,
    h2_seq: u64,
) -> (
    String,
    fdai_domain_core::higher_order_monitor::HotBindingContract,
    fdai_domain_core::higher_order_monitor::HotRiskGateAdjustmentContract,
) {
    use fdai_domain_core::higher_order_monitor::{
        apply_hot_subtractive_risk_gate, bind_higher_order_thought, compute_recurrent_convergence,
        evaluate_pre_reasoning_meta, DEFAULT_IGNITION_THRESHOLD,
    };
    use fdai_domain_core::GateVerdict;

    let base_verdict = match base_gate_route.trim().to_ascii_lowercase().as_str() {
        "auto" | "allow" | "auto_approve" => GateVerdict::Auto,
        "deny" | "block" => GateVerdict::Deny,
        "abstain" | "unmeasured" => GateVerdict::Abstain,
        _ => GateVerdict::Hil,
    };
    let s1_id = format!("s1-forseti-{}-{}", rule_id.trim(), h2_seq);
    let pre = evaluate_pre_reasoning_meta(
        &s1_id,
        usize::from(!resource_ref.trim().is_empty()),
        1,
        observed_fields.min(4),
        2,
        domain_brier_ema,
        1,
    );
    let claimed_conf = if observed_fields >= 2 { 0.85 } else { 0.70 };
    let verify_rate = if observed_fields >= 2 { 0.95 } else { 0.45 };
    let conv = compute_recurrent_convergence(
        usize::from(pre.recommended_sweeps),
        claimed_conf,
        Some(verify_rate),
        usize::from(pre.tot_active),
        false,
    );
    let binding = bind_higher_order_thought(
        &pre,
        claimed_conf,
        conv,
        DEFAULT_IGNITION_THRESHOLD,
        domain_brier_ema,
        h2_seq,
    );
    let (adjusted, adj_contract) =
        apply_hot_subtractive_risk_gate(base_verdict, claimed_conf, &binding, domain_brier_ema, false);
    let route_out = if adj_contract.downgraded {
        match adjusted {
            GateVerdict::Auto => String::from("auto"),
            GateVerdict::Hil => String::from("hil"),
            GateVerdict::Abstain => String::from("abstain"),
            GateVerdict::Deny => String::from("deny"),
        }
    } else {
        base_gate_route.to_string()
    };
    (route_out, binding, adj_contract)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_writer_topic_ownership_is_strictly_enforced() {
        assert!(assert_can_publish(PantheonAgent::Huginn, TOPIC_OBJECT_CHANGE).is_ok());
        assert!(assert_can_publish(PantheonAgent::Forseti, TOPIC_OBJECT_VERDICT).is_ok());
        assert!(assert_can_publish(PantheonAgent::Saga, TOPIC_OBJECT_AUDIT).is_ok());
        // Cross-agent topic writes MUST fail closed
        assert!(assert_can_publish(PantheonAgent::Forseti, TOPIC_OBJECT_AUDIT).is_err());
        assert!(assert_can_publish(PantheonAgent::Huginn, TOPIC_OBJECT_VERDICT).is_err());
        assert!(assert_can_publish(PantheonAgent::Saga, TOPIC_OBJECT_CHANGE).is_err());
    }

    #[test]
    fn forseti_hot_verdict_is_subtractive_and_preserves_no_authority() {
        let (route_auto, bind_auto, adj_auto) =
            evaluate_forseti_verdict_hot("rule-a", "res-1", "auto", 0, 0.32, 11);
        assert!(matches!(route_auto.as_str(), "hil" | "abstain"));
        assert!(adj_auto.downgraded);
        assert!(!bind_auto.execution_authority);
        assert!(!bind_auto.phenomenal_consciousness_proven);

        let (route_deny, _, adj_deny) =
            evaluate_forseti_verdict_hot("rule-b", "res-2", "deny", 4, 0.05, 12);
        assert_eq!(route_deny, "deny");
        assert!(!adj_deny.downgraded);
    }

    #[test]
    fn policy_ref_mapping_and_rego_projection_preserve_honest_observed_set() {
        assert_eq!(
            policy_ref_to_package_key("policies/compute/vm_environment_tag_required.rego"),
            Some((
                String::from("compute"),
                String::from("vm_environment_tag_required")
            ))
        );
        let vm_env = json!({
            "id": "scope-1/resource-group/rg-1/vm-1",
            "name": "vm-1",
            "type": "compute.vm",
            "properties": {
                "tags": { "owner": "sre" },
                "identity_type": "SystemAssigned",
                "properties": {}
            }
        });
        let proj = project_resource_for_rego("scope-1/resource-group/rg-1/vm-1", &vm_env)
            .expect("vm projection");
        assert!(proj.observed_props.contains("tags"));
        assert!(proj.observed_props.contains("identity_type"));
        assert!(!proj.observed_props.contains("diagnostic_settings"));
        assert_eq!(
            proj.rego_input["resource"]["props"]["identity_type"],
            "SystemAssigned"
        );

        let kv_with_diag = json!({
            "id": "scope-1/resource-group/rg-1/kv-1",
            "name": "kv-1",
            "type": "secret-store",
            "properties": {
                "tags": {},
                "diagnostic_settings": [
                    { "name": "audit-to-law", "workspaceId": "/subscriptions/sub-1/resourceGroups/rg-sec/providers/Microsoft.OperationalInsights/workspaces/law-1" }
                ],
                "properties": {}
            }
        });
        let kv_proj = project_resource_for_rego("scope-1/resource-group/rg-1/kv-1", &kv_with_diag)
            .expect("kv projection");
        assert!(kv_proj.observed_props.contains("diagnostic_settings"));
    }

    #[tokio::test]
    async fn opa_batch_eval_executes_real_rego_policies_when_opa_installed() {
        let Some(opa) = resolve_opa_binary() else {
            return;
        };
        let policies_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .map(|r| r.join("policies"))
            .unwrap_or_else(|| PathBuf::from("policies"));
        if !policies_dir.is_dir() {
            return;
        }
        let vm_missing_tag = project_resource_for_rego(
            "scope-test/resource-group/rg-1/vm-1",
            &json!({
                "name": "vm-1",
                "type": "compute.vm",
                "properties": { "tags": {} }
            }),
        )
        .expect("proj");
        let results = run_opa_batch_eval(&opa, &policies_dir, &[vm_missing_tag])
            .await
            .expect("opa batch eval");
        assert_eq!(results.len(), 1);
        assert_eq!(
            results[0]["compute"]["vm_environment_tag_required"]["deny"],
            Value::Bool(true)
        );
        assert_eq!(
            results[0]["compute"]["vm_environment_tag_required"]["deny_reason"],
            Value::String(String::from("missing_required_tag:environment"))
        );
    }

    #[test]
    fn parse_rego_rules_from_rules_json_extracts_only_rego_rules() {
        let raw = r#"[
            {"id":"r-rego","resource_type":"Compute.VM","severity":"High","category":"governance","title_ko":"VM 태그 필수","origin":"active","check_logic":{"kind":"rego","reference":"policies/compute/vm_environment_tag_required.rego"}},
            {"id":"r-arg","resource_type":"compute.vm","severity":"critical","category":"security","title":"ARG query","origin":"collected","check_logic":{"kind":"arg","reference":"queries/vm.kql"}}
        ]"#;
        let rows = parse_rego_rules_from_rules_json(raw);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "r-rego");
        assert_eq!(rows[0].resource_type, "compute.vm");
        assert_eq!(rows[0].title, "VM 태그 필수");
        assert_eq!(
            rows[0].pkg_key,
            (
                String::from("compute"),
                String::from("vm_environment_tag_required")
            )
        );
    }
}
