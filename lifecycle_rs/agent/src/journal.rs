//! Persistent atomic idempotency and fencing journal for Lifecycle Agent transitions.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransitionRecord {
    pub plan_id: String,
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

    pub fn save_atomic(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create journal dir {}: {e}", parent.display()))?;
            }
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("failed to serialize transition journal: {e}"))?;
        let tmp_path = path.with_extension(format!("tmp.{}", std::process::id()));
        fs::write(&tmp_path, json.as_bytes())
            .map_err(|e| format!("failed to write temp journal {}: {e}", tmp_path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
        }
        fs::rename(&tmp_path, path)
            .map_err(|e| format!("failed to atomically replace journal {}: {e}", path.display()))?;
        Ok(())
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
