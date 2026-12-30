// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The event that agents exchange.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::spec::{owner_of, AgentName};

/// An event that an agent wants to publish.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NewEvent {
    pub topic: String,
    /// Follows one situation from the first signal to the learned rule.
    pub correlation_id: String,
    /// Publishing the same topic and key again has no effect.
    pub idempotency_key: String,
    /// Events with the same key reach each agent in order, one at a time.
    pub ordering_key: String,
    pub payload: Value,
}

impl NewEvent {
    /// An event ordered by its situation. Use [`NewEvent::ordered_by`] for a resource change.
    #[must_use]
    pub fn new(
        topic: &str,
        correlation_id: impl Into<String>,
        idempotency_key: impl Into<String>,
        payload: Value,
    ) -> Self {
        let correlation_id = correlation_id.into();
        Self {
            topic: topic.to_string(),
            ordering_key: correlation_id.clone(),
            correlation_id,
            idempotency_key: idempotency_key.into(),
            payload,
        }
    }

    #[must_use]
    pub fn ordered_by(mut self, key: impl Into<String>) -> Self {
        self.ordering_key = key.into();
        self
    }

    /// Checks that `publisher` may publish this event and that it can be traced and deduplicated.
    ///
    /// # Errors
    /// Returns a stable reason code.
    pub fn validate(&self, publisher: AgentName) -> Result<(), &'static str> {
        if owner_of(&self.topic) != Some(publisher) {
            return Err("topic_not_owned_by_publisher");
        }
        if [&self.correlation_id, &self.idempotency_key, &self.ordering_key]
            .iter()
            .any(|value| value.trim().is_empty())
        {
            return Err("event_identity_missing");
        }
        if !self.payload.is_object() {
            return Err("event_payload_not_an_object");
        }
        Ok(())
    }
}

/// A stored event as an agent receives it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentEvent {
    pub seq: i64,
    pub event_id: String,
    pub topic: String,
    pub publisher: AgentName,
    pub correlation_id: String,
    pub idempotency_key: String,
    pub ordering_key: String,
    pub emitted_at: String,
    /// Seconds since 1970, from the database clock.
    pub emitted_at_s: i64,
    pub payload: Value,
}

impl AgentEvent {
    /// A text field of the payload, or an empty string.
    #[must_use]
    pub fn text(&self, field: &str) -> &str {
        self.payload.get(field).and_then(Value::as_str).unwrap_or("")
    }

    #[must_use]
    pub fn number(&self, field: &str) -> Option<f64> {
        self.payload.get(field).and_then(Value::as_f64)
    }

    #[must_use]
    pub fn flag(&self, field: &str) -> bool {
        self.payload.get(field).and_then(Value::as_bool) == Some(true)
    }
}
