// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Typed, secret-free cycle outcomes and bounded terminal receipts.
//!
//! Only the source, kind, and HTTP status of a failure are ever persisted. Response bodies,
//! identifiers, and raw error text stay out of state.

use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde_json::{self, json, Value};

use super::cycle_lock::CYCLE_LOCK_LOST_REASON;
use super::SyncLane;

/// Marks errors raised by Azure Resource Graph requests.
pub(super) const RESOURCE_GRAPH_ERROR_PREFIX: &str = "resource_graph: ";
pub(super) const IDENTITY_ERROR_PREFIX: &str = "identity: ";
pub(super) const STATE_STORE_ERROR_PREFIX: &str = "state_store: ";

pub(super) const CAMPAIGN_STATE_KEY: &str = "observation-campaign:source:inventory";
/// Retention is per outcome class, so healthy cycles never evict a failure.
pub(super) const MAX_TERMINAL_RECEIPTS: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FailureSource {
    ResourceGraph,
    Arm,
    Identity,
    StateStore,
    Observer,
}

impl FailureSource {
    const fn as_str(self) -> &'static str {
        match self {
            Self::ResourceGraph => "resource_graph",
            Self::Arm => "arm",
            Self::Identity => "identity",
            Self::StateStore => "state_store",
            Self::Observer => "observer",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FailureKind {
    Unauthorized,
    Forbidden,
    SubscriptionDenied,
    ProviderNotRegistered,
    Throttled,
    Timeout,
    Transport,
    ServerError,
    RequestRejected,
    MalformedResponse,
    PageCap,
    ResultTruncated,
    NextLinkRejected,
    NoSubscriptions,
    Unavailable,
    LockLost,
    Unclassified,
}

impl FailureKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::SubscriptionDenied => "subscription_denied",
            Self::ProviderNotRegistered => "provider_not_registered",
            Self::Throttled => "throttled",
            Self::Timeout => "timeout",
            Self::Transport => "transport",
            Self::ServerError => "server_error",
            Self::RequestRejected => "request_rejected",
            Self::MalformedResponse => "malformed_response",
            Self::PageCap => "page_cap",
            Self::ResultTruncated => "result_truncated",
            Self::NextLinkRejected => "next_link_rejected",
            Self::NoSubscriptions => "no_subscriptions",
            Self::Unavailable => "unavailable",
            Self::LockLost => "lock_lost",
            Self::Unclassified => "unclassified",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ObserverFailure {
    pub(super) source: FailureSource,
    pub(super) kind: FailureKind,
    pub(super) http_status: Option<u16>,
}

impl ObserverFailure {
    pub(super) const fn new(source: FailureSource, kind: FailureKind) -> Self {
        Self {
            source,
            kind,
            http_status: None,
        }
    }

    /// Classify an internal error string. The input is inspected and then discarded.
    pub(super) fn classify(error: &str) -> Self {
        if let Some(rest) = error.strip_prefix(STATE_STORE_ERROR_PREFIX) {
            let kind = if rest == CYCLE_LOCK_LOST_REASON {
                FailureKind::LockLost
            } else {
                FailureKind::Unavailable
            };
            return Self::new(FailureSource::StateStore, kind);
        }
        if let Some(rest) = error.strip_prefix(IDENTITY_ERROR_PREFIX) {
            let kind = if rest.contains("timed out") {
                FailureKind::Timeout
            } else {
                FailureKind::Unavailable
            };
            return Self::new(FailureSource::Identity, kind);
        }
        let (source, message) = match error.strip_prefix(RESOURCE_GRAPH_ERROR_PREFIX) {
            Some(rest) => (FailureSource::ResourceGraph, rest),
            None if error.starts_with("ARM ") => (FailureSource::Arm, error),
            None if error.starts_with("no enabled Azure subscriptions") => {
                return Self::new(FailureSource::Arm, FailureKind::NoSubscriptions);
            }
            None => (FailureSource::Observer, error),
        };
        if let Some(rest) = message.strip_prefix("ARM HTTP ") {
            let http_status = rest
                .split(|c: char| !c.is_ascii_digit())
                .next()
                .and_then(|digits| digits.parse::<u16>().ok());
            let kind = if rest.contains("MissingSubscriptionRegistration") {
                FailureKind::ProviderNotRegistered
            } else if rest.contains("SubscriptionNotFound") {
                FailureKind::SubscriptionDenied
            } else {
                match http_status {
                    Some(401) => FailureKind::Unauthorized,
                    // Every Resource Graph request is scoped to a subscription list.
                    Some(403) if source == FailureSource::ResourceGraph => {
                        FailureKind::SubscriptionDenied
                    }
                    Some(403) => FailureKind::Forbidden,
                    Some(408 | 504) => FailureKind::Timeout,
                    Some(429) => FailureKind::Throttled,
                    Some(500..=599) => FailureKind::ServerError,
                    _ if rest.contains("AuthorizationFailed") => FailureKind::Forbidden,
                    _ => FailureKind::RequestRejected,
                }
            };
            return Self {
                source,
                kind,
                http_status,
            };
        }
        let kind = if message.starts_with("ARM request timed out")
            || message.starts_with("ARM response body timed out")
        {
            FailureKind::Timeout
        } else if message.starts_with("ARM request failed")
            || message.starts_with("ARM response read error")
        {
            FailureKind::Transport
        } else if message.starts_with("ARM JSON decode error") {
            FailureKind::MalformedResponse
        } else if message.starts_with("ARM nextLink rejected") {
            FailureKind::NextLinkRejected
        } else {
            FailureKind::Unclassified
        };
        Self::new(source, kind)
    }

    /// Whether Resource Graph itself is blocked, so direct ARM listing is worth attempting.
    pub(super) fn permits_arm_fallback(self) -> bool {
        self.source == FailureSource::ResourceGraph
            && (self.http_status == Some(403)
                || matches!(
                    self.kind,
                    FailureKind::Forbidden | FailureKind::ProviderNotRegistered
                ))
    }

    pub(super) fn code(self) -> String {
        format!("{}_{}", self.source.as_str(), self.kind.as_str())
    }

    pub(super) fn summary(self) -> String {
        match self.http_status {
            Some(status) => format!("{} (http {status})", self.code()),
            None => self.code(),
        }
    }

    pub(super) fn to_json(self) -> Value {
        json!({
            "code": self.code(),
            "source": self.source.as_str(),
            "kind": self.kind.as_str(),
            "http_status": self.http_status,
        })
    }
}

/// Append `value` when it is not already present.
pub(super) fn push_unique<T: PartialEq>(list: &mut Vec<T>, value: T) {
    if !list.contains(&value) {
        list.push(value);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TerminalOutcome {
    Success,
    Incomplete,
    Failure,
}

impl TerminalOutcome {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Incomplete => "incomplete",
            Self::Failure => "failure",
        }
    }
}

/// Carry earlier receipts into `current` and prepend the receipt of this cycle.
pub(super) fn merge_terminal_receipts(
    previous: Option<&Value>,
    mut current: Value,
    outcome: TerminalOutcome,
    receipt: Value,
) -> Value {
    let mut receipts = previous
        .and_then(|value| value.get("terminal_receipts"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let list = receipts
        .entry(outcome.as_str())
        .or_insert_with(|| Value::Array(Vec::new()));
    if let Some(entries) = list.as_array_mut() {
        entries.insert(0, receipt);
        entries.truncate(MAX_TERMINAL_RECEIPTS);
    }
    if let Some(object) = current.as_object_mut() {
        object.insert(String::from("terminal_receipts"), Value::Object(receipts));
    }
    current
}

/// Build the receipt from the already secret-free campaign state of this cycle.
pub(super) fn terminal_receipt(current: &Value) -> Value {
    let mut receipt = serde_json::Map::new();
    for field in [
        "observed_at",
        "lane",
        "cycle_seq",
        "status",
        "coverage",
        "reason_codes",
        "failures",
        "fallback_from",
    ] {
        if let Some(value) = current.get(field) {
            receipt.insert(String::from(field), value.clone());
        }
    }
    Value::Object(receipt)
}

/// Keep what the last scan of Resource Graph said while the ARM listing reports in between.
///
/// The listing runs far more often and reads names only, so a complete one says nothing about the
/// settings, relationships, and role assignments that the scan could not read.
pub(super) fn carry_deep_scan(previous: Option<&Value>, mut current: Value) -> Value {
    let was_fallback = !current["fallback_from"].is_null();
    if was_fallback || current["lane"] == SyncLane::ArgDeep.as_str() {
        let status = if was_fallback { json!("fallback") } else { current["status"].clone() };
        current["deep_scan"] = json!({
            "status": status,
            "reason_codes": current["reason_codes"],
            "observed_at": current["observed_at"],
        });
        return current;
    }
    let Some(deep) = previous.map(|value| &value["deep_scan"]).filter(|deep| deep.is_object()) else {
        return current;
    };
    current["deep_scan"] = deep.clone();
    if deep["status"] != "healthy" {
        let mut codes = current["reason_codes"].as_array().cloned().unwrap_or_default();
        for code in deep["reason_codes"].as_array().into_iter().flatten() {
            push_unique(&mut codes, code.clone());
        }
        current["reason_codes"] = Value::Array(codes);
        if current["status"] == "healthy" {
            current["status"] = json!("partial");
            current["coverage"] = json!("partial");
        }
    }
    current
}

/// Replace the campaign state while retaining the receipt history.
///
/// The transaction advisory lock serializes the read-merge-write across replicas.
pub(super) async fn persist_campaign_state(
    client: &mut PgWireClient,
    current: Value,
    outcome: TerminalOutcome,
) -> Result<(), &'static str> {
    let written = async {
        client
            .simple_query(
                "BEGIN; SELECT pg_advisory_xact_lock(hashtext('fdai.inventory.campaign-state.v1'))",
            )
            .await?;
        let key = pg_quote_literal(CAMPAIGN_STATE_KEY);
        let previous = client
            .simple_query(&format!(
                "SELECT value::text FROM state_kv WHERE key = {key} LIMIT 1"
            ))
            .await?;
        let previous = previous
            .rows
            .first()
            .and_then(|row| row.first())
            .and_then(Option::as_deref)
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok());
        let receipt = terminal_receipt(&current);
        let current = carry_deep_scan(previous.as_ref(), current);
        let merged = merge_terminal_receipts(previous.as_ref(), current, outcome, receipt);
        let value = pg_quote_literal(&merged.to_string());
        client
            .simple_query(&format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ({key}, {value}::jsonb, NOW()) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
            ))
            .await?;
        client.simple_query("COMMIT").await?;
        Ok::<(), String>(())
    }
    .await;
    if written.is_err() {
        let _ = client.simple_query("ROLLBACK").await;
        return Err("inventory campaign state write failed");
    }
    Ok(())
}
