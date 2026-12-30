// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The normal work that people registered in the Console.
//!
//! Mandatory monitoring judges events as they arrive, so Core keeps the registered entries here and
//! adds them to the lists of the policy file. No restart is needed.
#![deny(clippy::all)]

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryMonitoringPolicy;
use fdai_http_runtime::normal_work::{
    NormalWork, WorkKind, NORMAL_WORK_KEY_PREFIX, NORMAL_WORK_REVIEW_KEY,
};
use fdai_http_runtime::pg_adapter::{PgConnectionConfig, PgWireClient};
use std::sync::RwLock;

#[derive(Default)]
struct Registered {
    entries: Vec<NormalWork>,
    reviewed: bool,
}

static REGISTERED: RwLock<Registered> = RwLock::new(Registered { entries: Vec::new(), reviewed: false });

/// Reads the entries again. After a failed read the last known entries stay in place.
pub(crate) async fn refresh(dsn: &str) -> Result<(), String> {
    let found = read(dsn).await?;
    if let Ok(mut current) = REGISTERED.write() {
        *current = found;
    }
    Ok(())
}

async fn read(dsn: &str) -> Result<Registered, String> {
    let config = PgConnectionConfig::from_dsn(dsn).map_err(|_| String::from("database address"))?;
    let mut client = PgWireClient::checkout_pooled(&config).await?;
    let sql = format!(
        "SELECT value->>'kind', value->>'principal' FROM state_kv WHERE starts_with(key, '{NORMAL_WORK_KEY_PREFIX}') \
         UNION ALL SELECT 'reviewed', '' FROM state_kv WHERE key = '{NORMAL_WORK_REVIEW_KEY}'"
    );
    let rows = client.simple_query(&sql).await?.rows;
    PgWireClient::checkin_pooled(&config, client).await;
    let mut found = Registered::default();
    for row in rows {
        let [Some(kind), Some(principal)] = row.as_slice() else { continue };
        match WorkKind::parse(kind) {
            Some(kind) if !principal.trim().is_empty() => found.entries.push(NormalWork::new(kind, principal)),
            _ => found.reviewed |= kind == "reviewed",
        }
    }
    Ok(found)
}

/// `policy` with the registered entries added to its lists.
pub(crate) fn added_to(policy: &MandatoryMonitoringPolicy) -> MandatoryMonitoringPolicy {
    REGISTERED.read().map_or_else(|_| policy.clone(), |registered| merged(policy, &registered))
}

fn merged(policy: &MandatoryMonitoringPolicy, registered: &Registered) -> MandatoryMonitoringPolicy {
    let mut policy = policy.clone();
    policy.normal_work_reviewed |= registered.reviewed;
    for entry in &registered.entries {
        let list = match entry.kind {
            WorkKind::Deploy => &mut policy.cicd_principals,
            WorkKind::KeyRead => &mut policy.allowed_key_callers,
            WorkKind::RoleAssignment => &mut policy.allowed_rbac_callers,
            WorkKind::DiskExport => &mut policy.allowed_disk_export_callers,
            WorkKind::HighCostCompute => &mut policy.approved_high_cost_compute_callers,
        };
        list.push(entry.principal.clone());
    }
    policy
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_database::with_test_database;
    use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
        evaluate_mandatory_monitoring, evaluate_mandatory_monitoring_readiness, MandatoryArmEvent,
        MandatoryMonitoringInput, MandatoryMonitoringRuntimeContext,
    };
    use fdai_http_runtime::normal_work::save_normal_work_sql;
    use fdai_http_runtime::rule_switch::SwitchedBy;

    const PIPELINE: &str = "11111111-2222-3333-4444-555555555555";

    /// The controls that alert when `caller` runs `operation` under `policy`.
    fn alerts(policy: &MandatoryMonitoringPolicy, operation: &str, caller: &str) -> Vec<String> {
        let event = MandatoryArmEvent {
            operation: operation.into(),
            caller: caller.into(),
            status: "Succeeded".into(),
            timestamp_ms: 1_798_000_000_000,
            resource_id: "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Storage/storageAccounts/a".into(),
            ..MandatoryArmEvent::default()
        };
        let input = MandatoryMonitoringInput {
            now_ms: 1_798_000_060_000,
            arm_events: vec![event],
            ..MandatoryMonitoringInput::default()
        };
        evaluate_mandatory_monitoring(&input, policy).findings.into_iter().map(|f| f.control_id).collect()
    }

    #[test]
    fn a_registered_kind_of_work_stays_quiet_and_every_other_kind_still_alerts() {
        const KEY_READ: &str = "Microsoft.Storage/storageAccounts/listKeys/action";
        const DISK_EXPORT: &str = "Microsoft.Compute/disks/beginGetAccess/action";
        let file = MandatoryMonitoringPolicy::default();
        let registered = Registered {
            entries: vec![NormalWork::new(WorkKind::KeyRead, PIPELINE)],
            reviewed: true,
        };
        let policy = merged(&file, &registered);
        assert!(alerts(&file, KEY_READ, PIPELINE).contains(&String::from("fdai.mon.al-21")));
        assert!(!alerts(&policy, KEY_READ, &PIPELINE.to_uppercase()).contains(&String::from("fdai.mon.al-21")));
        assert!(alerts(&policy, KEY_READ, "someone@example.com").contains(&String::from("fdai.mon.al-21")));
        assert!(alerts(&policy, DISK_EXPORT, PIPELINE).contains(&String::from("fdai.mon.al-22")));
    }

    #[test]
    fn a_reviewed_empty_list_is_no_longer_a_missing_setting() {
        let codes = |policy: &MandatoryMonitoringPolicy| -> Vec<String> {
            let report = evaluate_mandatory_monitoring_readiness(policy, &MandatoryMonitoringRuntimeContext::default());
            report.advisories.into_iter().map(|a| a.code).collect()
        };
        let file = MandatoryMonitoringPolicy::default();
        let reviewed = merged(&file, &Registered { entries: Vec::new(), reviewed: true });
        for code in ["empty_cicd_principals_allowlist", "empty_allowed_key_callers", "empty_allowed_rbac_callers",
            "empty_allowed_observer_principals", "empty_allowed_disk_export_callers"] {
            assert!(codes(&file).iter().any(|c| c == code), "{code}");
            assert!(!codes(&reviewed).iter().any(|c| c == code), "{code}");
        }
        assert!(codes(&reviewed).iter().any(|c| c == "empty_approved_ai_scope"));
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn entries_apply_after_a_save_and_end_after_their_removal() {
        with_test_database(|db| async move {
            let by = SwitchedBy { id: "account-1", name: Some("a@example.com") };
            let items = [
                NormalWork::new(WorkKind::Deploy, PIPELINE),
                NormalWork::new(WorkKind::KeyRead, "Backup@Example.com"),
            ];
            let save = |items: Vec<NormalWork>, on: bool| {
                let (db, sql) = (&db, save_normal_work_sql(&items, on, by));
                async move { db.query(&sql).await.last().and_then(|row| row.last().cloned()).unwrap_or_default() }
            };
            assert!(!read(&db.dsn).await.expect("read").reviewed);
            assert_eq!(save(Vec::new(), true).await, "0");
            assert!(read(&db.dsn).await.expect("read").reviewed);
            assert_eq!(save(items.to_vec(), true).await, "2");
            // Saving the same entries again changes nothing and leaves no second record.
            assert_eq!(save(items.to_vec(), true).await, "0");
            let policy = merged(&MandatoryMonitoringPolicy::default(), &read(&db.dsn).await.expect("read"));
            assert_eq!(policy.cicd_principals, [PIPELINE]);
            assert_eq!(policy.allowed_key_callers, ["backup@example.com"]);
            assert_eq!(save(vec![items[0].clone()], false).await, "1");
            assert_eq!(read(&db.dsn).await.expect("read").entries, [items[1].clone()]);
            let changes = "SELECT count(*), count(*) FILTER (WHERE value->>'registered' = 'false'), min(value->>'actor_name') \
                FROM state_kv WHERE key LIKE 'operator-state:governance:normal-work-change:%'";
            assert_eq!(db.query(changes).await, [["3", "1", "a@example.com"]]);
        })
        .await;
    }
}
