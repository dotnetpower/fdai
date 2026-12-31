// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The persisted lock of a running Azure update: one update per installation, also after the Hub was restarted.

use crate::hub_azure_update::{direct_installation_key, upsert_direct_record_in, AzureDirectInstallationRecord};
use crate::hub_state::{now_unix_secs, AzureUpdateLockRecord, HubError, LifecycleHubState};
use serde_json::Value;

/// Persisted run locks outlive the process. A running update renews its lock, so the lock of a Hub that was
/// stopped does not block the installation for hours.
pub const UPDATE_LOCK_TTL_SECS: u64 = 4_200;

/// Acquires the persisted `sub/rg` run lock (expired locks are reclaimed) and records the
/// `azure_direct_update_started` audit event in the same atomic write.
pub fn acquire_update_lock(
    hub: &LifecycleHubState,
    lock: AzureUpdateLockRecord,
    detail: Value,
) -> Result<String, HubError> {
    let key = direct_installation_key(&lock.subscription_id, &lock.resource_group);
    let now = now_unix_secs();
    hub.mutate_and_persist(|draft| {
        draft.azure_update_locks.retain(|_, l| l.expires_at_unix > now);
        if let Some(existing) = draft.azure_update_locks.get(&key) {
            if existing.job_id != lock.job_id {
                return Err(HubError::conflict("update_already_running"));
            }
        }
        let job_id = lock.job_id.clone();
        draft.azure_update_locks.insert(key.clone(), lock);
        let action = if detail["restore_drill"].is_string() { "azure_restore_drill_started" } else { "azure_direct_update_started" };
        LifecycleHubState::append_audit_detail(draft, action, &key, &job_id, detail);
        Ok(())
    })?;
    Ok(key)
}

/// Keeps the lock of a run that is still working. A lock that another run took over stays as it is.
pub fn renew_update_lock(hub: &LifecycleHubState, lock_key: &str, job_id: &str) -> Result<(), HubError> {
    let until = now_unix_secs().saturating_add(UPDATE_LOCK_TTL_SECS);
    hub.mutate_and_persist(|draft| {
        if let Some(lock) = draft.azure_update_locks.get_mut(lock_key).filter(|l| l.job_id == job_id) {
            lock.expires_at_unix = until;
        }
        Ok(())
    })
}

/// Releases the run lock, optionally upserts the resulting installation record, and appends the
/// terminal audit event, all in one atomic write.
pub fn finish_update_lock(
    hub: &LifecycleHubState,
    lock_key: &str,
    job_id: &str,
    action: &str,
    record: Option<AzureDirectInstallationRecord>,
    detail: Value,
) -> Result<(), HubError> {
    hub.mutate_and_persist(|draft| {
        if draft.azure_update_locks.get(lock_key).is_some_and(|l| l.job_id == job_id) {
            draft.azure_update_locks.remove(lock_key);
        }
        let key = match record {
            Some(rec) => upsert_direct_record_in(draft, rec, None),
            None => lock_key.to_string(),
        };
        LifecycleHubState::append_audit_detail(draft, action, &key, job_id, detail);
        Ok(())
    })
}
