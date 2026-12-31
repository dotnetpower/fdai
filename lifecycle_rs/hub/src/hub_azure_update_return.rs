// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Going back to the version from before an update, with or without the stored data of that time.
//!
//! `update-console-azure.sh` writes one snapshot for each update into the folder of the person. The page offers the
//! newest one of each installation, also after the Hub started again.

use crate::hub_azure_update::AzureDirectUpdateJob;
use crate::hub_bootstrap_exec::redact_log_secrets;
use crate::hub_state::HubError;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const RETURN_POINT_PREFIX: &str = "FDAI_RETURN_POINT_JSON=";
const RETURN_PREFIX: &str = "FDAI_RETURN_JSON=";
const MAX_REPORT_BYTES: usize = 64 * 1024;
const MAX_SNAPSHOT_BYTES: u64 = 1024 * 1024;
/// Newest snapshots that are read. Older ones have no return point any more.
const MAX_SNAPSHOTS: usize = 40;

/// A request to go back.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AzureUpdateGoBack {
    /// File name of the snapshot, without a folder.
    pub snapshot: String,
    /// `apps` keeps every stored record, `data` also takes the stored data back, `undo` brings the later data back.
    pub mode: String,
}

impl AzureUpdateGoBack {
    /// The part of the command that differs from an update.
    pub fn argv(&self, dry_run: bool) -> Result<Vec<String>, HubError> {
        if !is_snapshot_name(&self.snapshot) {
            return Err(HubError::unprocessable("invalid_update_snapshot"));
        }
        let mut argv = vec![String::from("--rollback"), self.snapshot.clone(), String::from("--yes")];
        match self.mode.as_str() {
            "apps" => {}
            "data" => argv.push(String::from("--return-data")),
            "undo" if !dry_run => argv.push(String::from("--undo-return-data")),
            _ => return Err(HubError::unprocessable("invalid_go_back_mode")),
        }
        if dry_run {
            argv.push(String::from("--dry-run"));
        }
        Ok(argv)
    }
}

/// The updater names snapshots after the time, so nothing else can reach the command line.
fn is_snapshot_name(name: &str) -> bool {
    name.len() <= 40
        && name.strip_suffix(".json").is_some_and(|stem| {
            stem.len() >= 16 && stem.starts_with('2') && stem.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'T' | b'Z' | b'-'))
        })
}

/// Whether a line belongs to the return point.
#[must_use]
pub fn is_return_line(line: &str) -> bool {
    line.starts_with(RETURN_POINT_PREFIX) || line.starts_with(RETURN_PREFIX)
}

/// Removes secrets from texts. The counts of a table such as `standing_authorization_audit` stay numbers, which a
/// removal over the whole line would take for the value of a secret.
pub(crate) fn without_secrets(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(redact_log_secrets(&text)),
        Value::Array(items) => Value::Array(items.into_iter().map(without_secrets).collect()),
        Value::Object(fields) => Value::Object(fields.into_iter().map(|(key, item)| (key, without_secrets(item))).collect()),
        other => other,
    }
}

/// Keeps the return point that an update made, and the result of going back. `line` is what the script wrote.
pub fn collect_return(job: &mut AzureDirectUpdateJob, line: &str) {
    let object = |raw: &str| {
        (raw.len() <= MAX_REPORT_BYTES)
            .then(|| serde_json::from_str::<Value>(raw).ok())
            .flatten()
            .filter(Value::is_object)
            .map(without_secrets)
    };
    if let Some(raw) = line.strip_prefix(RETURN_POINT_PREFIX) {
        job.return_point = object(raw);
    } else if let Some(raw) = line.strip_prefix(RETURN_PREFIX) {
        job.returned = object(raw);
    }
}

/// A folder of the update script on this computer.
pub(crate) fn state_directory(name: &str) -> Option<PathBuf> {
    let base = std::env::var_os("FDAI_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME").filter(|v| !v.is_empty())?).join(".fdai")))?;
    Some(base.join(name))
}

/// The newest update of each installation that one can go back from.
#[must_use]
pub fn return_points() -> Vec<Value> {
    state_directory("update-snapshots").map(|dir| return_points_in(&dir)).unwrap_or_default()
}

fn return_points_in(dir: &Path) -> Vec<Value> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| entries.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| is_snapshot_name(n)).collect())
        .unwrap_or_default();
    names.sort_unstable_by(|a, b| b.cmp(a));
    let mut seen = BTreeSet::new();
    names.into_iter().take(MAX_SNAPSHOTS).filter_map(|name| {
        let path = dir.join(&name);
        if std::fs::metadata(&path).ok()?.len() > MAX_SNAPSHOT_BYTES {
            return None;
        }
        let snapshot: Value = serde_json::from_str(&std::fs::read_to_string(&path).ok()?).ok()?;
        let text = |key: &str| snapshot[key].as_str().unwrap_or("").to_string();
        // An update that failed has put its apps back already. Its return point has replaced the earlier one, though.
        let finished = !text("finished_at").is_empty();
        if snapshot["schema"] != "fdai.update-snapshot.v1" || (!finished && text("return_point_at").is_empty()) {
            return None;
        }
        let (group, subscription) = (text("resource_group"), text("subscription_id"));
        if group.is_empty() || !seen.insert(format!("{subscription}/{group}").to_ascii_lowercase()) {
            return None;
        }
        let managed = text("database_server").contains(".postgres.");
        let at = if managed { text("pitr_restore_point") } else { text("return_point_at") };
        Some(json!({
            "snapshot": name,
            "resource_group": group,
            "subscription_id": subscription,
            "finished": finished,
            "updated_at": if finished { text("finished_at") } else { text("pitr_restore_point") },
            "from_version": text("from_release"),
            "to_version": text("target_release"),
            "data": !at.is_empty() && !text("migrator_image").is_empty(),
            "at": at,
            "managed": managed,
            "went_back": text("went_back"),
        }))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn back(snapshot: &str, mode: &str) -> AzureUpdateGoBack {
        AzureUpdateGoBack { snapshot: snapshot.into(), mode: mode.into() }
    }

    #[test]
    fn a_request_becomes_the_command_of_the_updater_and_nothing_else_gets_in() {
        let name = "20260102T030405Z.json";
        assert_eq!(back(name, "apps").argv(false).ok(), Some(vec!["--rollback".into(), name.into(), "--yes".into()]));
        assert!(back(name, "data").argv(true).is_ok_and(|a| a.ends_with(&["--return-data".into(), "--dry-run".into()])));
        assert!(back("20260102T030405Z-1.json", "undo").argv(false).is_ok_and(|a| a.ends_with(&["--undo-return-data".into()])));
        for (snapshot, mode, dry_run) in [("../x.json", "apps", false), ("/tmp/2.json", "data", false), ("--yes", "apps", false), (name, "drop", false), (name, "undo", true)] {
            assert!(back(snapshot, mode).argv(dry_run).is_err(), "{snapshot} {mode}");
        }
    }

    #[test]
    fn the_newest_finished_update_of_each_installation_is_offered() {
        let dir = std::env::temp_dir().join(format!("fdai-return-points-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        let write = |name: &str, group: &str, finished: &str, at: &str| {
            let body = json!({"schema": "fdai.update-snapshot.v1", "resource_group": group, "subscription_id": "s", "finished_at": finished,
                "from_release": "1.0.0", "target_release": "1.1.0", "return_point_at": at, "migrator_image": "m", "database_server": "pg"});
            std::fs::write(dir.join(name), body.to_string()).expect("write");
        };
        write("20260101T000000Z.json", "rg-a", "t1", "2026-01-01T00:00:00Z");
        write("20260102T000000Z.json", "RG-A", "t2", "2026-01-02T00:00:00Z");
        write("20260103T000000Z.json", "rg-a", "", "");
        write("20260104T000000Z.json", "rg-b", "t3", "");
        std::fs::write(dir.join("notes.json"), "{}").expect("write");
        let points = return_points_in(&dir);
        std::fs::remove_dir_all(&dir).expect("remove");
        let seen: Vec<_> = points.iter().map(|p| (p["snapshot"].as_str().unwrap_or(""), p["data"].as_bool())).collect();
        assert_eq!(seen, [("20260104T000000Z.json", Some(false)), ("20260102T000000Z.json", Some(true))]);
    }
}
