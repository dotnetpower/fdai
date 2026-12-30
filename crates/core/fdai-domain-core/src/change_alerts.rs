// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How people are told about resources that changed without an approved change request.
//!
//! The choice is only about messages. Every such change is detected and recorded whatever is chosen.

use serde_json::Value;

/// The saved choice, with who made it and when.
pub const CHANGE_ALERT_SETTINGS_KEY: &str = "settings:change-alerts:v1";
/// Up to which moment the Core has told people about changes.
pub const CHANGE_ALERT_STATE_KEY: &str = "runtime:change-alerts:v1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChangeAlertMode {
    /// One message per resource, but many changes at the same moment still leave together.
    Instant,
    /// One message for all changes of an hour.
    #[default]
    Hourly,
    /// One message for all changes of a day.
    Daily,
    /// No message. The Console shows the changes as muted.
    Off,
}

impl ChangeAlertMode {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "instant" => Some(Self::Instant),
            "hourly" => Some(Self::Hourly),
            "daily" => Some(Self::Daily),
            "off" => Some(Self::Off),
            _ => None,
        }
    }

    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Instant => "instant",
            Self::Hourly => "hourly",
            Self::Daily => "daily",
            Self::Off => "off",
        }
    }

    /// The saved choice. Nothing saved, or an unknown value, means one message an hour: a broken value
    /// must not silence anything.
    #[must_use]
    pub fn from_settings(saved: &Value) -> Self {
        saved["mode"].as_str().and_then(Self::parse).unwrap_or_default()
    }

    /// Seconds between two messages about many changes.
    #[must_use]
    pub const fn period_secs(self) -> i64 {
        match self {
            Self::Instant | Self::Off => 0,
            Self::Hourly => 3600,
            Self::Daily => 86_400,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_saved_off_silences_the_messages() {
        use ChangeAlertMode::{Daily, Hourly, Instant, Off};
        for mode in [Instant, Hourly, Daily, Off] {
            assert_eq!(ChangeAlertMode::from_settings(&json!({ "mode": mode.code() })), mode);
        }
        for broken in [Value::Null, json!({ "mode": "OFF " }), json!({ "mode": 0 }), json!([])] {
            assert_eq!(ChangeAlertMode::from_settings(&broken), Hourly, "{broken}");
        }
    }
}
