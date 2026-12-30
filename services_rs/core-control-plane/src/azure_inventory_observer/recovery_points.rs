// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How old the newest backup of each protected resource is. Resource Graph knows the newest
//! recovery point of an item in a Recovery Services vault. For a Backup vault it only lists the
//! jobs of the last 14 days, so the newest completed backup counts there.

use super::*;

pub(crate) const RECOVERY_POINTS_KEY: &str = "azure_inventory:recovery_points";
const READ_EVERY_MS: i64 = 60 * 60 * 1_000;

/// Resource Graph refuses a query that names a column `kind`, because that is a word of its language.
const RECOVERY_POINTS_KQL: &str = concat!(
    "RecoveryServicesResources ",
    "| where type in~ ('microsoft.recoveryservices/vaults/backupfabrics/protectioncontainers/protecteditems', ",
    "'microsoft.dataprotection/backupvaults/backupinstances', ",
    "'microsoft.dataprotection/backupvaults/backupjobs') ",
    "| extend job = type endswith '/backupjobs' ",
    "| where not(job) or (properties.status startswith 'Completed' and properties.operationCategory startswith 'Backup') ",
    "| project id, role = case(job, 'job', type endswith '/backupinstances', 'instance', 'item'), ",
    "source = tolower(tostring(coalesce(properties.sourceResourceId, properties.virtualMachineId, ",
    "properties.dataSourceInfo.resourceID, properties.dataSourceId))), ",
    "at = tostring(iff(job, properties.startTime, properties.lastRecoveryPoint))"
);

/// The newest recovery point of each resource, or nothing when it has none. A resource that is
/// protected more than once is as old as its oldest item.
fn newest_points(rows: &[Value]) -> BTreeMap<String, Option<i64>> {
    let text = |row: &Value, key: &str| row[key].as_str().unwrap_or("").to_ascii_lowercase();
    let at = |row: &Value| {
        row["at"].as_str().and_then(
            fdai_domain_core::subscription_security_shield::entra_signin_detector::parse_iso8601_utc_ms,
        )
    };
    let mut jobs: BTreeMap<String, i64> = BTreeMap::new();
    for row in rows.iter().filter(|row| row["role"] == "job") {
        if let Some(at) = at(row) {
            let newest = jobs.entry(text(row, "source")).or_insert(at);
            *newest = at.max(*newest);
        }
    }
    let mut points: BTreeMap<String, Option<i64>> = BTreeMap::new();
    for row in rows.iter().filter(|row| row["role"] != "job") {
        let source = text(row, "source");
        if source.is_empty() {
            continue;
        }
        let found = if row["role"] == "instance" { jobs.get(&source).copied() } else { at(row) };
        // `None` sorts before every time, so an item without a recovery point wins.
        let oldest = points.entry(to_neutral_id(&source)).or_insert(found);
        *oldest = found.min(*oldest);
    }
    points
}

/// Stores the recovery points about once an hour. An incomplete answer stores nothing, so the last
/// complete one stays until it is too old to count.
pub(super) async fn store_recovery_points(
    dsn: Option<&str>,
    arm_base: &str,
    token: &str,
    subscriptions: &[String],
) -> Result<(), String> {
    let Some(dsn) = dsn else {
        return Ok(());
    };
    let cfg = PgConnectionConfig::from_dsn(dsn)?;
    let now_ms = current_unix_ms();
    let known = PgWireClient::query_once(
        &cfg,
        &format!("SELECT value->>'read_ms' FROM state_kv WHERE key = '{RECOVERY_POINTS_KEY}'"),
    )
    .await?;
    let last = known.rows.first().and_then(|row| row.first()?.as_deref()?.parse::<i64>().ok());
    if last.is_some_and(|last| last + READ_EVERY_MS > now_ms) {
        return Ok(());
    }
    let answer = query_arg_paginated(arm_base, token, subscriptions, RECOVERY_POINTS_KQL).await?;
    if !answer.complete {
        return Err(String::from("the list of recovery points is incomplete"));
    }
    let value = json!({"read_ms": now_ms, "points": newest_points(&answer.rows)});
    PgWireClient::query_once(
        &cfg,
        &format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ('{RECOVERY_POINTS_KEY}', {}::jsonb, \
             clock_timestamp()) ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, \
             updated_at = clock_timestamp()",
            pg_quote_literal(&value.to_string())
        ),
    )
    .await
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_names_no_column_with_a_word_of_its_language() {
        assert!(!RECOVERY_POINTS_KQL.contains("kind ="));
        for column in ["role = ", "source = ", "at = "] {
            assert!(RECOVERY_POINTS_KQL.contains(column), "{column}");
        }
    }

    #[test]
    fn a_resource_is_as_recoverable_as_its_oldest_item() {
        let row = |role: &str, source: &str, at: &str| json!({"role": role, "source": source, "at": at});
        let vm = "/subscriptions/sub-1/resourceGroups/rg-1/providers/Microsoft.Compute/virtualMachines/";
        let disk = "/subscriptions/sub-1/resourceGroups/rg-1/providers/Microsoft.Compute/disks/";
        let points = newest_points(&[
            row("item", &format!("{vm}vm-1"), "2026-12-02T00:00:00.1234567Z"),
            row("item", &format!("{vm}VM-1"), "2026-12-01T00:00:00Z"),
            row("item", &format!("{vm}vm-2"), "2026-12-01T00:00:00Z"),
            row("item", &format!("{vm}vm-2"), ""),
            row("instance", &format!("{disk}d-1"), ""),
            row("job", &format!("{disk}d-1"), "2026-12-01T00:00:00Z"),
            row("job", &format!("{disk}D-1"), "2026-12-03T00:00:00Z"),
            row("instance", &format!("{disk}d-2"), ""),
            // Nothing protects this disk any more.
            row("job", &format!("{disk}d-3"), "2026-12-03T00:00:00Z"),
            row("item", "", "2026-12-03T00:00:00Z"),
        ]);
        let day = 86_400_000;
        let first = points[&to_neutral_id(&format!("{vm}vm-1").to_ascii_lowercase())].expect("a point");
        let of = |id: String| points[&to_neutral_id(&id.to_ascii_lowercase())];
        assert_eq!(of(format!("{vm}vm-2")), None, "one item has no recovery point");
        assert_eq!(of(format!("{disk}d-1")), Some(first + 2 * day));
        assert_eq!(of(format!("{disk}d-2")), None);
        assert_eq!(points.len(), 4);
    }
}
