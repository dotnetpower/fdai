// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Layer: L6 | Domain: auto_healed
//! Deterministic (T0) Zero-Content AI Agent & Self-Hosted GPU Open-Weight LLM Endpoint
//! Discovery Engine with Three-Axis Governance (Resilience, Change Safety, Cost Governance),
//! Shadow-First rollout, audited Human Overrides, and L3 Privacy Fail-Closed enforcement.
//!
//! Pure Rust, zero I/O, zero `unsafe`, deterministic evaluation.

#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::ai_agent_discovery::{
    classify_agent_confidence, compute_agent_discovery_digest, is_l3_privacy_denied_tags,
    AgentBehaviorMetrics24h, AgentComputeKind, AgentDetectionConfidence,
    AgentDiscoveryCoverageReceipt, AgentDiscoveryOverride, AgentDiscoveryPantheonOwner,
    AgentDiscoveryRecord, AgentEvidenceItem, AgentGovernanceAxis, AgentGovernanceFinding,
    AgentOntologyRelationEdge, AgentRolloutMode, LlmEndpointAuthMode, LlmEndpointKind,
    LlmEndpointTarget, OpenWeightServingEngine, SelfHostedGpuEndpointRecord,
    AI_AGENT_DETECTOR_VERSION, AI_AGENT_DISCOVERY_SCHEMA_VERSION,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const RUNAWAY_LOOP_DEPTH_THRESHOLD: u32 = 8;
pub const RUNAWAY_THROTTLE_ERROR_THRESHOLD: u64 = 15;
pub const RUNAWAY_TOKEN_BURN_24H_THRESHOLD: u64 = 5_000_000;
pub const GPU_SPOF_MIN_DEPENDENT_AGENTS: u32 = 3;
pub const MIN_SAWTOOTH_BASE_TOKENS: u64 = 128;

const OPEN_WEIGHT_PORTS: &[u16] = &[8000, 8001, 11434, 30000, 8080, 4000, 1234, 9000, 8081];

const MANAGED_LLM_HOST_PATTERNS: &[(&str, LlmEndpointKind)] = &[
    ("openai.azure.com", LlmEndpointKind::ManagedCloudLlm),
    ("cognitiveservices.azure.com", LlmEndpointKind::ManagedCloudLlm),
    ("services.ai.azure.com", LlmEndpointKind::AiFoundry),
    ("models.inference.ai.azure.com", LlmEndpointKind::AiFoundry),
    ("inference.ml.azure.com", LlmEndpointKind::AiFoundry),
];

const EXTERNAL_COMMERCIAL_LLM_HOSTS: &[&str] = &[
    "api.openai.com",
    "api.anthropic.com",
    "generativelanguage.googleapis.com",
    "aiplatform.googleapis.com",
    "api.mistral.ai",
    "api.groq.com",
    "openrouter.ai",
    "api.together.ai",
    "api.together.xyz",
    "api.fireworks.ai",
    "api.deepseek.com",
    "api.x.ai",
    "api.cohere.com",
    "api.cohere.ai",
    "router.huggingface.co",
    "integrate.api.nvidia.com",
    "api.perplexity.ai",
];

const MODEL_HINT_TOKENS: &[&str] = &[
    "qwen", "llama", "deepseek", "mistral", "gemma", "phi", "gpt", "claude", "gemini", "mixtral",
];

/// Raw inventory snapshot of a compute resource candidate for self-hosted GPU LLM inference.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputeInventoryCandidate {
    pub resource_id: String,
    pub display_name: String,
    pub subscription_id: String,
    pub resource_group: String,
    pub compute_kind: AgentComputeKind,
    pub provider_sku: String,
    #[serde(default)]
    pub container_images: Vec<String>,
    #[serde(default)]
    pub private_network_refs: Vec<String>,
    #[serde(default)]
    pub exposed_ports: Vec<u16>,
    #[serde(default)]
    pub tags: Vec<(String, String)>,
    pub instance_count: u32,
    pub approved_internal_endpoint: bool,
}

/// Zero-content telemetry observation for a single workload across Tier 0/1/2 surfaces.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkloadTelemetryInput {
    pub host_resource_id: String,
    pub display_name: String,
    pub subscription_id: String,
    pub resource_group: String,
    pub compute_kind: AgentComputeKind,
    #[serde(default)]
    pub tags: Vec<(String, String)>,
    /// Tier 0: Managed Identity / SPN token target audience observed in sign-in logs.
    #[serde(default)]
    pub mi_cognitive_audiences: Vec<String>,
    /// Tier 0: Environment variable KEY NAMES only (never values/secrets).
    #[serde(default)]
    pub env_key_names: Vec<String>,
    /// Tier 1: Outbound targets from approved `AppDependencies.Target` column (host[:port]).
    #[serde(default)]
    pub dependency_targets: Vec<String>,
    /// Tier 1: Number of interleaved `LLM -> Tool -> LLM` cycles observed per `OperationId`.
    #[serde(default)]
    pub operation_loop_depths: Vec<u32>,
    /// Tier 1: Distinct non-LLM tool/storage/API targets called inside the same `OperationId`.
    pub tool_target_count: u32,
    /// Tier 1/2: Aggregate VNet Flow destinations `(dest_ref, dest_port, flow_count)`.
    #[serde(default)]
    pub vnet_flow_destinations: Vec<(String, u16, u64)>,
    /// Tier 1: Ordered 24h prompt token counts from non-PII diagnostic counters for sawtooth detection.
    #[serde(default)]
    pub prompt_token_series: Vec<u64>,
    pub call_count_24h: u64,
    pub est_prompt_tokens_24h: u64,
    pub est_completion_tokens_24h: u64,
    pub error_429_503_count_24h: u64,
    pub p95_duration_ms: u64,
    pub auth_mode: LlmEndpointAuthMode,
    pub effective_time_ms: i64,
    pub event_time_ms: i64,
    pub recorded_time_ms: i64,
    pub freshness_seconds: u64,
    #[serde(default)]
    pub missing_surfaces: Vec<String>,
}

/// Complete deterministic discovery and three-axis governance batch output.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TenantAgentDiscoveryBatch {
    pub self_hosted_gpu_endpoints: Vec<SelfHostedGpuEndpointRecord>,
    pub agents: Vec<AgentDiscoveryRecord>,
    pub gpu_findings: Vec<AgentGovernanceFinding>,
    pub coverage: AgentDiscoveryCoverageReceipt,
}

/// Returns `true` if a cloud-neutral compute SKU or resource profile indicates GPU acceleration.
#[must_use]
pub fn is_gpu_compute_sku(sku: &str) -> bool {
    let low = sku.trim().to_ascii_lowercase();
    if low.is_empty()
        || low.contains("non-gpu")
        || low.contains("no-gpu")
        || low.contains("cpu-only")
    {
        return false;
    }
    low.starts_with("standard_nc")
        || low.starts_with("standard_nd")
        || low.starts_with("standard_nv")
        || low.starts_with("standard_ng")
        || low.contains("nvidia.com/gpu")
        || low.contains("amd.com/gpu")
        || low.contains("consumption-gpu")
        || low.contains("dedicated-gpu")
        || low.contains("gpu-")
        || low.ends_with("-gpu")
}

/// Infers open-weight serving engine from container images, resource names, and exposed ports.
#[must_use]
pub fn infer_open_weight_serving_engine(
    display_name: &str,
    container_images: &[String],
    exposed_ports: &[u16],
) -> OpenWeightServingEngine {
    let mut corpus = display_name.to_ascii_lowercase();
    for img in container_images {
        corpus.push(' ');
        corpus.push_str(&img.to_ascii_lowercase());
    }
    if corpus.contains("vllm") {
        return OpenWeightServingEngine::Vllm;
    }
    if corpus.contains("ollama") || exposed_ports.contains(&11434) {
        return OpenWeightServingEngine::Ollama;
    }
    if corpus.contains("sglang") {
        return OpenWeightServingEngine::Sglang;
    }
    if corpus.contains("text-generation-inference")
        || corpus.split(|c: char| !c.is_ascii_alphanumeric()).any(|tok| tok == "tgi")
    {
        return OpenWeightServingEngine::Tgi;
    }
    if corpus.contains("llama.cpp") || corpus.contains("llamacpp") || corpus.contains("llama-server")
    {
        return OpenWeightServingEngine::LlamaCpp;
    }
    if corpus.contains("tensorrt-llm") || corpus.contains("trt-llm") {
        return OpenWeightServingEngine::TensorRtLlm;
    }
    if corpus.contains("nvcr.io/nim") || corpus.contains("-nim") || corpus.contains("nvidia-nim") {
        return OpenWeightServingEngine::NvidiaNim;
    }
    if corpus.contains("triton") {
        return OpenWeightServingEngine::Triton;
    }
    if corpus.contains("litellm") {
        return OpenWeightServingEngine::LiteLlmProxy;
    }
    OpenWeightServingEngine::Unknown
}

fn extract_model_hints(display_name: &str, container_images: &[String]) -> Vec<String> {
    let mut corpus = display_name.to_ascii_lowercase();
    for img in container_images {
        corpus.push(' ');
        corpus.push_str(&img.to_ascii_lowercase());
    }
    let tokens: Vec<&str> = corpus
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    let mut hints = BTreeSet::new();
    for &tok in MODEL_HINT_TOKENS {
        let matched = tokens.iter().any(|part| {
            *part == tok
                || part
                    .strip_prefix(tok)
                    .is_some_and(|rest| rest.as_bytes().first().is_some_and(u8::is_ascii_digit))
        });
        if matched {
            hints.insert(tok.to_string());
        }
    }
    hints.into_iter().collect()
}

/// Discovers self-hosted GPU open-weight LLM inference servers purely from cloud inventory
/// metadata (never probes arbitrary URLs; honors `allow_discovered_arbitrary_urls: false`).
#[must_use]
pub fn discover_self_hosted_gpu_endpoints(
    candidates: &[ComputeInventoryCandidate],
    recorded_time_ms: i64,
) -> Vec<SelfHostedGpuEndpointRecord> {
    let mut out = Vec::new();
    for c in candidates {
        if is_l3_privacy_denied_tags(&c.tags) {
            continue;
        }
        let has_gpu = is_gpu_compute_sku(&c.provider_sku)
            || c.compute_kind == AgentComputeKind::MlOnlineEndpoint;
        let engine =
            infer_open_weight_serving_engine(&c.display_name, &c.container_images, &c.exposed_ports);
        let has_open_weight_port = c
            .exposed_ports
            .iter()
            .any(|p| OPEN_WEIGHT_PORTS.contains(p));
        let model_hints = extract_model_hints(&c.display_name, &c.container_images);
        let qualifies = has_gpu
            || engine != OpenWeightServingEngine::Unknown
            || (has_open_weight_port && !model_hints.is_empty());
        if !qualifies {
            continue;
        }
        out.push(SelfHostedGpuEndpointRecord {
            resource_id: c.resource_id.clone(),
            display_name: c.display_name.clone(),
            subscription_id: c.subscription_id.clone(),
            resource_group: c.resource_group.clone(),
            compute_kind: c.compute_kind,
            provider_sku: c.provider_sku.clone(),
            serving_engine: engine,
            private_network_refs: c.private_network_refs.clone(),
            exposed_ports: c.exposed_ports.clone(),
            model_hints,
            dependent_agent_count: 0,
            call_count_24h: 0,
            is_single_instance: c.instance_count <= 1,
            is_spof: false,
            is_idle_gpu: has_gpu,
            approved: c.approved_internal_endpoint,
            recorded_time_ms,
        });
    }
    out
}

/// Detects multi-turn agent context accumulation ("sawtooth" prompt token growth followed by reset):
/// requires at least 2 consecutive rising steps (growth >= 15%) followed by a drop >= 35%.
#[must_use]
pub fn detect_prompt_token_sawtooth(series: &[u64]) -> bool {
    if series.len() < 4 {
        return false;
    }
    let mut consecutive_rises: usize = 0;
    for pair in series.windows(2) {
        let prev = pair[0];
        let curr = pair[1];
        if prev >= MIN_SAWTOOTH_BASE_TOKENS
            && curr >= prev.saturating_add((prev * 15) / 100).max(prev + 1)
        {
            consecutive_rises += 1;
        } else if consecutive_rises >= 2
            && prev >= MIN_SAWTOOTH_BASE_TOKENS
            && curr <= (prev * 65) / 100
        {
            return true;
        } else {
            consecutive_rises = 0;
        }
    }
    false
}

/// Returns `true` when an environment variable KEY NAME (never value) indicates LLM endpoint config.
#[must_use]
pub fn is_llm_config_env_key(key: &str) -> bool {
    let up = key.trim().to_ascii_uppercase();
    if up.is_empty()
        || up.contains("TELEMETRY")
        || up.contains("DATABASE")
        || up.contains("STORAGE")
        || up.contains("DOWNLOAD")
    {
        return false;
    }
    let has_provider = [
        "OPENAI",
        "AZURE_OPENAI",
        "ANTHROPIC",
        "GEMINI",
        "VLLM",
        "OLLAMA",
        "SGLANG",
        "LITELLM",
        "LOCAL_LLM",
        "INFERENCE",
        "LLM_",
        "FOUNDRY",
        "DEEPSEEK",
        "MISTRAL",
    ]
    .iter()
    .any(|tok| up.contains(tok));
    let has_endpoint_suffix = [
        "_BASE_URL",
        "_API_BASE",
        "_API_URL",
        "_ENDPOINT",
        "_HOST",
        "_URL",
        "_MODEL",
        "_DEPLOYMENT",
    ]
    .iter()
    .any(|sfx| up.ends_with(sfx));
    has_provider && has_endpoint_suffix
}

fn split_host_port(target: &str) -> (String, u16) {
    let raw = target.trim();
    let low = raw.to_ascii_lowercase();
    let (default_port, trimmed) = if let Some(rest) = low.strip_prefix("http://") {
        (80_u16, rest)
    } else if let Some(rest) = low.strip_prefix("https://") {
        (443_u16, rest)
    } else {
        (443_u16, low.as_str())
    };
    let host_port = trimmed.split(['/', '?', '#']).next().unwrap_or(trimmed);
    if let Some(rest) = host_port.strip_prefix('[') {
        if let Some((h, after)) = rest.split_once(']') {
            let h_clean = h.trim_end_matches('.');
            if let Some(port) = after.strip_prefix(':').and_then(|p| p.parse::<u16>().ok()) {
                return (h_clean.to_string(), port);
            }
            return (h_clean.to_string(), default_port);
        }
    }
    if let Some((h, p)) = host_port.rsplit_once(':') {
        if let Ok(port) = p.parse::<u16>() {
            return (h.trim_end_matches('.').to_string(), port);
        }
    }
    (host_port.trim_end_matches('.').to_string(), default_port)
}

fn match_self_hosted_gpu<'a>(
    host: &str,
    port: u16,
    registry: &'a [SelfHostedGpuEndpointRecord],
) -> Option<&'a SelfHostedGpuEndpointRecord> {
    let h_low = host.trim().to_ascii_lowercase();
    if h_low.is_empty() {
        return None;
    }
    let is_fqdn_or_name = h_low.chars().any(|c| c.is_ascii_alphabetic());
    registry.iter().find(|ep| {
        let ref_match = ep
            .private_network_refs
            .iter()
            .any(|r| r.eq_ignore_ascii_case(&h_low))
            || ep.display_name.eq_ignore_ascii_case(&h_low);
        let port_ok = ep.exposed_ports.is_empty()
            || ep.exposed_ports.contains(&port)
            || OPEN_WEIGHT_PORTS.contains(&port)
            || (is_fqdn_or_name && matches!(port, 80 | 443));
        ref_match && port_ok
    })
}

fn classify_dependency_target(
    raw_target: &str,
    auth_mode: LlmEndpointAuthMode,
    gpu_registry: &[SelfHostedGpuEndpointRecord],
) -> Option<LlmEndpointTarget> {
    let (host, port) = split_host_port(raw_target);
    if host.is_empty() {
        return None;
    }
    if let Some(gpu) = match_self_hosted_gpu(&host, port, gpu_registry) {
        return Some(LlmEndpointTarget {
            endpoint_id: gpu.resource_id.clone(),
            endpoint_kind: LlmEndpointKind::SelfHostedGpuOpenWeight,
            serving_engine: gpu.serving_engine,
            host_or_resource_ref: host,
            port,
            provider_sku: gpu.provider_sku.clone(),
            model_hints: gpu.model_hints.clone(),
            auth_mode,
            approved: gpu.approved,
        });
    }
    for &(suffix, kind) in MANAGED_LLM_HOST_PATTERNS {
        if host == suffix || host.ends_with(&format!(".{suffix}")) {
            return Some(LlmEndpointTarget {
                endpoint_id: format!("managed:{host}"),
                endpoint_kind: kind,
                serving_engine: OpenWeightServingEngine::ManagedProvider,
                host_or_resource_ref: host,
                port,
                provider_sku: String::from("managed-cloud-llm"),
                model_hints: Vec::new(),
                auth_mode,
                approved: true,
            });
        }
    }
    if EXTERNAL_COMMERCIAL_LLM_HOSTS
        .iter()
        .any(|&h| host == h || host.ends_with(&format!(".{h}")))
    {
        return Some(LlmEndpointTarget {
            endpoint_id: format!("external:{host}"),
            endpoint_kind: LlmEndpointKind::ExternalCommercialLlm,
            serving_engine: OpenWeightServingEngine::ManagedProvider,
            host_or_resource_ref: host,
            port,
            provider_sku: String::from("external-commercial-llm"),
            model_hints: Vec::new(),
            auth_mode,
            approved: false,
        });
    }
    None
}

/// Evaluates tenant workloads deterministically (T0) against dynamic self-hosted GPU open-weight
/// endpoints, L1/L2 telemetry surfaces, L3 privacy fail-closed rules, Shadow-First rollout, and
/// audited Human Overrides, emitting three-axis governance findings and ontology edges.
#[must_use]
pub fn evaluate_tenant_ai_agents(
    gpu_candidates: &[ComputeInventoryCandidate],
    workloads: &[WorkloadTelemetryInput],
    overrides: &[AgentDiscoveryOverride],
    default_rollout_mode: AgentRolloutMode,
    now_ms: i64,
) -> TenantAgentDiscoveryBatch {
    let mut gpu_endpoints = discover_self_hosted_gpu_endpoints(gpu_candidates, now_ms);
    for ep in &mut gpu_endpoints {
        if overrides.iter().any(|ov| {
            ov.disposition == AgentRolloutMode::ApprovedInternalEndpoint
                && ov.target_resource_id.eq_ignore_ascii_case(&ep.resource_id)
                && (ov.expires_at_ms == 0 || ov.expires_at_ms > now_ms)
        }) {
            ep.approved = true;
        }
    }
    let mut gpu_dep_counts: BTreeMap<String, (u32, u64)> = BTreeMap::new();
    let mut agents = Vec::new();
    let mut coverage = AgentDiscoveryCoverageReceipt {
        rollout_mode: default_rollout_mode,
        ..Default::default()
    };
    let mut sub_set: BTreeSet<String> = BTreeSet::new();
    let mut global_blind_spots: BTreeSet<String> = BTreeSet::new();

    for w in workloads {
        if !w.subscription_id.is_empty() {
            sub_set.insert(w.subscription_id.clone());
        }
        for bs in &w.missing_surfaces {
            global_blind_spots.insert(bs.clone());
        }

        // L3 Privacy Fail-Closed: zero network/telemetry inference on denied-tag workloads.
        if is_l3_privacy_denied_tags(&w.tags) {
            coverage.l3_privacy_excluded_count += 1;
            coverage.agents_abstained += 1;
            let mut blind = w.missing_surfaces.clone();
            blind.push(String::from("l3_privacy_tag_denied"));
            let digest = compute_agent_discovery_digest(
                &w.host_resource_id,
                AI_AGENT_DETECTOR_VERSION,
                AgentDetectionConfidence::Abstain,
                0,
            );
            agents.push(AgentDiscoveryRecord {
                schema_version: String::from(AI_AGENT_DISCOVERY_SCHEMA_VERSION),
                agent_id: format!("ai-agent:{}", w.host_resource_id),
                display_name: w.display_name.clone(),
                host_resource_id: w.host_resource_id.clone(),
                compute_kind: w.compute_kind,
                subscription_id: w.subscription_id.clone(),
                resource_group: w.resource_group.clone(),
                detector_version: String::from(AI_AGENT_DETECTOR_VERSION),
                rollout_mode: default_rollout_mode,
                confidence: AgentDetectionConfidence::Abstain,
                score: 0,
                effective_time_ms: w.effective_time_ms,
                event_time_ms: w.event_time_ms,
                recorded_time_ms: w.recorded_time_ms,
                freshness_seconds: w.freshness_seconds,
                completeness_pct: 0,
                audit_digest_fnv1a: digest,
                l3_privacy_excluded: true,
                target_endpoints: Vec::new(),
                behavior: AgentBehaviorMetrics24h::default(),
                evidence: Vec::new(),
                findings: Vec::new(),
                blind_spots: blind,
                ontology_edges: Vec::new(),
            });
            continue;
        }

        let mut score: u16 = 0;
        let mut has_endpoint_evidence = false;
        let mut has_behavioral_evidence = false;
        let mut evidence: Vec<AgentEvidenceItem> = Vec::new();
        let mut target_endpoints: Vec<LlmEndpointTarget> = Vec::new();

        // Tier 0: Managed Identity cognitive / AI Foundry token audience (URI or Entra ResourceDisplayName)
        for aud in &w.mi_cognitive_audiences {
            let low = aud.to_ascii_lowercase();
            let is_foundry_or_ml = low.contains("ai.azure")
                || low.contains("ml.azure")
                || low.contains("azure ai")
                || low.contains("ai foundry")
                || low.contains("machine learning");
            let is_cognitive_or_openai = low.contains("cognitiveservices")
                || low.contains("cognitive services")
                || low.contains("openai");
            if is_cognitive_or_openai || is_foundry_or_ml {
                score = score.saturating_add(45);
                has_endpoint_evidence = true;
                evidence.push(AgentEvidenceItem {
                    source_tier: String::from("tier0_identity"),
                    signal_kind: String::from("mi_cognitive_token_signin"),
                    weight: 45,
                    event_time_ms: w.event_time_ms,
                    recorded_time_ms: w.recorded_time_ms,
                    freshness_seconds: w.freshness_seconds,
                    summary: format!("Managed identity token observed for {aud}"),
                });
                if !target_endpoints
                    .iter()
                    .any(|t| t.host_or_resource_ref.eq_ignore_ascii_case(aud))
                {
                    target_endpoints.push(LlmEndpointTarget {
                        endpoint_id: format!("mi-audience:{low}"),
                        endpoint_kind: if is_foundry_or_ml {
                            LlmEndpointKind::AiFoundry
                        } else {
                            LlmEndpointKind::ManagedCloudLlm
                        },
                        serving_engine: OpenWeightServingEngine::ManagedProvider,
                        host_or_resource_ref: aud.clone(),
                        port: 443,
                        provider_sku: String::from("managed-cloud-llm"),
                        model_hints: Vec::new(),
                        auth_mode: LlmEndpointAuthMode::ManagedIdentity,
                        approved: true,
                    });
                }
                break;
            }
        }

        // Tier 0: Environment variable KEY NAMES only (never read values)
        let matched_env_keys: Vec<&String> = w
            .env_key_names
            .iter()
            .filter(|k| is_llm_config_env_key(k))
            .collect();
        if !matched_env_keys.is_empty() {
            score = score.saturating_add(15);
            has_endpoint_evidence = true;
            evidence.push(AgentEvidenceItem {
                source_tier: String::from("tier0_config_metadata"),
                signal_kind: String::from("llm_env_key_names"),
                weight: 15,
                event_time_ms: w.event_time_ms,
                recorded_time_ms: w.recorded_time_ms,
                freshness_seconds: w.freshness_seconds,
                summary: format!(
                    "Matched {} LLM config key name(s) (values unread)",
                    matched_env_keys.len()
                ),
            });
        }

        // Tier 1: Approved L1 AppDependencies.Target matching (managed, external, or self-hosted GPU)
        for dep in &w.dependency_targets {
            if let Some(ep) = classify_dependency_target(dep, w.auth_mode, &gpu_endpoints) {
                if !target_endpoints
                    .iter()
                    .any(|existing| existing.endpoint_id == ep.endpoint_id)
                {
                    let w_pts = match ep.endpoint_kind {
                        LlmEndpointKind::SelfHostedGpuOpenWeight => 40,
                        LlmEndpointKind::ManagedCloudLlm | LlmEndpointKind::AiFoundry => 40,
                        LlmEndpointKind::ExternalCommercialLlm => 40,
                        LlmEndpointKind::Unknown => 20,
                    };
                    score = score.saturating_add(w_pts);
                    has_endpoint_evidence = true;
                    evidence.push(AgentEvidenceItem {
                        source_tier: String::from("tier1_app_dependencies_l1"),
                        signal_kind: format!("dependency_target:{:?}", ep.endpoint_kind),
                        weight: w_pts,
                        event_time_ms: w.event_time_ms,
                        recorded_time_ms: w.recorded_time_ms,
                        freshness_seconds: w.freshness_seconds,
                        summary: format!(
                            "L1 dependency target {}:{} ({:?})",
                            ep.host_or_resource_ref, ep.port, ep.serving_engine
                        ),
                    });
                    target_endpoints.push(ep);
                }
            }
        }

        // Tier 2: VNet Flow Logs aggregate correlation against dynamic self-hosted GPU registry
        for (dest_ref, dest_port, flow_cnt) in &w.vnet_flow_destinations {
            if *flow_cnt == 0 {
                continue;
            }
            if let Some(gpu) = match_self_hosted_gpu(dest_ref, *dest_port, &gpu_endpoints) {
                if !target_endpoints
                    .iter()
                    .any(|existing| existing.endpoint_id == gpu.resource_id)
                {
                    score = score.saturating_add(30);
                    has_endpoint_evidence = true;
                    evidence.push(AgentEvidenceItem {
                        source_tier: String::from("tier2_vnet_flow_aggregate"),
                        signal_kind: String::from("vnet_flow_to_self_hosted_gpu"),
                        weight: 30,
                        event_time_ms: w.event_time_ms,
                        recorded_time_ms: w.recorded_time_ms,
                        freshness_seconds: w.freshness_seconds,
                        summary: format!(
                            "VNet flow ({flow_cnt} flows) to self-hosted GPU {}:{dest_port} ({:?})",
                            gpu.display_name, gpu.serving_engine
                        ),
                    });
                    target_endpoints.push(LlmEndpointTarget {
                        endpoint_id: gpu.resource_id.clone(),
                        endpoint_kind: LlmEndpointKind::SelfHostedGpuOpenWeight,
                        serving_engine: gpu.serving_engine,
                        host_or_resource_ref: dest_ref.clone(),
                        port: *dest_port,
                        provider_sku: gpu.provider_sku.clone(),
                        model_hints: gpu.model_hints.clone(),
                        auth_mode: w.auth_mode,
                        approved: gpu.approved,
                    });
                }
            }
        }

        // Behavioral: OperationId multi-turn loop depth
        let max_loop = w.operation_loop_depths.iter().copied().max().unwrap_or(0);
        let avg_loop = if w.operation_loop_depths.is_empty() {
            0
        } else {
            let sum: u64 = w.operation_loop_depths.iter().map(|&v| u64::from(v)).sum();
            (sum / (w.operation_loop_depths.len() as u64)) as u32
        };
        if max_loop >= 2 {
            score = score.saturating_add(40);
            has_behavioral_evidence = true;
            evidence.push(AgentEvidenceItem {
                source_tier: String::from("tier1_operation_graph"),
                signal_kind: String::from("operation_id_interleaved_llm_tool_loop"),
                weight: 40,
                event_time_ms: w.event_time_ms,
                recorded_time_ms: w.recorded_time_ms,
                freshness_seconds: w.freshness_seconds,
                summary: format!(
                    "Multi-turn LLM/Tool loop observed (avg_depth={avg_loop}, max_depth={max_loop})"
                ),
            });
        }

        // Behavioral: Prompt token sawtooth accumulation & reset
        let sawtooth = detect_prompt_token_sawtooth(&w.prompt_token_series);
        if sawtooth {
            score = score.saturating_add(30);
            has_behavioral_evidence = true;
            evidence.push(AgentEvidenceItem {
                source_tier: String::from("tier1_token_telemetry"),
                signal_kind: String::from("prompt_tokens_sawtooth"),
                weight: 30,
                event_time_ms: w.event_time_ms,
                recorded_time_ms: w.recorded_time_ms,
                freshness_seconds: w.freshness_seconds,
                summary: String::from(
                    "Sawtooth prompt token growth and session reset pattern observed",
                ),
            });
        }

        if w.tool_target_count >= 2 && has_endpoint_evidence {
            score = score.saturating_add(15);
            has_behavioral_evidence = true;
            evidence.push(AgentEvidenceItem {
                source_tier: String::from("tier1_operation_graph"),
                signal_kind: String::from("multi_tool_fanout"),
                weight: 15,
                event_time_ms: w.event_time_ms,
                recorded_time_ms: w.recorded_time_ms,
                freshness_seconds: w.freshness_seconds,
                summary: format!(
                    "Concurrent fan-out to {} distinct non-LLM tool targets",
                    w.tool_target_count
                ),
            });
        }

        let capped_score = score.min(100);
        let confidence =
            classify_agent_confidence(capped_score, has_behavioral_evidence, has_endpoint_evidence);

        // Apply active audited Human Override without erasing raw evidence or audit digest.
        let active_override = overrides.iter().find(|ov| {
            ov.target_resource_id
                .eq_ignore_ascii_case(&w.host_resource_id)
                && (ov.expires_at_ms == 0 || ov.expires_at_ms > now_ms)
        });
        let rollout_mode = active_override
            .map(|ov| ov.disposition)
            .unwrap_or(default_rollout_mode);

        // Update dependent agent counts for self-hosted GPU endpoints (skip overridden false positives).
        if confidence != AgentDetectionConfidence::Abstain
            && rollout_mode != AgentRolloutMode::OverriddenFalsePositive
        {
            for ep in &target_endpoints {
                if ep.endpoint_kind == LlmEndpointKind::SelfHostedGpuOpenWeight {
                    let entry = gpu_dep_counts.entry(ep.endpoint_id.clone()).or_insert((0, 0));
                    entry.0 = entry.0.saturating_add(1);
                    entry.1 = entry.1.saturating_add(w.call_count_24h);
                }
            }
        }

        match confidence {
            AgentDetectionConfidence::Confirmed => coverage.agents_confirmed += 1,
            AgentDetectionConfidence::High => coverage.agents_high += 1,
            AgentDetectionConfidence::Suspected => coverage.agents_suspected += 1,
            AgentDetectionConfidence::Abstain => coverage.agents_abstained += 1,
        }

        let behavior = AgentBehaviorMetrics24h {
            call_count: w.call_count_24h,
            avg_loop_depth: avg_loop,
            max_loop_depth: max_loop,
            sawtooth_detected: sawtooth,
            est_prompt_tokens: w.est_prompt_tokens_24h,
            est_completion_tokens: w.est_completion_tokens_24h,
            tool_target_count: w.tool_target_count,
            error_429_503_count: w.error_429_503_count_24h,
            p95_duration_ms: w.p95_duration_ms,
        };

        let findings = evaluate_agent_three_axis_findings(
            &w.host_resource_id,
            confidence,
            rollout_mode,
            &target_endpoints,
            &behavior,
        );

        let agent_id = format!("ai-agent:{}", w.host_resource_id);
        let mut edges = Vec::new();
        if confidence != AgentDetectionConfidence::Abstain {
            edges.push(AgentOntologyRelationEdge {
                from_id: agent_id.clone(),
                relation: String::from("HOSTED_ON"),
                to_id: w.host_resource_id.clone(),
                recorded_time_ms: w.recorded_time_ms,
            });
            for ep in &target_endpoints {
                edges.push(AgentOntologyRelationEdge {
                    from_id: agent_id.clone(),
                    relation: String::from("CALLS_LLM"),
                    to_id: ep.endpoint_id.clone(),
                    recorded_time_ms: w.recorded_time_ms,
                });
            }
        }

        let total_surfaces = 4_usize;
        let missing = w.missing_surfaces.len().min(total_surfaces);
        let completeness_pct = (((total_surfaces - missing) * 100) / total_surfaces) as u8;
        let audit_digest_fnv1a = compute_agent_discovery_digest(
            &w.host_resource_id,
            AI_AGENT_DETECTOR_VERSION,
            confidence,
            capped_score,
        );

        agents.push(AgentDiscoveryRecord {
            schema_version: String::from(AI_AGENT_DISCOVERY_SCHEMA_VERSION),
            agent_id,
            display_name: w.display_name.clone(),
            host_resource_id: w.host_resource_id.clone(),
            compute_kind: w.compute_kind,
            subscription_id: w.subscription_id.clone(),
            resource_group: w.resource_group.clone(),
            detector_version: String::from(AI_AGENT_DETECTOR_VERSION),
            rollout_mode,
            confidence,
            score: capped_score,
            effective_time_ms: w.effective_time_ms,
            event_time_ms: w.event_time_ms,
            recorded_time_ms: w.recorded_time_ms,
            freshness_seconds: w.freshness_seconds,
            completeness_pct,
            audit_digest_fnv1a,
            l3_privacy_excluded: false,
            target_endpoints,
            behavior,
            evidence,
            findings,
            blind_spots: w.missing_surfaces.clone(),
            ontology_edges: edges,
        });
    }

    // Finalize self-hosted GPU SPOF & idle GPU governance findings.
    let mut gpu_findings = Vec::new();
    let shadow_only = default_rollout_mode == AgentRolloutMode::Shadow;
    for ep in &mut gpu_endpoints {
        if !ep.subscription_id.is_empty() {
            sub_set.insert(ep.subscription_id.clone());
        }
        if let Some(&(dep_cnt, calls)) = gpu_dep_counts.get(&ep.resource_id) {
            ep.dependent_agent_count = dep_cnt;
            ep.call_count_24h = calls;
        }
        ep.is_spof = ep.is_single_instance && ep.dependent_agent_count >= GPU_SPOF_MIN_DEPENDENT_AGENTS;
        ep.is_idle_gpu = is_gpu_compute_sku(&ep.provider_sku)
            && ep.dependent_agent_count == 0
            && ep.call_count_24h == 0;

        if ep.is_spof {
            gpu_findings.push(AgentGovernanceFinding {
                axis: AgentGovernanceAxis::Resilience,
                code: String::from("SELF_HOSTED_GPU_SPOF"),
                severity: String::from("high"),
                target_resource_id: ep.resource_id.clone(),
                blast_radius_agents: ep.dependent_agent_count,
                recommended_action_type: String::from("tool.file-resilience-followup"),
                shadow_only,
                owner_agent: AgentDiscoveryPantheonOwner::OdinDecision,
                summary: format!(
                    "Single-instance GPU inference node {} ({:?}) serves {} dependent AI agents",
                    ep.display_name, ep.serving_engine, ep.dependent_agent_count
                ),
            });
        }
        if ep.dependent_agent_count > 0 {
            gpu_findings.push(AgentGovernanceFinding {
                axis: AgentGovernanceAxis::ChangeSafety,
                code: String::from("GPU_ENDPOINT_CHANGE_BLAST_RADIUS"),
                severity: if ep.dependent_agent_count >= GPU_SPOF_MIN_DEPENDENT_AGENTS {
                    String::from("high")
                } else {
                    String::from("medium")
                },
                target_resource_id: ep.resource_id.clone(),
                blast_radius_agents: ep.dependent_agent_count,
                recommended_action_type: String::from("tool.change-impact-assessment"),
                shadow_only,
                owner_agent: AgentDiscoveryPantheonOwner::ForsetiRiskGate,
                summary: format!(
                    "Changes to GPU inference endpoint {} impact {} downstream AI agent(s)",
                    ep.display_name, ep.dependent_agent_count
                ),
            });
        }
        if ep.is_idle_gpu {
            gpu_findings.push(AgentGovernanceFinding {
                axis: AgentGovernanceAxis::CostGovernance,
                code: String::from("IDLE_GPU_INFERENCE_NODE"),
                severity: String::from("medium"),
                target_resource_id: ep.resource_id.clone(),
                blast_radius_agents: 0,
                recommended_action_type: String::from("tool.cost-rightsizing-recommendation"),
                shadow_only,
                owner_agent: AgentDiscoveryPantheonOwner::OdinDecision,
                summary: format!(
                    "GPU inference resource {} ({}) has 0 dependent agents and 0 calls in 24h",
                    ep.display_name, ep.provider_sku
                ),
            });
        }
    }

    coverage.subscriptions_scanned = sub_set.len();
    coverage.self_hosted_gpu_endpoints_found = gpu_endpoints.len();
    coverage.blind_spots = global_blind_spots.into_iter().collect();

    TenantAgentDiscoveryBatch {
        self_hosted_gpu_endpoints: gpu_endpoints,
        agents,
        gpu_findings,
        coverage,
    }
}

fn evaluate_agent_three_axis_findings(
    host_resource_id: &str,
    confidence: AgentDetectionConfidence,
    rollout_mode: AgentRolloutMode,
    endpoints: &[LlmEndpointTarget],
    behavior: &AgentBehaviorMetrics24h,
) -> Vec<AgentGovernanceFinding> {
    if confidence == AgentDetectionConfidence::Abstain
        || rollout_mode == AgentRolloutMode::OverriddenFalsePositive
    {
        return Vec::new();
    }
    let shadow_only = rollout_mode == AgentRolloutMode::Shadow;
    let mut findings = Vec::new();

    // Resilience: Runaway agent loop or throttling cascade
    if behavior.max_loop_depth >= RUNAWAY_LOOP_DEPTH_THRESHOLD
        || behavior.error_429_503_count >= RUNAWAY_THROTTLE_ERROR_THRESHOLD
    {
        findings.push(AgentGovernanceFinding {
            axis: AgentGovernanceAxis::Resilience,
            code: String::from("AGENT_RUNAWAY_LOOP"),
            severity: String::from("high"),
            target_resource_id: host_resource_id.to_string(),
            blast_radius_agents: 1,
            recommended_action_type: String::from("tool.file-resilience-followup"),
            shadow_only,
            owner_agent: AgentDiscoveryPantheonOwner::OdinDecision,
            summary: format!(
                "Agent loop depth ({}) or 429/503 throttle cascade ({}) exceeded resilience guard",
                behavior.max_loop_depth, behavior.error_429_503_count
            ),
        });
    }

    // Change Safety / Security: Unapproved external or shadow AI endpoint
    let approved_by_override = rollout_mode == AgentRolloutMode::ApprovedInternalEndpoint;
    if !approved_by_override
        && endpoints
            .iter()
            .any(|ep| !ep.approved || ep.endpoint_kind == LlmEndpointKind::ExternalCommercialLlm)
    {
        findings.push(AgentGovernanceFinding {
            axis: AgentGovernanceAxis::ChangeSafety,
            code: String::from("SHADOW_AI_UNAPPROVED_ENDPOINT"),
            severity: String::from("critical"),
            target_resource_id: host_resource_id.to_string(),
            blast_radius_agents: 1,
            recommended_action_type: String::from("tool.file-security-followup"),
            shadow_only,
            owner_agent: AgentDiscoveryPantheonOwner::ForsetiRiskGate,
            summary: String::from(
                "Workload agent invokes an unapproved or external commercial LLM endpoint (AP-15/AP-19)",
            ),
        });
    }

    // Change Safety / Security: Non-keyless auth posture
    if endpoints.iter().any(|ep| {
        matches!(
            ep.auth_mode,
            LlmEndpointAuthMode::ApiKey | LlmEndpointAuthMode::UnauthenticatedInternal
        )
    }) {
        findings.push(AgentGovernanceFinding {
            axis: AgentGovernanceAxis::ChangeSafety,
            code: String::from("AGENT_NON_KEYLESS_AUTH"),
            severity: String::from("medium"),
            target_resource_id: host_resource_id.to_string(),
            blast_radius_agents: 1,
            recommended_action_type: String::from("tool.file-security-followup"),
            shadow_only,
            owner_agent: AgentDiscoveryPantheonOwner::ForsetiRiskGate,
            summary: String::from(
                "Workload agent accesses LLM endpoint without keyless Managed Identity",
            ),
        });
    }

    // Cost Governance: Runaway 24h token burn
    let total_tokens = behavior
        .est_prompt_tokens
        .saturating_add(behavior.est_completion_tokens);
    if total_tokens >= RUNAWAY_TOKEN_BURN_24H_THRESHOLD {
        findings.push(AgentGovernanceFinding {
            axis: AgentGovernanceAxis::CostGovernance,
            code: String::from("AGENT_RUNAWAY_TOKEN_BURN"),
            severity: String::from("high"),
            target_resource_id: host_resource_id.to_string(),
            blast_radius_agents: 1,
            recommended_action_type: String::from("tool.cost-anomaly-followup"),
            shadow_only,
            owner_agent: AgentDiscoveryPantheonOwner::OdinDecision,
            summary: format!(
                "Agent 24h estimated token burn ({total_tokens}) exceeded cost governance guardrail"
            ),
        });
    }

    findings
}

/// Projects an `AgentDiscoveryRecord` into the `properties.agent_profile` JSON object stored on
/// the host resource in `ontology_resource` so `/overview/resources` displays AI Agents without
/// double-counting physical cloud resources.
#[must_use]
pub fn build_agent_ontology_profile_json(record: &AgentDiscoveryRecord) -> Value {
    json!({
        "agent_id": record.agent_id,
        "detector_version": record.detector_version,
        "rollout_mode": record.rollout_mode,
        "confidence": record.confidence.as_str(),
        "score": record.score,
        "compute_kind": record.compute_kind,
        "host_resource_id": record.host_resource_id,
        "effective_time_ms": record.effective_time_ms,
        "event_time_ms": record.event_time_ms,
        "recorded_time_ms": record.recorded_time_ms,
        "freshness_seconds": record.freshness_seconds,
        "completeness_pct": record.completeness_pct,
        "audit_digest_fnv1a": record.audit_digest_fnv1a,
        "l3_privacy_excluded": record.l3_privacy_excluded,
        "target_endpoints": record.target_endpoints,
        "behavior": record.behavior,
        "evidence": record.evidence,
        "findings": record.findings,
        "blind_spots": record.blind_spots,
        "pantheon_owners": {
            "ingress": "Huginn",
            "coverage": "Heimdall",
            "ontology": "Muninn",
            "decision": "Odin",
            "security": "Forseti",
            "audit": "Saga",
            "presentation": "Bragi"
        }
    })
}

/// Projects a discovered `SelfHostedGpuEndpointRecord` and its matching three-axis findings into
/// `properties.self_hosted_llm_profile` on the host GPU compute resource in `ontology_resource`
/// so `/overview/resources` displays self-hosted open-weight LLM servers without inflating counts.
#[must_use]
pub fn build_self_hosted_gpu_ontology_profile_json(
    endpoint: &SelfHostedGpuEndpointRecord,
    gpu_findings: &[AgentGovernanceFinding],
) -> Value {
    let matched_findings: Vec<&AgentGovernanceFinding> = gpu_findings
        .iter()
        .filter(|f| f.target_resource_id == endpoint.resource_id)
        .collect();
    json!({
        "resource_id": endpoint.resource_id,
        "display_name": endpoint.display_name,
        "compute_kind": endpoint.compute_kind,
        "provider_sku": endpoint.provider_sku,
        "serving_engine": endpoint.serving_engine,
        "private_network_refs": endpoint.private_network_refs,
        "exposed_ports": endpoint.exposed_ports,
        "model_hints": endpoint.model_hints,
        "dependent_agent_count": endpoint.dependent_agent_count,
        "call_count_24h": endpoint.call_count_24h,
        "is_single_instance": endpoint.is_single_instance,
        "is_spof": endpoint.is_spof,
        "is_idle_gpu": endpoint.is_idle_gpu,
        "approved": endpoint.approved,
        "recorded_time_ms": endpoint.recorded_time_ms,
        "findings": matched_findings,
        "pantheon_owners": {
            "ingress": "Huginn",
            "coverage": "Heimdall",
            "ontology": "Muninn",
            "decision": "Odin",
            "security": "Forseti",
            "audit": "Saga",
            "presentation": "Bragi"
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_open_weight_vllm_and_ollama_agents_detected_with_spof_and_idle_gpu() {
        let gpu_candidates = vec![
            ComputeInventoryCandidate {
                resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.Compute/virtualMachines/vm-gpu-vllm-01"),
                display_name: String::from("vm-gpu-vllm-01"),
                subscription_id: String::from("sub-1"),
                resource_group: String::from("rg-ai"),
                compute_kind: AgentComputeKind::Vm,
                provider_sku: String::from("Standard_NC24ads_A100_v4"),
                container_images: vec![String::from("vllm/vllm-openai:v0.6.3-qwen2.5")],
                private_network_refs: vec![String::from("10.24.3.15"), String::from("vllm-01.internal")],
                exposed_ports: vec![8000],
                tags: vec![],
                instance_count: 1,
                approved_internal_endpoint: true,
            },
            ComputeInventoryCandidate {
                resource_id: String::from("/subscriptions/sub-2/resourceGroups/rg-ml/providers/Microsoft.Compute/virtualMachines/vm-gpu-idle-02"),
                display_name: String::from("vm-gpu-idle-02"),
                subscription_id: String::from("sub-2"),
                resource_group: String::from("rg-ml"),
                compute_kind: AgentComputeKind::Vm,
                provider_sku: String::from("Standard_ND96asr_v4"),
                container_images: vec![String::from("ollama/ollama:latest")],
                private_network_refs: vec![String::from("10.25.0.9")],
                exposed_ports: vec![11434],
                tags: vec![],
                instance_count: 1,
                approved_internal_endpoint: true,
            },
        ];

        let mk_agent = |name: &str, kind: AgentComputeKind, loop_d: u32, tokens: u64| WorkloadTelemetryInput {
            host_resource_id: format!("/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.Web/sites/{name}"),
            display_name: name.to_string(),
            subscription_id: String::from("sub-1"),
            resource_group: String::from("rg-app"),
            compute_kind: kind,
            tags: vec![],
            mi_cognitive_audiences: vec![],
            env_key_names: vec![String::from("VLLM_BASE_URL")],
            dependency_targets: vec![String::from("10.24.3.15:8000")],
            operation_loop_depths: vec![loop_d, loop_d + 1],
            tool_target_count: 3,
            vnet_flow_destinations: vec![(String::from("10.24.3.15"), 8000, 120)],
            prompt_token_series: vec![1000, 1600, 2400, 900],
            call_count_24h: 420,
            est_prompt_tokens_24h: tokens,
            est_completion_tokens_24h: 100_000,
            error_429_503_count_24h: 0,
            p95_duration_ms: 4200,
            auth_mode: LlmEndpointAuthMode::ApiKey,
            effective_time_ms: 1_700_000_000_000,
            event_time_ms: 1_700_000_000_000,
            recorded_time_ms: 1_700_000_001_000,
            freshness_seconds: 15,
            missing_surfaces: vec![],
        };

        let workloads = vec![
            mk_agent("func-triage-agent", AgentComputeKind::FunctionApp, 3, 250_000),
            mk_agent("app-support-agent", AgentComputeKind::AppService, 9, 6_000_000),
            mk_agent("aca-ops-agent", AgentComputeKind::ContainerApp, 2, 180_000),
        ];

        let batch = evaluate_tenant_ai_agents(
            &gpu_candidates,
            &workloads,
            &[],
            AgentRolloutMode::Shadow,
            1_700_000_005_000,
        );

        assert_eq!(batch.self_hosted_gpu_endpoints.len(), 2);
        assert_eq!(batch.coverage.agents_confirmed, 3);
        // vLLM GPU node has 3 dependent agents on single instance -> SPOF
        assert!(batch.gpu_findings.iter().any(|f| f.code == "SELF_HOSTED_GPU_SPOF" && f.shadow_only));
        // Second GPU node has 0 agents & 0 calls -> IDLE_GPU_INFERENCE_NODE
        assert!(batch.gpu_findings.iter().any(|f| f.code == "IDLE_GPU_INFERENCE_NODE" && f.shadow_only));
        // app-support-agent triggers runaway loop + runaway token burn in shadow mode
        let Some(support) = batch.agents.iter().find(|a| a.display_name == "app-support-agent") else {
            panic!("app-support-agent should be discovered");
        };
        assert!(support.findings.iter().any(|f| f.code == "AGENT_RUNAWAY_LOOP" && f.shadow_only));
        assert!(support.findings.iter().any(|f| f.code == "AGENT_RUNAWAY_TOKEN_BURN" && f.shadow_only));
        let profile = build_agent_ontology_profile_json(support);
        assert_eq!(profile["confidence"], "confirmed");
        assert_eq!(profile["pantheon_owners"]["ontology"], "Muninn");
        let gpu_profile = build_self_hosted_gpu_ontology_profile_json(
            &batch.self_hosted_gpu_endpoints[0],
            &batch.gpu_findings,
        );
        assert_eq!(gpu_profile["is_spof"], true);
        assert_eq!(gpu_profile["dependent_agent_count"], 3);
    }

    #[test]
    fn l3_privacy_tags_fail_closed_and_indirect_only_signals_clamp_to_suspected() {
        let workloads = vec![
            WorkloadTelemetryInput {
                host_resource_id: String::from("/subscriptions/s1/rg/r1/sites/pii-app"),
                display_name: String::from("pii-app"),
                subscription_id: String::from("s1"),
                resource_group: String::from("r1"),
                compute_kind: AgentComputeKind::AppService,
                tags: vec![(String::from("data-classification"), String::from("pii"))],
                dependency_targets: vec![String::from("api.openai.com")],
                operation_loop_depths: vec![4],
                ..Default::default()
            },
            WorkloadTelemetryInput {
                host_resource_id: String::from("/subscriptions/s1/rg/r1/sites/env-only-app"),
                display_name: String::from("env-only-app"),
                subscription_id: String::from("s1"),
                resource_group: String::from("r1"),
                compute_kind: AgentComputeKind::FunctionApp,
                env_key_names: vec![String::from("OPENAI_BASE_URL")],
                dependency_targets: vec![String::from("api.openai.com")],
                // No loop depth, no sawtooth, no tool fanout -> indirect endpoint correlation only
                ..Default::default()
            },
        ];

        let batch = evaluate_tenant_ai_agents(&[], &workloads, &[], AgentRolloutMode::Shadow, 1000);
        assert_eq!(batch.coverage.l3_privacy_excluded_count, 1);
        assert_eq!(batch.agents[0].confidence, AgentDetectionConfidence::Abstain);
        assert!(batch.agents[0].l3_privacy_excluded);
        assert_eq!(batch.agents[1].confidence, AgentDetectionConfidence::Suspected);
    }

    #[test]
    fn human_override_suppresses_false_positive_without_erasing_evidence() {
        let workloads = vec![WorkloadTelemetryInput {
            host_resource_id: String::from("/subscriptions/s1/rg/r1/sites/batch-translator"),
            display_name: String::from("batch-translator"),
            subscription_id: String::from("s1"),
            resource_group: String::from("r1"),
            compute_kind: AgentComputeKind::AppService,
            dependency_targets: vec![String::from("api.openai.com")],
            operation_loop_depths: vec![3],
            ..Default::default()
        }];
        let overrides = vec![AgentDiscoveryOverride {
            override_id: String::from("ov-1"),
            target_resource_id: String::from("/subscriptions/s1/rg/r1/sites/batch-translator"),
            disposition: AgentRolloutMode::OverriddenFalsePositive,
            actor_id: String::from("operator@example.com"),
            reason: String::from("Deterministic batch translation job, not an autonomous agent"),
            expires_at_ms: 9_999_999_999_999,
        }];
        let batch = evaluate_tenant_ai_agents(&[], &workloads, &overrides, AgentRolloutMode::Promoted, 1000);
        assert_eq!(batch.agents[0].rollout_mode, AgentRolloutMode::OverriddenFalsePositive);
        assert!(!batch.agents[0].evidence.is_empty(), "evidence must remain preserved for Saga audit");
        assert!(batch.agents[0].findings.is_empty(), "override must suppress downstream findings");
    }

    #[test]
    fn https_ingress_proxied_gpu_open_weight_host_and_sawtooth_noise_hardening() {
        assert!(!detect_prompt_token_sawtooth(&[40, 60, 90, 20]));
        assert!(detect_prompt_token_sawtooth(&[512, 820, 1400, 480]));

        let gpu = vec![ComputeInventoryCandidate {
            resource_id: String::from("/subscriptions/s1/rg/rg-gpu/providers/Microsoft.Compute/virtualMachines/vm-sglang-01"),
            display_name: String::from("vm-sglang-01"),
            subscription_id: String::from("s1"),
            resource_group: String::from("rg-gpu"),
            compute_kind: AgentComputeKind::Vm,
            provider_sku: String::from("Standard_NC40ads_H100_v5"),
            container_images: vec![String::from("lmsysorg/sglang:v0.4")],
            private_network_refs: vec![String::from("sglang-prod.internal"), String::from("fd00::10")],
            exposed_ports: vec![30000],
            tags: vec![],
            instance_count: 2,
            approved_internal_endpoint: true,
        }];
        let workloads = vec![WorkloadTelemetryInput {
            host_resource_id: String::from("/subscriptions/s1/rg/rg-app/providers/Microsoft.Web/sites/app-https-proxy"),
            display_name: String::from("app-https-proxy"),
            subscription_id: String::from("s1"),
            resource_group: String::from("rg-app"),
            compute_kind: AgentComputeKind::AppService,
            dependency_targets: vec![
                String::from("https://sglang-prod.internal/v1/chat/completions"),
                String::from("http://[fd00::10]:30000/v1/chat/completions"),
            ],
            operation_loop_depths: vec![3],
            prompt_token_series: vec![512, 900, 1500, 500],
            ..Default::default()
        }];
        let batch = evaluate_tenant_ai_agents(&gpu, &workloads, &[], AgentRolloutMode::Shadow, 2000);
        assert_eq!(batch.agents[0].confidence, AgentDetectionConfidence::Confirmed);
        assert_eq!(batch.agents[0].target_endpoints[0].serving_engine, OpenWeightServingEngine::Sglang);
    }

    #[test]
    fn entra_mi_display_names_and_gpu_approved_override_work_end_to_end() {
        let now_ms = 1_700_000_000_000_i64;
        let gpu_id = String::from("/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.Compute/virtualMachines/vm-gpu-tagless");
        let gpu = ComputeInventoryCandidate {
            resource_id: gpu_id.clone(),
            display_name: String::from("vm-gpu-tagless"),
            subscription_id: String::from("sub-1"),
            resource_group: String::from("rg-ai"),
            compute_kind: AgentComputeKind::Vm,
            provider_sku: String::from("Standard_NC24ads_A100_v4"),
            container_images: vec![String::from("vllm/vllm-openai:v0.6.4")],
            private_network_refs: vec![String::from("10.10.2.20")],
            exposed_ports: vec![8000],
            tags: Vec::new(),
            instance_count: 2,
            approved_internal_endpoint: false,
        };
        let workload = WorkloadTelemetryInput {
            host_resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.Web/sites/app-entra-display"),
            display_name: String::from("app-entra-display"),
            subscription_id: String::from("sub-1"),
            resource_group: String::from("rg-ai"),
            compute_kind: AgentComputeKind::AppService,
            tags: Vec::new(),
            mi_cognitive_audiences: vec![String::from("Microsoft Cognitive Services")],
            env_key_names: Vec::new(),
            dependency_targets: vec![String::from("10.10.2.20:8000")],
            operation_loop_depths: vec![3, 5],
            tool_target_count: 2,
            vnet_flow_destinations: Vec::new(),
            prompt_token_series: vec![500, 900, 1400, 400],
            call_count_24h: 120,
            est_prompt_tokens_24h: 180_000,
            est_completion_tokens_24h: 42_000,
            error_429_503_count_24h: 0,
            p95_duration_ms: 620,
            auth_mode: LlmEndpointAuthMode::ManagedIdentity,
            effective_time_ms: now_ms,
            event_time_ms: now_ms,
            recorded_time_ms: now_ms,
            freshness_seconds: 15,
            missing_surfaces: Vec::new(),
        };
        let overrides = vec![AgentDiscoveryOverride {
            override_id: String::from("ov-gpu-approved-1"),
            target_resource_id: gpu_id.clone(),
            disposition: AgentRolloutMode::ApprovedInternalEndpoint,
            actor_id: String::from("owner@contoso.test"),
            reason: String::from("Approved internal vLLM inference cluster"),
            expires_at_ms: now_ms + 86_400_000,
        }];
        let batch = evaluate_tenant_ai_agents(
            &[gpu],
            &[workload],
            &overrides,
            AgentRolloutMode::Promoted,
            now_ms,
        );
        assert_eq!(batch.self_hosted_gpu_endpoints.len(), 1);
        assert!(batch.self_hosted_gpu_endpoints[0].approved);
        assert_eq!(batch.agents.len(), 1);
        assert!(batch.agents[0].evidence.iter().any(|e| e.signal_kind == "mi_cognitive_token_signin"));
        assert!(!batch.agents[0].findings.iter().any(|f| f.code == "UNAPPROVED_SELF_HOSTED_GPU_ENDPOINT"));
    }

    #[test]
    fn rejects_tgi_substring_and_bare_generic_port_false_positives() {
        let non_llm_candidates = vec![
            ComputeInventoryCandidate {
                resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.Compute/virtualMachines/vm-postgis-db"),
                display_name: String::from("vm-postgis-db"),
                subscription_id: String::from("sub-1"),
                resource_group: String::from("rg-app"),
                compute_kind: AgentComputeKind::Vm,
                provider_sku: String::from("Standard_D4s_v5"),
                container_images: vec![String::from("postgis/postgis:16-3.4")],
                private_network_refs: vec![String::from("10.1.0.10")],
                exposed_ports: vec![5432, 4000],
                tags: Vec::new(),
                instance_count: 1,
                approved_internal_endpoint: false,
            },
            ComputeInventoryCandidate {
                resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg-app/providers/Microsoft.ContainerService/managedClusters/aks-outgoing-web"),
                display_name: String::from("aks-outgoing-web"),
                subscription_id: String::from("sub-1"),
                resource_group: String::from("rg-app"),
                compute_kind: AgentComputeKind::Kubernetes,
                provider_sku: String::from("Standard_D8s_v5"),
                container_images: vec![String::from("registry.contoso.test/web/widget-api:1.2")],
                private_network_refs: vec![String::from("10.1.0.20")],
                exposed_ports: vec![30000, 8080],
                tags: Vec::new(),
                instance_count: 3,
                approved_internal_endpoint: false,
            },
        ];
        let discovered = discover_self_hosted_gpu_endpoints(&non_llm_candidates, 1_700_000_000_000);
        assert!(discovered.is_empty(), "non-LLM postgis/widget hosts on ports 4000/30000 must not false-positive: {discovered:?}");

        assert_eq!(
            infer_open_weight_serving_engine("gpu-tgi-01", &[], &[8080]),
            OpenWeightServingEngine::Tgi
        );
        assert_eq!(
            infer_open_weight_serving_engine("llm-proxy", &[String::from("ghcr.io/berriai/litellm:main")], &[4000]),
            OpenWeightServingEngine::LiteLlmProxy
        );
        assert_eq!(
            infer_open_weight_serving_engine("sglang-router", &[], &[30000]),
            OpenWeightServingEngine::Sglang
        );

        // Layer 18 FP fix: `graphics-api` / `dolphin-web` on port 8080 must NOT match `phi` substring,
        // and `non-gpu-pool` must NOT match `is_gpu_compute_sku`.
        assert!(!is_gpu_compute_sku("non-gpu-pool"));
        assert!(!is_gpu_compute_sku("cpu-only-gpu-free"));
        let graphics_candidate = ComputeInventoryCandidate {
            resource_id: String::from("/subscriptions/sub-1/resourceGroups/rg-web/providers/Microsoft.App/containerApps/graphics-dolphin-api"),
            display_name: String::from("graphics-dolphin-api"),
            subscription_id: String::from("sub-1"),
            resource_group: String::from("rg-web"),
            compute_kind: AgentComputeKind::ContainerApp,
            provider_sku: String::from("Consumption"),
            container_images: vec![String::from("myacr.azurecr.io/sophia-graphics:1.2")],
            private_network_refs: vec![String::from("10.1.0.50")],
            exposed_ports: vec![8080],
            tags: Vec::new(),
            instance_count: 2,
            approved_internal_endpoint: false,
        };
        assert!(
            discover_self_hosted_gpu_endpoints(&[graphics_candidate], 1_700_000_000_000).is_empty(),
            "graphics/dolphin/sophia must not FP against `phi` model hint"
        );

        // Layer 18 FN fix: uppercase scheme + trailing dot + query string must still detect external LLM
        let classified = classify_dependency_target(
            "HTTPS://api.openai.com./v1/chat/completions?api-version=2025",
            LlmEndpointAuthMode::ApiKey,
            &[],
        );
        assert!(
            classified.is_some_and(|ep| ep.endpoint_kind == LlmEndpointKind::ExternalCommercialLlm),
            "Uppercase HTTPS:// with trailing dot must still classify external commercial LLM"
        );
    }
}
