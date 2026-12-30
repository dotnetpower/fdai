// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Persistent atomic idempotency and fencing journal for Lifecycle Agent transitions,
//! including the signed report outbox (re-sent idempotently until Hub acknowledges).

use crate::fs_atomic::write_private_atomic;
use crate::lifecycle_commands::{CommandEnforcement, VerifiedCommandSet};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Default number of terminal transitions retained in the journal.
pub const DEFAULT_MAX_TERMINAL_TRANSITIONS: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TransitionPhase {
    Verified,
    DryRunPassed,
    Applying,
    Observing,
    Applied,
    RollingBack,
    RolledBack,
    Failed,
    Rejected,
}

impl TransitionPhase {
    /// Non-terminal phases mean live workloads may be partially mutated (crash recovery needed).
    #[must_use]
    pub fn is_in_flight(&self) -> bool {
        matches!(self, Self::Applying | Self::Observing | Self::RollingBack)
    }

    #[must_use]
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Applied | Self::RolledBack | Self::Failed | Self::Rejected)
    }
}

/// A fully signed plan report persisted before delivery; the exact bytes and signature are
/// re-sent unchanged until Lifecycle Hub acknowledges it (idempotent by `report_key`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingReport {
    pub report_key: String,
    pub plan_id: String,
    pub attempt: u64,
    pub outcome: String,
    pub url_path: String,
    pub body_json: String,
    pub signature: String,
    pub enqueued_at: String,
    #[serde(default)]
    pub send_attempts: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransitionRecord {
    pub plan_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub plan_type: String,
    pub sequence: u64,
    pub exact_plan_digest: String,
    pub idempotency_key: String,
    pub target_release_id: String,
    pub previous_images: BTreeMap<String, String>,
    pub target_images: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_edition: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub previous_stencil_env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub target_stencil_env: BTreeMap<String, String>,
    pub phase: TransitionPhase,
    pub fencing_generation: u64,
    pub attempts: u64,
    pub updated_at: String,
    pub reason_code: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentTransitionJournal {
    pub installation_id: String,
    pub fencing_generation: u64,
    pub last_applied_sequence: u64,
    pub current_release: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_edition: Option<String>,
    pub current_schema_revision: u64,
    #[serde(default)]
    pub transitions: BTreeMap<String, TransitionRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_reports: Vec<PendingReport>,
    /// Last Hub-signed lifecycle command bundle that verified; kept (fail-safe) across fetch or
    /// verification failures, each command staying in force until its own expiry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lifecycle_commands: Option<VerifiedCommandSet>,
    /// Enforcement derived at the last reconcile cycle (local visibility for operators).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_enforcement: Option<CommandEnforcement>,
}

impl AgentTransitionJournal {
    #[must_use]
    pub fn fresh(installation_id: impl Into<String>, current_release: Option<String>, schema_revision: u64) -> Self {
        Self {
            installation_id: installation_id.into(),
            fencing_generation: 0,
            last_applied_sequence: 0,
            current_release,
            current_edition: None,
            current_schema_revision: schema_revision,
            transitions: BTreeMap::new(),
            pending_reports: Vec::new(),
            lifecycle_commands: None,
            command_enforcement: None,
        }
    }

    pub fn load_or_fresh(
        path: &Path,
        installation_id: &str,
        initial_release: Option<String>,
        initial_schema_revision: u64,
    ) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::fresh(installation_id, initial_release, initial_schema_revision));
        }
        let raw = fs::read_to_string(path)
            .map_err(|e| format!("failed to read transition journal {}: {e}", path.display()))?;
        let journal: Self = serde_json::from_str(&raw)
            .map_err(|e| format!("failed to parse transition journal {}: {e}", path.display()))?;
        if journal.installation_id != installation_id {
            return Err(format!(
                "transition journal installation_id '{}' does not match '{}'",
                journal.installation_id, installation_id
            ));
        }
        Ok(journal)
    }

    /// Crash-safe 0600 replace with file + directory fsync.
    pub fn save_atomic(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("failed to serialize transition journal: {e}"))?;
        write_private_atomic(path, json.as_bytes())
            .map_err(|e| format!("failed to persist transition journal: {e}"))
    }

    /// Drops the oldest terminal transitions beyond `keep`, never touching in-flight records
    /// or plans that still have undelivered reports.
    pub fn prune_terminal_transitions(&mut self, keep: usize) -> usize {
        let mut terminal: Vec<(u64, String, String)> = self
            .transitions
            .values()
            .filter(|r| r.phase.is_terminal())
            .filter(|r| !self.pending_reports.iter().any(|p| p.plan_id == r.plan_id))
            .map(|r| (r.sequence, r.updated_at.clone(), r.plan_id.clone()))
            .collect();
        if terminal.len() <= keep {
            return 0;
        }
        terminal.sort();
        let excess = terminal.len() - keep;
        for (_, _, plan_id) in terminal.into_iter().take(excess) {
            self.transitions.remove(&plan_id);
        }
        excess
    }

    /// Returns the in-flight (possibly partially applied) transition for this exact plan.
    #[must_use]
    pub fn in_flight_transition(&self, plan_id: &str, exact_plan_digest: &str) -> Option<&TransitionRecord> {
        self.transitions
            .get(plan_id)
            .filter(|r| r.exact_plan_digest == exact_plan_digest && r.phase.is_in_flight())
    }

    /// Enqueues a report once (deduplicated by `report_key`).
    pub fn enqueue_report(&mut self, report: PendingReport) {
        if !self.pending_reports.iter().any(|p| p.report_key == report.report_key) {
            self.pending_reports.push(report);
        }
    }

    /// Latest successfully applied transition (source of "current images" for health probes).
    #[must_use]
    pub fn latest_applied(&self) -> Option<&TransitionRecord> {
        self.transitions
            .values()
            .filter(|r| r.phase == TransitionPhase::Applied)
            .max_by_key(|r| r.sequence)
    }

    #[must_use]
    pub fn is_plan_completed(&self, plan_id: &str, exact_plan_digest: &str) -> bool {
        self.transitions.get(plan_id).is_some_and(|rec| {
            rec.exact_plan_digest == exact_plan_digest && rec.phase == TransitionPhase::Applied
        })
    }

    #[must_use]
    pub fn stable_idempotency_key(installation_id: &str, plan_id: &str, exact_plan_digest: &str) -> String {
        let short = &exact_plan_digest[..exact_plan_digest.len().min(16)];
        format!("{installation_id}:{plan_id}:{short}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(plan: &str, seq: u64, phase: TransitionPhase) -> TransitionRecord {
        TransitionRecord {
            plan_id: plan.into(),
            plan_type: "upgrade".into(),
            sequence: seq,
            exact_plan_digest: "d".repeat(64),
            idempotency_key: format!("k-{plan}"),
            target_release_id: "r".into(),
            previous_images: BTreeMap::new(),
            target_images: BTreeMap::new(),
            target_edition: None,
            previous_stencil_env: BTreeMap::new(),
            target_stencil_env: BTreeMap::new(),
            phase,
            fencing_generation: seq,
            attempts: 1,
            updated_at: format!("2026-01-01T00:00:{seq:02}Z"),
            reason_code: "x".into(),
        }
    }

    #[test]
    fn prune_keeps_in_flight_and_pending_report_plans() {
        let mut j = AgentTransitionJournal::fresh("inst", None, 1);
        for i in 1..=6 {
            j.transitions.insert(format!("p{i}"), rec(&format!("p{i}"), i, TransitionPhase::Applied));
        }
        j.transitions.insert("p7".into(), rec("p7", 7, TransitionPhase::Applying));
        j.enqueue_report(PendingReport {
            report_key: "p1:2".into(), plan_id: "p1".into(), attempt: 2, outcome: "applied".into(),
            url_path: "/x".into(), body_json: "{}".into(), signature: "s".into(),
            enqueued_at: "t".into(), send_attempts: 0, last_error: None,
        });
        j.enqueue_report(PendingReport {
            report_key: "p1:2".into(), plan_id: "p1".into(), attempt: 2, outcome: "applied".into(),
            url_path: "/x".into(), body_json: "{}".into(), signature: "s".into(),
            enqueued_at: "t".into(), send_attempts: 0, last_error: None,
        });
        assert_eq!(j.pending_reports.len(), 1);
        let removed = j.prune_terminal_transitions(2);
        assert_eq!(removed, 3);
        assert!(j.transitions.contains_key("p1"), "pending report plan retained");
        assert!(j.transitions.contains_key("p5") && j.transitions.contains_key("p6"));
        assert!(j.transitions.contains_key("p7"), "in-flight never pruned");
        assert!(!j.transitions.contains_key("p2"));
        assert_eq!(j.latest_applied().map(|r| r.plan_id.as_str()), Some("p6"));
        assert!(j.in_flight_transition("p7", &"d".repeat(64)).is_some());
        assert!(j.in_flight_transition("p7", &"e".repeat(64)).is_none());
    }

    #[test]
    fn legacy_journal_without_outbox_still_loads() -> Result<(), String> {
        let raw = r#"{"installation_id":"i","fencing_generation":0,"last_applied_sequence":0,
            "current_release":null,"current_schema_revision":1}"#;
        let j: AgentTransitionJournal = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        assert!(j.pending_reports.is_empty());
        Ok(())
    }
}
