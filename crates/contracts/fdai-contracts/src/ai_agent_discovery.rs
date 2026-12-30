// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Cloud-neutral contracts for tenant-wide workload AI agent and self-hosted GPU open-weight
//! LLM endpoint discovery, three-axis governance (Resilience, Change Safety, Cost Governance),
//! shadow-first rollout, audited human overrides, and bitemporal provenance.
//!
//! Zero-Content L1/L2 governance contract: never carries prompt text, response bodies,
//! query strings, or raw client PII.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};

use crate::canonical_digest_fnv1a64;

pub const AI_AGENT_DISCOVERY_SCHEMA_VERSION: &str = "1.0.0";
pub const AI_AGENT_DETECTOR_VERSION: &str = "t0-zero-content-agent-v1";
pub const CANONICAL_AGENT_RESOURCE_TYPE: &str = "ai-agent";
pub const CANONICAL_SELF_HOSTED_LLM_RESOURCE_TYPE: &str = "self-hosted-llm-endpoint";
pub const AI_AGENT_TELEMETRY_DELTA_KV_KEY: &str = "ai-agent-discovery:telemetry-delta:v1";
pub const AI_AGENT_OVERRIDES_KV_KEY: &str = "ai-agent-discovery:overrides:v1";
pub const AI_AGENT_COVERAGE_KV_KEY: &str = "ai-agent-discovery:coverage:v1";
pub const AI_AGENT_CAMPAIGN_KV_KEY: &str = "observation-campaign:source:ai-agent-telemetry-delta";

/// Cloud-neutral compute kind hosting an observed workload agent or inference server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentComputeKind {
    Vm,
    VmScaleSet,
    Kubernetes,
    AppService,
    FunctionApp,
    ContainerApp,
    MlOnlineEndpoint,
    #[default]
    Unknown,
}

/// Classification of the LLM endpoint invoked by a workload agent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmEndpointKind {
    ManagedCloudLlm,
    AiFoundry,
    SelfHostedGpuOpenWeight,
    ExternalCommercialLlm,
    #[default]
    Unknown,
}

/// Serving runtime detected for open-weight or gateway LLM endpoints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenWeightServingEngine {
    Vllm,
    Ollama,
    Sglang,
    Tgi,
    LlamaCpp,
    TensorRtLlm,
    NvidiaNim,
    Triton,
    LiteLlmProxy,
    ManagedProvider,
    #[default]
    Unknown,
}

/// Authentication posture used by a workload when calling an LLM endpoint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmEndpointAuthMode {
    ManagedIdentity,
    ServicePrincipal,
    ApiKey,
    UnauthenticatedInternal,
    #[default]
    Unknown,
}

/// Epistemic confidence grade preserving correlation vs causality separation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentDetectionConfidence {
    Confirmed,
    High,
    Suspected,
    #[default]
    Abstain,
}

impl AgentDetectionConfidence {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::High => "high",
            Self::Suspected => "suspected",
            Self::Abstain => "abstain",
        }
    }
}

/// Rollout lifecycle mode enforcing Shadow-First promotion and audited Human Overrides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRolloutMode {
    #[default]
    Shadow,
    Promoted,
    OverriddenFalsePositive,
    ApprovedInternalEndpoint,
}

/// FDAI three operating governance axes connected to discovered AI agents and GPU endpoints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentGovernanceAxis {
    #[default]
    Resilience,
    ChangeSafety,
    CostGovernance,
}

/// Pantheon ownership stage tags preserving event-bus boundaries across the 15-agent architecture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentDiscoveryPantheonOwner {
    #[default]
    HuginnIngress,
    HeimdallCoverage,
    MuninnOntology,
    OdinDecision,
    // Older records name an owner that is not one of the 15 agents.
    #[serde(alias = "tyr_security")]
    ForsetiRiskGate,
    VarHilApproval,
    ThorExecutor,
    SagaAudit,
    BragiReadOnly,
}

/// Target LLM endpoint invoked by a discovered workload agent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmEndpointTarget {
    pub endpoint_id: String,
    pub endpoint_kind: LlmEndpointKind,
    pub serving_engine: OpenWeightServingEngine,
    pub host_or_resource_ref: String,
    pub port: u16,
    pub provider_sku: String,
    #[serde(default)]
    pub model_hints: Vec<String>,
    pub auth_mode: LlmEndpointAuthMode,
    pub approved: bool,
}

/// Zero-content behavioral metrics aggregated over a 24-hour rolling window.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentBehaviorMetrics24h {
    pub call_count: u64,
    pub avg_loop_depth: u32,
    pub max_loop_depth: u32,
    pub sawtooth_detected: bool,
    pub est_prompt_tokens: u64,
    pub est_completion_tokens: u64,
    pub tool_target_count: u32,
    pub error_429_503_count: u64,
    pub p95_duration_ms: u64,
}

/// Single time-bounded, provenance-bearing detection signal (never contains prompt text or secrets).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentEvidenceItem {
    pub source_tier: String,
    pub signal_kind: String,
    pub weight: u16,
    pub event_time_ms: i64,
    pub recorded_time_ms: i64,
    pub freshness_seconds: u64,
    pub summary: String,
}

/// Three-axis governance finding tied to an agent or self-hosted GPU LLM endpoint.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentGovernanceFinding {
    pub axis: AgentGovernanceAxis,
    pub code: String,
    pub severity: String,
    pub target_resource_id: String,
    pub blast_radius_agents: u32,
    pub recommended_action_type: String,
    pub shadow_only: bool,
    pub owner_agent: AgentDiscoveryPantheonOwner,
    pub summary: String,
}

/// Scoped, policy-as-code Human Override record that preserves original findings in audit history.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDiscoveryOverride {
    pub override_id: String,
    pub target_resource_id: String,
    pub disposition: AgentRolloutMode,
    pub actor_id: String,
    pub reason: String,
    pub expires_at_ms: i64,
}

/// Self-hosted GPU open-weight LLM inference endpoint discovered from inventory and network metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelfHostedGpuEndpointRecord {
    pub resource_id: String,
    pub display_name: String,
    pub subscription_id: String,
    pub resource_group: String,
    pub compute_kind: AgentComputeKind,
    pub provider_sku: String,
    pub serving_engine: OpenWeightServingEngine,
    #[serde(default)]
    pub private_network_refs: Vec<String>,
    #[serde(default)]
    pub exposed_ports: Vec<u16>,
    #[serde(default)]
    pub model_hints: Vec<String>,
    pub dependent_agent_count: u32,
    pub call_count_24h: u64,
    pub is_single_instance: bool,
    pub is_spof: bool,
    pub is_idle_gpu: bool,
    pub approved: bool,
    pub recorded_time_ms: i64,
}

/// Canonical ontology edge emitted by Muninn for discovered agents and GPU endpoints.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentOntologyRelationEdge {
    pub from_id: String,
    pub relation: String,
    pub to_id: String,
    pub recorded_time_ms: i64,
}

/// Canonical discovered workload AI agent record with bitemporal provenance and audit digest.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDiscoveryRecord {
    pub schema_version: String,
    pub agent_id: String,
    pub display_name: String,
    pub host_resource_id: String,
    pub compute_kind: AgentComputeKind,
    pub subscription_id: String,
    pub resource_group: String,
    pub detector_version: String,
    pub rollout_mode: AgentRolloutMode,
    pub confidence: AgentDetectionConfidence,
    pub score: u16,
    pub effective_time_ms: i64,
    pub event_time_ms: i64,
    pub recorded_time_ms: i64,
    pub freshness_seconds: u64,
    pub completeness_pct: u8,
    pub audit_digest_fnv1a: u64,
    pub l3_privacy_excluded: bool,
    #[serde(default)]
    pub target_endpoints: Vec<LlmEndpointTarget>,
    pub behavior: AgentBehaviorMetrics24h,
    #[serde(default)]
    pub evidence: Vec<AgentEvidenceItem>,
    #[serde(default)]
    pub findings: Vec<AgentGovernanceFinding>,
    #[serde(default)]
    pub blind_spots: Vec<String>,
    #[serde(default)]
    pub ontology_edges: Vec<AgentOntologyRelationEdge>,
}

/// Epistemic coverage receipt for multi-subscription AI agent and GPU endpoint discovery.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDiscoveryCoverageReceipt {
    pub subscriptions_scanned: usize,
    pub self_hosted_gpu_endpoints_found: usize,
    pub agents_confirmed: usize,
    pub agents_high: usize,
    pub agents_suspected: usize,
    pub agents_abstained: usize,
    pub l3_privacy_excluded_count: usize,
    pub rollout_mode: AgentRolloutMode,
    #[serde(default)]
    pub blind_spots: Vec<String>,
}

/// Zero-Content L1 behavioral telemetry delta persisted by Log Analytics collectors in `state_kv`
/// and merged into inventory enrichment without ever storing prompt text or PII.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkloadTelemetryDeltaRecord {
    pub resource_id: String,
    #[serde(default)]
    pub app_role_name: String,
    #[serde(default)]
    pub principal_id: String,
    #[serde(default)]
    pub mi_cognitive_audiences: Vec<String>,
    #[serde(default)]
    pub dependency_targets: Vec<String>,
    #[serde(default)]
    pub operation_loop_depths: Vec<u32>,
    #[serde(default)]
    pub tool_target_count: u32,
    #[serde(default)]
    pub vnet_flow_destinations: Vec<(String, u16, u64)>,
    #[serde(default)]
    pub prompt_token_series: Vec<u64>,
    #[serde(default)]
    pub call_count_24h: u64,
    #[serde(default)]
    pub est_prompt_tokens_24h: u64,
    #[serde(default)]
    pub est_completion_tokens_24h: u64,
    #[serde(default)]
    pub error_429_503_count_24h: u64,
    #[serde(default)]
    pub p95_duration_ms: u64,
    #[serde(default)]
    pub auth_mode: LlmEndpointAuthMode,
    #[serde(default)]
    pub event_time_ms: i64,
    #[serde(default)]
    pub observed_surfaces: Vec<String>,
}

/// Persisted rollout mode and audited human override policy stored under `AI_AGENT_OVERRIDES_KV_KEY`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDiscoveryPolicyState {
    #[serde(default)]
    pub default_rollout_mode: AgentRolloutMode,
    #[serde(default)]
    pub overrides: Vec<AgentDiscoveryOverride>,
}

/// Classifies detection confidence while strictly enforcing correlation vs causality separation:
/// indirect-only signals without behavioral loop/sawtooth evidence are capped at `Suspected`
/// and can never promote to `Confirmed` or `High`.
#[must_use]
pub fn classify_agent_confidence(
    raw_score: u16,
    has_behavioral_evidence: bool,
    has_endpoint_evidence: bool,
) -> AgentDetectionConfidence {
    if !has_endpoint_evidence && !has_behavioral_evidence {
        return AgentDetectionConfidence::Abstain;
    }
    let effective_score = if !has_behavioral_evidence {
        raw_score.min(49)
    } else if !has_endpoint_evidence {
        raw_score.min(54)
    } else {
        raw_score.min(100)
    };
    if effective_score >= 80 {
        AgentDetectionConfidence::Confirmed
    } else if effective_score >= 55 {
        AgentDetectionConfidence::High
    } else if effective_score >= 30 {
        AgentDetectionConfidence::Suspected
    } else {
        AgentDetectionConfidence::Abstain
    }
}

/// Returns `true` when resource tags trigger L3 fail-closed telemetry denial per
/// `config/telemetry-privacy-policy.yaml` (`data-classification` or `fdai-log-access`).
#[must_use]
pub fn is_l3_privacy_denied_tags(tags: &[(String, String)]) -> bool {
    tags.iter().any(|(k, v)| {
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim().to_ascii_lowercase();
        (key == "data-classification"
            && matches!(
                val.as_str(),
                "pii" | "pci" | "phi" | "restricted" | "confidential-pii"
            ))
            || (key == "fdai-log-access" && matches!(val.as_str(), "deny" | "blocked"))
    })
}

/// Deterministic FNV-1a 64-bit digest for append-only audit replay of an agent discovery verdict.
#[must_use]
pub fn compute_agent_discovery_digest(
    host_resource_id: &str,
    detector_version: &str,
    confidence: AgentDetectionConfidence,
    score: u16,
) -> u64 {
    let payload = format!(
        "{}|{}|{}|{}",
        host_resource_id.trim().to_ascii_lowercase(),
        detector_version.trim(),
        confidence.as_str(),
        score.min(100),
    );
    canonical_digest_fnv1a64(payload.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indirect_only_signals_never_promote_to_confirmed() {
        assert_eq!(
            classify_agent_confidence(95, false, true),
            AgentDetectionConfidence::Suspected
        );
        assert_eq!(
            classify_agent_confidence(88, true, false),
            AgentDetectionConfidence::Suspected
        );
        assert_eq!(
            classify_agent_confidence(85, true, true),
            AgentDetectionConfidence::Confirmed
        );
        assert_eq!(
            classify_agent_confidence(60, true, true),
            AgentDetectionConfidence::High
        );
        assert_eq!(
            classify_agent_confidence(20, false, false),
            AgentDetectionConfidence::Abstain
        );
    }

    #[test]
    fn l3_privacy_tags_fail_closed_case_insensitively() {
        assert!(is_l3_privacy_denied_tags(&[(
            String::from("Data-Classification"),
            String::from("PII"),
        )]));
        assert!(is_l3_privacy_denied_tags(&[(
            String::from("fdai-log-access"),
            String::from("DENY"),
        )]));
        assert!(!is_l3_privacy_denied_tags(&[(
            String::from("env"),
            String::from("prod"),
        )]));
    }

    #[test]
    fn discovery_digest_is_deterministic_and_non_zero() {
        let a = compute_agent_discovery_digest(
            "/subscriptions/s1/resourceGroups/rg1/providers/Microsoft.Compute/virtualMachines/vm1",
            AI_AGENT_DETECTOR_VERSION,
            AgentDetectionConfidence::Confirmed,
            88,
        );
        let b = compute_agent_discovery_digest(
            "/subscriptions/s1/resourceGroups/rg1/providers/Microsoft.Compute/virtualMachines/vm1",
            AI_AGENT_DETECTOR_VERSION,
            AgentDetectionConfidence::Confirmed,
            88,
        );
        assert_ne!(a, 0);
        assert_eq!(a, b);
    }
}
