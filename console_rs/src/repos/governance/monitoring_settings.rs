// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Settings of mandatory monitoring: what an Owner saved, and what monitoring saw and could be allowed.
//!
//! A candidate comes from an alert of the last 30 days. Being seen never allows anything: a person has
//! to pick it, and the screen says why some of them need a second look.

use super::*;
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{is_allowed_egress_target, MandatoryMonitoringPolicy};
use fdai_http_runtime::monitoring_settings::{
    egress_caution, save_monitoring_settings_sql, MonitoringSetting, SettingKind, Shape, MONITORING_REVIEW_KEY_PREFIX,
    MONITORING_SETTING_KEY_PREFIX,
};
use std::collections::BTreeMap;

const ENDPOINT: &str = "/api/v1/governance/monitoring-settings";
const LOOK_BACK_DAYS: i64 = 30;
const MAX_ALERTS: usize = 5_000;
/// Enough for a person to go through. The rest follows when these are answered.
const MAX_CANDIDATES: usize = 100;
/// Something that appeared this recently can belong to an intruder.
const KNOWN_AFTER_MS: i64 = 3 * 86_400_000;

#[derive(Debug, Default)]
struct Seen {
    amount: Option<u64>,
    alerts: i64,
    first_ms: i64,
    last_ms: i64,
    resource: String,
    source: String,
    /// The largest amount that left in one check, when the alert named only this address.
    bytes: u64,
}

/// `name=value` parts of the last bracket of an alert. One name can come several times.
fn parts(observation: &str) -> Vec<(&str, &str)> {
    let Some((_, inner)) = observation.trim_end().strip_suffix(']').and_then(|text| text.rsplit_once(" [")) else {
        return Vec::new();
    };
    inner.split("; ").filter_map(|part| part.split_once('=')).map(|(name, value)| (name.trim(), value.trim())).collect()
}

/// The settings that would keep this alert quiet.
fn allowed_by(control: &str, observation: &str) -> Vec<MonitoringSetting> {
    let parts = parts(observation);
    let values = |name: &str| parts.iter().filter(move |(n, _)| *n == name).map(|(_, v)| *v).collect::<Vec<_>>();
    let is = |name: &str, value: &str| values(name).first() == Some(&value);
    let named = |kind, names: Vec<&str>| names.into_iter().filter_map(|n| MonitoringSetting::new(kind, n, None)).collect::<Vec<_>>();
    match control {
        "fdai.mon.ex-04" => {
            let shared = MandatoryMonitoringPolicy::default();
            let hosts = values("destination").into_iter().flat_map(|list| list.split([',', ' ', '|']))
                .map(|host| host.split(':').next().unwrap_or(host))
                .filter(|host| !is_allowed_egress_target(host, &shared));
            named(SettingKind::EgressAddress, hosts.collect())
        }
        "fdai.mon.al-20" => {
            let capacity = values("capacity").first().and_then(|n| n.parse().ok());
            let model = values("model").first().and_then(|m| MonitoringSetting::new(SettingKind::AiModel, m, capacity));
            let mut found: Vec<_> = model.filter(|_| is("capacity_present", "true")).into_iter().collect();
            if is("sku_ok", "false") {
                found.extend(named(SettingKind::AiSku, values("sku")));
            }
            found
        }
        "fdai.mon.al-08" => {
            let mut found = named(SettingKind::AiSubscription, values("sub"));
            found.extend(named(SettingKind::AiRegion, values("location")));
            found
        }
        // A slot named "restore-" is always reported, so allowing it would change nothing.
        "fdai.mon.al-09" | "fdai.mon.pq-02" => {
            named(SettingKind::SlotName, values("slot").into_iter().filter(|s| !s.to_ascii_lowercase().starts_with("restore-")).collect())
        }
        "fdai.mon.pq-03" => named(SettingKind::WebJob, values("unapproved_webjob")),
        "fdai.mon.ex-09" if is("new_caller", "true") => {
            named(SettingKind::KeyVaultCaller, values("actor").into_iter().filter(|a| crate::people_names::is_account(a)).collect())
        }
        _ => Vec::new(),
    }
}

async fn candidates(db: &DbHandle) -> Result<Vec<(MonitoringSetting, Seen)>, String> {
    // fdai-ignore: fdai-ql/rust-sqli-format reason=only constant numbers of this program are inserted, and no request value reaches it
    let sql = format!(
        "SELECT value->>'category', value->>'observation', COALESCE(value->>'resource', ''), \
                (extract(epoch FROM (COALESCE(value->>'first_detected_at', value->>'detected_at'))::timestamptz) * 1000)::bigint::text, \
                (extract(epoch FROM (value->>'detected_at')::timestamptz) * 1000)::bigint::text \
         FROM state_kv WHERE starts_with(key, 'runtime:operational-alert:') \
           AND value->>'surface' = 'mandatory_monitoring_observer' \
           AND value->>'category' IN ('fdai.mon.ex-04', 'fdai.mon.al-20', 'fdai.mon.al-08', 'fdai.mon.al-09', 'fdai.mon.pq-02', 'fdai.mon.pq-03', 'fdai.mon.ex-09') \
           AND value->>'detected_at' ~ '^\\d{{4}}-\\d\\d-\\d\\dT' \
           AND updated_at > NOW() - INTERVAL '{LOOK_BACK_DAYS} days' \
         ORDER BY updated_at DESC LIMIT {MAX_ALERTS}"
    );
    let rows = db.query_single_readonly(&sql).await?.rows;
    let mut found: BTreeMap<(SettingKind, String), Seen> = BTreeMap::new();
    for row in &rows {
        let (control, observation) = (cell_str(row, 0), cell_str(row, 1));
        let (Some(first_ms), Some(last_ms)) = (cell_i64(row, 3), cell_i64(row, 4)) else { continue };
        let mut allowed = allowed_by(&control, &observation);
        allowed.sort();
        allowed.dedup();
        let alone = allowed.len() == 1;
        let number = |name: &str| parts(&observation).iter().find(|(n, _)| *n == name).and_then(|(_, v)| v.parse::<u64>().ok()).unwrap_or(0);
        for setting in allowed {
            let seen = found.entry((setting.kind, setting.name)).or_default();
            // The rows come with the newest first, so the first one names the resource.
            if seen.alerts == 0 {
                seen.resource = cell_str(row, 2);
                seen.source = parts(&observation).iter().find(|(n, _)| *n == "source").map(|(_, v)| (*v).to_string()).unwrap_or_default();
                seen.first_ms = first_ms;
            }
            seen.alerts += 1;
            seen.amount = seen.amount.max(setting.amount);
            seen.first_ms = seen.first_ms.min(first_ms);
            seen.last_ms = seen.last_ms.max(last_ms);
            if alone {
                seen.bytes = seen.bytes.max(number("bytes_sent"));
            }
        }
    }
    Ok(found
        .into_iter()
        .map(|((kind, name), seen)| (MonitoringSetting { kind, name, amount: seen.amount }, seen))
        .collect())
}

/// The saved settings, newest first, and when a person went through each group.
async fn saved(db: &DbHandle) -> Result<(Vec<(MonitoringSetting, Value)>, Value), String> {
    let sql = format!(
        "SELECT key, value::text FROM state_kv \
         WHERE starts_with(key, '{MONITORING_SETTING_KEY_PREFIX}') OR starts_with(key, '{MONITORING_REVIEW_KEY_PREFIX}') \
         ORDER BY (value->>'at_ms')::bigint DESC NULLS LAST, key"
    );
    let (mut settings, mut reviews) = (Vec::new(), json!({}));
    for row in &db.query_single_readonly(&sql).await?.rows {
        let Ok(value) = serde_json::from_str::<Value>(&cell_str(row, 1)) else { continue };
        if let Some(group) = cell_str(row, 0).strip_prefix(MONITORING_REVIEW_KEY_PREFIX) {
            reviews[group] = value["at_ms"].clone();
        } else if let Some(setting) = SettingKind::parse(value["kind"].as_str().unwrap_or_default())
            .and_then(|kind| MonitoringSetting::new(kind, value["name"].as_str().unwrap_or_default(), value["amount"].as_u64()))
        {
            settings.push((setting, value));
        }
    }
    Ok((settings, reviews))
}

pub async fn fetch_monitoring_settings(db: &DbHandle, now_ms: i64) -> Value {
    let (known, seen) = tokio::join!(saved(db), candidates(db));
    let ((settings, reviews), seen) = match (known, seen) {
        (Ok(known), Ok(seen)) => (known, seen),
        (Err(reason), _) | (_, Err(reason)) => return db.not_measured("governance", ENDPOINT, &reason),
    };
    let mut allowed = MandatoryMonitoringPolicy::default();
    for (setting, _) in settings.iter().filter(|(s, _)| s.kind == SettingKind::EgressAddress) {
        let list = if setting.name.contains('/') { &mut allowed.allowed_egress_cidrs } else { &mut allowed.allowed_egress_destinations };
        list.push(setting.name.clone());
    }
    let is_answered = |s: &MonitoringSetting| match s.kind {
        SettingKind::EgressAddress => is_allowed_egress_target(s.name.trim_end_matches("/32"), &allowed),
        // A larger deployment than the saved limit is a new question.
        _ => settings.iter().any(|(known, _)| known.kind == s.kind && known.name == s.name && known.amount >= s.amount),
    };
    let mut open: Vec<_> = seen.iter().filter(|(setting, _)| !is_answered(setting)).collect();
    // The quiet ones first: an address that needs a second look should not sit on top of the list.
    open.sort_by_key(|(setting, seen)| (setting.kind, egress_caution(&setting.name).is_some(), std::cmp::Reverse(seen.alerts)));
    let mut shown: BTreeMap<SettingKind, usize> = BTreeMap::new();
    let total = open.len();
    open.retain(|(setting, _)| {
        let count = shown.entry(setting.kind).or_default();
        *count += 1;
        *count <= MAX_CANDIDATES
    });
    json!({
        "measurement_status": "measured",
        "look_back_days": LOOK_BACK_DAYS,
        "reviewed": reviews,
        "saved": settings.iter().map(|(setting, saved)| json!({
            "kind": setting.kind.as_str(), "name": setting.name, "amount": setting.amount,
            "at_ms": saved["at_ms"], "actor_id": saved["actor_id"], "actor_name": saved["actor_name"],
        })).collect::<Vec<_>>(),
        "candidates": open.iter().map(|(setting, seen)| json!({
            "kind": setting.kind.as_str(), "name": setting.name, "amount": setting.amount,
            "alerts": seen.alerts, "first_ms": seen.first_ms, "last_ms": seen.last_ms, "resource": seen.resource,
            "source": seen.source, "bytes": seen.bytes, "is_new": now_ms - seen.first_ms < KNOWN_AFTER_MS,
            "caution": (setting.kind == SettingKind::EgressAddress).then(|| egress_caution(&setting.name)).flatten(),
        })).collect::<Vec<_>>(),
        "candidates_left_out": total - open.len(),
        "limits": SettingKind::ALL.into_iter().filter_map(|kind| match kind.shape() {
            Shape::Number { min, max } => Some((kind.as_str(), json!([min, max]))),
            Shape::NamesWithLimit { max } => Some((kind.as_str(), json!([1, max]))),
            Shape::Names => None,
        }).collect::<BTreeMap<_, _>>(),
    })
}

/// Saves or removes `items` of one group. The answer is the number of entries that changed.
pub async fn save_monitoring_settings(
    db: &DbHandle,
    group: &str,
    items: &[MonitoringSetting],
    keep: bool,
    by: SwitchedBy<'_>,
) -> Result<i64, String> {
    db.save_counted(&save_monitoring_settings_sql(group, items, keep, by)).await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;
    use crate::repos::test_graph::TestGraph;

    fn names(control: &str, observation: &str) -> Vec<(SettingKind, String, Option<u64>)> {
        allowed_by(control, observation).into_iter().map(|s| (s.kind, s.name, s.amount)).collect()
    }

    #[test]
    fn an_alert_names_what_could_be_allowed() {
        let text = "통신 [이상] (목적지=`x`). [actor=azure_firewall; source=azure_firewall; destination=api.example.com:443,203.0.113.9; bytes_sent=7; destination=mcr.microsoft.com; suppressed_duplicates=1]";
        assert_eq!(names("fdai.mon.ex-04", text), [
            (SettingKind::EgressAddress, "api.example.com".into(), None),
            (SettingKind::EgressAddress, "203.0.113.9/32".into(), None),
        ]);
        let model = "t [actor=a; model=Model-A; capacity=200; capacity_present=true; sku=Standard; model_ok=false; capacity_ok=false; sku_ok=true]";
        assert_eq!(names("fdai.mon.al-20", model), [(SettingKind::AiModel, "model-a".into(), Some(200))]);
        assert_eq!(names("fdai.mon.al-09", "t [slot=blue; is_restore_slot=false]"), [(SettingKind::SlotName, "blue".into(), None)]);
        for nothing in ["t [slot=; is_restore_slot=false]", "t [slot=restore-1]", "no bracket", "t []"] {
            assert!(names("fdai.mon.al-09", nothing).is_empty(), "{nothing}");
        }
        assert!(names("fdai.mon.ex-09", "t [actor=11111111-2222-3333-4444-555555555555; new_caller=false]").is_empty());
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_seen_address_is_offered_until_a_person_answers() {
        let graph = TestGraph::create("monitoring_settings", &[], &[]).await;
        graph.run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now())").await;
        let now_ms = 1_798_000_000_000_i64;
        let alert = async |id: &str, days_ago: i64, inner: &str| {
            let at = crate::repos::evidence::report_schedules::format_utc_rfc3339(now_ms / 1000 - days_ago * 86_400);
            let value = json!({
                "surface": "mandatory_monitoring_observer", "category": "fdai.mon.ex-04", "detected_at": at,
                "observation": format!("text [{inner}]"), "resource": "/r/firewall",
            });
            let value = pg_quote_literal(&value.to_string());
            graph.run(&format!("INSERT INTO state_kv VALUES ('runtime:operational-alert:{id}', {value})")).await;
        };
        alert("1", 9, "source=azure_firewall; destination=api.example.com; bytes_sent=700").await;
        alert("2", 1, "source=azure_firewall; destination=api.example.com; bytes_sent=0; destination=login.microsoftonline.com").await;
        alert("3", 1, "source=azure_firewall; destination=other.blob.core.windows.net; bytes_sent=5").await;

        let shown = fetch_monitoring_settings(&graph.db, now_ms).await;
        let list = shown["candidates"].as_array().expect("candidates");
        assert_eq!(list.len(), 2, "{shown}");
        assert_eq!((&list[0]["name"], &list[0]["alerts"], &list[0]["bytes"], &list[0]["is_new"], &list[0]["caution"]),
            (&json!("api.example.com"), &json!(2), &json!(700), &json!(false), &Value::Null));
        assert_eq!((&list[1]["caution"], &list[1]["is_new"]), (&json!("shared"), &json!(true)));

        let writer = graph.writable();
        let by = SwitchedBy { id: "account-1", name: Some("a@example.com") };
        // Allowing a name covers the names below it, as monitoring does.
        let item = MonitoringSetting::new(SettingKind::EgressAddress, "example.com", None).expect("setting");
        assert_eq!(save_monitoring_settings(&writer, "egress", &[item], true, by).await, Ok(1));
        let shown = fetch_monitoring_settings(&graph.db, now_ms).await;
        assert_eq!(shown["candidates"].as_array().map(Vec::len), Some(1));
        assert_eq!((&shown["saved"][0]["name"], &shown["saved"][0]["actor_name"]), (&json!("example.com"), &json!("a@example.com")));
        assert!(shown["reviewed"]["egress"].is_i64());
        graph.remove().await;
    }
}
