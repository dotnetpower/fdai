// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

pub mod closed_loop_assurance;
pub mod adversarial_multimodel_debate_hot;
pub mod azure_resource_hot_causal_shield;
pub mod invariant_defense;
pub mod code_security_hot_ontology;
pub mod code_security_ontology_bridge;
pub mod model_panel_ab_calibration;
pub mod patch_semantic_dedupe;
pub mod security_pipeline_orchestrator;
pub mod unified_vuln_ontology_causality;
pub mod specialist_auditor_ensemble;
pub mod audit_hash_chain;
pub mod chat_focus_grounding;
pub mod code_security_enterprise;
pub mod code_security_rules;
pub mod ag_ui_surface;
pub mod azure_support_ticket;
pub mod constitutional_command_deck;
pub mod continual_options;
pub mod continual_rl_core;
pub mod t1_case_memory_and_verifier;
pub mod conversation_grounding;
pub mod higher_order_monitor;
pub mod k8s_workload_analyzer;
pub mod korean_text;
pub mod llm_guardrails;
pub mod inbound_rules;
pub mod network_posture_analyzer;
pub mod typo_normalizer;
pub mod unknown_vuln_discovery;
pub mod vuln_proof_bridge;
pub mod cloud_formal_verifier;
pub mod cloud_tac_multihop;
pub mod provenance_anomaly;
pub mod aks_outbound_connector;
pub mod change_verification;
pub mod alert_mute;
pub mod on_call;
pub mod alert_words;
pub mod other_installation;
pub mod own_backup;
pub mod change_alerts;
pub mod change_freeze;
pub mod change_management;
pub mod azure_iam_catalog;
pub mod vm_oob_deployment;
pub mod telemetry_governance;
pub mod telemetry_readings;
pub mod anomaly_detection;
pub mod scoped_duty_planning;
pub mod ai_agent_discovery_engine;
pub mod subscription_security_shield;
pub mod migrated;
pub mod anti_hallucination;
pub mod assurance_twin_core;
pub mod causal_ontology;
pub mod code_causal_csp;
pub mod ontology_catalog;
pub mod ontology_storage_tier;
pub mod self_knowledge_distiller;
pub(crate) mod granger;
pub mod impact_direction;
pub mod temporal_causal;
pub mod threat_coverage_control_plane;
pub mod threat_fleet_lifecycle;
pub mod identity_containment_engine;
pub mod visibility_kev_edr_engine;
pub mod egress_updater_dlp_engine;
pub mod dr_cleanroom_ai_governance;
pub mod edge_devpc_living_rules;
pub mod gpu_driver_verification;
pub use fdai_contracts::ServiceKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoCurrentIncarnationError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FixedDecimalMicros(pub i128);

impl FixedDecimalMicros {
    #[must_use]
    pub const fn from_units(units: i64, micros: u32) -> Self {
        let sign = if units < 0 { -1_i128 } else { 1_i128 };
        Self((units as i128) * 1_000_000 + sign * (micros as i128))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GateVerdict { Auto, Hil, Abstain, Deny }

#[must_use]
pub const fn evaluate_cost_and_risk_gate(spend: FixedDecimalMicros, auto_cap: FixedDecimalMicros, grounded: bool) -> GateVerdict {
    if !grounded { GateVerdict::Abstain } else if spend.0 <= auto_cap.0 { GateVerdict::Auto } else { GateVerdict::Hil }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitemporalRevision<T> {
    pub event_time_ms: i64,
    pub knowledge_time_ms: i64,
    pub value: T,
}

pub fn resolve_bitemporal_as_of<T>(revs: &[BitemporalRevision<T>], ev_cut: i64, kn_cut: i64) -> Result<&T, NoCurrentIncarnationError> {
    revs.iter().filter(|r| r.event_time_ms <= ev_cut && r.knowledge_time_ms <= kn_cut).max_by_key(|r| (r.event_time_ms, r.knowledge_time_ms)).map(|r| &r.value).ok_or(NoCurrentIncarnationError)
}
