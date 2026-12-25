//! SRP submodule `part1_pantheonagent` split from `pantheon_control_loop`.

#[allow(unused_imports)]
use super::*;


pub const TOPIC_OBJECT_EVENT: &str = "object.event";
pub const TOPIC_OBJECT_CHANGE: &str = "object.change";
pub const TOPIC_OBJECT_DRIFT: &str = "object.drift";
pub const TOPIC_OBJECT_VERDICT: &str = "object.verdict";
pub const TOPIC_OBJECT_AUDIT: &str = "object.audit-entry";
pub const RULE_ACTIVATIONS_KV_KEY: &str = "operator-state:governance:rule-activations";
pub const PANTHEON_EVALUATOR_IDENTITY: &str = "fdai.pantheon.forseti.t0_opa";
/// Room for every transition of one full pass, so Saga never falls behind a normal burst.
pub(super) const VERDICT_CHANNEL_CAPACITY: usize = 16_384;
pub(super) const SAGA_AUDIT_ADVISORY_LOCK_KEY: i64 = 7_301_948_102;
pub(super) const DEFAULT_SCAN_INTERVAL_SECS: u64 = 120;
pub(super) const MIN_SCAN_INTERVAL_SECS: u64 = 30;
pub(super) const MAX_SCAN_INTERVAL_SECS: u64 = 600;
pub(super) const MAX_STATE_KV_FINDINGS: usize = 40;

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

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    pub(super) change_tx: broadcast::Sender<PantheonEnvelope>,
    pub(super) verdict_tx: broadcast::Sender<PantheonEnvelope>,
    pub(super) audit_tx: broadcast::Sender<PantheonEnvelope>,
    pub(super) database_url: Option<String>,
    pub(super) kafka_bootstrap: Option<String>,
    pub(super) objects_topic: String,
    pub(super) stages_topic: String,
    pub(super) seen_events: Arc<Mutex<outbox_bridge::DedupEventRing>>,
}

impl PantheonEventBus {
    #[must_use]
    pub fn from_env() -> Self {
        let (change_tx, _) = broadcast::channel(512);
        let (verdict_tx, _) = broadcast::channel(VERDICT_CHANNEL_CAPACITY);
        let (audit_tx, _) = broadcast::channel(256);
        let database_url = std::env::var("FDAI_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("FDAI_STATE_STORE_DSN").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let kafka_bootstrap = std::env::var("FDAI_KAFKA_BOOTSTRAP_SERVERS")
            .ok()
            .or_else(|| std::env::var("FDAI_KAFKA_BROKERS").ok())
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
            database_url,
            kafka_bootstrap,
            objects_topic,
            stages_topic,
            seen_events: Arc::new(Mutex::new(outbox_bridge::DedupEventRing::default())),
        }
    }

    pub fn inject_external_envelope(&self, envelope: PantheonEnvelope) {
        let is_new = self
            .seen_events
            .lock()
            .map(|mut g| g.mark_if_new(&envelope.event_id))
            .unwrap_or(true);
        if !is_new {
            return;
        }
        match envelope.topic.as_str() {
            TOPIC_OBJECT_CHANGE | TOPIC_OBJECT_EVENT => {
                let _ = self.change_tx.send(envelope);
            }
            TOPIC_OBJECT_VERDICT => {
                let _ = self.verdict_tx.send(envelope);
            }
            TOPIC_OBJECT_AUDIT => {
                let _ = self.audit_tx.send(envelope);
            }
            _ => {}
        }
    }

    pub fn publish(
        &self,
        agent: PantheonAgent,
        topic: &str,
        envelope: PantheonEnvelope,
    ) -> Result<(), String> {
        assert_can_publish(agent, topic)?;
        if let Ok(mut g) = self.seen_events.lock() {
            let _ = g.mark_if_new(&envelope.event_id);
        }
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
        if self.database_url.is_some() || self.kafka_bootstrap.is_some() {
            let db = self.database_url.clone();
            let broker = self.kafka_bootstrap.clone();
            let kafka_topic = if topic == TOPIC_OBJECT_AUDIT {
                self.stages_topic.clone()
            } else {
                self.objects_topic.clone()
            };
            tokio::spawn(async move {
                outbox_bridge::persist_and_publish_envelope(db, broker, kafka_topic, envelope)
                    .await;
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
        let enabled = fdai_contracts::runtime_settings::var("FDAI_PANTHEON_LOOP_ENABLED")
            .ok()
            .or_else(|| fdai_contracts::runtime_settings::var("FDAI_RULE_EVALUATOR_ENABLED").ok())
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

        let scan_interval_secs = fdai_contracts::runtime_settings::var("FDAI_PANTHEON_SCAN_INTERVAL_SECS")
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

pub(super) fn resolve_opa_binary() -> Option<PathBuf> {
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
    pub(super) config: Arc<PantheonLoopConfig>,
    pub(super) bus: PantheonEventBus,
    pub(super) relay_tx: mpsc::Sender<RelayChangeNotification>,
    pub(super) relay_rx: Arc<tokio::sync::Mutex<Option<mpsc::Receiver<RelayChangeNotification>>>>,
    pub(super) snapshot: Arc<RwLock<PantheonControlLoopSnapshot>>,
    pub(super) cycle_lock: Arc<tokio::sync::Mutex<()>>,
    pub(super) hot_calibration: Arc<
        RwLock<BTreeMap<String, fdai_domain_core::higher_order_monitor::HotDomainCalibrationState>>,
    >,
    pub(super) hot_seq: Arc<AtomicU64>,
}

/// Appends an audit entry, and retries while the store is unavailable. A verdict is dropped only
/// after the last attempt, and the caller then keeps it eligible for the next copy.
async fn saga_append_with_retry(
    dsn: &str,
    env: &PantheonEnvelope,
) -> Result<Option<(i64, String, bool)>, String> {
    let mut wait = Duration::from_millis(250);
    for _ in 0..5 {
        if let Ok(receipt) = saga_append_audit_entry(dsn, env).await {
            return Ok(receipt);
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(Duration::from_secs(5));
    }
    saga_append_audit_entry(dsn, env).await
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
            cycle_lock: Arc::new(tokio::sync::Mutex::new(())),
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
        if let Some(dsn) = self.config.database_url.as_deref() {
            crate::operational_alert_dispatcher::spawn_finding_delivery_worker(dsn);
        }
        outbox_bridge::spawn_outbox_relay_and_consumer(self.bus.clone());
    }

    pub(super) fn spawn_saga_agent(&self) {
        let bus = self.bus.clone();
        let cfg = Arc::clone(&self.config);
        let snapshot = Arc::clone(&self.snapshot);
        let mut rx = bus.subscribe_verdicts();
        tokio::spawn(async move {
            let mut last_verdict_sig: BTreeMap<(String, String), String> = BTreeMap::new();
            loop {
                let env = match rx.recv().await {
                    Ok(e) => e,
                    Err(broadcast::error::RecvError::Lagged(missed)) => {
                        eprintln!("[pantheon:Saga] {missed} verdicts were dropped before audit");
                        continue;
                    }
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
                    "{}|{}",
                    env.payload.get("tier").and_then(Value::as_str).unwrap_or("t0"),
                    env.payload.get("gate_route").and_then(Value::as_str).unwrap_or("abstain"),
                );
                // One resource can violate several rules, so each pair has its own last verdict.
                let verdict_pair = (
                    resource_ref.clone(),
                    env.payload.get("rule_id").and_then(Value::as_str).unwrap_or("").to_string(),
                );
                let payload_kind = env
                    .payload
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let bypass_verdict_dedup = matches!(
                    payload_kind,
                    "cycle_summary" | "incident.open" | "incident.transition"
                );
                let dedupes = !bypass_verdict_dedup && !resource_ref.is_empty();
                if dedupes && last_verdict_sig.get(&verdict_pair) == Some(&verdict_sig) {
                    continue;
                }

                match saga_append_with_retry(dsn, &env).await {
                    Ok(Some((seq, entry_hash, appended))) => {
                        // Only a stored entry may suppress a later copy of the same verdict.
                        if dedupes {
                            last_verdict_sig.insert(verdict_pair, verdict_sig);
                        }
                        {
                            let mut s = snapshot.write().await;
                            s.saga_audit_entries_written += u64::from(appended);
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
                    Ok(None) => {}
                    Err(err) => {
                        eprintln!("[pantheon:Saga] audit_log append failed (fail-safe shadow maintained): {err}");
                    }
                }
            }
        });
    }

    pub(super) fn spawn_forseti_agent(&self) {
        let state = self.clone();
        let mut rx = self.bus.subscribe_changes();
        tokio::spawn(async move {
            // Set when changes were lost or a pass failed, so the next pass checks everything.
            let mut must_reconcile_all = false;
            loop {
                let env = match rx.recv().await {
                    Ok(e) => e,
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        must_reconcile_all = true;
                        continue;
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                // Batch-drain queued Huginn change envelopes (short coalesce window) so
                // Forseti runs one bounded OPA evaluation pass per burst.
                let mut changed_ids: BTreeSet<String> = BTreeSet::new();
                let mut is_full_reconcile = env
                    .payload
                    .get("reconcile_all")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if let Some(rid) = env.payload.get("resource_id").and_then(Value::as_str) {
                    if rid == "*" {
                        is_full_reconcile = true;
                    } else if !rid.is_empty() {
                        changed_ids.insert(rid.to_string());
                    }
                }
                while let Ok(next_env) = rx.try_recv() {
                    if next_env
                        .payload
                        .get("reconcile_all")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    {
                        is_full_reconcile = true;
                    }
                    if let Some(rid) = next_env.payload.get("resource_id").and_then(Value::as_str) {
                        if rid == "*" {
                            is_full_reconcile = true;
                        } else if !rid.is_empty() {
                            changed_ids.insert(rid.to_string());
                        }
                    }
                }
                let filter_ids = if must_reconcile_all || is_full_reconcile || changed_ids.is_empty() {
                    None
                } else {
                    Some(changed_ids)
                };
                let outcome = state.run_forseti_t0_pass(filter_ids, &env.correlation_id).await;
                must_reconcile_all = outcome.is_err();
            }
        });
    }

    pub(super) fn spawn_huginn_agent(&self) {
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

    pub(super) async fn run_forseti_t0_pass(
        &self,
        filter_ids: Option<BTreeSet<String>>,
        correlation_id: &str,
    ) -> Result<(), String> {
        // Wait for a running pass. Returning early reported success for a pass that never ran.
        let _guard = self.cycle_lock.lock().await;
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
                for verdict_ev in &report.verdict_events {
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
                    let mut loaded_from_pg = None;
                    if let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) {
                        if let Ok(sql) = fdai_http_runtime::pg_adapter::temporal_causal_pg::build_fetch_hot_calibration_state_sql(&verdict_ev.rule_id) {
                            if let Ok(qr) = PgWireClient::query_once(&pg_cfg, &sql).await {
                                if let Some(row) = qr.rows.first() {
                                    let brier = row.get(1).and_then(|c| c.as_deref()).and_then(|s| s.parse::<f64>().ok()).filter(|v| v.is_finite() && (0.0..=1.0).contains(v));
                                    let drift = row.get(2).and_then(|c| c.as_deref()).and_then(|s| s.parse::<f64>().ok()).filter(|v| v.is_finite() && (0.0..=1.0).contains(v)).unwrap_or(0.0);
                                    let settlements = row.get(3).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
                                    let vetoes = row.get(4).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
                                    let zg = row.get(5).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0).min(64);
                                    let br = row.get(6).and_then(|c| c.as_deref()).and_then(|s| s.parse::<u32>().ok()).unwrap_or(0).min(64);
                                    if let Some(b) = brier {
                                        loaded_from_pg = Some((b, drift, settlements, vetoes, zg, br));
                                    }
                                }
                            }
                        }
                    }
                    let domain_brier_ema = {
                        let mut cal_map = self.hot_calibration.write().await;
                        let cal = cal_map
                            .entry(verdict_ev.rule_id.clone())
                            .or_insert_with(|| {
                                fdai_domain_core::higher_order_monitor::HotDomainCalibrationState::new(
                                    &verdict_ev.rule_id,
                                )
                            });
                        if let Some((b, drift, settlements, vetoes, zg, br)) = loaded_from_pg {
                            cal.rolling_brier_ema = b;
                            cal.last_calibration_drift = drift;
                            cal.total_settlements = settlements;
                            cal.total_hot_vetoes = vetoes;
                            cal.zero_gain_streak = zg;
                            cal.blind_repeat_streak = br;
                        }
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
                    if let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) {
                        let rec = {
                            let mut cal_map = self.hot_calibration.write().await;
                            let cal = cal_map
                                .entry(verdict_ev.rule_id.clone())
                                .or_insert_with(|| {
                                    fdai_domain_core::higher_order_monitor::HotDomainCalibrationState::new(
                                        &verdict_ev.rule_id,
                                    )
                                });
                            cal.last_calibration_drift = hot_binding.live_state_drift_linf.clamp(0.0, 1.0);
                            if hot_adj.downgraded || hot_binding.misrepresentation_blocked {
                                cal.total_hot_vetoes = cal.total_hot_vetoes.saturating_add(1);
                            }
                            fdai_http_runtime::pg_adapter::temporal_causal_pg::HotCalibrationStateRecord {
                                domain_slug: verdict_ev.rule_id.clone(),
                                rolling_brier_ema: cal.rolling_brier_ema.clamp(0.0, 1.0),
                                last_calibration_drift: cal.last_calibration_drift.clamp(0.0, 1.0),
                                total_settlements: i64::try_from(cal.total_settlements).unwrap_or(i64::MAX),
                                total_hot_vetoes: i64::try_from(cal.total_hot_vetoes).unwrap_or(i64::MAX),
                                zero_gain_streak: i32::try_from(cal.zero_gain_streak.min(64)).unwrap_or(64),
                                blind_repeat_streak: i32::try_from(cal.blind_repeat_streak.min(64)).unwrap_or(64),
                            }
                        };
                        if let Ok(up_sql) = fdai_http_runtime::pg_adapter::temporal_causal_pg::build_upsert_hot_calibration_state_sql(&rec) {
                            let _ = PgWireClient::query_once(&pg_cfg, &up_sql).await;
                        }
                    }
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

                // Forward newly detected Critical/High OPA rule verdicts to the real-time admin alert bridge.
                let forseti_alerts: Vec<crate::realtime_admin_alert_bridge::AdminAlertSignal> =
                    report
                        .verdict_events
                        .iter()
                        .filter(|v| {
                            crate::realtime_admin_alert_bridge::is_actionable_severity(&v.severity)
                        })
                        .map(|v| crate::realtime_admin_alert_bridge::AdminAlertSignal {
                            dedup_key: format!("{}:{}", v.rule_id, v.resource_ref),
                            source: String::from("pantheon_forseti_opa"),
                            severity: v.severity.clone(),
                            scope: v.resource_ref.clone(),
                            title: format!("Rule violation: {} ({})", v.rule_id, v.resource_name),
                            body: v.observation.clone(),
                            recommended_action: format!("review_hil_gate:{}", v.gate_route),
                            requires_hil_approval: true,
                        })
                        .collect();
                if !forseti_alerts.is_empty() {
                    let _ = crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(
                        &forseti_alerts,
                    );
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

                // Project active actionable findings (`critical`/`high`/`medium`) into canonical
                // `incident.open` / `incident.transition` envelopes through Saga's audit chain.
                match canonical_incident_projection::build_canonical_incident_envelopes_from_db(
                    dsn, &now_iso,
                )
                .await
                {
                    Ok(inc_envs) if !inc_envs.is_empty() => {
                        let count = inc_envs.len();
                        for inc_env in inc_envs {
                            let _ = self.bus.publish(
                                PantheonAgent::Forseti,
                                TOPIC_OBJECT_VERDICT,
                                inc_env,
                            );
                        }
                        eprintln!(
                            "[pantheon:Forseti] published {count} canonical incident lifecycle envelope(s) to Saga"
                        );
                    }
                    Ok(_) => {}
                    Err(e) => {
                        eprintln!(
                            "[pantheon:Forseti] canonical incident projection reconcile skipped: {e}"
                        );
                    }
                }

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
                // Even if OPA evaluation abstained/errored, still reconcile canonical incidents
                // from observed `ontology_finding` rows (e.g., Defender / Azure Policy findings).
                if let Ok(inc_envs) =
                    canonical_incident_projection::build_canonical_incident_envelopes_from_db(
                        dsn, &now_iso,
                    )
                    .await
                {
                    for inc_env in inc_envs {
                        let _ = self.bus.publish(
                            PantheonAgent::Forseti,
                            TOPIC_OBJECT_VERDICT,
                            inc_env,
                        );
                    }
                }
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

pub(super) async fn handle_pantheon_status(State(state): State<PantheonControlLoopState>) -> fdai_http_runtime::axum::response::Response {
    let snap = state.snapshot.read().await.clone();
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        serde_json::to_value(&snap).unwrap_or_else(|_| json!({})),
    )
}

pub(super) async fn handle_pantheon_run(
    State(state): State<PantheonControlLoopState>,
    headers: fdai_http_runtime::axum::http::HeaderMap,
) -> fdai_http_runtime::axum::response::Response {
    if let Err(resp) =
        crate::effect_observation_gateway::require_internal_control_operator(&headers).await
    {
        return resp;
    }
    let snap = state.trigger_reconcile_now().await;
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        json!({ "ok": snap.last_error.is_none(), "snapshot": snap }),
    )
}

#[derive(Debug, Clone)]
pub(super) struct RuleMeta {
    pub(super) rule_id: String,
    pub(super) pkg_key: (String, String),
    pub(super) severity: String,
    pub(super) category: String,
    pub(super) title: String,
    pub(super) enabled: bool,
}

#[derive(Debug, Clone)]
pub(super) struct ProjectedRegoInput {
    pub(super) resource_ref: String,
    pub(super) resource_name: String,
    pub(super) resource_type: String,
    pub(super) rego_input: Value,
    pub(super) observed_props: BTreeSet<String>,
}

#[derive(Debug, Clone)]
pub(super) struct VerdictEvent {
    pub(super) action_kind: String,
    pub(super) tier: String,
    pub(super) gate_route: String,
    pub(super) rule_id: String,
    pub(super) severity: String,
    pub(super) resource_ref: String,
    pub(super) resource_name: String,
    pub(super) resource_type: String,
    pub(super) reason: String,
    pub(super) observation: String,
}

pub(super) struct ForsetiEvalReport {
    pub(super) resources_evaluated: usize,
    pub(super) open_findings: usize,
    pub(super) newly_opened: usize,
    pub(super) newly_resolved: usize,
    pub(super) compliant_checks: usize,
    pub(super) abstained_checks: usize,
    pub(super) verdict_events: Vec<VerdictEvent>,
}

/// Maps `policies/<dir>/<file>.rego` reference to `(dir, file_stem)` matching `data.fdai.<dir>.<stem>`.
pub(super) fn policy_ref_to_package_key(reference: &str) -> Option<(String, String)> {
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
pub(super) fn required_observed_prop_for_rule(rule_id: &str) -> Option<&'static str> {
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
        "managed-identity.role-assignment.no-wildcard-action" => Some("role_assignment_actions"),
        "subscription.role-assignment.no-guest-privileged" => Some("guest_role_assignments"),
        r if r.contains("role-assignment") => Some("role_assignments"),
        "llm-endpoint.t2-proposer-unavailable" => Some("event_type"),
        "ops.change-summary" => Some("request_kind"),
        // Judges live database sessions, which the inventory does not hold.
        "postgresql-server.direct-query-tool-access" => Some("session"),
        _ => None,
    }
}

/// Every NSG rule field the policies read, with the name they read it by.
const NSG_RULE_FIELDS: &[(&str, &str)] = &[
    ("protocol", "protocol"),
    ("priority", "priority"),
    ("source_address_prefix", "sourceAddressPrefix"),
    ("source_address_prefixes", "sourceAddressPrefixes"),
    ("source_port_range", "sourcePortRange"),
    ("source_port_ranges", "sourcePortRanges"),
    ("destination_address_prefix", "destinationAddressPrefix"),
    ("destination_address_prefixes", "destinationAddressPrefixes"),
    ("destination_port_range", "destinationPortRange"),
    ("destination_port_ranges", "destinationPortRanges"),
    (
        "destination_application_security_groups",
        "destinationApplicationSecurityGroups",
    ),
];

/// Renames one ARM security rule for the policies. A field ARM left out, or sent as an empty
/// list, stays absent: the policies test some of these fields only for presence.
fn project_nsg_rule(rule: &Value) -> Value {
    let arm = rule.get("properties").unwrap_or(rule);
    let text = |key: &str| arm.get(key).and_then(Value::as_str).unwrap_or("");
    let mut out = Map::new();
    out.insert(String::from("direction"), json!(text("direction")));
    out.insert(String::from("access"), json!(text("access")));
    for (policy_name, arm_name) in NSG_RULE_FIELDS {
        if let Some(value) = arm.get(*arm_name).filter(|v| {
            !v.is_null() && !v.as_array().is_some_and(Vec::is_empty)
        }) {
            out.insert(String::from(*policy_name), value.clone());
        }
    }
    Value::Object(out)
}

/// Projects backup, encryption, DDoS, and availability zone settings. Where ARM leaves a setting
/// out to mean "not configured", the absence counts only when the collected record holds the
/// other ARM properties, so a record cut to its size limit still abstains.
fn project_backup_encryption_and_zones(
    rt: &str,
    inner: &Value,
    arm: &Value,
    props: &mut Map<String, Value>,
    observed: &mut BTreeSet<String>,
) {
    let mut observe = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            props.insert(String::from(key), value);
            observed.insert(String::from(key));
        }
    };
    let collected = arm.as_object().is_some_and(|m| !m.is_empty());
    match rt {
        "object-storage" => {
            // Azure accepts shared keys until the account turns them off.
            if collected && arm.get("allowSharedKeyAccess").is_none_or(Value::is_null) {
                observe("allow_shared_key_access", Some(json!(true)));
            }
            observe(
                "infrastructure_encryption_enabled",
                arm.get("encryption").filter(|e| e.is_object()).map(|e| {
                    json!(e["requireInfrastructureEncryption"].as_bool().unwrap_or(false))
                }),
            );
        }
        "network.vnet" => observe(
            "ddos_protection_plan_id",
            collected.then(|| {
                json!(arm
                    .pointer("/ddosProtectionPlan/id")
                    .and_then(Value::as_str)
                    .unwrap_or(""))
            }),
        ),
        "postgresql-server" => {
            observe(
                "backup_retention_days",
                arm.pointer("/backup/backupRetentionDays")
                    .filter(|v| v.is_number())
                    .cloned(),
            );
            // Flexible servers always encrypt storage; ARM reports with whose key.
            observe(
                "encryption_at_rest_enabled",
                arm.pointer("/dataEncryption/type")
                    .and_then(Value::as_str)
                    .map(|v| json!(!v.is_empty())),
            );
        }
        "sql-database" => {
            observe(
                "zone_redundant",
                arm.get("zoneRedundant").filter(|v| v.is_boolean()).cloned(),
            );
            observe(
                "geo_redundant_backup_enabled",
                arm.get("currentBackupStorageRedundancy")
                    .or_else(|| arm.get("requestedBackupStorageRedundancy"))
                    .and_then(Value::as_str)
                    .map(|v| json!(v.to_ascii_lowercase().starts_with("geo"))),
            );
        }
        "kubernetes-node-pool" => observe(
            "availability_zones",
            arm.get("availabilityZones")
                .filter(|v| v.is_array())
                .cloned()
                .or_else(|| collected.then(|| json!([]))),
        ),
        "compute.vm-scale-set" | "cache" => {
            observe("zones", inner.get("zones").filter(|v| v.is_array()).cloned());
        }
        _ => {}
    }
}

/// Projects the settings the inventory read apart from the resource. A setting Azure did not answer
/// for is absent here, so its rule abstains.
fn project_observed_settings(
    rt: &str,
    arm: &Value,
    props: &mut Map<String, Value>,
    observed: &mut BTreeSet<String>,
) {
    let keys: &[&str] = match rt {
        "object-storage" => &[
            "diagnostic_settings",
            "blob_soft_delete_enabled",
            "blob_versioning_enabled",
        ],
        "secret-store" => &["diagnostic_settings", "age_days"],
        "kubernetes-cluster" => &["diagnostic_settings"],
        "postgresql-server" => &["diagnostic_settings", "ssl_enforcement"],
        "sql-database" => &["diagnostic_settings", "tde_enabled", "audit_enabled"],
        "disk" => &["snapshot_policy_present"],
        "subscription" => &["role_assignments"],
        _ => return,
    };
    let settings = &arm[crate::azure_inventory_observer::setting_reads::OBSERVED_SETTINGS_KEY];
    for key in keys {
        if let Some(value) = settings.get(*key).filter(|v| !v.is_null()) {
            props.insert(String::from(*key), value.clone());
            observed.insert(String::from(*key));
        }
    }
    // A group can hold guests that this inventory does not list, so it hides the answer unless a
    // guest is already known.
    if let Some(grants) = settings["role_assignments"].as_array().filter(|_| rt == "subscription") {
        let privileged = |grant: &&Value| {
            matches!(
                grant["role_name"].as_str(),
                Some(
                    "Owner"
                        | "Contributor"
                        | "User Access Administrator"
                        | "Role Based Access Control Administrator"
                )
            )
        };
        let mut holders = grants
            .iter()
            .filter(privileged)
            .map(|grant| grant["principal_type"].as_str().unwrap_or(""));
        if holders.clone().any(|h| h == "Guest") || holders.all(|h| h == "User") {
            observed.insert(String::from("guest_role_assignments"));
        }
    }
}

/// Projects an `ontology_resource` JSON envelope into canonical Rego `input.resource`
/// and returns the exact set of genuinely observed property keys.
pub(super) fn project_resource_for_rego(id: &str, envelope: &Value) -> Option<ProjectedRegoInput> {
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

    // An absent tag map means the resource has no tags, unless the record was cut to its size limit.
    let tags = inner.get("tags").filter(|v| v.is_object()).cloned();
    if tags.is_some() || inner.get("_truncated").is_none() {
        observed.insert(String::from("tags"));
    }
    props.insert(String::from("tags"), tags.unwrap_or_else(|| json!({})));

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

    project_backup_encryption_and_zones(&rt, inner, arm, &mut props, &mut observed);
    project_observed_settings(&rt, arm, &mut props, &mut observed);

    // Network NSG security rules
    if let Some(rules) = arm.get("securityRules").and_then(Value::as_array) {
        let all: Vec<Value> = rules.iter().map(project_nsg_rule).collect();
        let inbound: Vec<Value> = all
            .iter()
            .filter(|r| r["direction"].as_str().is_some_and(|d| d.eq_ignore_ascii_case("Inbound")))
            .cloned()
            .collect();
        props.insert(String::from("security_rules"), Value::Array(all));
        props.insert(String::from("inbound_security_rules"), Value::Array(inbound));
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
pub(super) async fn run_opa_batch_eval(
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
pub(super) struct RawRegoRuleRow {
    pub(super) id: String,
    pub(super) resource_type: String,
    pub(super) severity: String,
    pub(super) category: String,
    pub(super) title: String,
    pub(super) origin: String,
    pub(super) pkg_key: (String, String),
}

#[derive(Clone, Debug)]
pub(super) struct CachedRegoCatalog {
    pub(super) version_key: String,
    pub(super) rows: Arc<Vec<RawRegoRuleRow>>,
}

pub(super) static REGO_RULE_CATALOG_CACHE: OnceLock<Mutex<Option<CachedRegoCatalog>>> = OnceLock::new();
pub(super) static REGO_RULE_CATALOG_REFRESH_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

pub(super) fn parse_rego_rules_from_rules_json(raw_rules_json: &str) -> Vec<RawRegoRuleRow> {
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

pub(super) async fn load_rego_rules_cached(client: &mut PgWireClient) -> Result<Arc<Vec<RawRegoRuleRow>>, String> {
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
