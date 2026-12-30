// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Hub lifecycle commands (suppression window, authority lowering, break-glass / kill switch)
//! consumed over the signed agent-pull channel `GET /v1/installations/{id}/commands/active`.
//!
//! Fail-safe contract:
//! - A response is honoured only when its schema, delivery, `installation_id`, trusted
//!   `hub_key_id`, Ed25519 signature (Hub key over
//!   `"fdai.hub.lifecycle-commands.v1\n" || canonical_json(payload without "signature")`) and
//!   freshness/monotonic `generated_at` all verify.
//! - A fetch or verification failure never means "no commands": the last verified set is kept
//!   (persisted in the journal) and every command in it stays in force until its own expiry.
//! - Enforcement: `engage_kill_switch` or a `suppression-window` blocks *new* plan applications;
//!   `authority-lowering` target mode/autonomy is recorded for visibility only; `break-glass`
//!   `bypass_scopes` are recorded only (maintenance/suppression bypass is evaluated Console-side
//!   and never widens what this agent does).

use crate::plan_verifier::{parse_rfc3339_to_unix, verify_ed25519_b64, LocalEffectBoundary, MAX_CLOCK_SKEW_SECS};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Domain-separation prefix the Hub signs the command bundle with.
pub const LIFECYCLE_COMMANDS_SIGNING_DOMAIN: &str = "fdai.hub.lifecycle-commands.v1\n";
pub const ACTIVE_COMMANDS_SCHEMA: &str = "fdai.lifecycle.active-commands.v1";
/// Env switch: `FDAI_AGENT_COMMAND_PULL=0|false|off|no` disables command pull (on by default).
pub const ENV_COMMAND_PULL: &str = "FDAI_AGENT_COMMAND_PULL";
/// A signed bundle older than this (plus clock skew) is treated as a replay and ignored.
pub const MAX_BUNDLE_AGE_SECS: u64 = 900;
const KNOWN_KINDS: [&str; 3] = ["suppression-window", "authority-lowering", "break-glass"];

#[must_use]
pub fn command_pull_enabled_from_env() -> bool {
    std::env::var(ENV_COMMAND_PULL).ok().is_none_or(|v| {
        !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off" | "no")
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveLifecycleCommand {
    pub command_id: String,
    pub kind: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub actor: String,
    pub starts_at: String,
    pub expires_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_action_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_autonomy: Option<String>,
    #[serde(default)]
    pub engage_kill_switch: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bypass_scopes: Vec<String>,
    #[serde(default)]
    pub reconciles_to_git_on_expiry: bool,
}

impl ActiveLifecycleCommand {
    /// In force at `now` (skew-tolerant on both edges; restrictive commands err on staying on).
    #[must_use]
    pub fn is_in_force(&self, now: u64, skew: u64) -> bool {
        let (Some(start), Some(exp)) = (parse_rfc3339_to_unix(&self.starts_at), parse_rfc3339_to_unix(&self.expires_at))
        else {
            return false;
        };
        exp > start && start <= now.saturating_add(skew) && now < exp.saturating_add(skew)
    }

    #[must_use]
    pub fn blocks_new_applications(&self) -> bool {
        self.engage_kill_switch || self.kind == "suppression-window"
    }
}

/// Last verified signed command bundle, persisted in the agent journal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedCommandSet {
    pub hub_key_id: String,
    pub generated_at: String,
    pub verified_at: String,
    #[serde(default)]
    pub commands: Vec<ActiveLifecycleCommand>,
}

/// Effective enforcement derived from the commands in force at a given instant.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandEnforcement {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub active_command_ids: Vec<String>,
    /// `suppressed_by_command:<command_id>` when new plan applications are blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_reason: Option<String>,
    /// Authority-lowering targets (recorded for visibility; no new execution semantics).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_autonomy: Option<String>,
    /// Break-glass bypass scopes (recorded only; bypass is a Console-side concern).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub break_glass_bypass_scopes: Vec<String>,
}

impl CommandEnforcement {
    #[must_use]
    pub fn from_set(set: Option<&VerifiedCommandSet>, now: u64, skew: u64) -> Self {
        let mut out = Self::default();
        let Some(set) = set else {
            return out;
        };
        let mut in_force: Vec<&ActiveLifecycleCommand> =
            set.commands.iter().filter(|c| c.is_in_force(now, skew)).collect();
        in_force.sort_by(|a, b| a.command_id.cmp(&b.command_id));
        for c in in_force {
            out.active_command_ids.push(c.command_id.clone());
            if out.block_reason.is_none() && c.blocks_new_applications() {
                out.block_reason = Some(format!("suppressed_by_command:{}", c.command_id));
            }
            if c.kind == "authority-lowering" {
                // Most restrictive wins: "shadow" < "hil".
                if c.target_mode.is_some() {
                    out.target_mode.clone_from(&c.target_mode);
                }
                if let Some(ref a) = c.target_autonomy {
                    if out.target_autonomy.as_deref() != Some("shadow") {
                        out.target_autonomy = Some(a.clone());
                    }
                }
            }
            if c.kind == "break-glass" {
                for s in &c.bypass_scopes {
                    if !out.break_glass_bypass_scopes.contains(s) {
                        out.break_glass_bypass_scopes.push(s.clone());
                    }
                }
            }
        }
        out
    }
}

/// Verifies a raw `commands/active` response body. `previous` (the persisted last-verified set)
/// enforces monotonic `generated_at` so a replayed older bundle cannot clear a kill switch.
pub fn verify_active_commands(
    body: &[u8],
    boundary: &LocalEffectBoundary,
    previous: Option<&VerifiedCommandSet>,
    now: u64,
    verified_at: String,
) -> Result<VerifiedCommandSet, String> {
    let doc: Value = serde_json::from_slice(body).map_err(|e| format!("commands_invalid_json: {e}"))?;
    let Value::Object(mut obj) = doc else {
        return Err(String::from("commands_not_object"));
    };
    let Some(Value::String(sig)) = obj.remove("signature") else {
        return Err(String::from("commands_signature_missing"));
    };
    let field = |k: &str| obj.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    if field("schema") != ACTIVE_COMMANDS_SCHEMA || field("delivery") != "agent-pull" {
        return Err(String::from("commands_schema_unsupported"));
    }
    if field("installation_id") != boundary.installation_id {
        return Err(String::from("commands_installation_mismatch"));
    }
    let hub_key_id = field("hub_key_id");
    let Some(pk) = boundary.trusted_key_for(&hub_key_id) else {
        return Err(format!("commands_hub_key_untrusted: {hub_key_id}"));
    };
    let mut msg = LIFECYCLE_COMMANDS_SIGNING_DOMAIN.as_bytes().to_vec();
    msg.extend_from_slice(&fdai_contracts::digest::canonical_json_bytes(&Value::Object(obj.clone())));
    if !verify_ed25519_b64(pk, &msg, &sig) {
        return Err(String::from("commands_signature_invalid"));
    }
    let generated_at = field("generated_at");
    let Some(gen_u) = parse_rfc3339_to_unix(&generated_at) else {
        return Err(String::from("commands_generated_at_invalid"));
    };
    let skew = boundary.clock_skew_secs.min(MAX_CLOCK_SKEW_SECS);
    if gen_u > now.saturating_add(skew) {
        return Err(String::from("commands_generated_at_in_future"));
    }
    if gen_u.saturating_add(MAX_BUNDLE_AGE_SECS + skew) < now {
        return Err(String::from("commands_bundle_stale"));
    }
    if let Some(prev_u) = previous.and_then(|p| parse_rfc3339_to_unix(&p.generated_at)) {
        if gen_u < prev_u {
            return Err(String::from("commands_bundle_replayed"));
        }
    }
    let Some(Value::Array(items)) = obj.remove("commands") else {
        return Err(String::from("commands_list_missing"));
    };
    let mut commands = Vec::with_capacity(items.len());
    for item in items {
        let cmd: ActiveLifecycleCommand =
            serde_json::from_value(item).map_err(|e| format!("commands_entry_invalid: {e}"))?;
        if !KNOWN_KINDS.contains(&cmd.kind.as_str()) {
            eprintln!("[fdai-agent] ignoring lifecycle command {} of unknown kind '{}'", cmd.command_id, cmd.kind);
            continue;
        }
        if cmd.is_in_force(now, skew) {
            commands.push(cmd);
        }
    }
    Ok(VerifiedCommandSet { hub_key_id, generated_at, verified_at, commands })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(id: &str, kind: &str, start: &str, end: &str) -> ActiveLifecycleCommand {
        ActiveLifecycleCommand {
            command_id: id.into(),
            kind: kind.into(),
            scope: "installation".into(),
            reason: "r".into(),
            actor: "op".into(),
            starts_at: start.into(),
            expires_at: end.into(),
            target_action_type: None,
            target_mode: None,
            target_autonomy: None,
            engage_kill_switch: false,
            bypass_scopes: Vec::new(),
            reconciles_to_git_on_expiry: true,
        }
    }

    #[test]
    fn enforcement_derivation_respects_expiry_and_kinds() {
        let now = parse_rfc3339_to_unix("2030-01-01T00:00:00Z").unwrap_or(0);
        let mut lower = cmd("c-lower", "authority-lowering", "2029-12-31T00:00:00Z", "2030-01-02T00:00:00Z");
        lower.target_mode = Some("shadow".into());
        lower.target_autonomy = Some("hil".into());
        let mut bg = cmd("c-bg", "break-glass", "2029-12-31T00:00:00Z", "2030-01-02T00:00:00Z");
        bg.bypass_scopes = vec!["maintenance-window".into()];
        let expired = cmd("c-old", "suppression-window", "2029-12-30T00:00:00Z", "2029-12-31T00:00:00Z");
        let set = VerifiedCommandSet {
            hub_key_id: "k".into(),
            generated_at: "2030-01-01T00:00:00Z".into(),
            verified_at: "2030-01-01T00:00:00Z".into(),
            commands: vec![lower.clone(), bg, expired],
        };
        let e = CommandEnforcement::from_set(Some(&set), now, 120);
        assert_eq!(e.active_command_ids, vec!["c-bg", "c-lower"]);
        assert_eq!(e.block_reason, None, "expired suppression and lowering without kill switch do not block");
        assert_eq!(e.target_mode.as_deref(), Some("shadow"));
        assert_eq!(e.target_autonomy.as_deref(), Some("hil"));
        assert_eq!(e.break_glass_bypass_scopes, vec!["maintenance-window"]);

        lower.engage_kill_switch = true;
        let set2 = VerifiedCommandSet { commands: vec![lower], ..set };
        let e2 = CommandEnforcement::from_set(Some(&set2), now, 120);
        assert_eq!(e2.block_reason.as_deref(), Some("suppressed_by_command:c-lower"));
        assert_eq!(CommandEnforcement::from_set(Some(&set2), now + 2 * 86_400, 120).block_reason, None);
        assert_eq!(CommandEnforcement::from_set(None, now, 120), CommandEnforcement::default());
    }
}
