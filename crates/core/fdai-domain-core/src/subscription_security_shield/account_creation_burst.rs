// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Unified Azure GPU SKU Classifier, Entra Operation Normalizer, and
//! Stateful Sliding-Window High-Frequency Account Creation Burst Detector.
//!
//! Pure-Rust, zero-I/O, deterministic (`execution_authority = false`).
//! Detects mass account/identity creation and privilege/credential spray bursts across
//! 5-minute, 15-minute, and 60-minute sliding windows for both single-actor and
//! distributed multi-actor attacks, persisting state across polls via serde checkpoints.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use serde::{Deserialize, Serialize};

use super::entra_app_changes::is_app_role_for_people;
use super::m365_audit_detector::M365AuditRecord;

pub const BURST_WINDOW_5M_MS: i64 = 300_000;
pub const BURST_WINDOW_15M_MS: i64 = 900_000;
pub const BURST_WINDOW_60M_MS: i64 = 3_600_000;
pub const MAX_TRACKED_ACCOUNT_CREATION_EVENTS: usize = 8_192;

/// Normalizes Microsoft Entra / Graph operation names so Unicode en-dash (`–` U+2013),
/// em-dash (`—` U+2014), and minus (`−` U+2212) match canonical ASCII `-` patterns.
#[must_use]
pub fn normalize_entra_operation_name(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|c| match c {
            '\u{2013}' | '\u{2014}' | '\u{2212}' | '\u{2010}' | '\u{2011}' => '-',
            other => other.to_ascii_lowercase(),
        })
        .collect::<String>()
        .trim_end_matches('.')
        .to_string()
}

/// Canonical single-source-of-truth Azure GPU SKU / workload classifier.
/// Covers NC/NCC/ND/NV/NG/NP families, H100/H200/B200/GB200/A100/A10/L4/L40/L40S/T4/V100/V710,
/// AMD MI250/MI300/MI325, Container Apps GPU profiles (`Consumption-GPU-*`, `Dedicated-GPU-*`,
/// `NC8as-T4`, `NC24-A100`), and Kubernetes GPU device requests (`nvidia.com/gpu`, `amd.com/gpu`)
/// without false-positiving on plain CPU Azure ML computes (e.g. `Standard_DS3_v2`).
#[must_use]
pub fn is_azure_gpu_sku_or_workload(
    resource_type: &str,
    sku_or_size: &str,
    extra_text: &str,
) -> bool {
    let rtype = resource_type.trim().to_ascii_lowercase();
    let sku = sku_or_size.trim().to_ascii_lowercase();
    let extra = extra_text.trim().to_ascii_lowercase();

    let matches_gpu_token = |s: &str| -> bool {
        if s.is_empty() {
            return false;
        }
        s.contains("standard_nc")
            || s.contains("standard_nd")
            || s.contains("standard_nv")
            || s.contains("standard_ng")
            || s.contains("standard_np")
            || s.contains("nc8as-t4")
            || s.contains("nc24-a100")
            || s.contains("nc48-a100")
            || s.contains("nc96-a100")
            || s.contains("consumption-gpu")
            || s.contains("dedicated-gpu")
            || s.contains("nvidia.com/gpu")
            || s.contains("amd.com/gpu")
            || s.contains("gb200")
            || s.contains("b200")
            || s.contains("h200")
            || s.contains("h100")
            || s.contains("a100")
            || s.contains("a10g")
            || s.contains("a10_v5")
            || s.contains("a10-v5")
            || s.contains("l40s")
            || s.contains("l40_")
            || s.contains("l40-")
            || s.contains("_l4_")
            || s.contains("-l4-")
            || s.contains("_t4_")
            || s.contains("-t4")
            || s.contains("v100")
            || s.contains("v710")
            || s.contains("v620")
            || s.contains("mi250")
            || s.contains("mi300")
            || s.contains("mi325")
            || s.contains("standardnd")
            || s.contains("standardnc")
            || s.contains("standardnv")
            || s.contains("standardng")
            || s.contains("gpu-pool")
            || s.contains("gpupool")
    };

    if matches_gpu_token(&sku) || matches_gpu_token(&extra) {
        return true;
    }

    // Only flag ML compute when no explicit non-GPU CPU SKU is visible and GPU indicators exist
    if rtype.contains("machinelearningservices/workspaces/computes")
        && (extra.contains("gpu") || sku.contains("gpu"))
    {
        return true;
    }
    false
}

/// Identifies ultra-high-cost AI/HPC GPU SKUs where even 1–2 unauthorized instances represent
/// severe cryptojacking / denial-of-wallet / LLMjacking risk.
#[must_use]
pub fn is_ultra_high_cost_gpu_sku(sku_or_size: &str, extra_text: &str) -> bool {
    let combined = format!(
        "{} {}",
        sku_or_size.trim().to_ascii_lowercase(),
        extra_text.trim().to_ascii_lowercase()
    );
    combined.contains("h100")
        || combined.contains("h200")
        || combined.contains("b200")
        || combined.contains("gb200")
        || combined.contains("a100")
        || combined.contains("mi300")
        || combined.contains("mi325")
        || combined.contains("standard_nd96")
        || combined.contains("standard_nc96")
        || combined.contains("standard_ncc")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AccountCreationKind {
    User,
    GuestInvite,
    Application,
    ServicePrincipal,
    GroupMemberAdd,
    RoleAssignment,
    CredentialInjection,
}

impl AccountCreationKind {
    #[must_use]
    pub const fn as_slug(self) -> &'static str {
        match self {
            Self::User => "user_create",
            Self::GuestInvite => "guest_invite",
            Self::Application => "app_create",
            Self::ServicePrincipal => "sp_create",
            Self::GroupMemberAdd => "group_member_add",
            Self::RoleAssignment => "role_assignment",
            Self::CredentialInjection => "credential_injection",
        }
    }

    #[must_use]
    pub const fn label_en(self) -> &'static str {
        match self {
            Self::User => "Entra user creation",
            Self::GuestInvite => "B2B external guest invitation",
            Self::Application => "Entra application registration",
            Self::ServicePrincipal => "Service Principal creation",
            Self::GroupMemberAdd => "Entra group membership addition",
            Self::RoleAssignment => "Privileged RBAC / directory role assignment",
            Self::CredentialInjection => "Application / SP credential injection",
        }
    }

    /// `(5m_actor_threshold, 15m_actor_threshold, 60m_actor_threshold, 15m_tenant_threshold)`
    #[must_use]
    pub const fn thresholds(self) -> (usize, usize, usize, usize) {
        match self {
            Self::User => (5, 10, 20, 15),
            Self::GuestInvite => (5, 10, 20, 15),
            Self::Application => (4, 8, 15, 12),
            Self::ServicePrincipal => (4, 8, 15, 12),
            Self::GroupMemberAdd => (6, 12, 25, 20),
            Self::RoleAssignment => (3, 6, 12, 10),
            Self::CredentialInjection => (3, 6, 10, 8),
        }
    }
}

/// Classifies an Entra Directory Audit / M365 Audit / ARM Activity operation into a high-frequency
/// account-creation or privilege-provisioning burst bucket.
#[must_use]
pub fn classify_account_creation_operation(operation: &str) -> Option<AccountCreationKind> {
    let op = normalize_entra_operation_name(operation);
    if op.is_empty() {
        return None;
    }
    if op == "add user" || op == "create user" || op.starts_with("add user ") {
        return Some(AccountCreationKind::User);
    }
    if op.contains("invite external user")
        || op.contains("redeem external user invite")
        || op.contains("add guest user")
    {
        return Some(AccountCreationKind::GuestInvite);
    }
    if op == "add application" || op == "create application" {
        return Some(AccountCreationKind::Application);
    }
    if op == "add service principal" || op == "create service principal" {
        return Some(AccountCreationKind::ServicePrincipal);
    }
    if op.contains("add member to group") || op.contains("add owner to group") {
        return Some(AccountCreationKind::GroupMemberAdd);
    }
    if op.contains("add member to role")
        || op.contains("add scoped member to role")
        || op.contains("add eligible member to role")
        || (op.contains("add app role assignment") && !is_app_role_for_people(&op))
        || op.contains("microsoft.authorization/roleassignments/write")
    {
        return Some(AccountCreationKind::RoleAssignment);
    }
    if op.contains("certificates and secrets management")
        || op.contains("add service principal credentials")
        || op.contains("add application credentials")
        || op.contains("add service principal password")
        || op.contains("add key credential")
        || op.contains("add federated identity credential")
        || op.contains("add owner to application")
        || op.contains("add owner to service principal")
    {
        return Some(AccountCreationKind::CredentialInjection);
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountCreationEvent {
    pub event_id: String,
    pub timestamp_ms: i64,
    pub actor_id: String,
    pub target_id: String,
    pub operation: String,
    pub kind: AccountCreationKind,
    #[serde(default)]
    pub scope_id: String,
}

/// Stateful 60-minute sliding-window tracker that persists across control-plane polls and restarts.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AccountCreationBurstTracker {
    #[serde(default)]
    events: VecDeque<AccountCreationEvent>,
    #[serde(default)]
    seen_ids: BTreeSet<String>,
}

impl AccountCreationBurstTracker {
    pub fn ingest(&mut self, incoming: &[AccountCreationEvent], now_ms: i64) {
        let max_ts = incoming
            .iter()
            .map(|e| e.timestamp_ms)
            .fold(now_ms, i64::max);
        let cutoff = max_ts.saturating_sub(BURST_WINDOW_60M_MS);

        while let Some(front) = self.events.front() {
            if front.timestamp_ms < cutoff {
                if let Some(old) = self.events.pop_front() {
                    self.seen_ids.remove(&old.event_id);
                }
            } else {
                break;
            }
        }

        for ev in incoming {
            if ev.timestamp_ms > 0 && ev.timestamp_ms < cutoff {
                continue;
            }
            let dedup_id = if ev.event_id.trim().is_empty() {
                format!(
                    "{}:{}:{}:{}",
                    ev.kind.as_slug(),
                    ev.actor_id.to_ascii_lowercase(),
                    ev.target_id.to_ascii_lowercase(),
                    ev.timestamp_ms
                )
            } else {
                ev.event_id.trim().to_string()
            };
            if !self.seen_ids.insert(dedup_id.clone()) {
                continue;
            }
            if self.events.len() >= MAX_TRACKED_ACCOUNT_CREATION_EVENTS {
                if let Some(old) = self.events.pop_front() {
                    self.seen_ids.remove(&old.event_id);
                }
            }
            let mut normalized = ev.clone();
            normalized.event_id = dedup_id;
            if normalized.timestamp_ms <= 0 {
                normalized.timestamp_ms = now_ms;
            }
            if normalized.actor_id.trim().is_empty() {
                normalized.actor_id = String::from("unknown-entra-actor");
            }
            self.events.push_back(normalized);
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.events.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Evaluates per-actor (5m, 15m, 60m) and tenant-wide distributed (15m) bursts.
    #[must_use]
    pub fn evaluate_bursts(&self, default_ts_ms: i64) -> Vec<SecurityActivitySignal> {
        let mut signals = Vec::new();
        let mut by_actor_kind: BTreeMap<(String, AccountCreationKind), Vec<&AccountCreationEvent>> =
            BTreeMap::new();
        let mut by_kind: BTreeMap<AccountCreationKind, Vec<&AccountCreationEvent>> =
            BTreeMap::new();

        for ev in &self.events {
            by_actor_kind
                .entry((ev.actor_id.to_ascii_lowercase(), ev.kind))
                .or_default()
                .push(ev);
            by_kind.entry(ev.kind).or_default().push(ev);
        }

        // 1. Per-actor sliding-window bursts (5m / 15m / 60m)
        for ((actor, kind), mut rows) in by_actor_kind {
            rows.sort_by_key(|r| r.timestamp_ms);
            let (t5, t15, t60, _) = kind.thresholds();
            let windows: [(&str, i64, usize, u32); 3] = [
                ("5m", BURST_WINDOW_5M_MS, t5, 920),
                ("15m", BURST_WINDOW_15M_MS, t15, 860),
                ("60m", BURST_WINDOW_60M_MS, t60, 780),
            ];
            for (win_label, win_ms, threshold, base_score) in windows {
                if let Some((count, distinct_targets, first_ts, last_ts)) =
                    max_sliding_window_count(&rows, win_ms)
                {
                    if count >= threshold {
                        let ts = if last_ts > 0 { last_ts } else { default_ts_ms };
                        let bucket = ts / win_ms.max(1);
                        let score = if count >= threshold.saturating_mul(2) {
                            965
                        } else {
                            base_score
                        };
                        let signal_kind = match kind {
                            AccountCreationKind::RoleAssignment
                            | AccountCreationKind::CredentialInjection => {
                                ActivitySignalKind::RbacEscalation
                            }
                            _ => ActivitySignalKind::OffHoursMassProvisioningBurst,
                        };
                        signals.push(SecurityActivitySignal {
                            signal_id: format!(
                                "entra-account-burst-{}-{}-{win_label}-{bucket}",
                                kind.as_slug(),
                                sanitize_id_part(&actor)
                            ),
                            event_time_ms: ts,
                            actor_id: actor.clone(),
                            target_node_id: format!("entra:identity-burst:{}", kind.as_slug()),
                            kind: signal_kind,
                            anomaly_score_x100: score,
                            detail: format!(
                                "HIGH-FREQUENCY ACCOUNT ATTACK ({win_label}): {} burst by `{actor}` — {count} events ({distinct_targets} distinct targets, span={}s, threshold={threshold})",
                                kind.label_en(),
                                (last_ts.saturating_sub(first_ts)) / 1_000
                            ),
                        });
                        // Emit the tightest (most severe) matching window per (actor, kind)
                        break;
                    }
                }
            }
        }

        // 2. Distributed multi-actor tenant-wide bursts (15m window, >=2 distinct actors)
        for (kind, mut rows) in by_kind {
            rows.sort_by_key(|r| r.timestamp_ms);
            let (_, _, _, tenant_t15) = kind.thresholds();
            if let Some((count, distinct_actors, distinct_targets, last_ts)) =
                max_distributed_window_count(&rows, BURST_WINDOW_15M_MS)
            {
                if count >= tenant_t15 && distinct_actors >= 2 {
                    let ts = if last_ts > 0 { last_ts } else { default_ts_ms };
                    let bucket = ts / BURST_WINDOW_15M_MS;
                    signals.push(SecurityActivitySignal {
                        signal_id: format!(
                            "entra-distributed-account-burst-{}-{bucket}",
                            kind.as_slug()
                        ),
                        event_time_ms: ts,
                        actor_id: format!("distributed:{distinct_actors}-actors"),
                        target_node_id: format!("entra:tenant-burst:{}", kind.as_slug()),
                        kind: ActivitySignalKind::OffHoursMassProvisioningBurst,
                        anomaly_score_x100: 955,
                        detail: format!(
                            "DISTRIBUTED HIGH-FREQUENCY ACCOUNT ATTACK (15m): {} across {distinct_actors} distinct actors — {count} events ({distinct_targets} distinct targets, threshold={tenant_t15})",
                            kind.label_en()
                        ),
                    });
                }
            }
        }

        signals.sort_by(|a, b| {
            b.anomaly_score_x100
                .cmp(&a.anomaly_score_x100)
                .then_with(|| b.event_time_ms.cmp(&a.event_time_ms))
                .then_with(|| a.signal_id.cmp(&b.signal_id))
        });
        signals
    }
}

fn sanitize_id_part(raw: &str) -> String {
    let out: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(48)
        .collect();
    if out.is_empty() {
        String::from("actor")
    } else {
        out
    }
}

fn max_sliding_window_count(
    sorted_rows: &[&AccountCreationEvent],
    window_ms: i64,
) -> Option<(usize, usize, i64, i64)> {
    if sorted_rows.is_empty() {
        return None;
    }
    let mut left = 0_usize;
    let mut best: Option<(usize, usize, i64, i64)> = None;
    for right in 0..sorted_rows.len() {
        while sorted_rows[right]
            .timestamp_ms
            .saturating_sub(sorted_rows[left].timestamp_ms)
            > window_ms
        {
            left += 1;
        }
        let count = right - left + 1;
        let is_better = best.is_none_or(|(best_cnt, _, _, _)| count > best_cnt);
        if is_better {
            let distinct_targets: BTreeSet<&str> = sorted_rows[left..=right]
                .iter()
                .map(|r| r.target_id.as_str())
                .filter(|s| !s.is_empty())
                .collect();
            best = Some((
                count,
                distinct_targets.len().max(1),
                sorted_rows[left].timestamp_ms,
                sorted_rows[right].timestamp_ms,
            ));
        }
    }
    best
}

fn max_distributed_window_count(
    sorted_rows: &[&AccountCreationEvent],
    window_ms: i64,
) -> Option<(usize, usize, usize, i64)> {
    if sorted_rows.is_empty() {
        return None;
    }
    let mut left = 0_usize;
    let mut best: Option<(usize, usize, usize, i64)> = None;
    for right in 0..sorted_rows.len() {
        while sorted_rows[right]
            .timestamp_ms
            .saturating_sub(sorted_rows[left].timestamp_ms)
            > window_ms
        {
            left += 1;
        }
        let count = right - left + 1;
        let is_better = best.is_none_or(|(best_cnt, _, _, _)| count > best_cnt);
        if is_better {
            let actors: BTreeSet<String> = sorted_rows[left..=right]
                .iter()
                .map(|r| r.actor_id.to_ascii_lowercase())
                .collect();
            let targets: BTreeSet<&str> = sorted_rows[left..=right]
                .iter()
                .map(|r| r.target_id.as_str())
                .filter(|s| !s.is_empty())
                .collect();
            best = Some((
                count,
                actors.len(),
                targets.len().max(1),
                sorted_rows[right].timestamp_ms,
            ));
        }
    }
    best
}

/// Stateless batch convenience helper for evaluating high-frequency account creation bursts.
#[must_use]
pub fn evaluate_account_creation_bursts(
    events: &[AccountCreationEvent],
    default_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let mut tracker = AccountCreationBurstTracker::default();
    tracker.ingest(events, default_ts_ms);
    tracker.evaluate_bursts(default_ts_ms)
}

/// Extracts `AccountCreationEvent` items from parsed Entra Directory Audit / M365 UAL records.
#[must_use]
pub fn extract_account_creation_events_from_m365_audits(
    records: &[M365AuditRecord],
    default_ts_ms: i64,
) -> Vec<AccountCreationEvent> {
    let mut out = Vec::new();
    for (idx, rec) in records.iter().enumerate() {
        let Some(kind) = classify_account_creation_operation(&rec.operation) else {
            continue;
        };
        if rec.adds_no_key() {
            continue;
        }
        let ts = if rec.timestamp_ms > 0 {
            rec.timestamp_ms
        } else {
            default_ts_ms
        };
        let actor = if !rec.actor.trim().is_empty() {
            rec.actor.trim().to_string()
        } else if !rec.client_ip.trim().is_empty() {
            rec.client_ip.trim().to_string()
        } else {
            String::from("unknown-entra-actor")
        };
        let target = if !rec.target_hint.trim().is_empty() {
            rec.target_hint.trim().to_string()
        } else if !rec.target_app_id.trim().is_empty() {
            rec.target_app_id.trim().to_string()
        } else {
            format!("target-{idx}")
        };
        out.push(AccountCreationEvent {
            event_id: format!("m365-acct-{idx}-{ts}-{}", kind.as_slug()),
            timestamp_ms: ts,
            actor_id: actor,
            target_id: target,
            operation: rec.operation.clone(),
            kind,
            scope_id: String::from("entra:tenant"),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_gpu_sku_classifier_covers_all_modern_families_without_cpu_fp() {
        for gpu in [
            "Standard_NC24ads_A100_v4",
            "Standard_ND96isr_H100_v5",
            "Standard_ND96isr_H200_v5",
            "Standard_ND128isr_GB200_v6",
            "Standard_NV36ads_A10_v5",
            "Standard_NV36ads_V710_v5",
            "Standard_NG32ads_V620_v1",
            "Standard_NCC40ads_H100_v5",
            "Standard_NP10s",
            "Standard_ND96isr_MI300X_v5",
            "Consumption-GPU-NC8as-T4",
            "Dedicated-GPU-NC24-A100",
            "NC8as-T4",
            "NC24-A100",
        ] {
            assert!(
                is_azure_gpu_sku_or_workload("microsoft.compute/virtualmachines", gpu, ""),
                "expected GPU match for {gpu}"
            );
        }
        assert!(!is_azure_gpu_sku_or_workload(
            "microsoft.machinelearningservices/workspaces/computes",
            "Standard_DS3_v2",
            "cpu-cluster"
        ));
        assert!(is_azure_gpu_sku_or_workload(
            "microsoft.containerservice/managedclusters",
            "",
            "agentPoolProfiles vmSize Standard_NC48ads_A100_v4"
        ));
    }

    #[test]
    fn detects_single_actor_and_distributed_mass_account_creation_and_persists_across_polls() {
        let t0 = 1_770_000_000_000_i64;
        // 1. Single-actor 5m burst: 6 Add user events (threshold = 5)
        let mut tracker = AccountCreationBurstTracker::default();
        let wave1: Vec<AccountCreationEvent> = (0..3)
            .map(|i| AccountCreationEvent {
                event_id: format!("ev-u-{i}"),
                timestamp_ms: t0 + i * 20_000,
                actor_id: String::from("compromised-admin@example.invalid"),
                target_id: format!("rogue{i}@example.invalid"),
                operation: String::from("Add user"),
                kind: AccountCreationKind::User,
                scope_id: String::from("entra:tenant"),
            })
            .collect();
        tracker.ingest(&wave1, t0 + 60_000);
        assert!(
            tracker.evaluate_bursts(t0 + 60_000).is_empty(),
            "3 users must not fire 5m burst"
        );

        // Second poll wave arrives 90s later -> crosses 5m threshold across checkpoint roundtrip
        let json = match serde_json::to_string(&tracker) {
            Ok(s) => s,
            Err(e) => panic!("serialize tracker failed: {e}"),
        };
        let mut restored: AccountCreationBurstTracker = match serde_json::from_str(&json) {
            Ok(v) => v,
            Err(e) => panic!("deserialize tracker failed: {e}"),
        };
        let wave2: Vec<AccountCreationEvent> = (3..6)
            .map(|i| AccountCreationEvent {
                event_id: format!("ev-u-{i}"),
                timestamp_ms: t0 + i * 20_000,
                actor_id: String::from("compromised-admin@example.invalid"),
                target_id: format!("rogue{i}@example.invalid"),
                operation: String::from("Add user"),
                kind: AccountCreationKind::User,
                scope_id: String::from("entra:tenant"),
            })
            .collect();
        restored.ingest(&wave2, t0 + 140_000);
        let sigs = restored.evaluate_bursts(t0 + 140_000);
        assert!(
            sigs.iter()
                .any(|s| s.signal_id.starts_with("entra-account-burst-user_create-")
                    && s.anomaly_score_x100 >= 900),
            "expected critical 5m Add user burst across poll boundary, got: {sigs:?}"
        );

        // 2. Unicode en-dash credential injection burst (3 in 5m)
        let cred_events: Vec<AccountCreationEvent> = (0..3)
            .map(|i| {
                let op = "Update application \u{2013} Certificates and secrets management";
                let Some(kind) = classify_account_creation_operation(op) else {
                    panic!("failed to classify en-dash cred op");
                };
                AccountCreationEvent {
                    event_id: format!("ev-c-{i}"),
                    timestamp_ms: t0 + i * 10_000,
                    actor_id: String::from("attacker@example.invalid"),
                    target_id: format!("app-{i}"),
                    operation: String::from(op),
                    kind,
                    scope_id: String::from("entra:tenant"),
                }
            })
            .collect();
        let cred_sigs = evaluate_account_creation_bursts(&cred_events, t0 + 40_000);
        assert!(
            cred_sigs
                .iter()
                .any(|s| s.kind == ActivitySignalKind::RbacEscalation),
            "expected en-dash credential spray burst alert, got: {cred_sigs:?}"
        );

        // 3. Distributed multi-actor guest invite flood (4 actors x 4 invites = 16 >= 15 in 15m)
        let mut dist = Vec::new();
        for a in 0..4 {
            for j in 0..4 {
                dist.push(AccountCreationEvent {
                    event_id: format!("dist-{a}-{j}"),
                    timestamp_ms: t0 + (a * 4 + j) * 15_000,
                    actor_id: format!("bot{a}@example.invalid"),
                    target_id: format!("guest-{a}-{j}@attacker.invalid"),
                    operation: String::from("Invite external user"),
                    kind: AccountCreationKind::GuestInvite,
                    scope_id: String::from("entra:tenant"),
                });
            }
        }
        let dist_sigs = evaluate_account_creation_bursts(&dist, t0 + 300_000);
        assert!(
            dist_sigs
                .iter()
                .any(|s| s.signal_id.starts_with("entra-distributed-account-burst-guest_invite-")),
            "expected distributed guest invite burst alert, got: {dist_sigs:?}"
        );
    }
}
