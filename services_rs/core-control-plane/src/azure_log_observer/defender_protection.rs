// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Microsoft Defender for Cloud turns on the protection of an AI account by itself, when its plan is on.
//!
//! A write to this setting can also turn the protection off, and the Activity Log does not say which it was.
//! It is no threat only when all of this holds:
//!
//! - The token of the request belongs to the application of Microsoft for this task. An application ID is
//!   unique in Microsoft Entra ID, and this one is owned by the tenant of Microsoft. The application signed in
//!   with a certificate and not with a password that somebody added.
//! - Azure says now that the setting is on, that it holds nothing else, and that this application wrote it
//!   last, at the time of the request.
//!
//! Whatever cannot be read or differs is told as always. So is a write that a later one replaced, because
//! nobody can tell any more what it did.

use crate::mandatory_monitoring_observer::telemetry_source::SourceFuture;
use crate::subscription_shield_collector::parse_iso8601_utc_ms;
use fdai_http_runtime::serde_json::Value;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// "Microsoft Defender for Cloud for AI", owned by the Microsoft Services tenant.
const DEFENDER_FOR_AI: &str = "1efb1569-5fd6-4938-8b8d-9f3aa07c658d";
const WRITE: &str = "microsoft.cognitiveservices/accounts/defenderforaisettings/write";
const SETTING: &str = "/defenderforaisettings/";
const API: &str = "2024-10-01";
const CLOCK_MS: i64 = 5_000;
/// One read of the log asks for at most this many settings.
const MOST_READS: usize = 20;
const MOST_KNOWN: usize = 1_000;
const READ_LIMIT: Duration = Duration::from_secs(10);

/// A record of a write by the application of Microsoft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProtectionWrite {
    path: String,
    correlation: String,
    at_ms: i64,
}

/// Writes that are proven, so that a later read does not need Azure again.
static PROVEN: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

impl ProtectionWrite {
    pub(crate) fn read(item: &Value) -> Option<Self> {
        let text = |pointer: &str| item.pointer(pointer).and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
        let is_microsoft = text("/claims/appid") == DEFENDER_FOR_AI && text("/claims/idtyp") == "app" && text("/claims/appidacr") == "2";
        if text("/operationName/value") != WRITE || !is_microsoft {
            return None;
        }
        let (path, correlation) = (text("/resourceId"), text("/correlationId"));
        let is_plain = path.starts_with("/subscriptions/") && path.contains(SETTING) && path.bytes().all(|b| b.is_ascii_alphanumeric() || b"/-_.()".contains(&b));
        let at_ms = item.get("eventTimestamp").and_then(Value::as_str).and_then(parse_iso8601_utc_ms)?;
        (is_plain && !path.contains("..") && !correlation.is_empty()).then_some(Self { path, correlation, at_ms })
    }

    fn key(&self) -> (String, String) {
        (self.path.clone(), self.correlation.clone())
    }

    pub(crate) fn is_proven(&self) -> bool {
        PROVEN.lock().unwrap_or_else(PoisonError::into_inner).contains(&self.key())
    }
}

/// `now` is the setting as Azure returns it. `writes` are all records of one request.
fn turned_on(now: &Value, writes: &[&ProtectionWrite]) -> bool {
    let text = |pointer: &str| now.pointer(pointer).and_then(Value::as_str).unwrap_or("");
    let is_on = now.get("properties").and_then(Value::as_object).is_some_and(|all| all.len() == 1) && text("/properties/state") == "Enabled";
    let is_by_it = text("/systemData/lastModifiedBy").eq_ignore_ascii_case(DEFENDER_FOR_AI) && text("/systemData/lastModifiedByType") == "Application";
    let (first, last) = (writes.iter().map(|one| one.at_ms).min(), writes.iter().map(|one| one.at_ms).max());
    let written = parse_iso8601_utc_ms(text("/systemData/lastModifiedAt"));
    let is_this = matches!((first, last, written), (Some(first), Some(last), Some(at)) if (first - CLOCK_MS..=last + CLOCK_MS).contains(&at));
    is_on && is_by_it && is_this
}

/// Asks Azure what these writes did. `ProtectionWrite::is_proven` knows it afterwards.
pub(crate) async fn prove<'s>(get: &(dyn Fn(String) -> SourceFuture<'s, Value> + Send + Sync + 's), writes: &[ProtectionWrite]) {
    let mut keys: Vec<(String, String)> = writes.iter().filter(|one| !one.is_proven()).map(ProtectionWrite::key).collect();
    keys.sort();
    keys.dedup();
    let asked = keys.into_iter().take(MOST_READS).map(|key| async move {
        let path = format!("{}?api-version={API}", key.0);
        let now = tokio::time::timeout(READ_LIMIT, get(path)).await.ok()?.ok()?;
        let of: Vec<&ProtectionWrite> = writes.iter().filter(|one| one.path == key.0 && one.correlation == key.1).collect();
        turned_on(&now, &of).then_some(key)
    });
    let proven: Vec<(String, String)> = futures_util::future::join_all(asked).await.into_iter().flatten().collect();
    let mut known = PROVEN.lock().unwrap_or_else(PoisonError::into_inner);
    if known.len() + proven.len() > MOST_KNOWN {
        known.clear();
    }
    known.extend(proven);
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;

    const PATH: &str = "/subscriptions/00000000-0000-0000-0000-0000000000aa/resourceGroups/rg-one/providers/Microsoft.CognitiveServices/accounts/ai-one/DefenderForAISettings/Default";

    fn record(correlation: &str, second: u32) -> Value {
        json!({ "operationName": { "value": "Microsoft.CognitiveServices/accounts/DefenderForAISettings/write" }, "resourceId": PATH, "correlationId": correlation,
                "eventTimestamp": format!("2026-12-31T06:54:{second:02}.5Z"), "claims": { "appid": DEFENDER_FOR_AI, "idtyp": "app", "appidacr": "2" } })
    }

    fn setting(state: &str) -> Value {
        json!({ "properties": { "state": state }, "systemData": { "lastModifiedAt": "2026-12-31T06:54:12.6559813Z", "lastModifiedBy": DEFENDER_FOR_AI, "lastModifiedByType": "Application" } })
    }

    #[test]
    fn only_the_application_of_microsoft_with_its_certificate_is_asked_about() {
        assert!(ProtectionWrite::read(&record("c1", 12)).is_some());
        for (claim, value) in [("appid", "00000000-0000-0000-0000-0000000000e1"), ("appidacr", "1"), ("idtyp", "user"), ("appid", "")] {
            let mut other = record("c1", 12);
            other["claims"][claim] = json!(value);
            assert_eq!(ProtectionWrite::read(&other), None, "{claim}={value}");
        }
        let mut other = record("c1", 12);
        other["operationName"]["value"] = json!("Microsoft.CognitiveServices/accounts/raiPolicies/write");
        assert_eq!(ProtectionWrite::read(&other), None);
        let mut other = record("c1", 12);
        other["resourceId"] = json!(format!("{PATH}?x=1"));
        assert_eq!(ProtectionWrite::read(&other), None);
    }

    #[test]
    fn the_protection_must_be_on_through_this_write() {
        let write = ProtectionWrite::read(&record("c1", 12)).expect("a write");
        let is_on = |now: &Value| turned_on(now, &[&write]);
        assert!(is_on(&setting("Enabled")));
        assert!(!is_on(&setting("Disabled")) && !is_on(&setting("")) && !is_on(&json!({})));
        for (pointer, value) in [
            ("/systemData/lastModifiedBy", json!("person@example.com")),
            ("/systemData/lastModifiedByType", json!("User")),
            ("/systemData/lastModifiedAt", json!("2026-12-31T06:58:00Z")),
            ("/systemData/lastModifiedAt", json!("2026-12-31T06:50:00Z")),
            ("/systemData/lastModifiedAt", json!(null)),
            ("/properties", json!({ "state": "Enabled", "exclusions": ["x"] })),
        ] {
            let mut now = setting("Enabled");
            *now.pointer_mut(pointer).expect("a part") = value;
            assert!(!is_on(&now), "{pointer}");
        }
    }

    #[tokio::test]
    async fn what_azure_does_not_answer_is_not_proven() {
        let write = |correlation: &str| ProtectionWrite::read(&record(correlation, 12)).expect("a write");
        let none = |_: String| -> SourceFuture<'static, Value> { Box::pin(async { Err(String::from("403")) }) };
        prove(&none, &[write("c-none")]).await;
        assert!(!write("c-none").is_proven());
        let on = |path: String| -> SourceFuture<'static, Value> {
            assert!(path.ends_with("/defenderforaisettings/default?api-version=2024-10-01"), "{path}");
            Box::pin(async { Ok(setting("Enabled")) })
        };
        prove(&on, &[write("c-on")]).await;
        assert!(write("c-on").is_proven() && !write("c-off").is_proven());
        prove(&none, &[write("c-on")]).await;
        assert!(write("c-on").is_proven(), "a later read does not ask again");
    }
}
