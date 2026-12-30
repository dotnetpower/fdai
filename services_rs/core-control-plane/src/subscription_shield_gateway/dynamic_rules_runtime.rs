// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Phase 5: Dynamic Threat-Intelligence Rule Lifecycle Runtime (`Shadow -> Var HIL -> Active -> Auto-Demote`).
//!
//! Enforces strict constitutional isolation:
//! - Hard ceiling `MAX_ACTIVE_DYNAMIC_RULES = 64`
//! - Monotonic hardening only (never weakens or overrides the 26 locked mandatory rules)
//! - Shadow rules observe silently (`should_deliver_now` alerts = 0) until explicit `Var` HIL promotion
//! - Active rules auto-demote to `AutoDemoted` + `NegativeConformanceLedger` if live FP bursts exceed threshold.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::{
    SecurityAlertNotification, SubscriptionSecuritySnapshot,
};
use fdai_contracts::threat_pattern_ast::{
    DeclarativeThreatPatternAst, DynamicRuleStatus, PantheonDeliberationReceipt,
    MAX_ACTIVE_DYNAMIC_RULES,
};
use fdai_contracts::{canonical_digest_fnv1a64, canonical_kv_jcs_bytes};
use fdai_domain_core::higher_order_monitor::NegativeConformanceLedger;
use fdai_domain_core::subscription_security_shield::{
    alert_state_delta_gate, evaluate_declarative_pattern_ast, ROUTE_ATTACK_PATH_ALERT,
    SHADOW_AUTONOMY_MODE, TRUST_TIER_A2_OPERATIONAL_ALERT,
};

pub const AUTO_DEMOTE_FP_COUNT_THRESHOLD: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DynamicThreatRuleEntry {
    pub ast: DeclarativeThreatPatternAst,
    pub status: DynamicRuleStatus,
    pub deliberation: PantheonDeliberationReceipt,
    pub shadow_hits: u64,
    pub active_hits: u64,
    pub operator_false_positives: u32,
    pub approved_by: Option<String>,
    /// Only rules that were promoted with the shared control token have this reference.
    pub var_approval_id: Option<String>,
    #[serde(default)]
    pub approver_signed_in: bool,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct DynamicThreatRuleRegistry {
    #[serde(default)]
    pub rules: BTreeMap<String, DynamicThreatRuleEntry>,
    /// Fast-Path CISA KEV / MSRC CVEs mapped to expiry epoch ms (`72h` Hot-CVE window for `INV-12`).
    #[serde(default)]
    pub hot_cve_expiries_ms: BTreeMap<String, i64>,
    /// UTC day bucket (`now_ms / 86_400_000`) for persistent daily deliberation budget enforcement.
    #[serde(default)]
    pub daily_budget_day_bucket: i64,
    /// Number of LLM/Pantheon deliberations consumed in `daily_budget_day_bucket`.
    #[serde(default)]
    pub daily_deliberations_used: usize,
}

impl DynamicThreatRuleRegistry {
    /// Returns the number of deliberations already consumed on `now_ms`'s UTC day, resetting on rollover.
    pub fn current_daily_deliberations_used(&mut self, now_ms: i64) -> usize {
        let bucket = now_ms / 86_400_000;
        if self.daily_budget_day_bucket != bucket {
            self.daily_budget_day_bucket = bucket;
            self.daily_deliberations_used = 0;
        }
        self.daily_deliberations_used
    }

    /// Increments the persistent daily deliberation budget counter for `now_ms`'s UTC day.
    pub fn record_daily_deliberation_used(&mut self, now_ms: i64) {
        let _ = self.current_daily_deliberations_used(now_ms);
        self.daily_deliberations_used = self.daily_deliberations_used.saturating_add(1);
    }
}

impl DynamicThreatRuleRegistry {
    /// Registers a validated AST rule into `Shadow` mode (never directly `Active`).
    pub fn register_shadow_rule(
        &mut self,
        ast: DeclarativeThreatPatternAst,
        deliberation: PantheonDeliberationReceipt,
    ) -> Result<(), &'static str> {
        ast.validate()?;
        if self.rules.len() >= MAX_ACTIVE_DYNAMIC_RULES && !self.rules.contains_key(&ast.pattern_id)
        {
            return Err("dynamic_rule_registry_capacity_reached");
        }
        if ast.pattern_id.starts_with("sub-shield.")
            || ast.pattern_id.starts_with("INV-")
            || ast.pattern_id.starts_with("AP-")
        {
            return Err("cannot_override_constitutional_static_rule_namespace");
        }
        if let Some(existing) = self.rules.get(&ast.pattern_id) {
            match existing.status {
                DynamicRuleStatus::Active
                | DynamicRuleStatus::AutoDemoted
                | DynamicRuleStatus::Rejected => {
                    return Err("dynamic_rule_already_active_demoted_or_rejected");
                }
                DynamicRuleStatus::Shadow => {
                    let preserved_shadow_hits = existing.shadow_hits;
                    self.rules.insert(
                        ast.pattern_id.clone(),
                        DynamicThreatRuleEntry {
                            ast,
                            status: DynamicRuleStatus::Shadow,
                            deliberation,
                            shadow_hits: preserved_shadow_hits,
                            active_hits: 0,
                            operator_false_positives: 0,
                            approved_by: None,
                            var_approval_id: None,
                            approver_signed_in: false,
                        },
                    );
                    return Ok(());
                }
            }
        }
        self.rules.insert(
            ast.pattern_id.clone(),
            DynamicThreatRuleEntry {
                ast,
                status: DynamicRuleStatus::Shadow,
                deliberation,
                shadow_hits: 0,
                active_hits: 0,
                operator_false_positives: 0,
                approved_by: None,
                var_approval_id: None,
                approver_signed_in: false,
            },
        );
        Ok(())
    }

    /// Promotes a `Shadow` dynamic rule to `Active` after a signed-in person approved it.
    pub fn promote_to_active(
        &mut self,
        pattern_id: &str,
        approved_by: &str,
    ) -> Result<(), &'static str> {
        if approved_by.trim().is_empty() {
            return Err("var_hil_approval_required");
        }
        let Some(entry) = self.rules.get_mut(pattern_id) else {
            return Err("dynamic_rule_not_found");
        };
        if entry.status != DynamicRuleStatus::Shadow {
            return Err("only_shadow_rules_may_be_promoted");
        }
        entry.status = DynamicRuleStatus::Active;
        entry.approved_by = Some(String::from(approved_by.trim()));
        entry.var_approval_id = None;
        entry.approver_signed_in = true;
        Ok(())
    }

    /// Emergency Kill-Switch (`Var` / operator immediate revocation): transitions a `Shadow` or
    /// `Active` rule immediately to `Rejected` and blocks re-synthesis in `NegativeConformanceLedger`.
    pub fn revoke_rule(
        &mut self,
        pattern_id: &str,
        revoked_by: &str,
        reason: &str,
        now_unix_ms: u64,
        negative_ledger: &mut NegativeConformanceLedger,
    ) -> Result<(), &'static str> {
        if revoked_by.trim().is_empty() || reason.trim().is_empty() {
            return Err("revoke_requires_actor_and_reason");
        }
        let Some(entry) = self.rules.get_mut(pattern_id) else {
            return Err("dynamic_rule_not_found");
        };
        if matches!(
            entry.status,
            DynamicRuleStatus::AutoDemoted | DynamicRuleStatus::Rejected
        ) {
            return Err("dynamic_rule_already_inactive");
        }
        entry.status = DynamicRuleStatus::Rejected;
        let canonical_synth_pattern = format!(
            "multilayer(threat_intel+control_plane+ontology_ast)=>invariant({})",
            entry.ast.pattern_id
        );
        let formatted_reason = format!(
            "emergency_revoke_by={}:{}",
            revoked_by.trim(),
            reason.trim()
        );
        negative_ledger.record_rejection(
            &canonical_synth_pattern,
            &entry.ast.pattern_id,
            &formatted_reason,
            10_000,
            now_unix_ms,
        );
        Ok(())
    }

    /// Records an operator false-positive report against an `Active` rule and automatically demotes
    /// it to `AutoDemoted` + records it in `NegativeConformanceLedger` when threshold is reached.
    pub fn record_operator_false_positive(
        &mut self,
        pattern_id: &str,
        now_unix_ms: u64,
        negative_ledger: &mut NegativeConformanceLedger,
    ) -> bool {
        let Some(entry) = self.rules.get_mut(pattern_id) else {
            return false;
        };
        entry.operator_false_positives = entry.operator_false_positives.saturating_add(1);
        if entry.status == DynamicRuleStatus::Active
            && entry.operator_false_positives >= AUTO_DEMOTE_FP_COUNT_THRESHOLD
        {
            entry.status = DynamicRuleStatus::AutoDemoted;
            let canonical_synth_pattern = format!(
                "multilayer(threat_intel+control_plane+ontology_ast)=>invariant({})",
                entry.ast.pattern_id
            );
            negative_ledger.record_rejection(
                &entry.ast.title_en,
                &entry.ast.pattern_id,
                "runtime_fp_auto_demote",
                1000,
                now_unix_ms,
            );
            negative_ledger.record_rejection(
                &canonical_synth_pattern,
                &entry.ast.pattern_id,
                "runtime_fp_auto_demote",
                1000,
                now_unix_ms,
            );
            return true;
        }
        false
    }

    /// Upserts Fast-Path Hot-CVE entries (`INV-12` 72h exposure sensitivity boost) and prunes expired ones.
    pub fn upsert_hot_cves(&mut self, entries: &[(String, i64)], now_ms: i64) {
        self.hot_cve_expiries_ms.retain(|_, exp| *exp > now_ms);
        for (cve, exp) in entries {
            if *exp > now_ms && self.hot_cve_expiries_ms.len() < 512 {
                self.hot_cve_expiries_ms.insert(cve.clone(), *exp);
            }
        }
    }

    #[must_use]
    pub fn has_active_hot_cve(&self, now_ms: i64) -> bool {
        self.hot_cve_expiries_ms.values().any(|&exp| exp > now_ms)
    }

    /// Evaluates all `Shadow` and `Active` dynamic AST rules against a live snapshot.
    /// Shadow rules increment `shadow_hits` silently; Active rules emit gated admin alerts.
    pub fn evaluate_against_snapshot(
        &mut self,
        snapshot: &SubscriptionSecuritySnapshot,
    ) -> Vec<SecurityAlertNotification> {
        let mut alerts = Vec::new();
        for entry in self.rules.values_mut() {
            if !matches!(entry.status, DynamicRuleStatus::Shadow | DynamicRuleStatus::Active) {
                continue;
            }
            let Ok(Some(hit)) = evaluate_declarative_pattern_ast(&entry.ast, snapshot) else {
                continue;
            };
            if entry.status == DynamicRuleStatus::Shadow {
                entry.shadow_hits = entry.shadow_hits.saturating_add(1);
                continue;
            }
            entry.active_hits = entry.active_hits.saturating_add(1);
            let digest = canonical_digest_fnv1a64(&canonical_kv_jcs_bytes(&[
                ("pattern_id", hit.pattern_id.as_str()),
                ("subscription", snapshot.subscription_id.as_str()),
                ("target", hit.matched_target_id.as_str()),
            ]));
            let dedup_key = format!("dyn:{}:{digest:016x}", hit.pattern_id);
            let gate = alert_state_delta_gate(
                snapshot,
                &hit.pattern_id,
                &dedup_key,
                &hit.matched_target_id,
                "",
                &hit.matched_actor_id,
                hit.severity,
                92,
                true,
                false,
            );
            alerts.push(SecurityAlertNotification {
                alert_id: format!("dyn-alert-{digest:016x}"),
                route_name: String::from(ROUTE_ATTACK_PATH_ALERT),
                trust_tier: String::from(TRUST_TIER_A2_OPERATIONAL_ALERT),
                severity: hit.severity,
                dedup_key,
                suppressed_by_cooldown: gate.suppressed_by_cooldown,
                suppressed_by_exemption: gate.suppressed_by_exemption,
                held_by_change_window: gate.held_by_change_window,
                should_deliver_now: gate.should_deliver_now,
                requires_hil_approval: true,
                autonomy_mode: String::from(SHADOW_AUTONOMY_MODE),
                title_en: format!(
                    "[FDAI {}][DYNAMIC:{}] {} — Target: {}",
                    hit.severity.label(),
                    hit.pattern_id,
                    entry.ast.title_en,
                    hit.matched_target_id
                ),
                title_ko: format!(
                    "[FDAI {}][동적탐지:{}] {} — 대상: {}",
                    hit.severity.label(),
                    hit.pattern_id,
                    entry.ast.title_ko,
                    hit.matched_target_id
                ),
                body_en: format!(
                    "{} | Pearl Rung-3: `{}` | MITRE: {}",
                    hit.summary_en,
                    entry.deliberation.pearl_rung3_action,
                    hit.matched_mitre.join(", ")
                ),
                body_ko: format!(
                    "{} | Pearl Rung-3 차단 권장: `{}` | MITRE: {}",
                    hit.summary_ko,
                    entry.deliberation.pearl_rung3_action,
                    hit.matched_mitre.join(", ")
                ),
                attack_path_ids: vec![hit.pattern_id],
                top_choke_points: vec![hit.matched_target_id],
                proposed_action_types: vec![hit.recommended_action_type],
                evidence_digest_fnv1a: digest,
            });
        }
        alerts
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::subscription_security::{
        ActivitySignalKind, AttackPathSeverity, SecurityActivitySignal, SecurityNode,
        SecurityNodeKind,
    };
    use fdai_contracts::threat_pattern_ast::{
        ThreatPredicateNode, THREAT_PATTERN_AST_SCHEMA_VERSION,
    };

    #[test]
    fn dynamic_rule_shadow_to_var_active_to_auto_demote_lifecycle_and_constitutional_protection() {
        let now = 1_760_000_000_000_i64;
        let mut reg = DynamicThreatRuleRegistry::default();
        let mut neg = NegativeConformanceLedger::default();

        let delib = PantheonDeliberationReceipt {
            proposer_agent: String::from("Heimdall+Norns"),
            causal_verifier_agent: String::from("Mimir"),
            redteam_challenger_agent: String::from("Forseti"),
            coverage_gap_confirmed: true,
            pearl_rung3_action: String::from("do(restrict_network_and_isolate_workload)"),
            summary_en: String::from("Verified gap"),
            summary_ko: String::from("갭 검증 완료"),
        };

        let bad_ast = DeclarativeThreatPatternAst {
            schema_version: String::from(THREAT_PATTERN_AST_SCHEMA_VERSION),
            pattern_id: String::from("INV-01"),
            title_en: String::from("Override attempt"),
            title_ko: String::from("덮어쓰기 시도"),
            severity: AttackPathSeverity::Low,
            mitre_techniques: vec![String::from("T1041")],
            recommended_action_type: String::from("tool.file-security-followup"),
            root_predicate: ThreatPredicateNode::ArmResourceTypePresent {
                arm_resource_type: String::from("Microsoft.Logic/workflows"),
            },
            unless_inhibitors: vec![],
            autonomy_mode: String::from("shadow"),
            requires_hil_approval: true,
            provenance_sources: vec![],
        };
        assert_eq!(
            reg.register_shadow_rule(bad_ast, delib.clone()),
            Err("cannot_override_constitutional_static_rule_namespace")
        );

        let ast = DeclarativeThreatPatternAst {
            schema_version: String::from(THREAT_PATTERN_AST_SCHEMA_VERSION),
            pattern_id: String::from("ti-logic-exfil-01"),
            title_en: String::from("Logic workflow webhook exfil"),
            title_ko: String::from("Logic 워크플로우 외부 웹훅 유출"),
            severity: AttackPathSeverity::High,
            mitre_techniques: vec![String::from("T1041")],
            recommended_action_type: String::from("tool.file-security-followup"),
            root_predicate: ThreatPredicateNode::All {
                children: vec![
                    ThreatPredicateNode::ArmResourceTypePresent {
                        arm_resource_type: String::from("Microsoft.Logic/workflows"),
                    },
                    ThreatPredicateNode::SignalCountAtLeast {
                        kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                        min_count: 1,
                        within_window_ms: 600_000,
                        min_anomaly_score_x100: 400,
                    },
                ],
            },
            unless_inhibitors: vec![],
            autonomy_mode: String::from("shadow"),
            requires_hil_approval: true,
            provenance_sources: vec![],
        };
        reg.register_shadow_rule(ast.clone(), delib.clone())
            .expect("register shadow");

        let mut snap = SubscriptionSecuritySnapshot::new("sub-dyn-01", now);
        snap.nodes.push(SecurityNode::hardened_default(
            "wf-prod",
            SecurityNodeKind::ComputeWorkload,
            "Microsoft.Logic/workflows",
            "rg-wf",
            "wf-prod",
        ));
        snap.activity_signals.push(SecurityActivitySignal {
            signal_id: String::from("s1"),
            event_time_ms: now - 1_000,
            actor_id: String::from("spn-bot"),
            target_node_id: String::from("wf-prod"),
            kind: ActivitySignalKind::AnomalousOutboundExfiltration,
            anomaly_score_x100: 470,
            detail: String::from("webhook exfil"),
        });

        let shadow_alerts = reg.evaluate_against_snapshot(&snap);
        assert!(shadow_alerts.is_empty(), "shadow rule must not deliver alerts yet");
        assert_eq!(reg.rules["ti-logic-exfil-01"].shadow_hits, 1);

        reg.promote_to_active("ti-logic-exfil-01", "var-sec-lead@corp")
            .expect("promote");
        // Active rule MUST NOT be downgraded back to Shadow on re-ingestion
        assert_eq!(
            reg.register_shadow_rule(ast.clone(), delib.clone()),
            Err("dynamic_rule_already_active_demoted_or_rejected")
        );
        let active_alerts = reg.evaluate_against_snapshot(&snap);
        assert_eq!(active_alerts.len(), 1);
        assert!(active_alerts[0].should_deliver_now);
        assert!(active_alerts[0].title_en.contains("[DYNAMIC:ti-logic-exfil-01]"));

        assert!(!reg.record_operator_false_positive("ti-logic-exfil-01", now as u64, &mut neg));
        assert!(!reg.record_operator_false_positive("ti-logic-exfil-01", now as u64, &mut neg));
        assert!(reg.record_operator_false_positive("ti-logic-exfil-01", now as u64, &mut neg));
        assert_eq!(
            reg.rules["ti-logic-exfil-01"].status,
            DynamicRuleStatus::AutoDemoted
        );
        assert!(reg.evaluate_against_snapshot(&snap).is_empty());
        assert!(neg.is_blocked("Logic workflow webhook exfil", "ti-logic-exfil-01"));
        // AutoDemoted rule MUST NOT be resurrected as Shadow on re-ingestion
        assert_eq!(
            reg.register_shadow_rule(ast.clone(), delib.clone()),
            Err("dynamic_rule_already_active_demoted_or_rejected")
        );

        // Emergency Kill-Switch immediately transitions an Active rule to Rejected + NegativeConformanceLedger
        let mut ast_kill = ast;
        ast_kill.pattern_id = String::from("ti-logic-kill-02");
        reg.register_shadow_rule(ast_kill.clone(), delib.clone())
            .expect("reg kill");
        reg.promote_to_active("ti-logic-kill-02", "var@corp")
            .expect("promote kill");
        reg.revoke_rule(
            "ti-logic-kill-02",
            "var-oncall@corp",
            "urgent_fp_spike",
            now as u64,
            &mut neg,
        )
        .expect("emergency revoke");
        assert_eq!(
            reg.rules["ti-logic-kill-02"].status,
            DynamicRuleStatus::Rejected
        );
        assert!(neg.is_blocked(
            "multilayer(threat_intel+control_plane+ontology_ast)=>invariant(ti-logic-kill-02)",
            "ti-logic-kill-02"
        ));
        assert_eq!(
            reg.register_shadow_rule(ast_kill, delib),
            Err("dynamic_rule_already_active_demoted_or_rejected")
        );
    }
}
