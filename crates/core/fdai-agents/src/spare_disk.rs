// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deletes a disk that no machine has used for a month, after a snapshot of it is complete.
//!
//! The snapshot stays. It costs less than the disk, and an undo makes the same disk from it again.

use serde_json::{json, Map, Value};

pub const REMOVE: &str = "remediate.remove-orphan-resource";
pub const DISK: &str = "microsoft.compute/disks";
/// The tag of a snapshot that names the disk it was made from.
pub const SNAPSHOT_TAG: &str = "fdai-snapshot-of";
/// A disk that somebody took off a machine yesterday may be needed tomorrow.
pub const UNUSED_DAYS: i64 = 30;
/// Azure makes no snapshot of these kinds that is complete at once.
const OTHER_KINDS: &[&str] = &["premiumv2_lrs", "ultrassd_lrs"];
/// A cluster or a recovery service that made a disk also decides when it goes.
const OWNER_TAGS: &[&str] = &["kubernetes.io", "k8s-azure", "asr-", "rsvaultbackup"];

/// What is needed to make the same disk again. `zones` and `tags` are beside the properties.
fn config(row: &Value) -> Value {
    const PROPERTIES: &[&str] = &[
        "diskSizeGB", "osType", "hyperVGeneration", "encryption", "networkAccessPolicy", "publicNetworkAccess",
        "diskAccessId", "tier", "burstingEnabled", "maxShares", "securityProfile", "supportedCapabilities",
        "supportsHibernation", "purchasePlan",
    ];
    let mut kept = Map::new();
    for name in ["location", "zones", "tags", "extendedLocation"] {
        kept.insert(name.to_string(), row[name].clone());
    }
    kept.insert(String::from("sku"), json!({"name": row["sku"]["name"]}));
    let raw = &row["properties"];
    let properties = PROPERTIES.iter().filter(|name| !raw[**name].is_null());
    kept.insert(String::from("properties"), properties.map(|name| ((*name).to_string(), raw[*name].clone())).collect());
    kept.retain(|_, value| !value.is_null());
    Value::Object(kept)
}

/// The day of a time such as `2026-05-04T10:00:00Z`, counted from the first day of 1970.
fn day(time: &str) -> Option<i64> {
    let mut parts = time.get(..10)?.split('-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // A year that starts in March has its leap day at the end.
    let (year, month) = if month <= 2 { (year - 1, month + 9) } else { (year, month - 3) };
    let days = 365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 1;
    Some(days - 719_468)
}

/// How many days ago a machine used the disk for the last time. A disk in use has 0, and `None` means that
/// Azure does not say. `row` is the disk in Azure or in the inventory.
#[must_use]
pub fn unused_days(row: &Value, now_s: i64) -> Option<i64> {
    let raw = &row["properties"];
    if !raw["diskState"].as_str()?.eq_ignore_ascii_case("unattached") {
        return Some(0);
    }
    let since = ["LastOwnershipUpdateTime", "lastOwnershipUpdateTime", "timeCreated"];
    let since = since.iter().find_map(|name| raw[*name].as_str()).and_then(day)?;
    Some((now_s / 86_400 - since).max(0))
}

/// What matters before a disk is deleted. `row` is the disk in Azure or in the inventory.
#[must_use]
pub fn state(row: &Value, now_s: i64) -> Option<Value> {
    let raw = row["properties"].as_object().map(|_| &row["properties"])?;
    let text = |value: &Value| value.as_str().unwrap_or("").to_ascii_lowercase();
    let used = row["managedBy"].is_string() || row["managedByExtended"].as_array().is_some_and(|all| !all.is_empty());
    let tags = row["tags"].as_object();
    let owned = tags.is_some_and(|tags| {
        tags.keys().any(|name| OWNER_TAGS.iter().any(|owner| name.to_ascii_lowercase().starts_with(owner)))
    });
    Some(json!({
        "exists": true,
        "free": !used && text(&raw["diskState"]) == "unattached",
        "long_unused": unused_days(row, now_s).is_some_and(|days| days > UNUSED_DAYS),
        "owned_by_a_service": owned,
        "can_be_copied": !OTHER_KINDS.contains(&text(&row["sku"]["name"]).as_str()),
        "_config": config(row),
    }))
}

/// What is left when the disk is gone.
#[must_use]
pub fn gone() -> Value {
    json!({"exists": false})
}

/// # Errors
/// Returns a stable code when somebody may still need the disk.
pub fn goal(current: &Value) -> Result<Option<Value>, &'static str> {
    if current["exists"] == false {
        return Ok(None);
    }
    for (fact, wanted, reason) in [
        ("free", true, "the_disk_is_in_use"),
        ("owned_by_a_service", false, "a_service_manages_this_disk"),
        ("long_unused", true, "the_disk_was_in_use_within_a_month"),
        ("can_be_copied", true, "this_kind_of_disk_has_no_instant_snapshot"),
    ] {
        if current[fact] != wanted {
            return Err(reason);
        }
    }
    Ok(Some(gone()))
}

#[must_use]
pub fn restored(before: &Value) -> Value {
    json!({"exists": before["exists"], "_config": before["_config"]})
}

/// The name of a snapshot. `id` is the identity that Azure gives each disk once.
#[must_use]
pub fn snapshot_name(id: &str, now_s: i64) -> String {
    let short: String = id.chars().filter(char::is_ascii_alphanumeric).take(12).collect();
    format!("fdai-snapshot-{}-{now_s}", short.to_ascii_lowercase())
}

/// The snapshot to ask for. An incremental one costs only for what the disk holds.
#[must_use]
pub fn snapshot(disk: &str, row: &Value) -> Value {
    json!({
        "location": row["location"],
        "tags": {SNAPSHOT_TAG: disk.rsplit('/').next()},
        "properties": {"incremental": true, "creationData": {"createOption": "Copy", "sourceResourceId": disk}},
    })
}

/// The newest complete snapshot of this disk. With `id`, only one that was made since the last use of
/// that very disk counts.
#[must_use]
pub fn newest<'a>(snapshots: &'a [Value], disk: &str, same: Option<(&str, &str)>) -> Option<&'a Value> {
    let made = |one: &Value| one["properties"]["timeCreated"].as_str().unwrap_or("").to_string();
    let fits = |one: &&Value| {
        let (raw, data) = (&one["properties"], &one["properties"]["creationData"]);
        let of = data["sourceResourceId"].as_str().is_some_and(|id| id.eq_ignore_ascii_case(disk));
        let complete = raw["provisioningState"] == "Succeeded" && raw["completionPercent"].as_f64().is_none_or(|done| done >= 100.0);
        let current = same.is_none_or(|(id, used)| data["sourceUniqueId"] == id && made(one).as_str() > used);
        one["tags"][SNAPSHOT_TAG].is_string() && of && complete && current
    };
    snapshots.iter().filter(fits).max_by_key(|one| made(one))
}

/// The same disk, made from its snapshot.
#[must_use]
pub fn again(config: &Value, snapshot: &str) -> Value {
    let mut disk = config.clone();
    disk["properties"]["creationData"] = json!({"createOption": "Copy", "sourceResourceId": snapshot});
    disk
}

#[must_use]
pub fn in_words(value: &Value) -> String {
    if value["exists"] == false {
        return String::from("deleted, with a snapshot of it kept");
    }
    match value["_config"]["properties"]["diskSizeGB"].as_i64() {
        Some(size) => format!("{size} GB that no machine uses"),
        None => String::from("one that no machine uses"),
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    const ID: &str = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Compute/disks/old";

    /// 2026-05-15.
    const NOW: i64 = 20_588 * 86_400;

    #[test]
    fn a_day_is_counted_from_1970() {
        assert_eq!(day("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!((day("2000-02-29"), day("2026-05-15")), (Some(11_016), Some(20_588)));
        assert_eq!((day("2026-13-01"), day("soon")), (None, None));
    }

    fn disk() -> Value {
        json!({"location": "koreacentral", "sku": {"name": "Premium_LRS", "tier": "Premium"}, "zones": ["1"], "tags": {"owner": "a"},
            "properties": {"diskState": "Unattached", "LastOwnershipUpdateTime": "2026-03-01T09:00:00.1+00:00", "diskSizeGB": 64, "uniqueId": "u-1",
                "encryption": {"type": "EncryptionAtRestWithPlatformKey"}}})
    }

    fn judged(change: impl Fn(&mut Value)) -> Result<Option<Value>, &'static str> {
        let mut row = disk();
        change(&mut row);
        goal(&state(&row, NOW).expect("state"))
    }

    #[test]
    fn only_a_disk_that_nobody_used_for_a_month_goes() {
        assert_eq!(judged(|_| {}), Ok(Some(gone())));
        assert_eq!(judged(|d| d["managedBy"] = json!("vm")), Err("the_disk_is_in_use"));
        assert_eq!(judged(|d| d["properties"]["diskState"] = json!("Reserved")), Err("the_disk_is_in_use"));
        assert_eq!(judged(|d| d["properties"]["LastOwnershipUpdateTime"] = json!("2026-04-30T00:00:00Z")), Err("the_disk_was_in_use_within_a_month"));
        assert_eq!(judged(|d| d["properties"]["LastOwnershipUpdateTime"] = json!("?")), Err("the_disk_was_in_use_within_a_month"));
        assert_eq!(judged(|d| d["tags"]["kubernetes.io-created-for-pv-name"] = json!("pv")), Err("a_service_manages_this_disk"));
        assert!(judged(|d| d["sku"]["name"] = json!("UltraSSD_LRS")).is_err());
        assert_eq!(goal(&gone()), Ok(None));
    }

    #[test]
    fn only_a_complete_snapshot_of_the_same_disk_counts() {
        let made = |unique: &str, at: &str, done: f64| json!({"id": format!("snap-{at}"), "tags": {SNAPSHOT_TAG: "old"},
            "properties": {"provisioningState": "Succeeded", "completionPercent": done, "timeCreated": at,
                "creationData": {"sourceResourceId": ID.to_uppercase(), "sourceUniqueId": unique}}});
        let id = |all: &[Value], same| newest(all, ID, same).and_then(|one| one["id"].as_str().map(String::from));
        let same = Some(("u-1", "2026-01-02"));
        assert_eq!(id(&[made("u-1", "2026-01-03", 100.0), made("u-0", "2026-01-04", 100.0)], same).as_deref(), Some("snap-2026-01-03"));
        assert_eq!(id(&[made("u-1", "2026-01-01", 100.0)], same), None, "the disk was used after this one");
        assert_eq!(id(&[made("u-1", "2026-01-03", 40.0)], same), None);
        assert_eq!(id(&[made("u-1", "2026-01-01", 100.0), made("u-1", "2026-01-03", 100.0)], None).as_deref(), Some("snap-2026-01-03"));
    }

    #[test]
    fn an_undo_makes_the_same_disk_again() {
        let before = state(&disk(), NOW).expect("state");
        let back = again(&restored(&before)["_config"], "snap");
        assert_eq!((&back["sku"]["name"], &back["zones"], &back["tags"], &back["properties"]["diskSizeGB"]),
            (&json!("Premium_LRS"), &json!(["1"]), &json!({"owner": "a"}), &json!(64)));
        assert_eq!(back["properties"]["creationData"], json!({"createOption": "Copy", "sourceResourceId": "snap"}));
        assert!(back["properties"]["diskState"].is_null());
    }
}
