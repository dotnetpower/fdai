// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deterministic release/edition evaluation, plan issuance, and installation read models.

use serde_json::{json, Value};
use std::collections::BTreeMap;

use crate::hub_state::{
    add_minutes_rfc3339, build_canonical_stencil_env, canonical_json_bytes, compare_semver,
    edition_requires_entitlement, format_unix_rfc3339, now_unix_secs, parse_rfc3339_to_unix,
    parse_semver, semver_matches_range, sha256_hex, AcceptedCatalogRelease, CandidateCheckRecord,
    EvaluationRecord, HubError, InstallationRecord, LifecycleHubState, PersistedLifecycleHubData,
    MaintenanceWindow, PlanEventRecord, PlanRecord, PlanReportRecord, SuppressionRecord,
    suppression_is_active,
};

/// `true` when `start <= now < start + duration` using unix time (any RFC3339 offset accepted).
#[must_use]
pub fn maintenance_window_open(w: &MaintenanceWindow, now_u: u64) -> bool {
    parse_rfc3339_to_unix(&w.start).is_some_and(|start| {
        let end = start.saturating_add(u64::from(w.duration_minutes) * 60);
        start <= now_u && now_u < end
    })
}

pub const PLAN_SIGNATURE_DOMAIN_V2: &str = "fdai.lifecycle.plan.v2";
pub const HANDOFF_SIGNATURE_DOMAIN_V2: &str = "fdai.lifecycle.handoff.v2";

/// Stage 2 toggle (`FDAI_LIFECYCLE_HUB_SIGNATURE_V2=1`): emits domain-tagged v2 signatures and
/// `not_before` (`nbf`) on issued Plans and entitlement handoffs (C-2, C-3). Defaults to `false`
/// during Stage 1 rollout so already-deployed v1 Agents continue verifying Plans cleanly.
#[must_use]
pub fn signature_v2_enabled() -> bool {
    std::env::var("FDAI_LIFECYCLE_HUB_SIGNATURE_V2")
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}

#[must_use]
pub fn domain_tagged_signing_input(domain: &str, canonical_bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(domain.len() + 1 + canonical_bytes.len());
    out.extend_from_slice(domain.as_bytes());
    out.push(0);
    out.extend_from_slice(canonical_bytes);
    out
}

impl LifecycleHubState {
    /// Deterministically evaluate eligible releases and issue or withdraw plans for an installation.
    pub fn evaluate_and_plan_locked(
        &self,
        data: &mut PersistedLifecycleHubData,
        installation_id: &str,
    ) -> Result<EvaluationRecord, HubError> {
        let Some(inst) = data.installations.get(installation_id).cloned() else {
            return Err(HubError::not_found("unknown_installation"));
        };
        let now_u = now_unix_secs();
        let now_s = format_unix_rfc3339(now_u);
        let managed_ids: Vec<String> = inst.entities.iter().filter(|e| e.managed).map(|e| e.entity_id.clone()).collect();
        if managed_ids.is_empty() {
            Self::supersede_open_plans(data, installation_id, &now_s);
            let eval = EvaluationRecord {
                outcome: String::from("no-managed-entity"),
                target_release_id: None,
                plan_id: None,
                checks: Vec::new(),
                evaluated_at: now_s,
            };
            if let Some(slot) = data.installations.get_mut(installation_id) {
                slot.last_evaluation = Some(eval.clone());
            }
            return Ok(eval);
        }

        let active_suppression = inst.suppressions.iter().any(|s| suppression_is_active(s, now_u));
        let window_open = inst.windows.is_empty()
            || inst.windows.iter().any(|w| maintenance_window_open(w, now_u));
        let policy = match inst.upgrade_policy.trim() {
            "manual" => "manual",
            "patch-only-auto" => "patch-only-auto",
            _ => "auto",
        };
        let mut checks = Vec::new();
        let mut chosen: Option<AcceptedCatalogRelease> = None;
        let mut waiting_gate_blocked = active_suppression;

        if let Some(ref cat) = data.accepted_catalog {
            let mut candidates: Vec<AcceptedCatalogRelease> = cat
                .releases
                .iter()
                .filter(|r| {
                    r.channels.iter().any(|c| c == &inst.channel)
                        || data.local_channels.get(&inst.channel).is_some_and(|ids| ids.contains(&r.release_id))
                })
                .cloned()
                .collect();
            candidates.sort_by(|a, b| compare_semver(&b.release_id, &a.release_id));
            for cand in candidates {
                let mut blocks = Vec::new();
                let explicitly_approved =
                    inst.approved_target_release.as_deref() == Some(cand.release_id.as_str());
                let already_running =
                    inst.current_release.as_deref() == Some(cand.release_id.as_str());
                if cand.recalled {
                    blocks.push(json!({"reason_code": "release_recalled", "details": [cand.release_id]}));
                }
                if !semver_matches_range(&cand.release_id, &inst.version_range) {
                    blocks.push(json!({"reason_code": "version_range_mismatch", "details": [format!("{} not in {}", cand.release_id, inst.version_range)]}));
                }
                if active_suppression {
                    blocks.push(json!({"reason_code": "suppression_active", "details": ["active suppression window"]}));
                }
                if !inst.allowed_regions.is_empty() && !inst.allowed_regions.contains(&inst.region) {
                    blocks.push(json!({"reason_code": "region_not_allowed", "details": [inst.region]}));
                }
                if let Some(target_schema) = cand.schema_target {
                    if target_schema < inst.schema_revision {
                        blocks.push(json!({"reason_code": "schema_downgrade_blocked", "details": [format!("{target_schema} < {}", inst.schema_revision)]}));
                    }
                }
                if !cand.images.iter().all(|img| {
                    img.get("image_digest")
                        .or_else(|| img.get("digest"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .is_some_and(crate::hub_catalog::is_valid_sha256_digest)
                }) {
                    blocks.push(json!({"reason_code": "invalid_image_digest", "details": [cand.release_id]}));
                }
                if !already_running && !explicitly_approved {
                    if !window_open {
                        waiting_gate_blocked = true;
                        blocks.push(json!({"reason_code": "outside_maintenance_window", "details": ["no configured maintenance window is currently open"]}));
                    }
                    if policy == "manual" {
                        waiting_gate_blocked = true;
                        blocks.push(json!({"reason_code": "operator_approval_required", "details": [format!("release {} requires explicit operator approval", cand.release_id)]}));
                    } else if policy == "patch-only-auto" {
                        if let Some(cur) = inst.current_release.as_deref() {
                            let same_track = match (parse_semver(cur), parse_semver(&cand.release_id)) {
                                (Some((cm, cn, _, _)), Some((tm, tn, _, _))) => cm == tm && cn == tn,
                                _ => false,
                            };
                            if !same_track {
                                waiting_gate_blocked = true;
                                blocks.push(json!({"reason_code": "minor_or_major_approval_required", "details": [format!("upgrade {cur} -> {} crosses major/minor boundary", cand.release_id)]}));
                            }
                        }
                    }
                }
                let ok = blocks.is_empty();
                checks.push(CandidateCheckRecord { release_id: cand.release_id.clone(), blocks });
                if ok && chosen.is_none() {
                    chosen = Some(cand);
                }
            }
        }

        let Some(target) = chosen else {
            if let Some(edition_eval) = self.evaluate_edition_upgrade_locked(
                data,
                installation_id,
                &inst,
                &managed_ids,
                active_suppression,
                window_open,
                now_u,
                &now_s,
                &mut checks,
            ) {
                return Ok(edition_eval);
            }
            if active_suppression {
                Self::supersede_open_plans(data, installation_id, &now_s);
            }
            let outcome = if waiting_gate_blocked { "waiting" } else { "no-eligible-release" };
            let eval = EvaluationRecord {
                outcome: String::from(outcome),
                target_release_id: None,
                plan_id: None,
                checks,
                evaluated_at: now_s,
            };
            if let Some(slot) = data.installations.get_mut(installation_id) {
                slot.last_evaluation = Some(eval.clone());
            }
            return Ok(eval);
        };

        if inst.current_release.as_deref() == Some(target.release_id.as_str()) {
            if let Some(edition_eval) = self.evaluate_edition_upgrade_locked(
                data,
                installation_id,
                &inst,
                &managed_ids,
                active_suppression,
                window_open,
                now_u,
                &now_s,
                &mut checks,
            ) {
                return Ok(edition_eval);
            }
            Self::supersede_open_plans(data, installation_id, &now_s);
            let eval = EvaluationRecord {
                outcome: String::from("up-to-date"),
                target_release_id: Some(target.release_id),
                plan_id: None,
                checks,
                evaluated_at: now_s,
            };
            if let Some(slot) = data.installations.get_mut(installation_id) {
                slot.last_evaluation = Some(eval.clone());
            }
            return Ok(eval);
        }

        if let Some(existing_open) = data.plans.values().find(|p| p.installation_id == installation_id && p.is_open() && p.plan_type == "upgrade" && p.target_release_id == target.release_id) {
            let eval = EvaluationRecord {
                outcome: String::from("unchanged"),
                target_release_id: Some(target.release_id),
                plan_id: Some(existing_open.plan_id.clone()),
                checks,
                evaluated_at: now_s,
            };
            if let Some(slot) = data.installations.get_mut(installation_id) {
                slot.last_evaluation = Some(eval.clone());
            }
            return Ok(eval);
        }

        Self::supersede_open_plans(data, installation_id, &now_s);
        let next_seq = inst.plan_sequence + 1;
        let plan_id = format!("plan-{installation_id}-{next_seq}");
        let expires_at = format_unix_rfc3339(now_u.saturating_add(u64::from(inst.plan_duration_minutes.max(15)) * 60));
        let source_state_digest = sha256_hex(format!("{installation_id}|{}|{}", inst.reported_at, inst.schema_revision).as_bytes());
        let mut target_images = BTreeMap::new();
        for img in &target.images {
            if let (Some(comp), Some(dg)) = (
                img.get("component").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()),
                img.get("image_digest")
                    .or_else(|| img.get("digest"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| crate::hub_catalog::is_valid_sha256_digest(s)),
            ) {
                target_images.insert(comp.to_string(), dg.to_string());
            }
        }
        let target_release_digest = target.digest.clone();
        let target_schema_revision = target.schema_target;
        let target_source_registry = target.source_registry.clone();
        let mut plan_payload = json!({
            "plan_id": plan_id,
            "installation_id": installation_id,
            "sequence": next_seq,
            "plan_type": "upgrade",
            "target_release_id": target.release_id,
            "target_release_digest": target_release_digest,
            "target_images": target_images,
            "target_schema_revision": target_schema_revision,
            "source_state_digest": source_state_digest,
            "configuration_digest": inst.configuration_digest,
            "hub_key_id": self.hub_key_id,
            "entity_ids": managed_ids,
            "expires_at": expires_at,
        });
        let v2 = signature_v2_enabled();
        let not_before = v2.then(|| now_s.clone());
        let signature_domain = v2.then(|| String::from(PLAN_SIGNATURE_DOMAIN_V2));
        if let (Some(ref src_reg), Some(obj)) = (&target_source_registry, plan_payload.as_object_mut()) {
            obj.insert(String::from("target_source_registry"), Value::String(src_reg.clone()));
        }
        if let (Some(ref nbf), Some(obj)) = (&not_before, plan_payload.as_object_mut()) {
            obj.insert(String::from("not_before"), Value::String(nbf.clone()));
        }
        if let (Some(ref dom), Some(obj)) = (&signature_domain, plan_payload.as_object_mut()) {
            obj.insert(String::from("signature_domain"), Value::String(dom.clone()));
        }
        let canonical = canonical_json_bytes(&plan_payload);
        let exact_plan_digest = sha256_hex(&canonical);
        let sig = if v2 {
            self.sign_b64(&domain_tagged_signing_input(PLAN_SIGNATURE_DOMAIN_V2, &canonical))
        } else {
            self.sign_b64(&canonical)
        };
        let eval = EvaluationRecord {
            outcome: String::from("issued"),
            target_release_id: Some(target.release_id.clone()),
            plan_id: Some(plan_id.clone()),
            checks,
            evaluated_at: now_s.clone(),
        };
        let plan = PlanRecord {
            plan_id: plan_id.clone(),
            installation_id: installation_id.to_string(),
            sequence: next_seq,
            plan_type: String::from("upgrade"),
            target_release_id: target.release_id,
            target_release_digest,
            target_images,
            target_source_registry,
            target_schema_revision,
            target_edition: None,
            target_stencil_env: BTreeMap::new(),
            entitlement_carrier_handoff: None,
            source_state_digest,
            configuration_digest: inst.configuration_digest,
            hub_key_id: self.hub_key_id.clone(),
            entity_ids: managed_ids,
            not_before,
            expires_at,
            signature_domain,
            exact_plan_digest,
            signature: sig,
            events: vec![PlanEventRecord { kind: String::from("ISSUED"), recorded_at: now_s }],
            evaluations: vec![eval.clone()],
            reports: Vec::new(),
        };
        data.plans.insert(plan_id.clone(), plan);
        if let Some(slot) = data.installations.get_mut(installation_id) {
            slot.plan_sequence = next_seq;
            slot.last_evaluation = Some(eval.clone());
        }
        Self::append_audit(data, "plan_issued", installation_id, &plan_id);
        Ok(eval)
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_edition_upgrade_locked(
        &self,
        data: &mut PersistedLifecycleHubData,
        installation_id: &str,
        inst: &InstallationRecord,
        managed_ids: &[String],
        active_suppression: bool,
        window_open: bool,
        now_u: u64,
        now_s: &str,
        checks: &mut Vec<CandidateCheckRecord>,
    ) -> Option<EvaluationRecord> {
        let raw_desired = inst.desired_edition.as_deref()?.trim();
        if raw_desired.is_empty() {
            return None;
        }
        let target_ed = fdai_contracts::console_menu_catalog::normalize_edition_id(raw_desired)
            .unwrap_or(raw_desired);
        let current_ed = inst
            .current_edition
            .as_deref()
            .and_then(fdai_contracts::console_menu_catalog::normalize_edition_id)
            .or(inst.current_edition.as_deref());
        if current_ed == Some(target_ed) {
            return None;
        }

        let mut blocks = Vec::new();
        if active_suppression {
            blocks.push(json!({"reason_code": "suppression_active", "details": ["active suppression window"]}));
        }
        if !inst.allowed_regions.is_empty() && !inst.allowed_regions.contains(&inst.region) {
            blocks.push(json!({"reason_code": "region_not_allowed", "details": [inst.region]}));
        }
        let approved = inst
            .approved_target_edition
            .as_deref()
            .map(|a| fdai_contracts::console_menu_catalog::normalize_edition_id(a).unwrap_or(a))
            == Some(target_ed);
        if !approved {
            blocks.push(json!({
                "reason_code": "edition_upgrade_approval_required",
                "details": [format!("edition transition to {target_ed} requires explicit operator approval")]
            }));
        }
        if !window_open && !inst.override_maintenance_window {
            blocks.push(json!({
                "reason_code": "outside_maintenance_window",
                "details": ["no configured maintenance window is currently open (set override_maintenance_window=true to bypass)"]
            }));
        }
        let carrier = data.entitlement_handoffs.get(installation_id).cloned();
        let has_entitlement = carrier.is_some()
            || inst.entitlement_status.as_deref() == Some("active-full")
            || inst.allow_trial_watermark_upgrade;
        if edition_requires_entitlement(target_ed) && !has_entitlement {
            blocks.push(json!({
                "reason_code": "entitlement_required_for_enterprise",
                "details": [format!("edition {target_ed} requires a staged signed entitlement carrier or explicit trial acknowledgement")]
            }));
        }
        let target_stencil_env = if !inst.desired_stencil_panels.is_empty() {
            let valid: std::collections::BTreeSet<&str> =
                fdai_contracts::console_menu_catalog::all_catalog_panel_ids()
                    .into_iter()
                    .collect();
            if inst.desired_stencil_panels.iter().all(|p| valid.contains(p.as_str())) {
                let mut m = BTreeMap::new();
                if let Some(canon) = fdai_contracts::console_menu_catalog::normalize_edition_id(target_ed) {
                    m.insert(String::from("FDAI_STENCIL_EDITION"), String::from(canon));
                }
                m.insert(String::from("FDAI_STENCIL_ID"), target_ed.to_string());
                m.insert(
                    String::from("FDAI_STENCIL_ENABLED_PANELS"),
                    inst.desired_stencil_panels.join(","),
                );
                m.insert(String::from("FDAI_STENCIL_ENFORCE_INACTIVE_MENUS"), String::from("1"));
                m
            } else {
                blocks.push(json!({"reason_code": "invalid_custom_stencil_panels", "details": [target_ed]}));
                BTreeMap::new()
            }
        } else {
            match build_canonical_stencil_env(target_ed) {
                Ok(env) => env,
                Err(_) => {
                    blocks.push(json!({"reason_code": "invalid_edition", "details": [target_ed]}));
                    BTreeMap::new()
                }
            }
        };

        let check_label = format!("edition:{target_ed}");
        if !blocks.is_empty() {
            checks.push(CandidateCheckRecord { release_id: check_label, blocks });
            if active_suppression {
                Self::supersede_open_plans(data, installation_id, now_s);
            }
            let eval = EvaluationRecord {
                outcome: String::from("waiting"),
                target_release_id: inst.current_release.clone(),
                plan_id: None,
                checks: checks.clone(),
                evaluated_at: now_s.to_string(),
            };
            if let Some(slot) = data.installations.get_mut(installation_id) {
                slot.last_evaluation = Some(eval.clone());
            }
            return Some(eval);
        }
        checks.push(CandidateCheckRecord { release_id: check_label, blocks: Vec::new() });

        if let Some(existing_open) = data.plans.values().find(|p| {
            p.installation_id == installation_id
                && p.is_open()
                && p.plan_type == "edition-upgrade"
                && p.target_edition.as_deref() == Some(target_ed)
                && p.target_stencil_env == target_stencil_env
                && p.entitlement_carrier_handoff == carrier
        }) {
            let eval = EvaluationRecord {
                outcome: String::from("unchanged"),
                target_release_id: Some(existing_open.target_release_id.clone()),
                plan_id: Some(existing_open.plan_id.clone()),
                checks: checks.clone(),
                evaluated_at: now_s.to_string(),
            };
            if let Some(slot) = data.installations.get_mut(installation_id) {
                slot.last_evaluation = Some(eval.clone());
            }
            return Some(eval);
        }

        Self::supersede_open_plans(data, installation_id, now_s);
        let next_seq = inst.plan_sequence + 1;
        let plan_id = format!("plan-{installation_id}-{next_seq}");
        let expires_at = format_unix_rfc3339(now_u.saturating_add(u64::from(inst.plan_duration_minutes.max(15)) * 60));
        let source_state_digest = sha256_hex(
            format!(
                "{installation_id}|{}|{}|{}",
                inst.reported_at,
                inst.schema_revision,
                current_ed.unwrap_or("unknown")
            )
            .as_bytes(),
        );
        let target_release_id = inst
            .current_release
            .clone()
            .unwrap_or_else(|| String::from("current"));
        let mut plan_payload = json!({
            "plan_id": plan_id,
            "installation_id": installation_id,
            "sequence": next_seq,
            "plan_type": "edition-upgrade",
            "target_release_id": target_release_id,
            "target_release_digest": "",
            "target_images": {},
            "target_schema_revision": inst.schema_revision,
            "target_edition": target_ed,
            "target_stencil_env": target_stencil_env,
            "source_state_digest": source_state_digest,
            "configuration_digest": inst.configuration_digest,
            "hub_key_id": self.hub_key_id,
            "entity_ids": managed_ids,
            "expires_at": expires_at,
        });
        let v2 = signature_v2_enabled();
        let not_before = v2.then(|| now_s.to_string());
        let signature_domain = v2.then(|| String::from(PLAN_SIGNATURE_DOMAIN_V2));
        if let (Some(ref handoff), Some(obj)) = (&carrier, plan_payload.as_object_mut()) {
            obj.insert(String::from("entitlement_carrier_handoff"), handoff.clone());
        }
        if let (Some(ref nbf), Some(obj)) = (&not_before, plan_payload.as_object_mut()) {
            obj.insert(String::from("not_before"), Value::String(nbf.clone()));
        }
        if let (Some(ref dom), Some(obj)) = (&signature_domain, plan_payload.as_object_mut()) {
            obj.insert(String::from("signature_domain"), Value::String(dom.clone()));
        }
        let canonical = canonical_json_bytes(&plan_payload);
        let exact_plan_digest = sha256_hex(&canonical);
        let sig = if v2 {
            self.sign_b64(&domain_tagged_signing_input(PLAN_SIGNATURE_DOMAIN_V2, &canonical))
        } else {
            self.sign_b64(&canonical)
        };
        let eval = EvaluationRecord {
            outcome: String::from("issued"),
            target_release_id: Some(target_release_id.clone()),
            plan_id: Some(plan_id.clone()),
            checks: checks.clone(),
            evaluated_at: now_s.to_string(),
        };
        let plan = PlanRecord {
            plan_id: plan_id.clone(),
            installation_id: installation_id.to_string(),
            sequence: next_seq,
            plan_type: String::from("edition-upgrade"),
            target_release_id,
            target_release_digest: String::new(),
            target_images: BTreeMap::new(),
            target_source_registry: None,
            target_schema_revision: Some(inst.schema_revision),
            target_edition: Some(target_ed.to_string()),
            target_stencil_env,
            entitlement_carrier_handoff: carrier,
            source_state_digest,
            configuration_digest: inst.configuration_digest.clone(),
            hub_key_id: self.hub_key_id.clone(),
            entity_ids: managed_ids.to_vec(),
            not_before,
            expires_at,
            signature_domain,
            exact_plan_digest,
            signature: sig,
            events: vec![PlanEventRecord { kind: String::from("ISSUED"), recorded_at: now_s.to_string() }],
            evaluations: vec![eval.clone()],
            reports: Vec::new(),
        };
        data.plans.insert(plan_id.clone(), plan);
        if let Some(slot) = data.installations.get_mut(installation_id) {
            slot.plan_sequence = next_seq;
            slot.last_evaluation = Some(eval.clone());
        }
        Self::append_audit(data, "edition_upgrade_plan_issued", installation_id, &format!("{plan_id}:{target_ed}"));
        Some(eval)
    }

    fn compute_report_freshness(data: &PersistedLifecycleHubData, inst: &InstallationRecord) -> &'static str {
        let has_plan_report = data
            .plans
            .values()
            .any(|p| p.installation_id == inst.installation_id && !p.reports.is_empty());
        if inst.current_release.is_none() && !has_plan_report {
            return "never_reported";
        }
        let now = now_unix_secs();
        match parse_rfc3339_to_unix(&inst.reported_at) {
            Some(ts) if now.saturating_sub(ts) <= 86_400 => "recent",
            Some(_) => "stale",
            None => "never_reported",
        }
    }

    fn compute_lifecycle_stage(
        inst: &InstallationRecord,
        open_plan: Option<&PlanRecord>,
        target_release: Option<&str>,
    ) -> &'static str {
        if inst.current_release.is_none() {
            if open_plan.is_some() {
                return "plan_issued_awaiting_agent";
            }
            return "enrolled_awaiting_report";
        }
        if open_plan.is_some() {
            return "upgrade_plan_issued";
        }
        if let (Some(cur), Some(target)) = (inst.current_release.as_deref(), target_release) {
            if cur != target {
                return "upgrade_available";
            }
        }
        if inst.health.as_deref() != Some("healthy") {
            return "attention_needed";
        }
        "up_to_date"
    }

    fn resolve_console_url(inst: &InstallationRecord) -> Option<String> {
        if let Some(ref url) = inst.console_url {
            let trimmed = url.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
        std::env::var("FDAI_LIFECYCLE_HUB_INSTALLATION_CONSOLE_URLS")
            .ok()
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .and_then(|doc| {
                doc.get(&inst.installation_id)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
            })
    }

    #[must_use]
    pub fn build_installation_summary(data: &PersistedLifecycleHubData, inst: &InstallationRecord) -> Value {
        let open_plan = data.plans.values().find(|p| p.installation_id == inst.installation_id && p.is_open());
        let first_win = inst.windows.first();
        let win_end = first_win.map(|w| add_minutes_rfc3339(&w.start, w.duration_minutes));
        let win_open = first_win.is_some_and(|w| maintenance_window_open(w, now_unix_secs()));
        let target_release = open_plan
            .map(|p| p.target_release_id.as_str())
            .or_else(|| inst.last_evaluation.as_ref().and_then(|e| e.target_release_id.as_deref()));
        let report_freshness = Self::compute_report_freshness(data, inst);
        let lifecycle_stage = Self::compute_lifecycle_stage(inst, open_plan, target_release);
        let console_url = Self::resolve_console_url(inst);
        json!({
            "installation_id": inst.installation_id,
            "channel": inst.channel,
            "version_range": inst.version_range,
            "region": inst.region,
            "product": inst.product,
            "console_url": console_url,
            "reported_at": inst.reported_at,
            "entity_count": inst.entities.len(),
            "current_release": inst.current_release,
            "current_edition": inst.current_edition,
            "desired_edition": inst.desired_edition,
            "entitlement_status": inst.entitlement_status,
            "database_mode": inst.database_mode,
            "target_release_id": target_release,
            "open_plan_id": open_plan.map(|p| p.plan_id.as_str()),
            "open_plan_type": open_plan.map(|p| p.plan_type.as_str()),
            "open_plan_target_edition": open_plan.and_then(|p| p.target_edition.as_deref()),
            "open_plan_expires_at": open_plan.map(|p| p.expires_at.as_str()),
            "report_freshness": report_freshness,
            "lifecycle_stage": lifecycle_stage,
            "outcome": inst.last_evaluation.as_ref().map(|e| e.outcome.as_str()),
            "health": inst.health,
            "next_window_starts_at": first_win.map(|w| w.start.as_str()),
            "next_window_ends_at": win_end,
            "next_window_open": win_open,
            "upgrade_policy": if inst.upgrade_policy.is_empty() { "auto" } else { inst.upgrade_policy.as_str() },
            "approved_target_release": inst.approved_target_release,
            "last_evaluated_at": inst.last_evaluation.as_ref().map(|e| e.evaluated_at.as_str()),
        })
    }

    #[must_use]
    pub fn build_installation_detail(data: &PersistedLifecycleHubData, inst: &InstallationRecord) -> Value {
        let open_plan_rec = data.plans.values().find(|p| p.installation_id == inst.installation_id && p.is_open());
        let open_plan = open_plan_rec.map(|p| {
            json!({
                "plan_id": p.plan_id,
                "sequence": p.sequence,
                "plan_type": p.plan_type,
                "target_release_id": p.target_release_id,
                "target_edition": p.target_edition,
                "expires_at": p.expires_at,
            })
        });
        let staged_handoff = data.entitlement_handoffs.get(&inst.installation_id).map(|h| {
            json!({
                "staged": true,
                "tier": h.get("tier").and_then(Value::as_str),
                "issued_at": h.get("issued_at").and_then(Value::as_str),
                "expires_at": h.get("expires_at").and_then(Value::as_str),
                "hub_key_id": h.get("hub_key_id").and_then(Value::as_str),
            })
        });
        let target_release = open_plan_rec
            .map(|p| p.target_release_id.as_str())
            .or_else(|| inst.last_evaluation.as_ref().and_then(|e| e.target_release_id.as_deref()));
        let report_freshness = Self::compute_report_freshness(data, inst);
        let lifecycle_stage = Self::compute_lifecycle_stage(inst, open_plan_rec, target_release);
        let console_url = Self::resolve_console_url(inst);
        let mut reports: Vec<&PlanReportRecord> = data
            .plans
            .values()
            .filter(|p| p.installation_id == inst.installation_id)
            .flat_map(|p| p.reports.iter())
            .collect();
        reports.sort_by(|a, b| b.received_at.cmp(&a.received_at));
        let now_u = now_unix_secs();
        let active_supps: Vec<&SuppressionRecord> = inst
            .suppressions
            .iter()
            .filter(|s| !s.lifted && parse_rfc3339_to_unix(&s.ends_at).is_some_and(|e| e > now_u))
            .collect();
        json!({
            "installation_id": inst.installation_id,
            "enrollment": inst.enrollment,
            "console_url": console_url,
            "product": inst.product,
            "report_freshness": report_freshness,
            "lifecycle_stage": lifecycle_stage,
            "settings": {
                "channel": inst.channel,
                "version_range": inst.version_range,
                "region": inst.region,
                "allowed_regions": inst.allowed_regions,
                "windows": inst.windows,
                "upgrade_policy": if inst.upgrade_policy.is_empty() { "auto" } else { inst.upgrade_policy.as_str() },
                "approved_target_release": inst.approved_target_release,
            },
            "configuration_digest": inst.configuration_digest,
            "reported_at": inst.reported_at,
            "schema_revision": inst.schema_revision,
            "current_release": inst.current_release,
            "current_edition": inst.current_edition,
            "desired_edition": inst.desired_edition,
            "approved_target_edition": inst.approved_target_edition,
            "database_mode": inst.database_mode,
            "entitlement_status": inst.entitlement_status,
            "observed_workloads": inst.observed_workloads,
            "entitlement_handoff": staged_handoff,
            "health": inst.health,
            "entities": inst.entities,
            "suppressions": active_supps,
            "open_plan": open_plan,
            "last_evaluation": inst.last_evaluation,
            "reports": reports,
        })
    }
}
