// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which alerts leave by mail, chosen per severity in Settings > Integrations.

use serde_json::{json, Value};

/// Most urgent first, the order in which people read them.
pub const SEVERITIES: [&str; 4] = ["critical", "high", "medium", "low"];
/// How long a digest collects alerts.
pub const DIGEST_HOURS: [u64; 3] = [1, 4, 24];
const ALERTS: &str = "key LIKE 'runtime:operational-alert:%'";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailTiming {
    /// One mail per alert, at once.
    Now,
    /// One mail for all alerts of a period.
    Digest,
    /// Only the Console shows the alert.
    Off,
}

impl MailTiming {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "now" => Some(Self::Now),
            "digest" => Some(Self::Digest),
            "off" => Some(Self::Off),
            _ => None,
        }
    }

    const fn code(self) -> &'static str {
        match self {
            Self::Now => "now",
            Self::Digest => "digest",
            Self::Off => "off",
        }
    }
}

/// When mail and chat channels get the list of problems that were told before and are still there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DailySummary(Option<i64>);

impl Default for DailySummary {
    /// 09:00 in Korea.
    fn default() -> Self {
        Self(Some(0))
    }
}

impl DailySummary {
    pub const KEY: &'static str = "daily_summary_hour";

    /// `off`, or an hour of the day in UTC.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "off" => Some(Self(None)),
            hour => hour.parse().ok().filter(|hour| (0..24).contains(hour)).map(|hour| Self(Some(hour))),
        }
    }

    #[must_use]
    pub fn from_settings(settings: &Value) -> Self {
        settings[Self::KEY].as_str().and_then(Self::parse).unwrap_or_default()
    }

    #[must_use]
    pub fn code(self) -> String {
        self.0.map_or_else(|| String::from("off"), |hour| hour.to_string())
    }

    /// The last time at or before `now` at which the list was due. `None` when nobody wants it.
    #[must_use]
    pub fn slot(self, now: i64) -> Option<i64> {
        let offset = self.0? * 3600;
        Some((now - offset).div_euclid(86_400) * 86_400 + offset)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MailLevels {
    /// In the order of [`SEVERITIES`].
    timing: [MailTiming; 4],
    pub digest_hours: u64,
}

impl Default for MailLevels {
    /// Only what cannot wait interrupts people. An installation can raise hundreds of high alerts a day.
    fn default() -> Self {
        Self {
            timing: [MailTiming::Now, MailTiming::Digest, MailTiming::Off, MailTiming::Off],
            digest_hours: DIGEST_HOURS[0],
        }
    }
}

impl MailLevels {
    /// Reads the saved integration settings. A missing or unknown value keeps its default.
    #[must_use]
    pub fn from_settings(settings: &Value) -> Self {
        let mut levels = Self::default();
        for (slot, severity) in levels.timing.iter_mut().zip(SEVERITIES) {
            let saved = settings["email_levels"][severity].as_str();
            *slot = saved.and_then(MailTiming::parse).unwrap_or(*slot);
        }
        if let Some(hours) = settings["email_digest_hours"].as_u64().filter(|h| DIGEST_HOURS.contains(h)) {
            levels.digest_hours = hours;
        }
        levels
    }

    /// Whether every given value is one that [`Self::from_settings`] understands.
    #[must_use]
    pub fn accepts(levels: Option<&Value>, digest_hours: Option<u64>) -> bool {
        digest_hours.is_none_or(|hours| DIGEST_HOURS.contains(&hours))
            && levels.is_none_or(|levels| {
                levels.as_object().is_some_and(|levels| {
                    levels.iter().all(|(severity, timing)| {
                        SEVERITIES.contains(&severity.as_str())
                            && timing.as_str().and_then(MailTiming::parse).is_some()
                    })
                })
            })
    }

    /// The `email_levels` part of the saved settings.
    #[must_use]
    pub fn to_value(&self) -> Value {
        json!({
            "critical": self.timing[0].code(),
            "high": self.timing[1].code(),
            "medium": self.timing[2].code(),
            "low": self.timing[3].code(),
        })
    }

    #[must_use]
    pub fn timing(&self, severity: &str) -> MailTiming {
        let at = SEVERITIES.iter().position(|known| severity.trim().eq_ignore_ascii_case(known));
        at.map_or(MailTiming::Off, |at| self.timing[at])
    }

    #[must_use]
    pub fn digest_severities(&self) -> Vec<&'static str> {
        SEVERITIES
            .into_iter()
            .filter(|severity| self.timing(severity) == MailTiming::Digest)
            .collect()
    }

    #[must_use]
    pub fn are_all_off(&self) -> bool {
        SEVERITIES.iter().all(|severity| self.timing(severity) == MailTiming::Off)
    }

    /// Open alerts of the digest severities that were raised or repeated since `since`, newest first.
    #[must_use]
    pub fn digest_sql(&self, since: i64, limit: usize) -> Option<String> {
        let severities = self.digest_severities();
        (!severities.is_empty()).then(|| {
            format!(
                "SELECT value::text FROM state_kv WHERE {ALERTS} \
                 AND COALESCE(value->>'state', 'open') = 'open' \
                 AND COALESCE(value->>'notification', '') <> 'muted' \
                 AND value->>'severity' IN ('{}') AND updated_at >= to_timestamp({since}) \
                 ORDER BY updated_at DESC, key LIMIT {limit}",
                severities.join("', '")
            )
        })
    }
}

/// Alerts per severity in the last 24 hours, so that a choice shows its cost in mails.
pub const RECENT_COUNTS_SQL: &str = "SELECT value->>'severity', count(*)::text FROM state_kv \
     WHERE key LIKE 'runtime:operational-alert:%' AND updated_at >= now() - interval '24 hours' \
     GROUP BY 1";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_daily_summary_is_due_at_its_hour_unless_it_is_off() {
        let at = |raw: &str| DailySummary::from_settings(&json!({ DailySummary::KEY: raw }));
        let day = 86_400 * 20_000;
        assert_eq!(at("5").slot(day + 5 * 3600), Some(day + 5 * 3600));
        assert_eq!(at("5").slot(day + 5 * 3600 - 1), Some(day - 19 * 3600));
        assert_eq!((at("off").slot(day), at("off").code()), (None, String::from("off")));
        assert_eq!((at("24"), at("23").code()), (DailySummary::default(), String::from("23")));
    }

    #[test]
    fn only_critical_alerts_interrupt_until_someone_chooses_otherwise() {
        let levels = MailLevels::from_settings(&Value::Null);
        assert_eq!(levels, MailLevels::default());
        let all = SEVERITIES.map(|severity| levels.timing(severity));
        assert_eq!(all, [MailTiming::Now, MailTiming::Digest, MailTiming::Off, MailTiming::Off]);
        assert_eq!(levels.timing("unknown"), MailTiming::Off);

        let saved = json!({
            "email_levels": { "critical": "digest", "low": "now", "high": "sometimes" },
            "email_digest_hours": 24,
        });
        let levels = MailLevels::from_settings(&saved);
        assert_eq!(levels.digest_severities(), ["critical", "high"]);
        assert_eq!((levels.timing("low"), levels.digest_hours), (MailTiming::Now, 24));
        let again = json!({ "email_levels": levels.to_value(), "email_digest_hours": 24 });
        assert_eq!(MailLevels::from_settings(&again), levels);
        let sql = levels.digest_sql(10, 5).unwrap_or_default();
        assert!(sql.contains("IN ('critical', 'high')") && sql.contains("to_timestamp(10)"));
    }

    #[test]
    fn a_save_with_an_unknown_level_is_refused() {
        assert!(MailLevels::accepts(None, None));
        assert!(MailLevels::accepts(Some(&json!({ "high": "off" })), Some(4)));
        assert!(!MailLevels::accepts(Some(&json!({ "high": "maybe" })), None));
        assert!(!MailLevels::accepts(Some(&json!({ "urgent": "now" })), None));
        assert!(!MailLevels::accepts(Some(&json!("now")), None));
        assert!(!MailLevels::accepts(None, Some(2)));
        let none = json!({ "email_levels": { "high": "off" } });
        assert_eq!(MailLevels::from_settings(&none).digest_sql(0, 1), None);
    }
}
