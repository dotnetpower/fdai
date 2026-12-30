// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What the shield must still know after a restart: which findings were told, who usually acts, and the counts of
//! attacks that go on for hours. Without it every restart tells all findings again and takes everyone for known.
//!
//! One small record per subscription, written only when it changed. Resources and log lines are read from Azure
//! again and are not part of it.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, VecDeque};

use fdai_contracts::canonical_digest_fnv1a64;
use fdai_contracts::subscription_security::ActiveIncidentAlertState;
use fdai_http_runtime::serde_json::{self, Value};

use super::agentic_breakout_ledger::AgenticBreakoutState;
use super::invariant_alert_bridge::RollingProvisionEvent;
use super::outgoing_alerts::ToldAlert;
use super::shield_persistence_and_discovery::{SubscriptionNoveltyState, TrackedSensorHeartbeat};
use super::{ShieldLedger, SubscriptionShieldGatewayState};
use crate::mandatory_monitoring_observer::MandatoryObserverPersistence;

const BLOB_PREFIX: &str = "shield_memory:";
/// Counts change with every log line; losing ten minutes of them loses no alert, because the lines are read again.
const COUNTS_EVERY_MS: i64 = 10 * 60_000;
/// An unchanged record is written once a day, so that only those of removed subscriptions expire.
const REFRESH_EVERY_MS: i64 = 24 * 3_600_000;
const EXPIRES_AFTER_MS: i64 = 90 * 24 * 3_600_000;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Told {
    alerts: BTreeMap<String, ToldAlert>,
    incidents: BTreeMap<String, ActiveIncidentAlertState>,
    cooldowns: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Counts {
    provisioning: VecDeque<RollingProvisionEvent>,
    breakout: AgenticBreakoutState,
    usual: SubscriptionNoveltyState,
    sensors: BTreeMap<String, TrackedSensorHeartbeat>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Record {
    told: Told,
    counts: Counts,
}

fn record_of(ledger: &ShieldLedger, subscription_id: &str) -> Record {
    fn of<T: Clone + Default>(map: &BTreeMap<String, T>, key: &str) -> T {
        map.get(key).cloned().unwrap_or_default()
    }
    Record {
        told: Told {
            alerts: of(&ledger.told_alerts, subscription_id),
            incidents: of(&ledger.active_incident_states, subscription_id),
            cooldowns: of(&ledger.cooldowns, subscription_id),
        },
        counts: Counts {
            provisioning: of(&ledger.rolling_provisioning, subscription_id),
            breakout: of(&ledger.breakout_states, subscription_id),
            usual: of(&ledger.novelty_states, subscription_id),
            sensors: of(&ledger.sensor_heartbeats, subscription_id),
        },
    }
}

/// Takes a saved record over. What an event told this process before the record was read stays.
fn take_over(ledger: &mut ShieldLedger, subscription_id: &str, mut saved: Record, now_ms: i64) {
    let key = || String::from(subscription_id);
    // The time without a running process is no sign that a finding ended or that a sensor fell silent.
    saved.told.alerts.values_mut().for_each(|told| told.seen(now_ms));
    saved.counts.sensors.values_mut().for_each(|sensor| sensor.last_seen_ms = now_ms);

    let mut alerts = saved.told.alerts;
    alerts.append(ledger.told_alerts.entry(key()).or_default());
    ledger.told_alerts.insert(key(), alerts);
    let mut incidents = saved.told.incidents;
    incidents.append(ledger.active_incident_states.entry(key()).or_default());
    ledger.active_incident_states.insert(key(), incidents);
    let mut cooldowns = saved.told.cooldowns;
    cooldowns.append(ledger.cooldowns.entry(key()).or_default());
    ledger.cooldowns.insert(key(), cooldowns);
    let mut sensors = saved.counts.sensors;
    sensors.append(ledger.sensor_heartbeats.entry(key()).or_default());
    ledger.sensor_heartbeats.insert(key(), sensors);
    // The log lines behind these are read again, so the saved state is complete without the few events since.
    ledger.rolling_provisioning.insert(key(), saved.counts.provisioning);
    ledger.breakout_states.insert(key(), saved.counts.breakout);
    ledger.novelty_states.insert(key(), saved.counts.usual);
}

/// A digest without the times that every round moves.
fn digest(value: &impl serde::Serialize) -> u64 {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(map) => {
                map.remove("last_seen_ms");
                map.remove("coalesced_count");
                map.values_mut().for_each(strip);
            }
            Value::Array(list) => list.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut value = serde_json::to_value(value).unwrap_or(Value::Null);
    strip(&mut value);
    canonical_digest_fnv1a64(value.to_string().as_bytes())
}

struct Saved {
    at_ms: i64,
    told: u64,
    counts: u64,
}

/// Which records were read and written by this process.
#[derive(Default)]
pub(super) struct ShieldMemory {
    is_loaded: bool,
    saved: BTreeMap<String, Saved>,
    store: Option<MandatoryObserverPersistence>,
}

impl ShieldMemory {
    fn store(&mut self) -> &MandatoryObserverPersistence {
        self.store.get_or_insert_with(MandatoryObserverPersistence::from_env)
    }

    /// Reads the saved records before the first evaluation. While the database does not answer, every round
    /// tries again, and nothing is written over what is stored.
    pub(super) async fn load(&mut self, state: &SubscriptionShieldGatewayState, monitored: &[String], now_ms: i64) {
        if self.is_loaded {
            return;
        }
        let Ok(blobs) = self.store().load_state_blobs(BLOB_PREFIX, true, now_ms).await else {
            return;
        };
        self.is_loaded = true;
        self.restore(state, monitored, blobs, now_ms);
    }

    fn restore(&self, state: &SubscriptionShieldGatewayState, monitored: &[String], blobs: Vec<(String, Value)>, now_ms: i64) {
        let Ok(mut ledger) = state.ledger.write() else {
            return;
        };
        for (key, blob) in blobs {
            let Some(sub) = key.strip_prefix(BLOB_PREFIX) else {
                continue;
            };
            // A subscription that is no longer watched would be reported as silent.
            if !monitored.iter().any(|id| id == sub) {
                continue;
            }
            if let Ok(record) = serde_json::from_value::<Record>(blob) {
                take_over(&mut ledger, sub, record, now_ms);
            }
        }
    }

    /// The record to write now, if something in it changed.
    fn due(&self, state: &SubscriptionShieldGatewayState, subscription_id: &str, now_ms: i64) -> Option<(Value, Saved)> {
        let record = record_of(&*state.ledger.read().ok()?, subscription_id);
        let next = Saved { at_ms: now_ms, told: digest(&record.told), counts: digest(&record.counts) };
        let is_due = self.saved.get(subscription_id).is_none_or(|last| {
            let age = now_ms.saturating_sub(last.at_ms);
            last.told != next.told
                || (last.counts != next.counts && age >= COUNTS_EVERY_MS)
                || age >= REFRESH_EVERY_MS
        });
        if !is_due {
            return None;
        }
        Some((serde_json::to_value(&record).ok()?, next))
    }

    pub(super) async fn save(&mut self, state: &SubscriptionShieldGatewayState, subscription_id: &str, now_ms: i64) {
        if !self.is_loaded {
            return;
        }
        let Some((blob, next)) = self.due(state, subscription_id, now_ms) else {
            return;
        };
        let key = format!("{BLOB_PREFIX}{subscription_id}");
        let written = self
            .store()
            .persist_state_blob(&key, &blob, now_ms, Some(now_ms + EXPIRES_AFTER_MS))
            .await;
        if written.is_ok() {
            self.saved.insert(String::from(subscription_id), next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription_shield_gateway::evaluate_and_record;
    use fdai_contracts::subscription_security::{
        ActivitySignalKind, SecurityActivitySignal, SecurityNode, SecurityNodeKind, SubscriptionSecuritySnapshot,
    };

    const SUB: &str = "sub-memory";
    const MINUTE: i64 = 60_000;
    const HOUR: i64 = 60 * MINUTE;
    const T0: i64 = 1_760_000_000_000;

    fn round(state: &SubscriptionShieldGatewayState, now_ms: i64, actors: &[&str]) -> Vec<String> {
        let mut snapshot = SubscriptionSecuritySnapshot::new(SUB, now_ms);
        snapshot.nodes.push(SecurityNode::hardened_default(
            "kv-main",
            SecurityNodeKind::KeyVault,
            "Microsoft.KeyVault/vaults",
            "rg-core",
            "kv-main",
        ));
        for actor in actors {
            snapshot.activity_signals.push(SecurityActivitySignal {
                signal_id: format!("{actor}-{now_ms}"),
                event_time_ms: now_ms,
                actor_id: String::from(*actor),
                target_node_id: String::from("kv-main"),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 160,
                detail: String::new(),
            });
        }
        let answer = evaluate_and_record(state, snapshot, None).expect("evaluated");
        answer.assessment.notifications.into_iter().filter(|a| a.title_en.contains("[NOVELTY]")).map(|a| a.title_en).collect()
    }

    fn told(state: &SubscriptionShieldGatewayState) -> usize {
        state.ledger.read().expect("ledger").told_alerts.get(SUB).map_or(0, BTreeMap::len)
    }

    fn restarted(state: &SubscriptionShieldGatewayState, now_ms: i64) -> SubscriptionShieldGatewayState {
        let (blob, _) = ShieldMemory::default().due(state, SUB, now_ms).expect("never written");
        let next = SubscriptionShieldGatewayState::new(None);
        let blobs = vec![(format!("{BLOB_PREFIX}{SUB}"), blob.clone()), (format!("{BLOB_PREFIX}gone"), blob)];
        ShieldMemory::default().restore(&next, &[String::from(SUB)], blobs, now_ms);
        next
    }

    #[test]
    fn a_restart_forgets_neither_who_is_known_nor_what_was_told() {
        let state = SubscriptionShieldGatewayState::new(None);
        assert!(round(&state, T0, &["ops"]).is_empty());
        assert!(round(&state, T0 + 5 * HOUR, &["night-job"]).is_empty(), "still learning");
        let later = T0 + 25 * HOUR;
        assert_eq!(round(&state, later, &["ops", "night-job", "intruder"]).len(), 1);
        let before = told(&state);
        assert!(before > 0);

        let next = restarted(&state, later + 5 * HOUR);
        assert_eq!(told(&next), before);
        assert!(!next.ledger.read().expect("ledger").told_alerts.contains_key("gone"), "no longer watched");
        let sent = |state: &SubscriptionShieldGatewayState, at| {
            let held = state.ledger.read().expect("ledger").told_alerts.get(SUB).cloned().unwrap_or_default();
            assert_eq!(round(state, at, &["ops", "intruder"]).len(), 1, "stays visible for a day");
            let guard = state.ledger.read().expect("ledger");
            guard.told_alerts[SUB].iter().filter(|(key, entry)| held.get(*key).is_none_or(|was| was.told_at_ms() != entry.told_at_ms())).count()
        };
        assert_eq!(sent(&next, later + 5 * HOUR + 2 * MINUTE), 0, "nothing is told again");
        assert!(sent(&SubscriptionShieldGatewayState::new(None).tap_learned(later), later + 5 * HOUR + 2 * MINUTE) > 0, "without the record it is");
        assert_eq!(round(&next, later + 6 * HOUR, &["stranger"]).len(), 1, "a new actor is still found");
        assert!(round(&next, later + 25 * HOUR, &["intruder"]).is_empty(), "told once, then known");
    }

    impl SubscriptionShieldGatewayState {
        /// A process that only knows `ops`.
        fn tap_learned(self, now_ms: i64) -> Self {
            assert!(round(&self, now_ms - 25 * HOUR, &["ops"]).is_empty());
            self
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_database_gives_the_next_process_what_this_one_knew() {
        crate::test_database::with_test_database(|db| async move {
            let memory = || ShieldMemory {
                store: Some(MandatoryObserverPersistence::for_test(db.cfg.clone())),
                ..ShieldMemory::default()
            };
            let watched = [String::from(SUB)];
            let state = SubscriptionShieldGatewayState::new(None);
            let mut first = memory();
            first.save(&state, SUB, T0).await;
            first.load(&state, &watched, T0).await;
            round(&state, T0, &["ops"]);
            round(&state, T0 + 25 * HOUR, &["ops", "intruder"]);
            first.save(&state, SUB, T0 + 25 * HOUR).await;

            let next = SubscriptionShieldGatewayState::new(None);
            memory().load(&next, &watched, T0 + 26 * HOUR).await;
            assert!(told(&state) > 0);
            assert_eq!(told(&next), told(&state));
            assert_eq!(round(&next, T0 + 26 * HOUR, &["ops", "stranger"]).len(), 1, "ops is known");
        })
        .await;
    }

    #[test]
    fn an_unchanged_record_is_not_written_again() {
        let state = SubscriptionShieldGatewayState::new(None);
        round(&state, T0, &["ops"]);
        let mut memory = ShieldMemory { is_loaded: true, ..ShieldMemory::default() };
        let (blob, saved) = memory.due(&state, SUB, T0).expect("first");
        assert!(blob.to_string().len() < 4_096, "{}", blob.to_string().len());
        memory.saved.insert(String::from(SUB), saved);
        let mut written = Vec::new();
        for minute in (2..60).step_by(2) {
            round(&state, T0 + minute * MINUTE, &[]);
            if let Some((_, saved)) = memory.due(&state, SUB, T0 + minute * MINUTE) {
                written.push(minute);
                memory.saved.insert(String::from(SUB), saved);
            }
        }
        assert_eq!(written, [32], "only when an attack stage leaves its window of 30 minutes");
        round(&state, T0 + HOUR, &["other"]);
        assert!(memory.due(&state, SUB, T0 + HOUR).is_some());
    }
}
