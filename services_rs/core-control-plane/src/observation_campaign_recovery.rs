// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Alerts from Azure Recovery Services vaults: one for every backup that fails, and one for a vault
//! that Azure could not set up.
//!
//! A backup that failed and then succeeded is fine again, so only the last result of each protected
//! item counts. Two items never share an alert, even when they have the same name.

use crate::operational_alert_dispatcher::{AlertSeverity, OperationalAlertEvent};
use crate::standing_alerts::{keep_standing_alerts, short_name, Sent, Standing};
use fdai_http_runtime::pg_adapter::PgWireClient;
use fdai_http_runtime::serde_json::Value;
use std::collections::BTreeMap;

const ALERT_SOURCE: &str = "observation_campaign_collectors";
const BACKUP_KIND: &str = "backup_job_failure";
const VAULT_KIND: &str = "backup_vault_failed";

/// A protected item whose last finished job failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FailedItem {
    /// Tells the item apart from every other one of the vault.
    pub key: String,
    pub name: String,
    /// Resource group or server of the item, when Azure names it.
    pub place: String,
    pub operation: String,
    /// Start of the last failed job, without fractions of a second.
    pub failed_at: String,
}

/// What one vault reported.
#[derive(Clone, Debug)]
pub(crate) struct VaultRead {
    pub arm_id: String,
    pub is_failed: bool,
    /// The jobs were read completely, so an item that is not in `failing` is fine.
    pub jobs_complete: bool,
    pub failing: Vec<FailedItem>,
}

/// The vaults of one subscription.
#[derive(Clone, Debug)]
pub(crate) struct RecoveryRead {
    pub subscription_id: String,
    /// The list of vaults was read completely, so a vault that is not listed does not exist.
    pub vaults_complete: bool,
    pub vaults: Vec<VaultRead>,
}

fn scope_of(subscription_id: &str) -> String {
    format!("scope-{}", short_digest(subscription_id))
}

fn short_digest(text: &str) -> String {
    fdai_contracts::digest::sha256_prefixed_hex(text.as_bytes())[7..23].to_string()
}

fn vault_ref(arm_id: &str, scope: &str) -> String {
    let neutral = crate::azure_inventory_observer::to_neutral_id(arm_id);
    if neutral.is_empty() {
        format!("{scope}/recovery/{}", short_digest(&arm_id.to_ascii_lowercase()))
    } else {
        neutral
    }
}

/// `iaasvmcontainerv2;rg-example;vm-example` is a machine in a resource group. Other containers are servers.
fn place_of(container: &str) -> String {
    let parts: Vec<&str> = container.split(';').collect();
    match parts.as_slice() {
        [_, group, _] => (*group).to_string(),
        _ => parts.last().copied().unwrap_or_default().to_string(),
    }
}

/// The items whose last finished job failed. `jobs` may hold jobs of every state.
pub(crate) fn failing_items(jobs: &[Value]) -> Vec<FailedItem> {
    let mut last: BTreeMap<String, (String, bool, FailedItem)> = BTreeMap::new();
    for job in jobs {
        let text = |field: &str| {
            job.pointer(&format!("/properties/{field}")).and_then(Value::as_str).unwrap_or("").trim().to_string()
        };
        let status = text("status");
        let failed = status.eq_ignore_ascii_case("Failed");
        // A job that runs or was cancelled says nothing about the item.
        if !failed && !status.to_ascii_lowercase().starts_with("completed") {
            continue;
        }
        let (name, operation, started) = (text("entityFriendlyName"), text("operation"), text("startTime"));
        let container = text("containerName");
        let parts = [&name, &container, &text("backupManagementType"), &operation];
        let key = if name.is_empty() {
            // Without a name nothing says that two jobs are about the same item.
            job.get("name").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase()
        } else {
            parts.map(|part| part.to_ascii_lowercase()).join("|")
        };
        if key.is_empty() {
            continue;
        }
        let failed_at = started.get(..19).map_or_else(|| started.clone(), |time| format!("{time}Z"));
        if last.get(&key).is_some_and(|(before, _, _)| *before > started) {
            continue;
        }
        let item = FailedItem { key: key.clone(), name, place: place_of(&container), operation, failed_at };
        last.insert(key, (started, failed, item));
    }
    last.into_values().filter(|(_, failed, _)| *failed).map(|(_, _, item)| item).collect()
}

fn evidence(kind: &str, scope: &str, vault: &str) -> String {
    format!("{kind}:{scope}:{}", short_digest(vault))
}

fn event(kind: &str, scope: &str, vault: &str, title: String, summary: String, now_iso: &str) -> OperationalAlertEvent {
    OperationalAlertEvent {
        source: String::from(ALERT_SOURCE),
        alert_kind: kind.to_string(),
        severity: AlertSeverity::High,
        subscription_id: scope.to_string(),
        resource_id: vault.to_string(),
        title,
        summary,
        recommended_guard: Some(String::from("azure_backup_job_failure_alert")),
        evidence_digest: evidence(kind, scope, vault),
        observed_at: now_iso.to_string(),
    }
}

fn standing(reads: &[RecoveryRead], now_iso: &str) -> Vec<Standing> {
    let mut all = Vec::new();
    for read in reads {
        let scope = scope_of(&read.subscription_id);
        for vault in &read.vaults {
            let id = vault_ref(&vault.arm_id, &scope);
            if vault.is_failed {
                let title = String::from("Backup vault is in a failed state");
                let summary = String::from("Azure reports the provisioning state of the vault as Failed.");
                all.push(Standing {
                    event: event(VAULT_KIND, &scope, &id, title, summary, now_iso),
                    part: String::new(),
                    occurrence: None,
                    reach: Vec::new(),
                    group_title: "Backup vaults in a failed state",
                    line: short_name(&id),
                });
            }
            for item in &vault.failing {
                let name = if item.name.is_empty() { "an item without a name" } else { &item.name };
                let what = if item.operation.is_empty() { "Backup" } else { &item.operation };
                let place = if item.place.is_empty() { String::new() } else { format!(" ({})", item.place) };
                let title = format!("Azure Backup job failed: {name}");
                let summary = format!("Last failed job of {name}{place}: {what}, started {}.", item.failed_at);
                all.push(Standing {
                    event: event(BACKUP_KIND, &scope, &id, title, summary, now_iso),
                    part: item.key.clone(),
                    occurrence: Some(item.failed_at.clone()),
                    reach: Vec::new(),
                    group_title: "Azure Backup jobs failed",
                    line: format!("{name}{place}: {what}, started {}", item.failed_at),
                });
            }
        }
    }
    all
}

/// Whether an open alert whose condition is not reported any more is over. What was not read proves nothing.
fn is_over(reads: &[RecoveryRead], evidence_digest: &str) -> bool {
    let known = evidence_digest.split('@').next().unwrap_or(evidence_digest);
    reads.iter().any(|read| {
        let scope = scope_of(&read.subscription_id);
        // Before each item had an alert, a subscription had one without names.
        if known.starts_with(&format!("backup-fail:{scope}:")) {
            return read.vaults_complete;
        }
        let of_vault = |kind: &str, vault: &VaultRead| known == evidence(kind, &scope, &vault_ref(&vault.arm_id, &scope));
        match read.vaults.iter().find(|vault| of_vault(BACKUP_KIND, vault) || of_vault(VAULT_KIND, vault)) {
            Some(vault) => known.starts_with(VAULT_KIND) || vault.jobs_complete,
            None => {
                read.vaults_complete
                    && [BACKUP_KIND, VAULT_KIND].iter().any(|kind| known.starts_with(&format!("{kind}:{scope}:")))
            }
        }
    })
}

/// Raises and ends the backup alerts, and returns those that people get now.
pub(crate) async fn apply_recovery(
    client: &mut PgWireClient,
    reads: &[RecoveryRead],
    now_iso: &str,
) -> Result<Vec<Sent>, String> {
    if reads.is_empty() {
        return Ok(Vec::new());
    }
    keep_standing_alerts(client, ALERT_SOURCE, &[BACKUP_KIND, VAULT_KIND], standing(reads, now_iso), |_, evidence| is_over(reads, evidence)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operational_alert_dispatcher::forget_sent_alert;
    use crate::standing_alerts::chat_signals;
    use crate::test_database::{with_test_database, TestDatabase};
    use fdai_http_runtime::serde_json::json;

    fn job(name: &str, group: &str, status: &str, day: u32) -> Value {
        json!({"name": format!("job-{name}-{group}-{day}"), "properties": {
            "entityFriendlyName": name, "containerName": format!("iaasvmcontainerv2;{group};{name}"),
            "backupManagementType": "AzureIaasVM", "operation": "Backup", "status": status,
            "startTime": format!("2026-12-{day:02}T01:00:00.1234567Z")}})
    }

    fn vault(subscription: &str, name: &str, jobs: &[Value]) -> VaultRead {
        VaultRead {
            arm_id: format!("/subscriptions/{subscription}/resourceGroups/rg-example/providers/Microsoft.RecoveryServices/vaults/{name}"),
            is_failed: false,
            jobs_complete: true,
            failing: failing_items(jobs),
        }
    }

    fn read(subscription: &str, vaults: Vec<VaultRead>) -> RecoveryRead {
        RecoveryRead { subscription_id: subscription.to_string(), vaults_complete: true, vaults }
    }

    #[test]
    fn only_the_last_finished_job_of_an_item_counts() {
        let names = |jobs: &[Value]| failing_items(jobs).into_iter().map(|item| item.name).collect::<Vec<_>>();
        assert_eq!(names(&[job("vm-a", "rg", "Failed", 2)]), ["vm-a"]);
        assert!(names(&[job("vm-a", "rg", "Failed", 2), job("vm-a", "rg", "Completed", 3)]).is_empty());
        assert!(names(&[job("vm-a", "rg", "CompletedWithWarnings", 3), job("vm-a", "rg", "Failed", 2)]).is_empty());
        assert_eq!(names(&[job("vm-a", "rg", "Completed", 2), job("vm-a", "rg", "Failed", 3)]), ["vm-a"]);
        assert_eq!(names(&[job("vm-a", "rg", "Failed", 2), job("vm-a", "rg", "InProgress", 3)]), ["vm-a"]);
        // Another machine with the same name is another item, and so is a restore.
        assert_eq!(names(&[job("vm-a", "rg-1", "Failed", 2), job("vm-a", "rg-2", "Failed", 2), job("vm-a", "rg-3", "Completed", 3)]).len(), 2);
        let mut restore = job("vm-a", "rg", "Completed", 4);
        restore["properties"]["operation"] = json!("Restore");
        assert_eq!(names(&[job("vm-a", "rg", "Failed", 2), restore]), ["vm-a"]);
        let unnamed = |id: &str| json!({"name": id, "properties": {"status": "Failed"}});
        assert_eq!(failing_items(&[unnamed("1"), unnamed("2")]).len(), 2);
    }

    async fn cycle(db: &TestDatabase, reads: &[RecoveryRead], day: u32) -> Vec<Sent> {
        let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
        apply_recovery(&mut client, reads, &format!("2026-12-{day:02}T09:00:00Z")).await.expect("cycle")
    }

    async fn count(db: &TestDatabase, state: &str) -> usize {
        let sql = format!("SELECT 1 FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND value->>'state' = '{state}'");
        db.query(&sql).await.len()
    }

    fn restart(sent: &[RecoveryRead]) {
        for item in standing(sent, "") {
            forget_sent_alert(&item.event, &item.part);
        }
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn every_failing_item_is_told_once_and_none_hides_another() {
        with_test_database(|db| async move {
            let s = "sub-recovery-one";
            let jobs = [job("vm-a", "rg-1", "Failed", 2), job("vm-a", "rg-2", "Failed", 2)];
            let first = [read(s, vec![vault(s, "rsv-1", &jobs)])];
            let sent = cycle(&db, &first, 2).await;
            assert_eq!(sent.len(), 2);
            let signals = chat_signals(&sent, &BTreeMap::from([(scope_of(s), String::from("Example production"))]), "next");
            assert_eq!(signals.len(), 1, "one message lists both");
            assert_eq!(signals[0].title, "Azure Backup jobs failed (2)");
            assert!(["Example production", "vm-a (rg-1)", "vm-a (rg-2)"].iter().all(|text| signals[0].body.contains(text)));
            assert!(cycle(&db, &first, 2).await.is_empty());
            restart(&first);
            assert!(cycle(&db, &first, 3).await.is_empty(), "neither a day nor a restart repeats it");

            // A third failure next to two open ones, and one in another vault.
            let more = [read(s, vec![vault(s, "rsv-1", &[jobs[0].clone(), jobs[1].clone(), job("vm-c", "rg-1", "Failed", 3)]),
                vault(s, "rsv-2", &[job("vm-a", "rg-1", "Failed", 3)])])];
            assert_eq!(cycle(&db, &more, 3).await.len(), 2);
            assert_eq!(count(&db, "open").await, 4);
        })
        .await;
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_new_failure_after_a_check_is_told_again_and_a_success_ends_only_its_item() {
        with_test_database(|db| async move {
            let s = "sub-recovery-two";
            let one = |jobs: &[Value]| [read(s, vec![vault(s, "rsv-1", jobs)])];
            let (a2, b2) = (job("vm-a", "rg", "Failed", 2), job("vm-b", "rg", "Failed", 2));
            assert_eq!(cycle(&db, &one(&[a2.clone(), b2.clone()]), 2).await.len(), 2);
            db.query("UPDATE state_kv SET value = value || '{\"state\": \"acknowledged\"}' WHERE key LIKE 'runtime:operational-alert:%'").await;
            assert!(cycle(&db, &one(&[a2.clone(), b2.clone()]), 2).await.is_empty(), "the checked failure");
            let sent = cycle(&db, &one(&[a2.clone(), b2.clone(), job("vm-a", "rg", "Failed", 3)]), 3).await;
            assert_eq!(sent.len(), 1);
            assert!(sent[0].event.title.ends_with("vm-a"));

            // An unread vault proves nothing; a success ends the alert of that item only.
            let mut unread = one(&[]);
            unread[0].vaults[0].jobs_complete = false;
            assert!(cycle(&db, &unread, 3).await.is_empty());
            assert_eq!(count(&db, "resolved").await, 0);
            let mut unlisted = [read(s, vec![])];
            unlisted[0].vaults_complete = false;
            cycle(&db, &unlisted, 3).await;
            assert_eq!(count(&db, "resolved").await, 0);
            cycle(&db, &one(&[a2.clone(), job("vm-a", "rg", "Completed", 4), b2.clone()]), 4).await;
            assert_eq!((count(&db, "resolved").await, count(&db, "acknowledged").await), (1, 1));
            assert_eq!(cycle(&db, &one(&[job("vm-a", "rg", "Failed", 5), b2]), 5).await.len(), 1, "it fails again");

            // The vault was removed.
            cycle(&db, &[read(s, vec![])], 6).await;
            assert_eq!(count(&db, "resolved").await, 2);
        })
        .await;
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_alert_without_names_and_a_failed_vault_are_kept_apart() {
        with_test_database(|db| async move {
            let s = "sub-recovery-three";
            db.query(&format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ('runtime:operational-alert:old', '{{\"alert_id\": \"old\", \"state\": \"open\",                  \"surface\": \"{ALERT_SOURCE}\", \"category\": \"{BACKUP_KIND}\", \"evidence_digest\": \"backup-fail:{}:2\"}}', now())",
                scope_of(s)
            ))
            .await;
            let mut now = [read(s, vec![vault(s, "rsv-1", &[job("vm-a", "rg", "Failed", 2)])])];
            now[0].vaults[0].is_failed = true;
            assert_eq!(cycle(&db, &now, 2).await.len(), 2, "the vault and the item");
            assert_eq!((count(&db, "open").await, count(&db, "resolved").await), (2, 1));
            now[0].vaults[0].is_failed = false;
            assert!(cycle(&db, &now, 2).await.is_empty());
            assert_eq!((count(&db, "open").await, count(&db, "resolved").await), (1, 2));
        })
        .await;
    }
}
