// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP Submodule for Extended M365 / Entra Directory Audit Rules (B1..B4, E3..E7) & SP Audit Lifecycle.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::ActivitySignalKind;

use super::super::entra_app_changes::is_app_role_for_people;
use super::super::m365_audit_detector::{is_suspicious_temp_secret_name, M365AuditRecord};
use super::sp_secret_and_advanced::SpSecretTrackingEntry;

const OWNER_TO_CRED_WINDOW_MS: i64 = 24 * 3_600 * 1_000;

/// Structured audit event returned by `M365ExtendedAuditState` for forensic/signal emission.
#[derive(Clone, Debug)]
pub(super) struct M365ExtendedEvent {
    pub category: &'static str,
    pub sig_prefix: &'static str,
    pub severity: &'static str,
    pub score_x100: u32,
    pub kind: ActivitySignalKind,
    pub timestamp_ms: i64,
    pub target: String,
    pub detail: String,
}

#[must_use]
pub(super) fn is_fic_operation(op_low: &str, mods_low: &str) -> bool {
    op_low.contains("federated identity credential")
        || mods_low.contains("federatedidentitycredential")
}

#[must_use]
pub(super) fn is_credential_remove_op(rec: &M365AuditRecord, op_low: &str) -> bool {
    rec.is_secret_removal
        || op_low.contains("remove service principal credentials")
        || op_low.contains("remove application credentials")
}

#[must_use]
pub(super) fn is_credential_add_op(op_low: &str, mods_low: &str) -> bool {
    ((op_low.contains("update application") || op_low.contains("update service principal"))
        && (op_low.contains("certificate") || op_low.contains("secret")))
        || op_low.contains("add service principal credentials")
        || (op_low.contains("add app role assignment") && !is_app_role_for_people(op_low))
        || (is_fic_operation(op_low, mods_low)
            && !op_low.contains("remove")
            && !op_low.contains("delete"))
}

#[must_use]
pub(super) fn resolve_sp_target_key(rec: &M365AuditRecord) -> String {
    if !rec.target_app_id.trim().is_empty() {
        rec.target_app_id.trim().to_ascii_lowercase()
    } else {
        rec.target_hint.trim().to_ascii_lowercase()
    }
}

/// Bounded-memory state tracking SP audit secret lifecycle & order-invariant 24h Owner -> Cred chains.
#[derive(Clone, Debug, Default)]
pub(super) struct M365ExtendedAuditState {
    sp_secret_audit: BTreeMap<String, SpSecretTrackingEntry>,
    app_owner_adds: BTreeMap<String, Vec<(i64, String)>>,
    app_cred_adds: BTreeMap<String, Vec<(i64, String)>>,
}

impl M365ExtendedAuditState {
    pub(super) fn record_credential_add(
        &mut self,
        rec: &M365AuditRecord,
        actor_key: &str,
        op_low: &str,
        mods_low: &str,
        in_window: bool,
        out: &mut Vec<M365ExtendedEvent>,
    ) -> bool {
        let sp_key = resolve_sp_target_key(rec);
        let is_fic = is_fic_operation(op_low, mods_low);
        let cred_kind = if is_fic {
            "federated"
        } else if op_low.contains("certificate") {
            "certificate"
        } else {
            "secret"
        };
        if !sp_key.is_empty() && self.sp_secret_audit.len() < 2_048 {
            let audit_k = format!("{sp_key}|{}", rec.secret_key_id.to_ascii_lowercase());
            let entry = self
                .sp_secret_audit
                .entry(audit_k)
                .or_insert_with(|| SpSecretTrackingEntry {
                    sp_id: sp_key.clone(),
                    sp_name: if rec.target_display_name.is_empty() {
                        rec.target_hint.clone()
                    } else {
                        rec.target_display_name.clone()
                    },
                    key_id: rec.secret_key_id.clone(),
                    credential_kind: cred_kind.to_string(),
                    ..SpSecretTrackingEntry::default()
                });
            if entry.added_by.is_empty() {
                entry.added_by = actor_key.to_string();
            }
            if entry.added_at_ms.is_none() {
                entry.added_at_ms = Some(rec.timestamp_ms);
            }
            if entry.secret_display_name.is_empty() && !rec.secret_display_name.is_empty() {
                entry.secret_display_name = rec.secret_display_name.clone();
            }
        }

        let mut is_temp_name = false;
        if in_window && is_suspicious_temp_secret_name(&rec.secret_display_name) {
            is_temp_name = true;
            out.push(M365ExtendedEvent {
                category: "suspicious_temp_secret_name",
                sig_prefix: "ual-temp-secret",
                severity: "critical",
                score_x100: 920,
                kind: ActivitySignalKind::StealthPersistenceMutated,
                timestamp_ms: rec.timestamp_ms,
                target: sp_key.clone(),
                detail: format!(
                    "Suspicious temporary/debug secret name `{}` added to app={sp_key}",
                    rec.secret_display_name
                ),
            });
        }

        if !sp_key.is_empty() {
            if self.app_cred_adds.len() < 2_048 {
                let list = self.app_cred_adds.entry(sp_key.clone()).or_default();
                if list.len() < 16 {
                    list.push((rec.timestamp_ms, actor_key.to_string()));
                }
            }
            let matched = self.app_owner_adds.get(&sp_key).and_then(|owners| {
                owners
                    .iter()
                    .find(|(o_ts, _)| {
                        rec.timestamp_ms >= *o_ts
                            && (rec.timestamp_ms - *o_ts) <= OWNER_TO_CRED_WINDOW_MS
                    })
                    .cloned()
            });
            if let Some((owner_ts, owner_actor)) = matched {
                if in_window {
                    self.mark_owner_to_cred(&sp_key);
                    out.push(M365ExtendedEvent {
                        category: "entra_owner_to_cred_chain",
                        sig_prefix: "ual-owner-to-cred",
                        severity: "critical",
                        score_x100: 970,
                        kind: ActivitySignalKind::RbacEscalation,
                        timestamp_ms: rec.timestamp_ms,
                        target: sp_key.clone(),
                        detail: format!(
                            "App/SP owner takeover chained to credential injection within {}s (app={sp_key}, owner_actor={owner_actor})",
                            (rec.timestamp_ms - owner_ts) / 1_000
                        ),
                    });
                }
            }
        }
        is_temp_name
    }

    pub(super) fn record_credential_removal(&mut self, rec: &M365AuditRecord) {
        let sp_key = resolve_sp_target_key(rec);
        if sp_key.is_empty() {
            return;
        }
        for entry in self.sp_secret_audit.values_mut() {
            if entry.sp_id == sp_key {
                entry.removed_at_ms = Some(rec.timestamp_ms);
            }
        }
    }

    pub(super) fn record_ephemeral_chain(
        &mut self,
        resolved_app: &str,
        rec: &M365AuditRecord,
        from_ms: i64,
        to_ms: i64,
        sec_name: &str,
        out: &mut Vec<M365ExtendedEvent>,
    ) {
        let sp_key = resolve_sp_target_key(rec);
        for entry in self.sp_secret_audit.values_mut() {
            if entry.sp_id.eq_ignore_ascii_case(resolved_app) || entry.sp_id == sp_key {
                entry.ephemeral_detected = true;
                entry.removed_at_ms = Some(to_ms);
            }
        }
        let life_secs = (to_ms - from_ms) / 1_000;
        out.push(M365ExtendedEvent {
            category: "ephemeral_app_secret_chain",
            sig_prefix: "ual-ephemeral-secret",
            severity: "critical",
            score_x100: 970,
            kind: ActivitySignalKind::StealthPersistenceMutated,
            timestamp_ms: to_ms,
            target: resolved_app.to_string(),
            detail: format!(
                "Ephemeral Entra app/SP secret added and deleted within {life_secs}s (app={resolved_app}, secret={sec_name})"
            ),
        });
    }

    pub(super) fn record_owner_add(
        &mut self,
        rec: &M365AuditRecord,
        actor_key: &str,
        out: &mut Vec<M365ExtendedEvent>,
    ) {
        let sp_key = resolve_sp_target_key(rec);
        if sp_key.is_empty() {
            return;
        }
        if self.app_owner_adds.len() < 2_048 {
            let list = self.app_owner_adds.entry(sp_key.clone()).or_default();
            if list.len() < 16 {
                list.push((rec.timestamp_ms, actor_key.to_string()));
            }
        }
        let matched = self.app_cred_adds.get(&sp_key).and_then(|creds| {
            creds
                .iter()
                .find(|(c_ts, _)| {
                    *c_ts >= rec.timestamp_ms
                        && (*c_ts - rec.timestamp_ms) <= OWNER_TO_CRED_WINDOW_MS
                })
                .cloned()
        });
        if let Some((cred_ts, cred_actor)) = matched {
            self.mark_owner_to_cred(&sp_key);
            out.push(M365ExtendedEvent {
                category: "entra_owner_to_cred_chain",
                sig_prefix: "ual-owner-to-cred",
                severity: "critical",
                score_x100: 970,
                kind: ActivitySignalKind::RbacEscalation,
                timestamp_ms: cred_ts,
                target: sp_key.clone(),
                detail: format!(
                    "App/SP owner takeover chained to credential injection within {}s (app={sp_key}, cred_actor={cred_actor})",
                    (cred_ts - rec.timestamp_ms) / 1_000
                ),
            });
        }
    }

    pub(super) fn collect_directory_and_sharing_events(
        rec: &M365AuditRecord,
        op_low: &str,
        mods_low: &str,
        out: &mut Vec<M365ExtendedEvent>,
    ) {
        let sp_key = resolve_sp_target_key(rec);
        if mods_low.contains("signinaudience") && mods_low.contains("azureadmultipleorgs") {
            out.push(M365ExtendedEvent {
                category: "entra_app_multitenant_backdoor",
                sig_prefix: "ual-multitenant",
                severity: "critical",
                score_x100: 950,
                kind: ActivitySignalKind::StealthPersistenceMutated,
                timestamp_ms: rec.timestamp_ms,
                target: sp_key.clone(),
                detail: format!(
                    "Entra app audience switched to AzureADMultipleOrgs op={} target={}",
                    rec.operation, rec.target_hint
                ),
            });
        }
        if mods_low.contains("replyurl") && !op_low.contains("delete") {
            out.push(M365ExtendedEvent {
                category: "entra_app_redirect_uri_hijack",
                sig_prefix: "ual-redirect-uri",
                severity: "high",
                score_x100: 910,
                kind: ActivitySignalKind::StealthPersistenceMutated,
                timestamp_ms: rec.timestamp_ms,
                target: sp_key,
                detail: format!(
                    "Entra app OAuth Redirect URI modified op={} target={}",
                    rec.operation, rec.target_hint
                ),
            });
        }
        if op_low.contains("named location") || mods_low.contains("namedlocation") {
            out.push(M365ExtendedEvent {
                category: "entra_ca_named_location_tampering",
                sig_prefix: "ual-named-loc",
                severity: "critical",
                score_x100: 940,
                kind: ActivitySignalKind::StealthPersistenceMutated,
                timestamp_ms: rec.timestamp_ms,
                target: rec.target_hint.clone(),
                detail: format!(
                    "Conditional Access Named Location modified op={} target={}",
                    rec.operation, rec.target_hint
                ),
            });
        }
        if op_low.contains("temporary access pass") || mods_low.contains("temporaryaccesspass") {
            out.push(M365ExtendedEvent {
                category: "entra_tap_backdoor",
                sig_prefix: "ual-tap",
                severity: "critical",
                score_x100: 920,
                kind: ActivitySignalKind::RbacEscalation,
                timestamp_ms: rec.timestamp_ms,
                target: rec.target_hint.clone(),
                detail: format!(
                    "Temporary Access Pass (TAP) issued/modified op={} target={}",
                    rec.operation, rec.target_hint
                ),
            });
        }
        if op_low.contains("anonymouslinkcreated")
            || op_low.contains("companylinkcreated")
            || op_low.contains("sharinginvitationcreated")
        {
            out.push(M365ExtendedEvent {
                category: "external_anonymous_sharing",
                sig_prefix: "ual-share",
                severity: "medium",
                score_x100: 780,
                kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                timestamp_ms: rec.timestamp_ms,
                target: rec.target_hint.clone(),
                detail: format!(
                    "External/anonymous sharing link created op={} target={}",
                    rec.operation, rec.target_hint
                ),
            });
        }
        if op_low.contains("highestriskvbablocked") {
            out.push(M365ExtendedEvent {
                category: "highest_risk_vba_blocked",
                sig_prefix: "ual-vba-critical",
                severity: "critical",
                score_x100: 910,
                kind: ActivitySignalKind::StealthPersistenceMutated,
                timestamp_ms: rec.timestamp_ms,
                target: rec.target_hint.clone(),
                detail: format!(
                    "Highest-risk VBA macro blocked op={} target={}",
                    rec.operation, rec.target_hint
                ),
            });
        }
    }

    fn mark_owner_to_cred(&mut self, sp_key: &str) {
        for entry in self.sp_secret_audit.values_mut() {
            if entry.sp_id == sp_key {
                entry.owner_to_cred_detected = true;
            }
        }
    }

    pub(super) fn into_sp_audit_entries(self) -> Vec<SpSecretTrackingEntry> {
        self.sp_secret_audit
            .into_values()
            .map(|mut e| {
                e.recompute_risk_tier();
                e
            })
            .collect()
    }
}
