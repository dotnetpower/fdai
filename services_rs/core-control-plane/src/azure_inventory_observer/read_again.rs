// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads resources from Azure now because a person waits for the current state.

use super::AzureInventoryObserverState;
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// How long a request waits for a running cycle of this or another process.
const WAIT_FOR_A_CYCLE: Duration = Duration::from_secs(300);
/// One cycle reads a limited number of settings, so a large request needs several.
const MOST_CYCLES: usize = 3;

impl AzureInventoryObserverState {
    /// Runs a full read in which the settings of `resources`, by neutral id, are not taken from the
    /// cache. Returns how many of these resources still hold an older setting afterwards.
    pub(crate) async fn read_again(&self, resources: &[String]) -> Result<usize, String> {
        if !self.config.enabled || self.config.database_url.is_none() {
            return Err(String::from("the inventory is not collected here"));
        }
        let resources: HashSet<String> = resources.iter().cloned().collect();
        let started = Instant::now();
        // A cycle that runs already may have read a resource before the person changed it.
        self.setting_reads.expire(&resources);
        for _ in 0..MOST_CYCLES {
            while self.run_sync_once().await?.is_skipped() {
                if started.elapsed() >= WAIT_FOR_A_CYCLE {
                    return Err(String::from("another cycle did not end"));
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
            if self.setting_reads.not_tried(&resources) == 0 {
                break;
            }
        }
        Ok(self.setting_reads.older_than(&resources, started))
    }
}
