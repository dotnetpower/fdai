// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads once an hour whether Azure can restore the database server of FDAI itself.
//!
//! It only reads. A database in the installation itself has no backup of Azure, so nothing is written then.

use crate::observation_campaign_collectors::{arm_get_paginated_values_bounded, arm_request_json, upsert_kv, ARM_BASE_URL};
use fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs;
use fdai_domain_core::own_backup::{OwnBackup, OWN_BACKUP_KEY};
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::pg_adapter::PgWireClient;
use fdai_http_runtime::serde_json::{json, Value};
use std::sync::atomic::{AtomicI64, Ordering};

const EVERY: i64 = 3600;
const VERSION: &str = "2024-08-01";

static NEXT: AtomicI64 = AtomicI64::new(0);

/// The host of the database when it is a server of Azure Database for PostgreSQL.
fn azure_server(host: &str) -> Option<String> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let is_name = host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'));
    (is_name && host.contains(".postgres.database.")).then_some(host)
}

pub(crate) async fn read_when_due(subscriptions: &[String], host: &str, token: Option<&str>, now: i64) -> Option<OwnBackup> {
    let (host, token) = (azure_server(host)?, token?);
    if subscriptions.is_empty() || now < NEXT.load(Ordering::Relaxed) {
        return None;
    }
    NEXT.store(now + EVERY, Ordering::Relaxed);
    match read(subscriptions, &host, token).await {
        Ok(found) => Some(OwnBackup { read_at: now.unsigned_abs(), ..found }),
        Err(reason) => {
            eprintln!("[observation-campaign] source=own-backup not read: {reason}");
            None
        }
    }
}

async fn read(subscriptions: &[String], host: &str, token: &str) -> Result<OwnBackup, String> {
    let query = format!(
        "resources | where type =~ 'microsoft.dbforpostgresql/flexibleservers' and tostring(properties.fullyQualifiedDomainName) =~ '{host}' | project id"
    );
    let url = format!("{ARM_BASE_URL}/providers/Microsoft.ResourceGraph/resources?api-version=2022-10-01");
    let body = json!({"subscriptions": subscriptions, "query": query, "options": {"resultFormat": "objectArray"}});
    let answer = arm_request_json(Method::POST, &url, token, Some(body.to_string())).await?;
    let rows = answer["data"].as_array().ok_or("resource graph answered without rows")?;
    let Some(id) = rows.first().and_then(|row| row["id"].as_str()).filter(|id| id.starts_with("/subscriptions/")) else {
        return Ok(OwnBackup::default());
    };
    let server = arm_request_json(Method::GET, &format!("{ARM_BASE_URL}{id}?api-version={VERSION}"), token, None).await?;
    let (backups, _) = arm_get_paginated_values_bounded(&format!("{ARM_BASE_URL}{id}/backups?api-version={VERSION}"), token).await?;
    Ok(judged(id, &server, &backups))
}

fn judged(id: &str, server: &Value, backups: &[Value]) -> OwnBackup {
    let time = |value: &Value| value.as_str().and_then(parse_rfc3339_epoch_secs).and_then(|at| u64::try_from(at).ok());
    let backup = &server["properties"]["backup"];
    OwnBackup {
        read_at: 0,
        found: true,
        server: id.to_string(),
        earliest: time(&backup["earliestRestoreDate"]),
        last: backups.iter().filter_map(|one| time(&one["properties"]["completedTime"])).max(),
        kept_days: backup["backupRetentionDays"].as_u64().unwrap_or(0),
        other_region: backup["geoRedundantBackup"] == "Enabled",
    }
}

/// What could not be stored is read again in the next cycle.
pub(crate) async fn store(client: &mut PgWireClient, found: Option<&OwnBackup>) {
    let Some(found) = found else { return };
    if let Err(reason) = upsert_kv(client, OWN_BACKUP_KEY, &json!(found)).await {
        NEXT.store(0, Ordering::Relaxed);
        eprintln!("[observation-campaign] source=own-backup not stored: {reason}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_server_of_azure_is_asked_for_backups() {
        assert_eq!(azure_server("PSQL-x.postgres.database.azure.com."), Some(String::from("psql-x.postgres.database.azure.com")));
        for other in ["127.0.0.1", "fdai-postgres", "x' or 1==1.postgres.database.azure.com"] {
            assert_eq!(azure_server(other), None, "{other}");
        }
    }

    /// The shape that Azure answered.
    #[test]
    fn the_newest_backup_and_the_oldest_time_are_read() {
        let server = json!({"properties": {"backup": {
            "backupRetentionDays": 7, "earliestRestoreDate": "2026-12-29T16:52:12.4324583+00:00", "geoRedundantBackup": "Disabled"}}});
        let one = |at: &str| json!({"properties": {"backupType": "Full", "completedTime": at, "source": "Automatic"}});
        let found = judged("/subscriptions/s", &server, &[one("2026-12-29T16:52:12.4324583+00:00"), one("2026-12-30T16:52:58.5338385+00:00")]);
        assert_eq!((found.earliest, found.last), (Some(1_798_563_132), Some(1_798_649_578)));
        assert_eq!((found.kept_days, found.other_region, found.found), (7, false, true));
        let empty = judged("/subscriptions/s", &json!({"properties": {}}), &[]);
        assert_eq!((empty.earliest, empty.last, empty.kept_days), (None, None, 0));
    }

    /// Set `FDAI_TEST_ARM_TOKEN`, `FDAI_TEST_BACKUP_HOST` and `FDAI_SHIELD_REAL_SUBSCRIPTION`. It only reads.
    #[tokio::test]
    #[ignore = "reads a real server: set FDAI_TEST_ARM_TOKEN"]
    async fn a_real_server_answers() {
        // CI runs every ignored test with a database only.
        let Ok(token) = std::env::var("FDAI_TEST_ARM_TOKEN") else { return };
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        let subscriptions: Vec<String> = var("FDAI_SHIELD_REAL_SUBSCRIPTION").split(',').map(str::to_string).collect();
        let found = read(&subscriptions, &var("FDAI_TEST_BACKUP_HOST"), &token).await.expect("an answer");
        eprintln!("earliest={:?} last={:?} days={} other_region={}", found.earliest, found.last, found.kept_days, found.other_region);
        assert!(found.found && found.last.is_some() && found.kept_days >= 7);
    }
}
