// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deletes a disk after a snapshot of it is complete, and makes it again from the snapshot.

use super::{Azure, ProviderError, Seen};
use fdai_agents::spare_disk::{again, gone, newest, snapshot, snapshot_name, state};
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

const API: &str = "2024-03-02";

fn now_s() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let now = i64::try_from(now.as_secs()).unwrap_or(0);
    #[cfg(test)]
    let now = now + later::seconds();
    now
}

fn snapshots_at(disk: &str) -> String {
    format!("{}/providers/Microsoft.Compute/snapshots", disk.split("/providers/").next().unwrap_or(""))
}

impl Azure {
    async fn disk(&self, scope: &str) -> Result<Option<Value>, ProviderError> {
        match self.get(&format!("{scope}?api-version={API}")).await {
            Err(ProviderError::Refused(reason)) if reason.starts_with("azure_404") => Ok(None),
            answer => answer.map(Some),
        }
    }

    pub(super) async fn read_disk(&self, scope: &str) -> Result<Seen, ProviderError> {
        let Some(disk) = self.disk(scope).await? else {
            return Ok(Seen::new(gone(), true));
        };
        let missing = || ProviderError::Unknown(String::from("azure_disk_missing_in_answer"));
        let value = state(&disk, now_s()).ok_or_else(missing)?;
        Ok(Seen::new(value, disk["properties"]["provisioningState"] == "Succeeded"))
    }

    /// The first request makes the snapshot. The caller asks again, and only a complete snapshot lets the
    /// disk go.
    pub(super) async fn write_disk(&self, scope: &str, value: &Value) -> Result<Option<String>, ProviderError> {
        let refused = |code: &str| ProviderError::Refused(String::from(code));
        let path = format!("{scope}?api-version={API}");
        let snapshots = self.list(&format!("{}?api-version={API}", snapshots_at(scope))).await?;
        if value["exists"] == true {
            let source = newest(&snapshots, scope, None).and_then(|one| one["id"].as_str());
            let source = source.ok_or_else(|| refused("the_snapshot_of_the_disk_is_missing"))?;
            return self.call_when(Method::PUT, &path, &again(&value["_config"], source), None).await.map(|(_, work)| work);
        }
        let Some(disk) = self.disk(scope).await? else {
            return Ok(None);
        };
        let raw = &disk["properties"];
        let id = raw["uniqueId"].as_str().ok_or_else(|| refused("azure_disk_without_an_identity"))?;
        let used = ["LastOwnershipUpdateTime", "timeCreated"].iter().find_map(|name| raw[*name].as_str()).unwrap_or("9");
        if newest(&snapshots, scope, Some((id, used))).is_some() {
            return self.call_when(Method::DELETE, &path, &Value::Null, None).await.map(|(_, work)| work);
        }
        let copying = |one: &Value| {
            let raw = &one["properties"];
            raw["creationData"]["sourceUniqueId"] == id
                && raw["provisioningState"] != "Failed"
                && (raw["provisioningState"] != "Succeeded" || raw["completionPercent"].as_f64().is_some_and(|done| done < 100.0))
        };
        // Azure still copies, and the caller asks again. Nothing is asked twice.
        if snapshots.iter().any(copying) {
            return Ok(None);
        }
        let name = snapshot_name(id, now_s());
        let target = format!("{}/{name}?api-version={API}", snapshots_at(scope));
        self.call_when(Method::PUT, &target, &snapshot(scope, &disk), None).await.map(|(_, work)| work)
    }
}

#[cfg(test)]
mod later {
    /// The proof on Azure cannot wait a month for its disk.
    pub(super) fn seconds() -> i64 {
        std::env::var("FDAI_VALIDATION_DAYS").ok().and_then(|days| days.parse::<i64>().ok()).unwrap_or(0) * 86_400
    }
}
