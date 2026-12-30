// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Live 90-Day First-Seen Novelty Learning, Mandatory Sensor Heartbeat Liveness Tracking,
//! and Atomic JSON Checkpoint Persistence (`tmp -> sync_all -> rename`) for `ShieldLedger`.
//!
//! Eliminates dead-wiring (`&[], &[]`) in `evaluate_and_record()` and prevents epistemic amnesia
//! across control-plane restarts while respecting bounded per-subscription OOM ceilings.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::Write as _;
use std::path::Path;

use fdai_contracts::subscription_security::{
    ActiveIncidentAlertState, SubscriptionSecuritySnapshot,
};
use fdai_domain_core::subscription_security_shield::{
    ActivityFiveTuple, SensorHeartbeatObservation,
};

use super::agentic_breakout_ledger::AgenticBreakoutState;
use super::invariant_alert_bridge::RollingProvisionEvent;
use super::SubscriptionShieldGatewayState;

pub(super) const MAX_NOVELTY_TUPLES_PER_SUB: usize = 2_048;
pub(super) const MAX_SENSORS_PER_SUB: usize = 64;
/// Work of a normal day is learned before anyone counts as new.
const LEARNING_MS: i64 = 24 * 3_600_000;
/// A new actor stays in the findings for a day and is known afterwards.
const NEW_ACTOR_MS: i64 = 24 * 3_600_000;
const LEDGER_CHECKPOINT_SCHEMA_VERSION: &str = "1.0.0";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub(super) struct NoveltyTupleRecord {
    pub(super) actor_id: String,
    pub(super) action: String,
    pub(super) resource_group: String,
    pub(super) asn: String,
    pub(super) user_agent: String,
}

impl NoveltyTupleRecord {
    fn to_five_tuple(&self) -> ActivityFiveTuple {
        ActivityFiveTuple {
            actor_id: self.actor_id.clone(),
            action: self.action.clone(),
            resource_group: self.resource_group.clone(),
            asn: self.asn.clone(),
            user_agent: self.user_agent.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct SubscriptionNoveltyState {
    #[serde(default)]
    pub(super) baseline: BTreeSet<NoveltyTupleRecord>,
    #[serde(default)]
    pub(super) warmed_up: bool,
    #[serde(default)]
    pub(super) learning_since_ms: Option<i64>,
    /// Actors that were reported, with the time of the first report.
    #[serde(default)]
    pub(super) new_actors: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct TrackedSensorHeartbeat {
    pub(super) sensor_id: String,
    pub(super) sensor_kind: String,
    pub(super) last_seen_ms: i64,
    pub(super) max_silence_ms: i64,
    pub(super) expected_active: bool,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ShieldLedgerCheckpoint {
    pub schema_version: String,
    #[serde(default)]
    pub active_incident_states: BTreeMap<String, BTreeMap<String, ActiveIncidentAlertState>>,
    #[serde(default)]
    pub told_alerts: BTreeMap<String, BTreeMap<String, super::outgoing_alerts::ToldAlert>>,
    #[serde(default)]
    pub rolling_provisioning: BTreeMap<String, VecDeque<RollingProvisionEvent>>,
    #[serde(default)]
    pub breakout_states: BTreeMap<String, AgenticBreakoutState>,
    #[serde(default)]
    pub novelty_states: BTreeMap<String, SubscriptionNoveltyState>,
    #[serde(default)]
    pub sensor_heartbeats: BTreeMap<String, BTreeMap<String, TrackedSensorHeartbeat>>,
    #[serde(default)]
    pub dynamic_rules: super::dynamic_rules_runtime::DynamicThreatRuleRegistry,
    #[serde(default)]
    pub snapshots: BTreeMap<String, SubscriptionSecuritySnapshot>,
    #[serde(default)]
    pub multi_surface_coverages:
        BTreeMap<String, crate::subscription_shield_collector::MultiSurfaceCollectReceipt>,
    #[serde(default)]
    pub ontology_causal_hot_summaries:
        BTreeMap<String, super::ontology_causal_hot_bridge::SubscriptionOntologyCausalHotSummary>,
    #[serde(default)]
    pub hot_causal_reports:
        BTreeMap<String, fdai_contracts::azure_resource_hot_causal::AzureResourceHotCausalReportContract>,
    #[serde(default)]
    pub hot_negative_conformance_entries:
        Vec<fdai_contracts::higher_order_monitor::HotNegativeConformanceEntryContract>,
    #[serde(default)]
    pub exemptions: BTreeMap<String, Vec<fdai_contracts::subscription_security::SecurityExemption>>,
}

/// Evaluates incoming snapshot signals against the subscription's learned 90-day 5-tuple baseline.
/// During the first day (`!state.warmed_up`), seeds known tuples with zero false positives;
/// thereafter emits `(observed, baseline)` pairs for unseen actors/actions so `INV-09` `[NOVELTY]`
/// fires automatically inside `evaluate_and_record()`.
pub(super) fn evaluate_and_learn_novelty_observations(
    state: &mut SubscriptionNoveltyState,
    snapshot: &SubscriptionSecuritySnapshot,
) -> Vec<(ActivityFiveTuple, BTreeSet<ActivityFiveTuple>)> {
    if snapshot.activity_signals.is_empty() {
        return Vec::new();
    }
    let mut incoming: Vec<NoveltyTupleRecord> = Vec::new();
    for sig in &snapshot.activity_signals {
        let actor = sig.actor_id.trim();
        if actor.is_empty() {
            continue;
        }
        let rg = snapshot
            .nodes
            .iter()
            .find(|n| n.node_id.eq_ignore_ascii_case(&sig.target_node_id))
            .map(|n| n.resource_group.clone())
            .unwrap_or_else(|| String::from("subscription"));
        let action = format!("{:?}", sig.kind);
        incoming.push(NoveltyTupleRecord {
            actor_id: actor.to_ascii_lowercase(),
            action,
            resource_group: rg.to_ascii_lowercase(),
            asn: String::from("arm-control-plane"),
            user_agent: String::from("azure-activity"),
        });
    }

    let now_ms = snapshot.observed_at_ms;
    if !state.warmed_up && now_ms.saturating_sub(*state.learning_since_ms.get_or_insert(now_ms)) >= LEARNING_MS {
        state.warmed_up = true;
    }
    if !state.warmed_up {
        for rec in incoming {
            if state.baseline.len() < MAX_NOVELTY_TUPLES_PER_SUB {
                state.baseline.insert(rec);
            }
        }
        return Vec::new();
    }

    let baseline_set: BTreeSet<ActivityFiveTuple> = state
        .baseline
        .iter()
        .map(NoveltyTupleRecord::to_five_tuple)
        .collect();
    let mut out = Vec::new();
    let mut seen_new_actors: BTreeSet<String> = BTreeSet::new();
    for rec in incoming {
        let actor_known = state.baseline.iter().any(|b| b.actor_id == rec.actor_id);
        if !actor_known {
            if !seen_new_actors.insert(rec.actor_id.clone()) {
                continue;
            }
            let first_ms = *state.new_actors.entry(rec.actor_id.clone()).or_insert(now_ms);
            if now_ms.saturating_sub(first_ms) < NEW_ACTOR_MS {
                out.push((rec.to_five_tuple(), baseline_set.clone()));
                continue;
            }
            state.new_actors.remove(&rec.actor_id);
            // Who acts is worth more than a second kind of act of someone known.
            if state.baseline.len() >= MAX_NOVELTY_TUPLES_PER_SUB {
                let spare = state.baseline.iter().zip(state.baseline.iter().skip(1)).find(|(a, b)| a.actor_id == b.actor_id).map(|(a, _)| a.clone());
                if let Some(spare) = spare {
                    state.baseline.remove(&spare);
                }
            }
            state.baseline.insert(rec);
        } else if state.baseline.len() < MAX_NOVELTY_TUPLES_PER_SUB {
            state.baseline.insert(rec);
        }
    }
    out
}

/// Tracks per-subscription collector/guardrail heartbeat timestamps and returns
/// `SensorHeartbeatObservation`s so `detect_silent_disappearance()` automatically fires `[SILENT-LOSS]`
/// when telemetry drops beyond `max_silence_ms` or forged future timestamps appear.
pub(super) fn update_and_collect_sensor_heartbeats(
    sensors: &mut BTreeMap<String, TrackedSensorHeartbeat>,
    snapshot: &SubscriptionSecuritySnapshot,
) -> Vec<SensorHeartbeatObservation> {
    let default_max_silence_ms = i64::try_from(snapshot.max_freshness_seconds)
        .unwrap_or(900)
        .saturating_mul(1_000)
        .max(120_000);
    let collector_id = format!("arg-delta-collector:{}", snapshot.subscription_id);

    let mut observations: Vec<SensorHeartbeatObservation> = sensors
        .values()
        .map(|s| SensorHeartbeatObservation {
            sensor_id: s.sensor_id.clone(),
            sensor_kind: s.sensor_kind.clone(),
            last_seen_ms: s.last_seen_ms,
            max_silence_ms: s.max_silence_ms,
            expected_active: s.expected_active,
        })
        .collect();

    let effective_last_seen = snapshot
        .observed_at_ms
        .saturating_sub(i64::try_from(snapshot.freshness_seconds).unwrap_or(0).saturating_mul(1_000));
    if sensors.len() < MAX_SENSORS_PER_SUB || sensors.contains_key(&collector_id) {
        sensors.insert(
            collector_id.clone(),
            TrackedSensorHeartbeat {
                sensor_id: collector_id,
                sensor_kind: String::from("arg_delta_collector"),
                last_seen_ms: effective_last_seen,
                max_silence_ms: default_max_silence_ms,
                expected_active: true,
            },
        );
    }

    for node in &snapshot.nodes {
        if let Some(raw_ts) = node.tags.get("sensor_last_seen_ms") {
            if let Ok(ts) = raw_ts.trim().parse::<i64>() {
                let max_s = node
                    .tags
                    .get("sensor_max_silence_ms")
                    .and_then(|s| s.trim().parse::<i64>().ok())
                    .unwrap_or(default_max_silence_ms);
                observations.push(SensorHeartbeatObservation {
                    sensor_id: node.node_id.clone(),
                    sensor_kind: node.resource_type.clone(),
                    last_seen_ms: ts,
                    max_silence_ms: max_s,
                    expected_active: true,
                });
            }
        }
    }

    observations
}

impl SubscriptionShieldGatewayState {
    /// Serializes live durable shield ledger state (24h breakout, 1h rolling provisioning,
    /// active-incident coalescing, 90d novelty baselines, sensor heartbeats) as JSON.
    pub fn export_ledger_checkpoint_json(&self) -> Result<String, String> {
        let guard = self
            .ledger
            .read()
            .map_err(|_| String::from("shield ledger read lock poisoned"))?;
        let cp = ShieldLedgerCheckpoint {
            schema_version: String::from(LEDGER_CHECKPOINT_SCHEMA_VERSION),
            active_incident_states: guard.active_incident_states.clone(),
            told_alerts: guard.told_alerts.clone(),
            rolling_provisioning: guard.rolling_provisioning.clone(),
            breakout_states: guard.breakout_states.clone(),
            novelty_states: guard.novelty_states.clone(),
            sensor_heartbeats: guard.sensor_heartbeats.clone(),
            dynamic_rules: guard.dynamic_rules.clone(),
            snapshots: guard.snapshots.clone(),
            multi_surface_coverages: guard.multi_surface_coverages.clone(),
            ontology_causal_hot_summaries: guard.ontology_causal_hot_summaries.clone(),
            hot_causal_reports: guard.hot_causal_reports.clone(),
            hot_negative_conformance_entries: guard.hot_negative_ledger.export_entries(),
            exemptions: guard.exemptions.clone(),
        };
        fdai_http_runtime::serde_json::to_string_pretty(&cp)
            .map_err(|e| format!("checkpoint serialize error: {e}"))
    }

    /// Restores durable shield ledger state from a serialized JSON checkpoint.
    pub fn import_ledger_checkpoint_json(&self, raw: &str) -> Result<usize, String> {
        let cp: ShieldLedgerCheckpoint = fdai_http_runtime::serde_json::from_str(raw)
            .map_err(|e| format!("checkpoint deserialize error: {e}"))?;
        let mut guard = self
            .ledger
            .write()
            .map_err(|_| String::from("shield ledger write lock poisoned"))?;
        let restored_subs = cp
            .breakout_states
            .len()
            .max(cp.active_incident_states.len())
            .max(cp.rolling_provisioning.len())
            .max(cp.novelty_states.len())
            .max(cp.snapshots.len())
            .max(cp.multi_surface_coverages.len())
            .max(cp.ontology_causal_hot_summaries.len())
            .max(cp.hot_causal_reports.len())
            .max(cp.dynamic_rules.rules.len())
            .max(cp.exemptions.len());
        guard.active_incident_states = cp.active_incident_states;
        guard.told_alerts = cp.told_alerts;
        guard.rolling_provisioning = cp.rolling_provisioning;
        guard.breakout_states = cp.breakout_states;
        guard.novelty_states = cp.novelty_states;
        guard.sensor_heartbeats = cp.sensor_heartbeats;
        guard.dynamic_rules = cp.dynamic_rules;
        guard.snapshots = cp.snapshots;
        guard.multi_surface_coverages = cp.multi_surface_coverages;
        guard.ontology_causal_hot_summaries = cp.ontology_causal_hot_summaries;
        guard.hot_causal_reports = cp.hot_causal_reports;
        guard.exemptions = cp.exemptions;
        guard
            .hot_negative_ledger
            .restore_entries(cp.hot_negative_conformance_entries);
        Ok(restored_subs)
    }

    /// Best-effort atomic persistence whenever `checkpoint_path` is configured. Must be called
    /// ONLY after dropping any write lock on `self.ledger` to prevent self-deadlock.
    pub fn persist_checkpoint_if_configured(&self) {
        if let Some(path) = self.checkpoint_path.as_deref() {
            let _ = self.save_ledger_checkpoint_atomic(path);
        }
    }

    /// Atomically persists the ledger checkpoint via unique `tmp.<pid>.<seq> -> write_all -> sync_all -> rename`,
    /// eliminating concurrent writer clobbering across parallel HTTP requests.
    pub fn save_ledger_checkpoint_atomic(&self, path: &Path) -> Result<(), String> {
        static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let json = self.export_ledger_checkpoint_json()?;
        let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let base_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("shield_checkpoint.json");
        let tmp_path = path.with_file_name(format!(
            "{base_name}.tmp.{}.{seq}",
            std::process::id()
        ));
        let write_res = (|| -> Result<(), String> {
            let mut file = std::fs::File::create(&tmp_path)
                .map_err(|e| format!("checkpoint tmp create error: {e}"))?;
            file.write_all(json.as_bytes())
                .map_err(|e| format!("checkpoint tmp write error: {e}"))?;
            file.sync_all()
                .map_err(|e| format!("checkpoint tmp fsync error: {e}"))?;
            std::fs::rename(&tmp_path, path)
                .map_err(|e| format!("checkpoint atomic rename error: {e}"))
        })();
        if write_res.is_err() {
            let _ = std::fs::remove_file(&tmp_path);
        }
        write_res
    }

    /// Loads a ledger checkpoint if present and valid; returns `0` fail-safely if missing or corrupt.
    pub fn load_ledger_checkpoint_fail_safe(&self, path: &Path) -> usize {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return 0;
        };
        self.import_ledger_checkpoint_json(&raw).unwrap_or(0)
    }

    /// Proactive fleet-wide blind-spot sweep: inspects `sensor_heartbeats` across EVERY tracked
    /// subscription so a completely dark subscription (zero new snapshots arriving) immediately
    /// triggers `[SILENT-LOSS]` Critical admin alerts instead of waiting for recovery.
    pub fn sweep_silent_subscriptions_at(&self, now_ms: i64) -> Vec<crate::realtime_admin_alert_bridge::AdminAlertSignal> {
        let per_sub_obs: Vec<(String, Vec<SensorHeartbeatObservation>)> = {
            let Ok(guard) = self.ledger.read() else {
                return Vec::new();
            };
            guard
                .sensor_heartbeats
                .iter()
                .map(|(sub_id, sensors)| {
                    let obs = sensors
                        .values()
                        .map(|s| SensorHeartbeatObservation {
                            sensor_id: s.sensor_id.clone(),
                            sensor_kind: s.sensor_kind.clone(),
                            last_seen_ms: s.last_seen_ms,
                            max_silence_ms: s.max_silence_ms,
                            expected_active: s.expected_active,
                        })
                        .collect();
                    (sub_id.clone(), obs)
                })
                .collect()
        };

        let mut signals = Vec::new();
        for (sub_id, obs) in per_sub_obs {
            for silent in fdai_domain_core::unknown_vuln_discovery::detect_silent_disappearance(&obs, now_ms) {
                signals.push(crate::realtime_admin_alert_bridge::AdminAlertSignal {
                    dedup_key: format!("inv:SILENT:{sub_id}:{}", silent.sensor_id),
                    source: String::from("subscription_shield_watchdog"),
                    severity: String::from("critical"),
                    scope: sub_id.clone(),
                    title: format!(
                        "[FDAI CRITICAL][INV-04/10][SILENT-LOSS] Subscription telemetry blind-spot — {}",
                        silent.sensor_id
                    ),
                    body: format!(
                        "Subscription `{sub_id}` mandatory sensor `{}` ({}) has been silent for {}ms with no fresh snapshots.",
                        silent.sensor_id, silent.sensor_kind, silent.silent_duration_ms
                    ),
                    korean: Some((
                        format!("구독의 관제 신호가 끊겼습니다: {}", silent.sensor_id),
                        format!("필수 신호 {}({})가 {}분 동안 들어오지 않았습니다.", silent.sensor_id, silent.sensor_kind, silent.silent_duration_ms / 60_000),
                    )),
                    recommended_action: String::from("verify_uami_rbac_and_diagnostic_settings"),
                    requires_hil_approval: true,
                });
            }
        }
        if !signals.is_empty() {
            let _ = crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(&signals);
        }
        signals
    }
}

/// Opt-in background watchdog that periodically sweeps all tracked subscriptions for silent
/// collector/sensor disappearance (`FDAI_SHIELD_SILENCE_WATCHDOG_SECS`, clamped 30..=3600s).
/// Default off when unset so unit tests and air-gapped runs emit zero unsolicited alerts.
pub fn spawn_sensor_silence_watchdog_if_enabled(state: SubscriptionShieldGatewayState) {
    let Some(interval_secs) = fdai_contracts::runtime_settings::var("FDAI_SHIELD_SILENCE_WATCHDOG_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&s| s > 0)
        .map(|s| s.clamp(30, 3_600))
    else {
        return;
    };
    if tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(interval_secs));
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
            let _ = state.sweep_silent_subscriptions_at(now_ms);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription_shield_gateway::evaluate_and_record;
    use fdai_contracts::subscription_security::{
        ActivitySignalKind, SecurityActivitySignal, SecurityNode, SecurityNodeKind,
    };

    #[test]
    fn live_novelty_warmup_and_silent_disappearance_fire_automatically_in_evaluate_and_record() {
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-disc-live")));
        let t0 = 1_760_000_000_000_i64;

        let mut s1 = SubscriptionSecuritySnapshot::new("sub-live-disc", t0);
        s1.nodes.push(SecurityNode::hardened_default(
            "kv-main",
            SecurityNodeKind::KeyVault,
            "Microsoft.KeyVault/vaults",
            "rg-core",
            "kv-main",
        ));
        s1.activity_signals.push(SecurityActivitySignal {
            signal_id: String::from("warm-1"),
            event_time_ms: t0,
            actor_id: String::from("spn-known-ops"),
            target_node_id: String::from("kv-main"),
            kind: ActivitySignalKind::DeniedProbeAttempt,
            anomaly_score_x100: 150,
            detail: String::from("baseline warmup event"),
        });
        let r1 = evaluate_and_record(&state, s1, None).expect("eval warmup");
        assert!(!r1
            .assessment
            .notifications
            .iter()
            .any(|n| n.title_en.contains("[NOVELTY]")));

        let t1 = t0 + LEARNING_MS;
        let mut s2 = SubscriptionSecuritySnapshot::new("sub-live-disc", t1);
        s2.nodes.push(SecurityNode::hardened_default(
            "kv-main",
            SecurityNodeKind::KeyVault,
            "Microsoft.KeyVault/vaults",
            "rg-core",
            "kv-main",
        ));
        s2.activity_signals.push(SecurityActivitySignal {
            signal_id: String::from("unseen-actor-1"),
            event_time_ms: t1,
            actor_id: String::from("spn-unseen-intruder"),
            target_node_id: String::from("kv-main"),
            kind: ActivitySignalKind::DeniedProbeAttempt,
            anomaly_score_x100: 160,
            detail: String::from("first-seen intruder probe"),
        });
        let r2 = evaluate_and_record(&state, s2, None).expect("eval novelty + silence");
        assert!(
            r2.assessment
                .notifications
                .iter()
                .any(|n| n.title_en.contains("[NOVELTY]") && n.should_deliver_now),
            "evaluate_and_record must automatically fire [NOVELTY] on unseen actor after warm-up"
        );
        assert!(
            r2.assessment
                .notifications
                .iter()
                .any(|n| n.title_en.contains("[SILENT-LOSS]") && n.should_deliver_now),
            "evaluate_and_record must automatically fire [SILENT-LOSS] when collector heartbeat exceeds max_silence_ms"
        );
    }

    #[test]
    fn distributed_10_spn_target_breakout_auto_cadence_and_atomic_checkpoint_survive_restart() {
        let state_before = SubscriptionShieldGatewayState::new(Some(String::from("tok-persist")));
        let t0 = 1_760_000_000_000_i64;

        let mut s_dist = SubscriptionSecuritySnapshot::new("sub-dist-persist", t0);
        s_dist.nodes.push(SecurityNode::hardened_default(
            "db-crown-jewel",
            SecurityNodeKind::Database,
            "Microsoft.DBforPostgreSQL/flexibleServers",
            "rg-data",
            "db-crown-jewel",
        ));
        for spn in 0..10_i64 {
            for attempt in 0..3_i64 {
                s_dist.activity_signals.push(SecurityActivitySignal {
                    signal_id: format!("dist-{spn}-{attempt}"),
                    event_time_ms: t0 + (spn * 3 + attempt) * 1_000,
                    actor_id: format!("spn-bot-{spn}"),
                    target_node_id: String::from("db-crown-jewel"),
                    kind: ActivitySignalKind::DeniedProbeAttempt,
                    anomaly_score_x100: 160,
                    detail: String::from("distributed denied probe"),
                });
            }
        }
        for k in 0..16_i64 {
            s_dist.activity_signals.push(SecurityActivitySignal {
                signal_id: format!("cadence-{k}"),
                event_time_ms: t0 + 100_000 + k * 100 + (k % 2) * 2,
                actor_id: String::from("spn-cadence-scraper"),
                target_node_id: String::from("db-crown-jewel"),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 160,
                detail: String::from("mechanical enum"),
            });
        }
        let r_dist = evaluate_and_record(&state_before, s_dist, None).expect("eval distributed");
        assert!(
            r_dist
                .assessment
                .notifications
                .iter()
                .any(|n| n.title_en.contains("[INV-14][AUTO-CADENCE]") && n.should_deliver_now),
            "mechanical low-jitter IAT cadence must auto-fire INV-14"
        );

        let cp_path = std::env::temp_dir().join(format!(
            "fdai-shield-checkpoint-{}.json",
            std::process::id()
        ));
        state_before
            .save_ledger_checkpoint_atomic(&cp_path)
            .expect("save atomic checkpoint");

        let state_after = SubscriptionShieldGatewayState::new(Some(String::from("tok-persist")));
        let restored = state_after.load_ledger_checkpoint_fail_safe(&cp_path);
        assert!(restored >= 1);
        let _ = std::fs::remove_file(&cp_path);

        let t_succ = t0 + 120_000;
        let mut s_succ = SubscriptionSecuritySnapshot::new("sub-dist-persist", t_succ);
        s_succ.nodes.push(SecurityNode::hardened_default(
            "db-crown-jewel",
            SecurityNodeKind::Database,
            "Microsoft.DBforPostgreSQL/flexibleServers",
            "rg-data",
            "db-crown-jewel",
        ));
        s_succ.activity_signals.push(SecurityActivitySignal {
            signal_id: String::from("dist-breakout-succ"),
            event_time_ms: t_succ,
            actor_id: String::from("spn-bot-10"),
            target_node_id: String::from("db-crown-jewel"),
            kind: ActivitySignalKind::RbacEscalation,
            anomaly_score_x100: 490,
            detail: String::from("Succeeded RBAC escalation after 10-SPN distributed probing"),
        });
        let r_after = evaluate_and_record(&state_after, s_succ, None).expect("eval after restart");
        assert!(
            r_after
                .assessment
                .notifications
                .iter()
                .any(|n| n.title_en.contains("[INV-12]") && n.should_deliver_now),
            "10-SPN distributed target breakout must survive restart via atomic checkpoint and fire INV-12"
        );

        let bad_path = std::env::temp_dir().join("fdai-nonexistent-checkpoint-999999.json");
        assert_eq!(state_after.load_ledger_checkpoint_fail_safe(&bad_path), 0);
    }

    #[test]
    fn checkpoint_preserves_inventory_snapshots_and_multi_surface_coverage_across_restart() {
        use crate::subscription_shield_collector::{
            MultiSurfaceCollectReceipt, SurfaceObservationStatus,
        };
        let state_before = SubscriptionShieldGatewayState::new(Some(String::from("tok-cp-ms")));
        let sub_id = "00000000-0000-0000-0000-000000000505";
        let now = 1_760_000_000_000_i64;

        let mut inv = SubscriptionSecuritySnapshot::new(sub_id, now);
        inv.nodes.push(SecurityNode::hardened_default(
            "kv-persist-01",
            SecurityNodeKind::KeyVault,
            "microsoft.keyvault/vaults",
            "rg-prod",
            "kv-persist-01",
        ));
        evaluate_and_record(&state_before, inv, None).expect("seed inv");

        let cov = MultiSurfaceCollectReceipt {
            entra_graph_status: SurfaceObservationStatus::Observed,
            entra_la_status: SurfaceObservationStatus::Observed,
            l7_waf_status: SurfaceObservationStatus::Observed,
            ddos_status: SurfaceObservationStatus::Observed,
            defender_xdr_status: SurfaceObservationStatus::SkippedUnconfigured,
            dataplane_pii_status: SurfaceObservationStatus::Observed,
            discovered_workspaces: vec![String::from("00000000-0000-0000-0000-000000000777")],
            signals_collected: 4,
            blind_spots: vec![String::from("defender_xdr_edr_identity:SkippedUnconfigured")],
            complete_coverage: false,
        };
        super::super::models_and_ledger::record_multi_surface_coverage(&state_before, sub_id, cov);

        let raw_cp = state_before
            .export_ledger_checkpoint_json()
            .expect("export cp");
        let state_after = SubscriptionShieldGatewayState::new(Some(String::from("tok-cp-ms")));
        let restored = state_after
            .import_ledger_checkpoint_json(&raw_cp)
            .expect("import cp");
        assert!(restored >= 1);

        let (hydrated, ok) = super::super::models_and_ledger::hydrate_delta_snapshot_from_ledger(
            &state_after,
            sub_id,
            now + 60_000,
            Vec::new(),
        );
        assert!(ok, "inventory snapshot must survive checkpoint restart");
        assert_eq!(hydrated.nodes.len(), 1);
        assert_eq!(hydrated.nodes[0].node_id, "kv-persist-01");

        let guard = state_after.ledger.read().expect("read ledger");
        let saved_cov = guard
            .multi_surface_coverages
            .get(sub_id)
            .expect("multi_surface_coverage must survive checkpoint restart");
        assert!(!saved_cov.complete_coverage);
        assert_eq!(saved_cov.blind_spots.len(), 1);
        assert_eq!(
            saved_cov.discovered_workspaces,
            vec!["00000000-0000-0000-0000-000000000777"]
        );
    }

    #[test]
    fn checkpoint_preserves_governance_exemptions_across_restart() {
        let state_before = SubscriptionShieldGatewayState::new(Some(String::from("tok-cp-ex")));
        let now = 1_796_000_000_000_i64;
        let sub_id = "sub-exemption-persist-01";
        let ex = fdai_contracts::subscription_security::SecurityExemption {
            exemption_id: String::from("ex-persist-01"),
            signature_id: String::from("AP-01"),
            target_node_id: String::from("vm-jumpbox-01"),
            approved_by: String::from("var-approver"),
            rationale: String::from("Temporary maintenance window approved by Var"),
            expires_at_ms: now + 86_400_000,
        };
        {
            let mut g = state_before.ledger.write().expect("write ledger");
            g.exemptions.insert(String::from(sub_id), vec![ex.clone()]);
        }
        let raw_cp = state_before
            .export_ledger_checkpoint_json()
            .expect("export cp");
        let state_after = SubscriptionShieldGatewayState::new(Some(String::from("tok-cp-ex")));
        let restored = state_after
            .import_ledger_checkpoint_json(&raw_cp)
            .expect("import cp");
        assert!(restored >= 1);
        let guard = state_after.ledger.read().expect("read ledger");
        let restored_list = guard
            .exemptions
            .get(sub_id)
            .expect("exemptions must survive checkpoint restart");
        assert_eq!(restored_list.len(), 1);
        assert_eq!(restored_list[0].exemption_id, "ex-persist-01");
        assert_eq!(restored_list[0].target_node_id, "vm-jumpbox-01");
    }

    #[test]
    fn proactive_fleet_silence_sweep_detects_dark_subscription_without_new_snapshot() {
        let state = SubscriptionShieldGatewayState::new(Some(String::from("tok-silence-sweep")));
        let t0 = 1_796_000_000_000_i64;

        let mut dark = SubscriptionSecuritySnapshot::new("sub-dark-17", t0);
        dark.max_freshness_seconds = 300;
        let _ = evaluate_and_record(&state, dark, None).expect("record dark baseline");

        let mut healthy = SubscriptionSecuritySnapshot::new("sub-healthy-01", t0 + 800_000);
        healthy.max_freshness_seconds = 300;
        let _ = evaluate_and_record(&state, healthy, None).expect("record healthy baseline");

        // At t0 + 900_000ms: sub-dark-17 has been silent 900s (>300s) with ZERO new snapshots,
        // while sub-healthy-01 reported 100s ago (<300s).
        let alerts = state.sweep_silent_subscriptions_at(t0 + 900_000);
        assert_eq!(alerts.len(), 1, "only dark subscription must emit [SILENT-LOSS]");
        assert_eq!(alerts[0].scope, "sub-dark-17");
        assert_eq!(alerts[0].severity, "critical");
        assert!(alerts[0].title.contains("[SILENT-LOSS]"));
    }
}
