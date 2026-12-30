// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The monitoring settings that an Owner saved in the Console, added to the policy of the deployment.
//!
//! A list keeps the entries of the deployment and gets the saved ones. A number that was saved replaces
//! the one of the deployment. No restart is needed.
#![deny(clippy::all)]

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryMonitoringPolicy;
use fdai_http_runtime::monitoring_settings::{
    work_hours, MonitoringSetting, SettingKind, MONITORING_REVIEW_KEY_PREFIX, MONITORING_SETTING_KEY_PREFIX,
};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::RwLock;

const MIB: u64 = 1024 * 1024;

#[derive(Default)]
struct Saved {
    settings: Vec<MonitoringSetting>,
    reviewed: BTreeSet<String>,
}

static SAVED: RwLock<Saved> = RwLock::new(Saved { settings: Vec::new(), reviewed: BTreeSet::new() });

/// Reads the settings again. After a failed read the last known settings stay in place.
pub(crate) async fn refresh(dsn: &str) -> Result<(), String> {
    let found = read(dsn).await?;
    if let Ok(mut current) = SAVED.write() {
        *current = found;
    }
    Ok(())
}

async fn read(dsn: &str) -> Result<Saved, String> {
    let config = PgConnectionConfig::from_dsn(dsn).map_err(|_| String::from("database address"))?;
    let mut client = PgWireClient::checkout_pooled(&config).await?;
    let sql = format!(
        "SELECT value->>'kind', value->>'name', value->>'amount' FROM state_kv \
         WHERE starts_with(key, '{MONITORING_SETTING_KEY_PREFIX}') \
         UNION ALL SELECT 'reviewed', substr(key, length('{MONITORING_REVIEW_KEY_PREFIX}') + 1), NULL FROM state_kv \
         WHERE starts_with(key, '{MONITORING_REVIEW_KEY_PREFIX}') ORDER BY 1, 2"
    );
    let rows = client.simple_query(&sql).await?.rows;
    PgWireClient::checkin_pooled(&config, client).await;
    let mut found = Saved::default();
    for row in rows {
        let [Some(kind), Some(name), amount] = row.as_slice() else { continue };
        if kind == "reviewed" {
            found.reviewed.insert(name.clone());
        } else {
            found.settings.extend(MonitoringSetting::from_row(kind, name, amount.as_deref()));
        }
    }
    Ok(found)
}

/// The policy that monitoring uses now: the deployment, the saved settings, and the registered normal work.
pub(crate) fn in_use(policy: &MandatoryMonitoringPolicy) -> MandatoryMonitoringPolicy {
    let policy = crate::normal_work::added_to(policy);
    match SAVED.read() {
        Ok(saved) => merged(policy, &saved),
        Err(_) => policy,
    }
}

fn merged(mut policy: MandatoryMonitoringPolicy, saved: &Saved) -> MandatoryMonitoringPolicy {
    policy.reviewed_groups.extend(saved.reviewed.iter().cloned());
    for setting in &saved.settings {
        let (name, amount) = (setting.name.clone(), setting.amount.unwrap_or_default());
        match setting.kind {
            SettingKind::EgressAddress if name.contains('/') => policy.allowed_egress_cidrs.push(name),
            SettingKind::EgressAddress => policy.allowed_egress_destinations.push(name),
            SettingKind::AiModel => {
                policy.approved_aoai_model_max_capacity.retain(|model, _| !model.trim().eq_ignore_ascii_case(&name));
                policy.approved_aoai_model_max_capacity.insert(name, amount);
            }
            SettingKind::AiSku => policy.approved_aoai_skus.push(name),
            SettingKind::AiSubscription => policy.approved_ai_subscriptions.push(name),
            SettingKind::AiRegion => policy.approved_ai_regions.push(name),
            SettingKind::EmergencyAccount => policy.break_glass_accounts.push(name),
            SettingKind::SlotName => policy.approved_slot_names.push(name),
            SettingKind::WebJob => policy.approved_webjobs.push(name),
            SettingKind::KeyVaultCaller => policy.allowed_kv_service_callers.push(name),
            SettingKind::EgressVolumeMb => policy.egress_high_volume_bytes = amount.saturating_mul(MIB),
            SettingKind::MassDelete => policy.mass_delete_threshold_10m = amount as usize,
            SettingKind::SecretReads => policy.kv_mass_read_threshold = amount,
            SettingKind::LogRetentionDays => policy.min_log_retention_days = amount as u32,
            SettingKind::WorkHours => {
                if let Some((start, end)) = work_hours(amount) {
                    policy.kst_business_hours_start = start;
                    policy.kst_business_hours_end = end;
                }
            }
            SettingKind::WorkWeekdaysOnly => policy.business_hours_weekdays_only = amount == 1,
        }
    }
    policy
}

/// What the deployment set, for the Console. The lists of accounts are shown as numbers only.
pub(crate) fn of_deployment(policy: &MandatoryMonitoringPolicy, source: &str) -> Value {
    json!({
        "from_deployment": source != "default",
        "lists": {
            "egress_address": policy.allowed_egress_destinations.iter().chain(&policy.allowed_egress_cidrs).collect::<Vec<_>>(),
            "ai_model": policy.approved_aoai_model_max_capacity.iter().map(|(name, max)| json!([name, max])).collect::<Vec<_>>(),
            "ai_sku": policy.approved_aoai_skus,
            "ai_subscription": policy.approved_ai_subscriptions,
            "ai_region": policy.approved_ai_regions,
            "slot_name": policy.approved_slot_names,
            "web_job": policy.approved_webjobs,
        },
        "account_counts": {
            "emergency_account": policy.break_glass_accounts.len(),
            "key_vault_caller": policy.allowed_kv_service_callers.len(),
        },
        "numbers": numbers(policy),
        "numbers_in_use": numbers(&in_use(policy)),
    })
}

fn numbers(policy: &MandatoryMonitoringPolicy) -> Value {
    json!({
        "egress_volume_mb": policy.egress_high_volume_bytes / MIB,
        "mass_delete": policy.mass_delete_threshold_10m,
        "secret_reads": policy.kv_mass_read_threshold,
        "log_retention_days": policy.min_log_retention_days,
        "work_hours": u64::from(policy.kst_business_hours_start) * 100 + u64::from(policy.kst_business_hours_end),
        "work_weekdays_only": u8::from(policy.business_hours_weekdays_only),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;
    use crate::test_database::with_test_database;
    use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
        evaluate_mandatory_monitoring, evaluate_mandatory_monitoring_readiness, EgressFlowSample,
        MandatoryEvaluationStatus, MandatoryMonitoringInput, MandatoryMonitoringRuntimeContext,
    };
    use fdai_http_runtime::monitoring_settings::save_monitoring_settings_sql;
    use fdai_http_runtime::rule_switch::SwitchedBy;

    fn setting(kind: SettingKind, name: &str, amount: Option<u64>) -> MonitoringSetting {
        MonitoringSetting::new(kind, name, amount).expect("setting")
    }

    fn saved(settings: Vec<MonitoringSetting>) -> Saved {
        Saved { settings, reviewed: BTreeSet::new() }
    }

    fn is_reported(policy: &MandatoryMonitoringPolicy, destination: &str, bytes_sent: u64) -> bool {
        let input = MandatoryMonitoringInput {
            now_ms: 1_798_000_060_000,
            egress_flow_samples: vec![EgressFlowSample {
                destination: destination.into(), bytes_sent, timestamp_ms: 1_798_000_000_000, ..EgressFlowSample::default()
            }],
            ..MandatoryMonitoringInput::default()
        };
        evaluate_mandatory_monitoring(&input, policy).findings.iter().any(|f| f.control_id == "fdai.mon.ex-04" && f.status == MandatoryEvaluationStatus::Violated)
    }

    #[test]
    fn only_the_allowed_address_goes_quiet_and_a_large_transfer_never_does() {
        let file = MandatoryMonitoringPolicy::default();
        let policy = merged(file.clone(), &saved(vec![
            setting(SettingKind::EgressAddress, "api.example.com", None),
            setting(SettingKind::EgressAddress, "203.0.113.9", None),
        ]));
        for quiet in ["api.example.com", "v2.api.example.com:443", "203.0.113.9"] {
            assert!(is_reported(&file, quiet, 10) && !is_reported(&policy, quiet, 10), "{quiet}");
            assert!(is_reported(&policy, quiet, 600 * MIB), "{quiet}");
        }
        for loud in ["example.com", "notapi.example.com", "203.0.113.10"] {
            assert!(is_reported(&policy, loud, 10), "{loud}");
        }
    }

    #[test]
    fn saved_settings_stay_when_an_update_brings_other_values() {
        let saved = saved(vec![
            setting(SettingKind::EgressAddress, "api.example.com", None),
            setting(SettingKind::AiModel, "Model-A", Some(50)),
            setting(SettingKind::MassDelete, "", Some(40)),
            setting(SettingKind::WorkHours, "", Some(820)),
        ]);
        let mut newer = MandatoryMonitoringPolicy { mass_delete_threshold_10m: 7, ..Default::default() };
        newer.allowed_egress_destinations = vec!["graph.example.com".into()];
        newer.approved_aoai_model_max_capacity.insert("model-a".into(), 10);
        newer.approved_aoai_model_max_capacity.insert("model-b".into(), 20);
        let policy = merged(newer, &saved);
        assert_eq!(policy.allowed_egress_destinations, ["graph.example.com", "api.example.com"]);
        assert_eq!(policy.approved_aoai_model_max_capacity.into_iter().collect::<Vec<_>>(), [("model-a".into(), 50), ("model-b".into(), 20)]);
        assert_eq!((policy.mass_delete_threshold_10m, policy.kst_business_hours_start, policy.kst_business_hours_end), (40, 8, 20));
    }

    #[test]
    fn a_reviewed_group_is_no_longer_a_missing_setting() {
        let codes = |policy: &MandatoryMonitoringPolicy| -> Vec<String> {
            let report = evaluate_mandatory_monitoring_readiness(policy, &MandatoryMonitoringRuntimeContext::default());
            report.advisories.into_iter().map(|a| a.code).collect()
        };
        let file = MandatoryMonitoringPolicy::default();
        for (group, code) in [("egress", "empty_allowed_egress_allowlist"), ("ai", "empty_approved_ai_scope"),
            ("ai", "empty_approved_aoai_models"), ("emergency", "empty_break_glass_accounts")] {
            let reviewed = merged(file.clone(), &Saved { settings: Vec::new(), reviewed: [String::from(group)].into() });
            assert!(codes(&file).iter().any(|c| c == code) && !codes(&reviewed).iter().any(|c| c == code), "{code}");
        }
    }

    #[test]
    fn the_console_sees_the_deployment_without_its_accounts() {
        let policy = MandatoryMonitoringPolicy { break_glass_accounts: vec!["a@example.com".into()], ..Default::default() };
        let shown = of_deployment(&policy, "env:FDAI_MANDATORY_POLICY_JSON");
        assert_eq!((&shown["account_counts"]["emergency_account"], &shown["numbers"]["work_hours"]), (&json!(1), &json!(918)));
        assert!(!shown.to_string().contains("a@example.com"));
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn settings_apply_after_a_save_and_each_change_is_recorded() {
        with_test_database(|db| async move {
            let by = SwitchedBy { id: "account-1", name: Some("a@example.com") };
            let save = |items: Vec<MonitoringSetting>, keep: bool| {
                let (db, sql) = (&db, save_monitoring_settings_sql("egress", &items, keep, by));
                async move { db.query(&sql).await.last().and_then(|row| row.last().cloned()).unwrap_or_default() }
            };
            let address = setting(SettingKind::EgressAddress, "api.example.com", None);
            let number = |n| setting(SettingKind::MassDelete, "", Some(n));
            assert_eq!(save(Vec::new(), true).await, "0");
            assert!(read(&db.dsn).await.expect("read").reviewed.contains("egress"));
            assert_eq!(save(vec![address.clone(), number(30)], true).await, "2");
            // The same answer again changes nothing. Another number does.
            assert_eq!(save(vec![address.clone(), number(30)], true).await, "0");
            assert_eq!(save(vec![number(40)], true).await, "1");
            // A row that somebody widened in the database by hand is not used.
            db.query("INSERT INTO state_kv (key, value) VALUES ('operator-state:governance:monitoring-setting:x', '{\"kind\":\"egress_address\",\"name\":\"windows.net\"}')").await;
            assert_eq!(read(&db.dsn).await.expect("read").settings, [address.clone(), number(40)]);
            assert_eq!(save(vec![address], false).await, "1");
            assert_eq!(read(&db.dsn).await.expect("read").settings, [number(40)]);
            let log = "SELECT value->>'kind', value->>'amount_before', value->>'amount', value->>'kept', value->>'actor_name' FROM state_kv \
                WHERE key LIKE 'operator-state:governance:monitoring-setting-change:%' AND value->>'kind' = 'mass_delete' ORDER BY key";
            assert_eq!(db.query(log).await, [["mass_delete", "", "30", "true", "a@example.com"], ["mass_delete", "30", "40", "true", "a@example.com"]]);
        })
        .await;
    }
}
