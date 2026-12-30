// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pull-based Azure Monitor alert intake through Event Hubs.
//!
//! The deployed core has no public ingress, so Action Groups cannot call its webhook. They write to
//! an event hub instead and this consumer reads it over the Kafka endpoint with the core's managed
//! identity. Every record goes through the same parser and dispatcher as the webhook.
//!
//! Offsets are stored after a batch was handled (at-least-once). A replayed alert is absorbed by the
//! rolling event ring and the finding digest. The bearer token is only ever sent to an Event Hubs
//! host: the endpoint suffix is validated and the token audience is derived from that host.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::future::Future;
use std::time::Duration;

use fdai_adapter_kafka::{
    KafkaBrokerConfig, KafkaFetchBatch, KafkaOauthSession, ERR_OFFSET_OUT_OF_RANGE, OFFSET_EARLIEST,
};
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{AlertIntakeMode, AlertIntakeStatus};
use fdai_http_runtime::axum::{extract::State, Json};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, json, Value};
use tokio::sync::RwLock;

use super::{current_unix_ms, MandatoryMonitoringObserverState};
use crate::azure_log_observer::{AzureLogObserverState, CachedToken};

pub const DEFAULT_ALERT_TOPIC: &str = "mandatory-alerts";
const OFFSETS_BLOB_PREFIX: &str = "alert_intake_offsets:";
const EVENT_HUBS_SUFFIXES: [&str; 3] = [
    ".servicebus.windows.net",
    ".servicebus.usgovcloudapi.net",
    ".servicebus.chinacloudapi.cn",
];
/// Event Hubs drops a session when its token expires; reconnecting earlier avoids the error.
const SESSION_MAX_AGE_MS: i64 = 30 * 60 * 1_000;
/// Without a successful poll for this long the intake is reported as disconnected.
const CONNECTED_WINDOW_MS: i64 = 2 * 60 * 1_000;
const MAX_BACKOFF_SECS: u64 = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlertIntakeConfig {
    pub bootstrap: String,
    pub topic: String,
}

impl AlertIntakeConfig {
    /// `Ok(None)` when not configured; `Err` when configured with an unusable endpoint or topic.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Option<Self>, String> {
        let read = |k: &str| lookup(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let Some(bootstrap) = read("FDAI_MANDATORY_ALERT_EVENTHUB_BOOTSTRAP") else {
            return Ok(None);
        };
        let topic = read("FDAI_MANDATORY_ALERT_EVENTHUB_TOPIC").unwrap_or_else(|| String::from(DEFAULT_ALERT_TOPIC));
        let host = bootstrap
            .strip_suffix(":9093")
            .map(str::to_ascii_lowercase)
            .ok_or_else(|| String::from("alert_intake_bootstrap_must_use_port_9093"))?;
        let is_event_hubs = EVENT_HUBS_SUFFIXES.iter().any(|s| {
            host.strip_suffix(s).is_some_and(|ns| {
                !ns.is_empty() && ns.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        });
        if !is_event_hubs {
            return Err(String::from("alert_intake_bootstrap_is_not_an_event_hubs_namespace"));
        }
        if topic.len() > 256 || !topic.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')) {
            return Err(String::from("alert_intake_topic_is_invalid"));
        }
        Ok(Some(Self { bootstrap: format!("{host}:9093"), topic }))
    }

    pub fn from_env() -> Result<Option<Self>, String> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    fn token_scope(&self) -> String {
        format!("https://{}/.default", self.bootstrap.trim_end_matches(":9093"))
    }
}

/// Where alerts come from and whether Azure can reach this process at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlertIntakeSettings {
    /// `Err` keeps the reason of an unusable configuration so status can show it.
    pub event_hub: Result<Option<AlertIntakeConfig>, String>,
    pub local_venue: bool,
}

impl Default for AlertIntakeSettings {
    fn default() -> Self {
        Self { event_hub: Ok(None), local_venue: false }
    }
}

impl AlertIntakeSettings {
    #[must_use]
    pub fn from_env() -> Self {
        Self {
            event_hub: AlertIntakeConfig::from_env(),
            local_venue: std::env::var("FDAI_EXECUTION_VENUE").is_ok_and(|v| v.trim().eq_ignore_ascii_case("local")),
        }
    }
}

pub(super) async fn handle_alert_intake(State(state): State<MandatoryMonitoringObserverState>) -> Json<Value> {
    let status = state.alert_intake_status().await;
    let rt = state.alert_intake.read().await.clone();
    let settings = &state.alert_intake_settings;
    Json(json!({
        "mode": status.mode,
        "local_venue": status.local_venue,
        "connected": status.connected,
        "topic": settings.event_hub.as_ref().ok().and_then(|c| c.as_ref()).map(|c| c.topic.clone()),
        "last_alert_ms": rt.last_alert_ms,
        "last_alert_rule": rt.last_alert_rule,
        "alerts_received": rt.alerts_received,
        "alerts_dispatched": rt.alerts_dispatched,
        "records_rejected": rt.records_rejected,
        "last_error": status.last_error,
        "webhook_auth_configured": state.config.webhook_auth_configured(),
        "activity_log_direct": state.current_direct_read().await.map(|r| r.status),
    }))
}

/// Runtime facts about alert receipt, shared by the Event Hubs consumer and the webhook.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
pub struct AlertIntakeRuntime {
    pub last_poll_ok_ms: Option<i64>,
    pub last_alert_ms: Option<i64>,
    pub last_alert_rule: Option<String>,
    pub alerts_received: u64,
    pub alerts_dispatched: u64,
    pub records_rejected: u64,
    pub last_error: Option<String>,
}

impl AlertIntakeRuntime {
    #[must_use]
    pub fn connected_at(&self, now_ms: i64) -> bool {
        self.last_poll_ok_ms.is_some_and(|t| now_ms.saturating_sub(t) <= CONNECTED_WINDOW_MS)
    }

    pub(super) fn record_alert(&mut self, now_ms: i64, rule: &str, dispatched: bool) {
        self.last_alert_ms = Some(now_ms);
        let rule: String = rule.chars().filter(|c| !c.is_control()).take(256).collect();
        self.last_alert_rule = (!rule.is_empty()).then_some(rule);
        self.alerts_received = self.alerts_received.saturating_add(1);
        self.alerts_dispatched = self.alerts_dispatched.saturating_add(u64::from(dispatched));
    }
}

/// The broker operations the consumer needs (a scripted session replaces it in tests).
pub trait AlertSession: Send {
    fn partitions(&mut self, topic: &str) -> impl Future<Output = Result<Vec<i32>, String>> + Send;
    fn earliest(&mut self, topic: &str, partition: i32) -> impl Future<Output = Result<i64, String>> + Send;
    fn fetch(&mut self, topic: &str, partition: i32, offset: i64, wait_ms: i32) -> impl Future<Output = Result<KafkaFetchBatch, String>> + Send;
}

impl AlertSession for KafkaOauthSession {
    async fn partitions(&mut self, topic: &str) -> Result<Vec<i32>, String> {
        Self::partitions(self, topic).await
    }
    async fn earliest(&mut self, topic: &str, partition: i32) -> Result<i64, String> {
        self.list_offset(topic, partition, OFFSET_EARLIEST).await
    }
    async fn fetch(&mut self, topic: &str, partition: i32, offset: i64, wait_ms: i32) -> Result<KafkaFetchBatch, String> {
        Self::fetch(self, topic, partition, offset, wait_ms).await
    }
}

/// Common Alert Schema payloads in one record. `None` when the record is not JSON objects.
fn decode_record(value: &[u8]) -> Option<Vec<Value>> {
    match serde_json::from_slice::<Value>(value).ok()? {
        Value::Array(items) if !items.is_empty() && items.iter().all(Value::is_object) => Some(items),
        v @ Value::Object(_) => Some(vec![v]),
        _ => None,
    }
}

fn decode_offsets(blob: &Value) -> BTreeMap<i32, i64> {
    blob.get("next_offsets")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.parse().ok()?, v.as_i64().filter(|o| *o >= 0)?)))
        .collect()
}

impl MandatoryMonitoringObserverState {
    pub(crate) async fn alert_intake_status(&self) -> AlertIntakeStatus {
        let rt = self.alert_intake.read().await.clone();
        let (mode, connected, last_error) = match &self.alert_intake_settings.event_hub {
            Ok(Some(_)) => (AlertIntakeMode::EventHub, rt.connected_at(current_unix_ms()), rt.last_error),
            Err(e) => (AlertIntakeMode::EventHub, false, Some(e.clone())),
            Ok(None) if self.config.webhook_auth_configured() || super::webhook_entra_auth_available() => {
                (AlertIntakeMode::Webhook, rt.last_alert_ms.is_some(), None)
            }
            Ok(None) => (AlertIntakeMode::None, false, None),
        };
        AlertIntakeStatus {
            mode,
            local_venue: self.alert_intake_settings.local_venue,
            connected,
            last_alert_ms: rt.last_alert_ms,
            last_error,
        }
    }

    /// Polls every partition once. `offsets` advances only past records that were handled.
    pub(crate) async fn poll_alert_partitions<S: AlertSession>(
        &self,
        session: &mut S,
        topic: &str,
        partitions: &[i32],
        offsets: &mut BTreeMap<i32, i64>,
    ) -> Result<(), String> {
        let wait_ms = 2_000 / i32::try_from(partitions.len().max(1)).unwrap_or(i32::MAX);
        for &partition in partitions {
            let offset = match offsets.get(&partition) {
                Some(o) => *o,
                None => {
                    let earliest = session.earliest(topic, partition).await?;
                    offsets.insert(partition, earliest);
                    earliest
                }
            };
            let batch = match session.fetch(topic, partition, offset, wait_ms.max(100)).await {
                Ok(b) => b,
                Err(e) if e.ends_with(ERR_OFFSET_OUT_OF_RANGE) => {
                    // Retention passed the stored offset: resume at the oldest record and say so.
                    offsets.insert(partition, session.earliest(topic, partition).await?);
                    self.alert_intake.write().await.last_error =
                        Some(String::from("stored_offset_expired_some_alerts_were_not_read"));
                    continue;
                }
                Err(e) => return Err(e),
            };
            for record in &batch.records {
                match decode_record(&record.value) {
                    Some(payloads) => {
                        for payload in payloads {
                            self.ingest_azure_alert_webhook(&payload).await;
                        }
                    }
                    // A malformed record must not block the partition forever.
                    None => {
                        let mut rt = self.alert_intake.write().await;
                        rt.records_rejected = rt.records_rejected.saturating_add(1);
                    }
                }
            }
            if batch.records.is_empty() && batch.next_offset > offset {
                // Skipped offsets without records: a compression this client cannot read.
                let skipped = u64::try_from(batch.next_offset - offset).unwrap_or(0);
                let mut rt = self.alert_intake.write().await;
                rt.records_rejected = rt.records_rejected.saturating_add(skipped);
                rt.last_error = Some(String::from("records_could_not_be_decoded"));
            }
            if batch.next_offset > offset {
                offsets.insert(partition, batch.next_offset);
                self.persist_alert_offsets(topic, offsets).await;
            }
        }
        self.alert_intake.write().await.last_poll_ok_ms = Some(current_unix_ms());
        Ok(())
    }

    async fn persist_alert_offsets(&self, topic: &str, offsets: &BTreeMap<i32, i64>) {
        let next: serde_json::Map<String, Value> =
            offsets.iter().map(|(p, o)| (p.to_string(), Value::from(*o))).collect();
        let blob = json!({ "schema": "fdai.mandatory_monitoring.alert_offsets.v1", "next_offsets": next });
        if let Err(e) = self
            .persistence
            .persist_state_blob(&format!("{OFFSETS_BLOB_PREFIX}{topic}"), &blob, current_unix_ms(), None)
            .await
        {
            *self.last_persistence_error.write().await = Some(e);
        }
    }

    async fn load_alert_offsets(&self, topic: &str) -> Result<BTreeMap<i32, i64>, String> {
        let blobs = self
            .persistence
            .load_state_blobs(&format!("{OFFSETS_BLOB_PREFIX}{topic}"), false, current_unix_ms())
            .await?;
        Ok(blobs.first().map(|(_, b)| decode_offsets(b)).unwrap_or_default())
    }

    async fn run_alert_session(
        &self,
        cfg: &AlertIntakeConfig,
        token_cache: &RwLock<Option<CachedToken>>,
        force_token: bool,
        offsets: &mut Option<BTreeMap<i32, i64>>,
    ) -> Result<(), String> {
        let token = AzureLogObserverState::acquire_cached_token(token_cache, &cfg.token_scope(), force_token)
            .await
            .map_err(|_| String::from("event_hubs_token_unavailable"))?;
        let broker = KafkaBrokerConfig {
            broker_addr: cfg.bootstrap.clone(),
            client_id: String::from("fdai-mandatory-alert-intake"),
            dlq_topic: String::new(),
            use_tls: true,
        };
        let mut session = KafkaOauthSession::connect(&broker, &token).await?;
        let partitions = AlertSession::partitions(&mut session, &cfg.topic).await?;
        if offsets.is_none() {
            // Reading from the start because the store was briefly down would replay alerts.
            *offsets = Some(self.load_alert_offsets(&cfg.topic).await?);
        }
        let current = offsets.get_or_insert_with(BTreeMap::new);
        self.alert_intake.write().await.last_error = None;
        let opened = current_unix_ms();
        while current_unix_ms().saturating_sub(opened) < SESSION_MAX_AGE_MS {
            self.poll_alert_partitions(&mut session, &cfg.topic, &partitions, current).await?;
        }
        Ok(())
    }

    /// Runs the consumer until the process ends, reconnecting with bounded backoff.
    pub(crate) async fn run_alert_intake(self, cfg: AlertIntakeConfig) {
        let token_cache = RwLock::new(None);
        let mut offsets = None;
        let mut failures = 0_u32;
        loop {
            match self.run_alert_session(&cfg, &token_cache, failures > 0, &mut offsets).await {
                Ok(()) => failures = 0,
                Err(e) => {
                    // A session that had polled successfully starts the backoff over.
                    let was_connected = self.alert_intake.read().await.connected_at(current_unix_ms());
                    failures = if was_connected { 1 } else { failures.saturating_add(1) };
                    // Transport errors name the endpoint; status must not.
                    let host = cfg.bootstrap.trim_end_matches(":9093");
                    let text: String = e.replace(&cfg.bootstrap, "event hub").replace(host, "event hub")
                        .chars().filter(|c| !c.is_control()).take(200).collect();
                    self.alert_intake.write().await.last_error = Some(text);
                    let wait = 5_u64.saturating_mul(1 << failures.min(5)).min(MAX_BACKOFF_SECS);
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "alert_intake_tests.rs"]
mod tests;
