// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Situation-aware model priority routing, SLO-threshold failover, hysteresis recovery,
//! passive HTTP 429/5xx circuit breaking, and T1/T2 deep-reasoning pool isolation.
//!
//! Constitution & safety invariants:
//! - Model switching only governs inference candidate selection, never execution authority.
//! - Mixed-model publisher separation is enforced when `excluded_publisher` is supplied.
//! - Healthy primary models remain pinned within SLO bounds to preserve prompt-cache prefixes.
//! - Zero-Panic arithmetic (`saturating_sub` / `saturating_add`) and zero hardcoded tenant/endpoint values.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, OnceLock};

pub const DEFAULT_HYSTERESIS_COOLDOWN_SECS: u64 = 300;
pub const DEFAULT_MIN_RECOVERY_SUCCESSES: u64 = 2;
pub const DEFAULT_MAX_CONSECUTIVE_FAILURES: u64 = 2;
pub const DEFAULT_CIRCUIT_429_COOLDOWN_SECS: u64 = 120;
pub const DEFAULT_CIRCUIT_5XX_COOLDOWN_SECS: u64 = 60;
pub const PASSIVE_LATENCY_WINDOW: usize = 8;
pub const MAX_TRANSITION_HISTORY: usize = 50;

/// Operational task profiles governing minimum quality floor and latency SLOs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ModelTaskProfile {
    #[serde(rename = "t1.fast")]
    T1Fast,
    #[serde(rename = "t1.standard")]
    T1Standard,
    #[serde(rename = "t1.precise")]
    T1Precise,
    #[serde(rename = "t2.reasoning")]
    T2Reasoning,
}

impl ModelTaskProfile {
    pub const ALL: [Self; 4] = [
        Self::T1Fast,
        Self::T1Standard,
        Self::T1Precise,
        Self::T2Reasoning,
    ];

    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::T1Fast => "t1.fast",
            Self::T1Standard => "t1.standard",
            Self::T1Precise => "t1.precise",
            Self::T2Reasoning => "t2.reasoning",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "t1.fast" | "fast" | "nano" | "classify" | "route" => Self::T1Fast,
            "t1.precise" | "precise" | "triage" | "briefing" => Self::T1Precise,
            "t2.reasoning" | "t2" | "reasoning" | "rca" | "critic" => Self::T2Reasoning,
            _ => Self::T1Standard,
        }
    }

    #[must_use]
    pub const fn is_t1(&self) -> bool {
        !matches!(self, Self::T2Reasoning)
    }

    #[must_use]
    pub const fn default_thresholds(&self) -> SloThresholds {
        match self {
            Self::T1Fast => SloThresholds {
                max_ttft_p50_ms: 1_200,
                max_total_p50_ms: 1_800,
                recover_ttft_p50_ms: 900,
                recover_total_p50_ms: 1_400,
                min_cooldown_secs: DEFAULT_HYSTERESIS_COOLDOWN_SECS,
                min_recovery_successes: DEFAULT_MIN_RECOVERY_SUCCESSES,
                max_consecutive_failures: DEFAULT_MAX_CONSECUTIVE_FAILURES,
            },
            Self::T1Standard => SloThresholds {
                max_ttft_p50_ms: 1_500,
                max_total_p50_ms: 2_500,
                recover_ttft_p50_ms: 1_100,
                recover_total_p50_ms: 1_800,
                min_cooldown_secs: DEFAULT_HYSTERESIS_COOLDOWN_SECS,
                min_recovery_successes: DEFAULT_MIN_RECOVERY_SUCCESSES,
                max_consecutive_failures: DEFAULT_MAX_CONSECUTIVE_FAILURES,
            },
            Self::T1Precise => SloThresholds {
                max_ttft_p50_ms: 1_800,
                max_total_p50_ms: 3_000,
                recover_ttft_p50_ms: 1_300,
                recover_total_p50_ms: 2_200,
                min_cooldown_secs: DEFAULT_HYSTERESIS_COOLDOWN_SECS,
                min_recovery_successes: DEFAULT_MIN_RECOVERY_SUCCESSES,
                max_consecutive_failures: DEFAULT_MAX_CONSECUTIVE_FAILURES,
            },
            Self::T2Reasoning => SloThresholds {
                max_ttft_p50_ms: 10_000,
                max_total_p50_ms: 20_000,
                recover_ttft_p50_ms: 8_000,
                recover_total_p50_ms: 14_000,
                min_cooldown_secs: DEFAULT_HYSTERESIS_COOLDOWN_SECS,
                min_recovery_successes: DEFAULT_MIN_RECOVERY_SUCCESSES,
                max_consecutive_failures: DEFAULT_MAX_CONSECUTIVE_FAILURES,
            },
        }
    }
}

/// Ordered default model-family priority chain for a task profile.
#[must_use]
pub fn priority_families_for_profile(profile: ModelTaskProfile) -> &'static [&'static str] {
    match profile {
        ModelTaskProfile::T1Fast => &[
            "gpt-4.1-nano",
            "gpt-5-nano",
            "gpt-6-luna",
            "gpt-5.4-nano",
            "gpt-5.6-luna",
            "gpt-4.1-mini",
        ],
        ModelTaskProfile::T1Standard => &[
            "gpt-6-luna",
            "gpt-5.6-luna",
            "gpt-5.4-nano",
            "gpt-4.1-mini",
            "gpt-5.4-mini",
            "gpt-5-mini",
            "gpt-oss-120b",
            "phi-4",
            "phi-4-mini-instruct",
            "gpt-4.1-nano",
        ],
        ModelTaskProfile::T1Precise => &[
            "gpt-5.4-mini",
            "gpt-5.6-luna",
            "gpt-6-luna",
            "gpt-4.1-mini",
            "gpt-5-mini",
            "gpt-oss-120b",
        ],
        ModelTaskProfile::T2Reasoning => &[
            "gpt-5.4",
            "gpt-5.6-sol",
            "gpt-6-sol",
            "mai-thinking-1",
            "phi-4-reasoning",
            "phi-4-mini-reasoning",
        ],
    }
}

/// Returns true for deep-reasoning model families that must stay isolated from T1 latency pools.
#[must_use]
pub fn is_deep_reasoning_family(family: &str) -> bool {
    let fam = family.trim().to_ascii_lowercase();
    fam.contains("-reasoning")
        || fam.starts_with("mai-thinking")
        || fam == "o1"
        || fam.starts_with("o1-")
        || fam == "o3"
        || fam.starts_with("o3-")
        || fam == "o4-mini"
        || fam.starts_with("o4-")
        || fam.contains("deepseek-r1")
        || fam.contains("mai-ds-r1")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SloThresholds {
    pub max_ttft_p50_ms: u64,
    pub max_total_p50_ms: u64,
    pub recover_ttft_p50_ms: u64,
    pub recover_total_p50_ms: u64,
    pub min_cooldown_secs: u64,
    pub min_recovery_successes: u64,
    pub max_consecutive_failures: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassiveCircuitState {
    pub circuit_open_until_epoch: u64,
    pub last_status_code: Option<u16>,
    pub consecutive_failures: u64,
    pub consecutive_successes: u64,
    pub last_updated_epoch: u64,
    #[serde(default)]
    pub recent_total_ms: Vec<u64>,
    #[serde(default)]
    pub recent_ttft_ms: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateTelemetry {
    pub deployment: String,
    pub family: String,
    pub publisher: String,
    pub endpoint: String,
    pub ttft_p50_ms: Option<u64>,
    pub total_p50_ms: Option<u64>,
    pub consecutive_failures: u64,
    pub consecutive_successes: u64,
    pub circuit_open_until_epoch: u64,
    pub last_status_code: Option<u16>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileRoutingDecision {
    pub profile: String,
    pub selected_deployment: Option<String>,
    pub selected_family: Option<String>,
    pub selected_publisher: Option<String>,
    pub selected_endpoint: Option<String>,
    pub priority_rank: Option<usize>,
    pub reason: String,
    pub switched: bool,
    pub previous_deployment: Option<String>,
    pub last_switch_epoch_secs: u64,
    pub p50_ms: Option<u64>,
    pub ttft_p50_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRoutingTransitionAudit {
    pub timestamp_epoch_secs: u64,
    pub profile: String,
    pub from_deployment: Option<String>,
    pub to_deployment: Option<String>,
    pub to_family: Option<String>,
    pub reason: String,
    pub p50_ms: Option<u64>,
    pub ttft_p50_ms: Option<u64>,
}

/// Computes passive circuit-breaker open-until timestamp from an observed HTTP status code
/// (`0` denotes transport/timeout error).
#[must_use]
pub fn next_circuit_open_until(status_code: u16, now_secs: u64, base_cooldown_secs: u64) -> u64 {
    match status_code {
        200..=299 => 0,
        429 => now_secs.saturating_add(base_cooldown_secs.max(60)),
        0 | 500..=599 => now_secs.saturating_add((base_cooldown_secs / 2).max(30)),
        _ => 0,
    }
}

/// Returns true when a candidate satisfies the profile's SLO bounds and circuit-breaker health.
#[must_use]
pub fn is_candidate_slo_healthy(
    cand: &CandidateTelemetry,
    thresholds: &SloThresholds,
    now_secs: u64,
) -> bool {
    if cand.circuit_open_until_epoch > now_secs {
        return false;
    }
    if cand.consecutive_failures >= thresholds.max_consecutive_failures {
        return false;
    }
    if let Some(ttft) = cand.ttft_p50_ms {
        if ttft > thresholds.max_ttft_p50_ms {
            return false;
        }
    }
    if let Some(total) = cand.total_p50_ms {
        if total > thresholds.max_total_p50_ms {
            return false;
        }
    }
    true
}

/// Returns true only when a previously demoted higher-priority candidate satisfies hysteresis recovery:
/// cooldown elapsed + consecutive probe/passive successes + tighter latency recovery margin.
#[must_use]
pub fn can_candidate_recover_with_hysteresis(
    cand: &CandidateTelemetry,
    thresholds: &SloThresholds,
    last_switch_epoch: u64,
    now_secs: u64,
) -> bool {
    if cand.circuit_open_until_epoch > now_secs || cand.consecutive_failures > 0 {
        return false;
    }
    if now_secs.saturating_sub(last_switch_epoch) < thresholds.min_cooldown_secs {
        return false;
    }
    if cand.consecutive_successes < thresholds.min_recovery_successes {
        return false;
    }
    // Fail-closed: require measured total latency before promoting back to primary.
    let Some(total) = cand.total_p50_ms else {
        return false;
    };
    if total > thresholds.recover_total_p50_ms {
        return false;
    }
    if let Some(ttft) = cand.ttft_p50_ms {
        if ttft > thresholds.recover_ttft_p50_ms {
            return false;
        }
    }
    true
}

fn failure_reason_for_candidate(
    cand: &CandidateTelemetry,
    thresholds: &SloThresholds,
    now_secs: u64,
) -> &'static str {
    if cand.circuit_open_until_epoch > now_secs {
        if cand.last_status_code == Some(429) {
            return "http_429";
        }
        return "passive_circuit_open";
    }
    if cand.consecutive_failures >= thresholds.max_consecutive_failures {
        return "probe_failure";
    }
    if cand
        .ttft_p50_ms
        .is_some_and(|t| t > thresholds.max_ttft_p50_ms)
        || cand
            .total_p50_ms
            .is_some_and(|t| t > thresholds.max_total_p50_ms)
    {
        return "slo_breach";
    }
    "failover"
}

fn family_priority_rank(profile: ModelTaskProfile, family: &str) -> usize {
    let fam_lc = family.trim().to_ascii_lowercase();
    let chain = priority_families_for_profile(profile);
    chain
        .iter()
        .position(|p| *p == fam_lc)
        .unwrap_or(chain.len().saturating_add(1))
}

/// Cost-Safe Failover wrapper over `select_profile_deployment`: filters out failover candidates
/// that violate `ModelPricingCatalog::validate_cost_safe_failover` (`T1->T2` upward inversion
/// or `>2.0x` input/output cost multiplier relative to `primary_reference_family`).
#[must_use]
pub fn select_profile_deployment_cost_safe(
    profile: ModelTaskProfile,
    candidates: &[CandidateTelemetry],
    previous: Option<&ProfileRoutingDecision>,
    now_secs: u64,
    excluded_publisher: Option<&str>,
    primary_reference_family: Option<&str>,
) -> ProfileRoutingDecision {
    let Some(primary_fam) = primary_reference_family
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return select_profile_deployment(profile, candidates, previous, now_secs, excluded_publisher);
    };
    let primary_tier = if profile.is_t1() {
        fdai_domain_core::llm_guardrails::LlmTier::T1Lightweight
    } else {
        fdai_domain_core::llm_guardrails::LlmTier::T2Reasoning
    };
    let filtered: Vec<CandidateTelemetry> = candidates
        .iter()
        .filter(|c| {
            let cand_tier = fdai_domain_core::llm_guardrails::LlmTier::from_model_or_profile(&c.family);
            fdai_domain_core::llm_guardrails::ModelPricingCatalog::validate_cost_safe_failover(
                primary_fam,
                primary_tier,
                &c.family,
                cand_tier,
            )
            .is_ok()
        })
        .cloned()
        .collect();
    select_profile_deployment(profile, &filtered, previous, now_secs, excluded_publisher)
}

/// Deterministic situation-aware priority selector with SLO threshold failover, hysteresis recovery,
/// T1/T2 deep-reasoning isolation, and optional T2 mixed-model publisher exclusion.
#[must_use]
pub fn select_profile_deployment(
    profile: ModelTaskProfile,
    candidates: &[CandidateTelemetry],
    previous: Option<&ProfileRoutingDecision>,
    now_secs: u64,
    excluded_publisher: Option<&str>,
) -> ProfileRoutingDecision {
    let thresholds = profile.default_thresholds();
    let excluded_pub_lc = excluded_publisher
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let mut eligible: Vec<(usize, &CandidateTelemetry)> = candidates
        .iter()
        .filter(|c| {
            if let Some(ref ex) = excluded_pub_lc {
                if c.publisher.trim().to_ascii_lowercase() == *ex {
                    return false;
                }
            }
            !(profile.is_t1() && is_deep_reasoning_family(&c.family))
        })
        .map(|c| (family_priority_rank(profile, &c.family), c))
        .collect();

    eligible.sort_by(|(ra, ca), (rb, cb)| {
        ra.cmp(rb)
            .then_with(|| {
                ca.total_p50_ms
                    .unwrap_or(u64::MAX)
                    .cmp(&cb.total_p50_ms.unwrap_or(u64::MAX))
            })
            .then_with(|| ca.deployment.cmp(&cb.deployment))
    });

    let prev_dep = previous.and_then(|p| p.selected_deployment.as_deref());
    let prev_switch_epoch = previous.map(|p| p.last_switch_epoch_secs).unwrap_or(0);

    if eligible.is_empty() {
        return ProfileRoutingDecision {
            profile: profile.as_str().to_string(),
            selected_deployment: None,
            selected_family: None,
            selected_publisher: None,
            selected_endpoint: None,
            priority_rank: None,
            reason: String::from("all_candidates_unavailable"),
            switched: prev_dep.is_some(),
            previous_deployment: prev_dep.map(String::from),
            last_switch_epoch_secs: if prev_dep.is_some() { now_secs } else { prev_switch_epoch },
            p50_ms: None,
            ttft_p50_ms: None,
        };
    }

    // Check if the previously selected candidate is still present and healthy within SLO bounds.
    if let Some(p_dep) = prev_dep {
        if let Some((prev_idx, (_, prev_cand))) = eligible
            .iter()
            .enumerate()
            .find(|(_, (_, c))| c.deployment.eq_ignore_ascii_case(p_dep))
        {
            if is_candidate_slo_healthy(prev_cand, &thresholds, now_secs) {
                // Only promote a strictly higher-priority candidate if it satisfies full hysteresis recovery.
                if let Some((higher_idx, (_, higher_cand))) = eligible
                    .iter()
                    .enumerate()
                    .take(prev_idx)
                    .find(|(_, (_, c))| {
                        can_candidate_recover_with_hysteresis(
                            c,
                            &thresholds,
                            prev_switch_epoch,
                            now_secs,
                        )
                    })
                {
                    return ProfileRoutingDecision {
                        profile: profile.as_str().to_string(),
                        selected_deployment: Some(higher_cand.deployment.clone()),
                        selected_family: Some(higher_cand.family.clone()),
                        selected_publisher: Some(higher_cand.publisher.clone()),
                        selected_endpoint: Some(higher_cand.endpoint.clone()),
                        priority_rank: Some(higher_idx),
                        reason: String::from("hysteresis_recovered"),
                        switched: true,
                        previous_deployment: Some(prev_cand.deployment.clone()),
                        last_switch_epoch_secs: now_secs,
                        p50_ms: higher_cand.total_p50_ms,
                        ttft_p50_ms: higher_cand.ttft_p50_ms,
                    };
                }
                let reason = if prev_idx == 0 {
                    "primary_slo_ok"
                } else {
                    "hysteresis_hold"
                };
                return ProfileRoutingDecision {
                    profile: profile.as_str().to_string(),
                    selected_deployment: Some(prev_cand.deployment.clone()),
                    selected_family: Some(prev_cand.family.clone()),
                    selected_publisher: Some(prev_cand.publisher.clone()),
                    selected_endpoint: Some(prev_cand.endpoint.clone()),
                    priority_rank: Some(prev_idx),
                    reason: String::from(reason),
                    switched: false,
                    previous_deployment: Some(prev_cand.deployment.clone()),
                    last_switch_epoch_secs: prev_switch_epoch,
                    p50_ms: prev_cand.total_p50_ms,
                    ttft_p50_ms: prev_cand.ttft_p50_ms,
                };
            }
        }
    }

    // Determine failure reason of the demoted previous selection (if any) for audit clarity.
    let demotion_reason = prev_dep.and_then(|p_dep| {
        eligible
            .iter()
            .find(|(_, c)| c.deployment.eq_ignore_ascii_case(p_dep))
            .map(|(_, c)| failure_reason_for_candidate(c, &thresholds, now_secs))
    });

    // Pick the highest-priority SLO-healthy candidate.
    if let Some((idx, (_, chosen))) = eligible
        .iter()
        .enumerate()
        .find(|(_, (_, c))| is_candidate_slo_healthy(c, &thresholds, now_secs))
    {
        let switched = prev_dep.is_some_and(|p| !p.eq_ignore_ascii_case(&chosen.deployment));
        let reason = if switched {
            demotion_reason.unwrap_or("failover")
        } else if idx == 0 {
            "primary_slo_ok"
        } else {
            "priority_fallback"
        };
        return ProfileRoutingDecision {
            profile: profile.as_str().to_string(),
            selected_deployment: Some(chosen.deployment.clone()),
            selected_family: Some(chosen.family.clone()),
            selected_publisher: Some(chosen.publisher.clone()),
            selected_endpoint: Some(chosen.endpoint.clone()),
            priority_rank: Some(idx),
            reason: String::from(reason),
            switched,
            previous_deployment: prev_dep.map(String::from),
            last_switch_epoch_secs: if switched || prev_switch_epoch == 0 {
                now_secs
            } else {
                prev_switch_epoch
            },
            p50_ms: chosen.total_p50_ms,
            ttft_p50_ms: chosen.ttft_p50_ms,
        };
    }

    // All candidates breached SLO or failed: prefer any non-circuit-open survivor as degraded fallback,
    // otherwise fail closed (`None`) so callers do not treat tripped circuits as healthy.
    if let Some((idx, (_, survivor))) = eligible
        .iter()
        .enumerate()
        .filter(|(_, (_, c))| c.circuit_open_until_epoch <= now_secs)
        .min_by_key(|(_, (_, c))| c.total_p50_ms.unwrap_or(u64::MAX))
    {
        let switched = prev_dep.is_some_and(|p| !p.eq_ignore_ascii_case(&survivor.deployment));
        return ProfileRoutingDecision {
            profile: profile.as_str().to_string(),
            selected_deployment: Some(survivor.deployment.clone()),
            selected_family: Some(survivor.family.clone()),
            selected_publisher: Some(survivor.publisher.clone()),
            selected_endpoint: Some(survivor.endpoint.clone()),
            priority_rank: Some(idx),
            reason: String::from("degraded_fallback"),
            switched,
            previous_deployment: prev_dep.map(String::from),
            last_switch_epoch_secs: if switched { now_secs } else { prev_switch_epoch },
            p50_ms: survivor.total_p50_ms,
            ttft_p50_ms: survivor.ttft_p50_ms,
        };
    }

    ProfileRoutingDecision {
        profile: profile.as_str().to_string(),
        selected_deployment: None,
        selected_family: None,
        selected_publisher: None,
        selected_endpoint: None,
        priority_rank: None,
        reason: String::from("all_candidates_unavailable"),
        switched: prev_dep.is_some(),
        previous_deployment: prev_dep.map(String::from),
        last_switch_epoch_secs: now_secs,
        p50_ms: None,
        ttft_p50_ms: None,
    }
}

pub const DEFAULT_T1_MAX_TOTAL_P50_MS: u64 = 2_500;
pub const MIN_T1_MAX_TOTAL_P50_MS: u64 = 1_000;
pub const MAX_T1_MAX_TOTAL_P50_MS: u64 = 15_000;

/// Single-chain T1 priority selector over actually deployed lightweight models.
/// Respects operator `custom_priority_order` (by deployment name) first, then recommended
/// family priority (`t1.standard`), isolating deep-reasoning families out of the T1 pool.
/// Returns `(decision, ordered_deployment_names)`.
#[must_use]
pub fn select_t1_priority_deployment(
    candidates: &[CandidateTelemetry],
    custom_priority_order: &[String],
    max_total_p50_ms: u64,
    previous: Option<&ProfileRoutingDecision>,
    now_secs: u64,
) -> (ProfileRoutingDecision, Vec<String>) {
    let clamped_total = max_total_p50_ms.clamp(MIN_T1_MAX_TOTAL_P50_MS, MAX_T1_MAX_TOTAL_P50_MS);
    let thresholds = SloThresholds {
        max_ttft_p50_ms: (clamped_total * 60 / 100).max(800),
        max_total_p50_ms: clamped_total,
        recover_ttft_p50_ms: (clamped_total * 45 / 100).max(600),
        recover_total_p50_ms: (clamped_total * 75 / 100).max(900),
        min_cooldown_secs: DEFAULT_HYSTERESIS_COOLDOWN_SECS,
        min_recovery_successes: DEFAULT_MIN_RECOVERY_SUCCESSES,
        max_consecutive_failures: DEFAULT_MAX_CONSECUTIVE_FAILURES,
    };

    let custom_rank: BTreeMap<String, usize> = custom_priority_order
        .iter()
        .enumerate()
        .filter_map(|(i, dep)| {
            let k = dep.trim().to_ascii_lowercase();
            if k.is_empty() { None } else { Some((k, i)) }
        })
        .collect();
    let custom_offset = custom_rank.len().saturating_add(1);

    let mut eligible: Vec<(usize, &CandidateTelemetry)> = candidates
        .iter()
        .filter(|c| !is_deep_reasoning_family(&c.family))
        .map(|c| {
            let rank = custom_rank
                .get(&c.deployment.to_ascii_lowercase())
                .copied()
                .unwrap_or_else(|| {
                    custom_offset.saturating_add(family_priority_rank(
                        ModelTaskProfile::T1Standard,
                        &c.family,
                    ))
                });
            (rank, c)
        })
        .collect();

    eligible.sort_by(|(ra, ca), (rb, cb)| {
        ra.cmp(rb)
            .then_with(|| ca.deployment.cmp(&cb.deployment))
    });

    let ordered_deps: Vec<String> = eligible
        .iter()
        .map(|(_, c)| c.deployment.clone())
        .collect();

    let prev_dep = previous.and_then(|p| p.selected_deployment.as_deref());
    let prev_switch_epoch = previous.map(|p| p.last_switch_epoch_secs).unwrap_or(0);

    if eligible.is_empty() {
        return (
            ProfileRoutingDecision {
                profile: String::from("t1.standard"),
                selected_deployment: None,
                selected_family: None,
                selected_publisher: None,
                selected_endpoint: None,
                priority_rank: None,
                reason: String::from("all_candidates_unavailable"),
                switched: prev_dep.is_some(),
                previous_deployment: prev_dep.map(String::from),
                last_switch_epoch_secs: if prev_dep.is_some() { now_secs } else { prev_switch_epoch },
                p50_ms: None,
                ttft_p50_ms: None,
            },
            ordered_deps,
        );
    }

    if let Some(p_dep) = prev_dep {
        if let Some((prev_idx, (_, prev_cand))) = eligible
            .iter()
            .enumerate()
            .find(|(_, (_, c))| c.deployment.eq_ignore_ascii_case(p_dep))
        {
            if is_candidate_slo_healthy(prev_cand, &thresholds, now_secs) {
                if let Some((higher_idx, (_, higher_cand))) = eligible
                    .iter()
                    .enumerate()
                    .take(prev_idx)
                    .find(|(_, (_, c))| {
                        can_candidate_recover_with_hysteresis(
                            c,
                            &thresholds,
                            prev_switch_epoch,
                            now_secs,
                        )
                    })
                {
                    return (
                        ProfileRoutingDecision {
                            profile: String::from("t1.standard"),
                            selected_deployment: Some(higher_cand.deployment.clone()),
                            selected_family: Some(higher_cand.family.clone()),
                            selected_publisher: Some(higher_cand.publisher.clone()),
                            selected_endpoint: Some(higher_cand.endpoint.clone()),
                            priority_rank: Some(higher_idx),
                            reason: String::from("hysteresis_recovered"),
                            switched: true,
                            previous_deployment: Some(prev_cand.deployment.clone()),
                            last_switch_epoch_secs: now_secs,
                            p50_ms: higher_cand.total_p50_ms,
                            ttft_p50_ms: higher_cand.ttft_p50_ms,
                        },
                        ordered_deps,
                    );
                }
                let reason = if prev_idx == 0 { "primary_slo_ok" } else { "hysteresis_hold" };
                return (
                    ProfileRoutingDecision {
                        profile: String::from("t1.standard"),
                        selected_deployment: Some(prev_cand.deployment.clone()),
                        selected_family: Some(prev_cand.family.clone()),
                        selected_publisher: Some(prev_cand.publisher.clone()),
                        selected_endpoint: Some(prev_cand.endpoint.clone()),
                        priority_rank: Some(prev_idx),
                        reason: String::from(reason),
                        switched: false,
                        previous_deployment: Some(prev_cand.deployment.clone()),
                        last_switch_epoch_secs: prev_switch_epoch,
                        p50_ms: prev_cand.total_p50_ms,
                        ttft_p50_ms: prev_cand.ttft_p50_ms,
                    },
                    ordered_deps,
                );
            }
        }
    }

    let demotion_reason = prev_dep.and_then(|p_dep| {
        eligible
            .iter()
            .find(|(_, c)| c.deployment.eq_ignore_ascii_case(p_dep))
            .map(|(_, c)| failure_reason_for_candidate(c, &thresholds, now_secs))
    });

    if let Some((idx, (_, chosen))) = eligible
        .iter()
        .enumerate()
        .find(|(_, (_, c))| is_candidate_slo_healthy(c, &thresholds, now_secs))
    {
        let switched = prev_dep.is_some_and(|p| !p.eq_ignore_ascii_case(&chosen.deployment));
        let reason = if switched {
            demotion_reason.unwrap_or("failover")
        } else if idx == 0 {
            "primary_slo_ok"
        } else {
            "priority_fallback"
        };
        return (
            ProfileRoutingDecision {
                profile: String::from("t1.standard"),
                selected_deployment: Some(chosen.deployment.clone()),
                selected_family: Some(chosen.family.clone()),
                selected_publisher: Some(chosen.publisher.clone()),
                selected_endpoint: Some(chosen.endpoint.clone()),
                priority_rank: Some(idx),
                reason: String::from(reason),
                switched,
                previous_deployment: prev_dep.map(String::from),
                last_switch_epoch_secs: if switched || prev_switch_epoch == 0 {
                    now_secs
                } else {
                    prev_switch_epoch
                },
                p50_ms: chosen.total_p50_ms,
                ttft_p50_ms: chosen.ttft_p50_ms,
            },
            ordered_deps,
        );
    }

    if let Some((idx, (_, survivor))) = eligible
        .iter()
        .enumerate()
        .filter(|(_, (_, c))| c.circuit_open_until_epoch <= now_secs)
        .min_by_key(|(_, (_, c))| c.total_p50_ms.unwrap_or(u64::MAX))
    {
        let switched = prev_dep.is_some_and(|p| !p.eq_ignore_ascii_case(&survivor.deployment));
        return (
            ProfileRoutingDecision {
                profile: String::from("t1.standard"),
                selected_deployment: Some(survivor.deployment.clone()),
                selected_family: Some(survivor.family.clone()),
                selected_publisher: Some(survivor.publisher.clone()),
                selected_endpoint: Some(survivor.endpoint.clone()),
                priority_rank: Some(idx),
                reason: String::from("degraded_fallback"),
                switched,
                previous_deployment: prev_dep.map(String::from),
                last_switch_epoch_secs: if switched { now_secs } else { prev_switch_epoch },
                p50_ms: survivor.total_p50_ms,
                ttft_p50_ms: survivor.ttft_p50_ms,
            },
            ordered_deps,
        );
    }

    (
        ProfileRoutingDecision {
            profile: String::from("t1.standard"),
            selected_deployment: None,
            selected_family: None,
            selected_publisher: None,
            selected_endpoint: None,
            priority_rank: None,
            reason: String::from("all_candidates_unavailable"),
            switched: prev_dep.is_some(),
            previous_deployment: prev_dep.map(String::from),
            last_switch_epoch_secs: now_secs,
            p50_ms: None,
            ttft_p50_ms: None,
        },
        ordered_deps,
    )
}

/// Evaluates all four task profiles together and emits transition audit events for any switches.
#[must_use]
pub fn compute_multi_profile_routing(
    candidates: &[CandidateTelemetry],
    previous_by_profile: &BTreeMap<String, ProfileRoutingDecision>,
    now_secs: u64,
) -> (
    BTreeMap<String, ProfileRoutingDecision>,
    Vec<ModelRoutingTransitionAudit>,
) {
    let mut decisions = BTreeMap::new();
    let mut transitions = Vec::new();
    for profile in ModelTaskProfile::ALL {
        let key = profile.as_str().to_string();
        let prev = previous_by_profile.get(&key);
        let decision = select_profile_deployment(profile, candidates, prev, now_secs, None);
        if decision.switched {
            transitions.push(ModelRoutingTransitionAudit {
                timestamp_epoch_secs: now_secs,
                profile: key.clone(),
                from_deployment: decision.previous_deployment.clone(),
                to_deployment: decision.selected_deployment.clone(),
                to_family: decision.selected_family.clone(),
                reason: decision.reason.clone(),
                p50_ms: decision.p50_ms,
                ttft_p50_ms: decision.ttft_p50_ms,
            });
        }
        decisions.insert(key, decision);
    }
    (decisions, transitions)
}

#[derive(Default)]
struct PassiveCircuitRegistry {
    by_deployment: BTreeMap<String, (PassiveCircuitState, VecDeque<u64>, VecDeque<u64>)>,
}

fn passive_registry() -> &'static Mutex<PassiveCircuitRegistry> {
    static REG: OnceLock<Mutex<PassiveCircuitRegistry>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(PassiveCircuitRegistry::default()))
}

/// Records an observed live inference outcome (`status_code = 0` for timeout/transport error)
/// into the process-wide passive circuit breaker and latency sliding window.
pub fn record_passive_outcome(
    deployment: &str,
    status_code: u16,
    total_ms: Option<u64>,
    now_secs: u64,
) {
    record_passive_outcome_with_ttft(deployment, status_code, total_ms, None, now_secs);
}

/// Reference output-token budget used to normalize streaming completion duration against
/// interactive T1 latency SLOs so fast long-form replies are not misclassified as stalls.
pub const STREAM_PASSIVE_LATENCY_REF_TOKENS: u64 = 150;

/// Normalizes observed streaming completion latency to a standard interactive output budget
/// (`STREAM_PASSIVE_LATENCY_REF_TOKENS`) when `ttft_ms` is measured and the response exceeded
/// that token budget. Short responses and non-streaming calls retain raw `elapsed_ms`.
#[must_use]
pub fn normalize_streaming_passive_total_ms(
    elapsed_ms: u64,
    ttft_ms: Option<u64>,
    completion_tokens: Option<u64>,
    text_chars: usize,
) -> u64 {
    let Some(ttft) = ttft_ms else {
        return elapsed_ms;
    };
    let est_tokens = completion_tokens
        .filter(|&n| n > 0)
        .unwrap_or_else(|| ((text_chars as u64) / 3).max(1));
    if est_tokens <= STREAM_PASSIVE_LATENCY_REF_TOKENS {
        return elapsed_ms;
    }
    let gen_ms = elapsed_ms.saturating_sub(ttft);
    let normalized_gen_ms = gen_ms
        .saturating_mul(STREAM_PASSIVE_LATENCY_REF_TOKENS)
        / est_tokens;
    ttft.saturating_add(normalized_gen_ms)
}

tokio::task_local! {
    static UNTIMED: ();
}

/// Runs a call that nobody waits for. Its duration does not count when a fast deployment is chosen:
/// such a call may think longer, and that must not move the questions of people to another model.
pub async fn untimed<F: std::future::Future>(call: F) -> F::Output {
    UNTIMED.scope((), call).await
}

/// Chooses a model for such a call. A model that was slow keeps its place, because a weaker one asks for the
/// wrong records and takes longer in the end. A model that fails or is busy is still left out.
pub fn untimed_choice<T>(choose: impl FnOnce() -> T) -> T {
    UNTIMED.sync_scope((), choose)
}

/// Records an observed live inference outcome with optional Time-To-First-Token (`ttft_ms`).
pub fn record_passive_outcome_with_ttft(
    deployment: &str,
    status_code: u16,
    total_ms: Option<u64>,
    ttft_ms: Option<u64>,
    now_secs: u64,
) {
    let dep = deployment.trim().to_ascii_lowercase();
    if dep.is_empty() {
        return;
    }
    let (total_ms, ttft_ms) = if UNTIMED.try_with(|_| ()).is_ok() { (None, None) } else { (total_ms, ttft_ms) };
    let Ok(mut guard) = passive_registry().lock() else {
        return;
    };
    let (state, lat_win, ttft_win) = guard.by_deployment.entry(dep).or_insert_with(|| {
        (
            PassiveCircuitState::default(),
            VecDeque::with_capacity(PASSIVE_LATENCY_WINDOW),
            VecDeque::with_capacity(PASSIVE_LATENCY_WINDOW),
        )
    });
    state.last_status_code = Some(status_code);
    state.last_updated_epoch = now_secs;
    if (200..=299).contains(&status_code) {
        state.consecutive_failures = 0;
        state.consecutive_successes = state.consecutive_successes.saturating_add(1);
        state.circuit_open_until_epoch = 0;
        if let Some(ms) = total_ms {
            if lat_win.len() >= PASSIVE_LATENCY_WINDOW {
                lat_win.pop_front();
            }
            lat_win.push_back(ms);
            state.recent_total_ms = lat_win.iter().copied().collect();
        }
        if let Some(t_ms) = ttft_ms {
            if ttft_win.len() >= PASSIVE_LATENCY_WINDOW {
                ttft_win.pop_front();
            }
            ttft_win.push_back(t_ms);
            state.recent_ttft_ms = ttft_win.iter().copied().collect();
        }
    } else if status_code == 429 || status_code == 0 || (500..=599).contains(&status_code) {
        state.consecutive_successes = 0;
        state.consecutive_failures = state.consecutive_failures.saturating_add(1);
        let base_cd = if status_code == 429 {
            DEFAULT_CIRCUIT_429_COOLDOWN_SECS
        } else {
            DEFAULT_CIRCUIT_5XX_COOLDOWN_SECS * 2
        };
        let open_until = next_circuit_open_until(status_code, now_secs, base_cd);
        if open_until > state.circuit_open_until_epoch {
            state.circuit_open_until_epoch = open_until;
        }
    }
}

/// Returns a point-in-time copy of all passive circuit breaker states keyed by lowercase deployment name.
#[must_use]
pub fn snapshot_passive_circuits() -> BTreeMap<String, PassiveCircuitState> {
    let Ok(guard) = passive_registry().lock() else {
        return BTreeMap::new();
    };
    guard
        .by_deployment
        .iter()
        .map(|(k, (st, _, _))| (k.clone(), st.clone()))
        .collect()
}

/// Returns median passive total latency for a deployment when recent live samples exist.
#[must_use]
pub fn median_passive_latency_ms(state: &PassiveCircuitState) -> Option<u64> {
    if state.recent_total_ms.is_empty() {
        return None;
    }
    let mut sorted = state.recent_total_ms.clone();
    sorted.sort_unstable();
    sorted.get(sorted.len() / 2).copied()
}

/// Returns median passive TTFT latency for a deployment when recent streaming samples exist.
#[must_use]
pub fn median_passive_ttft_ms(state: &PassiveCircuitState) -> Option<u64> {
    if state.recent_ttft_ms.is_empty() {
        return None;
    }
    let mut sorted = state.recent_ttft_ms.clone();
    sorted.sort_unstable();
    sorted.get(sorted.len() / 2).copied()
}

/// Returns `true` when recent live traffic proves a deployment is circuit-broken or severely
/// exceeding the profile's interactive latency/TTFT SLO, so `AzureOpenAiConfig::from_env_for_profile`
/// can immediately fail over to the next healthy priority candidate without waiting for a probe cycle.
#[must_use]
pub fn is_deployment_passive_unhealthy_for_profile(
    deployment: &str,
    profile: ModelTaskProfile,
    now_secs: u64,
) -> bool {
    let dep = deployment.trim().to_ascii_lowercase();
    if dep.is_empty() {
        return false;
    }
    let Ok(guard) = passive_registry().lock() else {
        return false;
    };
    let Some((state, _, _)) = guard.by_deployment.get(&dep) else {
        return false;
    };
    // Expire stale passive latency observations after the hysteresis cooldown window so
    // recovered deployments can be re-evaluated cleanly.
    if state.last_updated_epoch > 0
        && now_secs.saturating_sub(state.last_updated_epoch) > DEFAULT_HYSTERESIS_COOLDOWN_SECS
        && state.circuit_open_until_epoch <= now_secs
    {
        return false;
    }
    let thresholds = profile.default_thresholds();
    if state.circuit_open_until_epoch > now_secs {
        return true;
    }
    if state.consecutive_failures >= thresholds.max_consecutive_failures {
        return true;
    }
    if UNTIMED.try_with(|_| ()).is_ok() {
        return false;
    }
    if let Some(ttft_med) = median_passive_ttft_ms(state) {
        if ttft_med > thresholds.max_ttft_p50_ms.saturating_mul(2) {
            return true;
        }
    }
    if let Some(tot_med) = median_passive_latency_ms(state) {
        if state.recent_total_ms.len() >= 2
            && tot_med > thresholds.max_total_p50_ms.saturating_mul(2)
        {
            return true;
        }
        if state.recent_total_ms.len() == 1
            && tot_med > thresholds.max_total_p50_ms.saturating_mul(3)
        {
            return true;
        }
    }
    false
}

/// Selects the highest-priority passive-healthy T1 `(deployment, endpoint, api_version)` from
/// `narrator_candidates` in `resolved-models*.json` when the pinned primary is circuit-broken
/// or severely exceeding interactive latency/TTFT SLOs.
#[must_use]
pub fn select_passive_healthy_t1_candidate(
    parsed_manifest: &serde_json::Value,
    profile: ModelTaskProfile,
    skip_deployment: &str,
    now_secs: u64,
    env_endpoint: Option<&str>,
    env_api_version: Option<&str>,
) -> Option<(String, String, String)> {
    let candidates = parsed_manifest
        .get("narrator_candidates")
        .and_then(serde_json::Value::as_array)?;
    let priority = priority_families_for_profile(profile);
    let mut ranked: Vec<(usize, String, String, String)> = Vec::new();
    for item in candidates {
        let Some(dep) = item
            .get("deployment")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if dep.eq_ignore_ascii_case(skip_deployment) {
            continue;
        }
        let family = item
            .get("family")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .unwrap_or(dep);
        if profile.is_t1() && is_deep_reasoning_family(family) {
            continue;
        }
        if is_deployment_passive_unhealthy_for_profile(dep, profile, now_secs) {
            continue;
        }
        let Some(endpoint) = item
            .get("endpoint")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or(env_endpoint)
        else {
            continue;
        };
        let api_ver = env_api_version
            .map(String::from)
            .or_else(|| {
                item.get("api_version")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
            })
            .unwrap_or_else(|| String::from("2024-10-21"));
        let fam_lc = family.to_ascii_lowercase();
        let rank = priority
            .iter()
            .position(|p| *p == fam_lc)
            .unwrap_or(priority.len().saturating_add(1));
        ranked.push((
            rank,
            dep.to_string(),
            endpoint.trim_end_matches('/').to_string(),
            api_ver,
        ));
    }
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let (_, deployment, endpoint, api_version) = ranked.into_iter().next()?;
    Some((deployment, endpoint, api_version))
}

#[cfg(test)]
pub fn reset_passive_registry_for_test() {
    if let Ok(mut guard) = passive_registry().lock() {
        guard.by_deployment.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_cand(
        dep: &str,
        fam: &str,
        pub_name: &str,
        (ttft, total): (u64, u64),
        (fails, succs): (u64, u64),
        open_until: u64,
        last_status: Option<u16>,
    ) -> CandidateTelemetry {
        CandidateTelemetry {
            deployment: dep.to_string(),
            family: fam.to_string(),
            publisher: pub_name.to_string(),
            endpoint: "https://example.openai.azure.com".to_string(),
            ttft_p50_ms: Some(ttft),
            total_p50_ms: Some(total),
            consecutive_failures: fails,
            consecutive_successes: succs,
            circuit_open_until_epoch: open_until,
            last_status_code: last_status,
        }
    }

    #[test]
    fn pins_healthy_primary_within_slo_even_when_lower_priority_is_faster() {
        // gpt-4.1-nano is faster (946ms) than gpt-6-luna (1428ms), but for t1.standard
        // gpt-6-luna is priority #1 and within SLO (<= 2500ms), so it stays pinned for prompt caching.
        let cands = vec![
            mk_cand("fdai-t1-gpt-4.1-nano", "gpt-4.1-nano", "OpenAI", (766, 946), (0, 4), 0, Some(200)),
            mk_cand("fdai-t1-gpt-6-luna", "gpt-6-luna", "OpenAI", (1181, 1428), (0, 4), 0, Some(200)),
            mk_cand("fdai-t1-gpt-5.6-luna", "gpt-5.6-luna", "OpenAI", (923, 1148), (0, 4), 0, Some(200)),
        ];
        let dec = select_profile_deployment(ModelTaskProfile::T1Standard, &cands, None, 10_000, None);
        assert_eq!(dec.selected_deployment.as_deref(), Some("fdai-t1-gpt-6-luna"));
        assert_eq!(dec.reason, "primary_slo_ok");

        // For t1.fast, gpt-4.1-nano IS priority #1.
        let fast = select_profile_deployment(ModelTaskProfile::T1Fast, &cands, None, 10_000, None);
        assert_eq!(fast.selected_deployment.as_deref(), Some("fdai-t1-gpt-4.1-nano"));
        assert_eq!(fast.reason, "primary_slo_ok");
    }

    #[test]
    fn cost_safe_failover_rejects_expensive_inversion_allows_same_tier_peer() {
        let now = 10_000_u64;
        let candidates = vec![
            mk_cand("dep-gpt-5.4", "gpt-5.4", "OpenAI", (400, 800), (0, 3), 0, Some(200)),
            mk_cand("dep-gpt-5.4-nano", "gpt-5.4-nano", "OpenAI", (450, 900), (0, 3), 0, Some(200)),
        ];
        let decision = select_profile_deployment_cost_safe(
            ModelTaskProfile::T1Fast,
            &candidates,
            None,
            now,
            None,
            Some("gpt-4.1-nano"),
        );
        assert_eq!(decision.selected_deployment.as_deref(), Some("dep-gpt-5.4-nano"));

        let expensive_only = vec![candidates[0].clone()];
        let closed = select_profile_deployment_cost_safe(
            ModelTaskProfile::T1Fast,
            &expensive_only,
            None,
            now,
            None,
            Some("gpt-4.1-nano"),
        );
        assert!(closed.selected_deployment.is_none());
    }

    #[tokio::test]
    async fn a_call_that_nobody_waits_for_leaves_the_latency_alone() {
        let latency = |dep: &str| snapshot_passive_circuits().get(dep).map(|s| (s.recent_total_ms.clone(), s.last_status_code));
        untimed(async { record_passive_outcome("dep-untimed", 200, Some(20_000), 100) }).await;
        assert_eq!(latency("dep-untimed"), Some((Vec::new(), Some(200))));
        record_passive_outcome("dep-untimed", 200, Some(900), 101);
        assert_eq!(latency("dep-untimed"), Some((vec![900], Some(200))));
    }

    #[test]
    fn passive_slo_breach_and_ttft_trigger_unhealthy_with_cooldown_expiry() -> Result<(), String> {
        let now = 50_000_u64;
        let dep_slow = "test-passive-slow-luna-v1";
        let dep_fast = "test-passive-fast-mini-v1";
        let dep_ttft = "test-passive-slow-ttft-v1";

        // Fast model within SLO stays healthy
        record_passive_outcome_with_ttft(dep_fast, 200, Some(1_150), Some(480), now);
        assert!(!is_deployment_passive_unhealthy_for_profile(
            dep_fast,
            ModelTaskProfile::T1Standard,
            now + 5,
        ));

        // Single severe 11.4s stall (> 3x 2,500ms T1Standard SLO) immediately triggers failover
        record_passive_outcome_with_ttft(dep_slow, 200, Some(11_385), Some(3_900), now);
        assert!(is_deployment_passive_unhealthy_for_profile(
            dep_slow,
            ModelTaskProfile::T1Standard,
            now + 5,
        ));
        // A task that may take its time keeps the slow model, but not one that fails.
        let left_out = |dep: &str| is_deployment_passive_unhealthy_for_profile(dep, ModelTaskProfile::T1Standard, now + 5);
        assert!(!untimed_choice(|| left_out(dep_slow)));
        record_passive_outcome("test-passive-busy-v1", 429, None, now);
        assert!(untimed_choice(|| left_out("test-passive-busy-v1")));
        // After hysteresis cooldown expires, deployment becomes eligible for re-evaluation
        assert!(!is_deployment_passive_unhealthy_for_profile(
            dep_slow,
            ModelTaskProfile::T1Standard,
            now + DEFAULT_HYSTERESIS_COOLDOWN_SECS + 10,
        ));

        // High TTFT (> 2x 1,500ms = 3,000ms) triggers failover even if total latency is moderate
        record_passive_outcome_with_ttft(dep_ttft, 200, Some(4_200), Some(3_400), now);
        assert!(is_deployment_passive_unhealthy_for_profile(
            dep_ttft,
            ModelTaskProfile::T1Standard,
            now + 5,
        ));

        // Manifest failover selects highest-priority healthy T1 candidate
        let manifest = serde_json::json!({
            "narrator_candidates": [
                {"deployment": dep_slow, "family": "gpt-6-luna", "endpoint": "https://example.openai.azure.com", "api_version": "2024-10-21"},
                {"deployment": "test-failover-gpt-4.1-mini", "family": "gpt-4.1-mini", "endpoint": "https://example.openai.azure.com", "api_version": "2024-10-21"},
                {"deployment": "test-failover-gpt-5.6-luna", "family": "gpt-5.6-luna", "endpoint": "https://example.openai.azure.com", "api_version": "2024-10-21"}
            ]
        });
        let (picked_dep, _, _) = select_passive_healthy_t1_candidate(
            &manifest,
            ModelTaskProfile::T1Standard,
            dep_slow,
            now + 5,
            None,
            None,
        )
        .ok_or("must fail over to healthy candidate")?;
        assert_eq!(picked_dep, "test-failover-gpt-5.6-luna");
        Ok(())
    }

    #[test]
    fn fails_over_on_429_and_enforces_hysteresis_before_recovery() {
        let now = 10_000_u64;
        let initial = ProfileRoutingDecision {
            profile: "t1.standard".into(),
            selected_deployment: Some("fdai-t1-gpt-6-luna".into()),
            selected_family: Some("gpt-6-luna".into()),
            selected_publisher: Some("OpenAI".into()),
            selected_endpoint: Some("https://example.openai.azure.com".into()),
            priority_rank: Some(0),
            reason: "primary_slo_ok".into(),
            switched: false,
            previous_deployment: None,
            last_switch_epoch_secs: 9_000,
            p50_ms: Some(1400),
            ttft_p50_ms: Some(1100),
        };

        // 1. Primary gets HTTP 429 -> immediate failover to #2 (gpt-5.6-luna).
        let cands_429 = vec![
            mk_cand("fdai-t1-gpt-6-luna", "gpt-6-luna", "OpenAI", (1100, 1400), (1, 0), now + 120, Some(429)),
            mk_cand("fdai-t1-gpt-5.6-luna", "gpt-5.6-luna", "OpenAI", (920, 1150), (0, 3), 0, Some(200)),
        ];
        let after_429 = select_profile_deployment(
            ModelTaskProfile::T1Standard,
            &cands_429,
            Some(&initial),
            now,
            None,
        );
        assert_eq!(after_429.selected_deployment.as_deref(), Some("fdai-t1-gpt-5.6-luna"));
        assert_eq!(after_429.reason, "http_429");
        assert!(after_429.switched);

        // 2. 150s later (< 300s cooldown), primary looks fast again -> hysteresis holds #2 (no flapping).
        let cands_early = vec![
            mk_cand("fdai-t1-gpt-6-luna", "gpt-6-luna", "OpenAI", (900, 1300), (0, 3), 0, Some(200)),
            mk_cand("fdai-t1-gpt-5.6-luna", "gpt-5.6-luna", "OpenAI", (950, 1200), (0, 5), 0, Some(200)),
        ];
        let hold = select_profile_deployment(
            ModelTaskProfile::T1Standard,
            &cands_early,
            Some(&after_429),
            now + 150,
            None,
        );
        assert_eq!(hold.selected_deployment.as_deref(), Some("fdai-t1-gpt-5.6-luna"));
        assert_eq!(hold.reason, "hysteresis_hold");
        assert!(!hold.switched);

        // 3. 350s later (>= 300s cooldown), primary passes tight margin (<= 1800ms) with >=2 successes -> recovers.
        let recovered = select_profile_deployment(
            ModelTaskProfile::T1Standard,
            &cands_early,
            Some(&hold),
            now + 350,
            None,
        );
        assert_eq!(recovered.selected_deployment.as_deref(), Some("fdai-t1-gpt-6-luna"));
        assert_eq!(recovered.reason, "hysteresis_recovered");
        assert!(recovered.switched);
    }

    #[test]
    fn isolates_deep_reasoning_from_t1_and_enforces_mixed_model_publisher_exclusion() {
        let cands = vec![
            mk_cand("fdai-t1-mai-thinking-1", "MAI-Thinking-1", "Microsoft", (7600, 7650), (0, 2), 0, Some(200)),
            mk_cand("fdai-t1-phi-4-reasoning", "Phi-4-reasoning", "Microsoft", (1777, 11559), (0, 2), 0, Some(200)),
            mk_cand("t2.reasoner.primary", "gpt-5.4", "OpenAI", (1200, 2200), (0, 2), 0, Some(200)),
        ];
        // T1 must reject deep-reasoning models; only non-deep-reasoning survives (none here except gpt-5.4).
        assert!(is_deep_reasoning_family("MAI-Thinking-1"));
        assert!(is_deep_reasoning_family("Phi-4-reasoning"));
        assert!(!is_deep_reasoning_family("gpt-6-luna"));

        // T2Reasoning with excluded_publisher = "OpenAI" must pick Microsoft's MAI-Thinking-1.
        let critic = select_profile_deployment(
            ModelTaskProfile::T2Reasoning,
            &cands,
            None,
            10_000,
            Some("OpenAI"),
        );
        assert_eq!(critic.selected_deployment.as_deref(), Some("fdai-t1-mai-thinking-1"));
        assert_eq!(critic.selected_publisher.as_deref(), Some("Microsoft"));
    }

    #[test]
    fn fails_closed_when_all_circuits_are_open() {
        let now = 20_000_u64;
        let cands = vec![
            mk_cand("fdai-t1-gpt-6-luna", "gpt-6-luna", "OpenAI", (1100, 1400), (2, 0), now + 120, Some(429)),
            mk_cand("fdai-t1-gpt-5.6-luna", "gpt-5.6-luna", "OpenAI", (900, 1200), (2, 0), now + 60, Some(503)),
        ];
        let dec = select_profile_deployment(ModelTaskProfile::T1Standard, &cands, None, now, None);
        assert_eq!(dec.selected_deployment, None);
        assert_eq!(dec.reason, "all_candidates_unavailable");
    }

    #[test]
    fn unmeasured_higher_priority_candidate_cannot_promote_via_hysteresis() {
        let now = 30_000_u64;
        let thresholds = ModelTaskProfile::T1Standard.default_thresholds();
        let unmeasured = CandidateTelemetry {
            deployment: "fdai-t1-gpt-6-luna".into(),
            family: "gpt-6-luna".into(),
            publisher: "OpenAI".into(),
            endpoint: "https://example.openai.azure.com".into(),
            ttft_p50_ms: None,
            total_p50_ms: None,
            consecutive_failures: 0,
            consecutive_successes: 3,
            circuit_open_until_epoch: 0,
            last_status_code: Some(200),
        };
        assert!(!can_candidate_recover_with_hysteresis(
            &unmeasured,
            &thresholds,
            now - 500,
            now,
        ));
    }

    #[test]
    fn cross_region_failover_selects_eastus2_backup_when_primary_region_breaches_slo() {
        let now = 40_000_u64;
        let cands = vec![
            mk_cand("fdai-t1-gpt-6-luna", "gpt-6-luna", "OpenAI", (2200, 3900), (0, 2), 0, Some(200)),
            mk_cand("fdai-t1-gpt-5.6-luna", "gpt-5.6-luna", "OpenAI", (1900, 3200), (0, 2), 0, Some(200)),
            mk_cand("fdai-t1-gpt-oss-120b", "gpt-oss-120b", "OpenAI-OSS", (1140, 1426), (0, 2), 0, Some(200)),
        ];
        let dec = select_profile_deployment(ModelTaskProfile::T1Standard, &cands, None, now, None);
        assert_eq!(dec.selected_deployment.as_deref(), Some("fdai-t1-gpt-oss-120b"));
        assert_eq!(dec.reason, "priority_fallback");
    }

    #[test]
    fn normalize_streaming_passive_total_ms_preserves_fast_long_streams_and_catches_stalls() {
        let now = 60_000_u64;
        // Fast long-form stream: 859 output tokens at ~165 tok/s (ttft 900ms, total 6117ms)
        let fast_long_eff = normalize_streaming_passive_total_ms(6_117, Some(900), Some(859), 1_595);
        assert!(fast_long_eff < 2_500, "expected fast long stream within SLO, got {fast_long_eff}ms");
        let dep_fast_long = "test-passive-fast-long-luna-v1";
        record_passive_outcome_with_ttft(dep_fast_long, 200, Some(fast_long_eff), Some(900), now);
        record_passive_outcome_with_ttft(dep_fast_long, 200, Some(fast_long_eff), Some(950), now + 2);
        assert!(!is_deployment_passive_unhealthy_for_profile(
            dep_fast_long,
            ModelTaskProfile::T1Standard,
            now + 5,
        ));

        // Short response (<= 150 tokens) keeps raw elapsed_ms unchanged
        assert_eq!(normalize_streaming_passive_total_ms(2_039, Some(1_780), Some(104), 180), 2_039);

        // Genuinely stalled long stream (300 tokens taking 18s -> ~9s normalized) still fails over
        let stalled_eff = normalize_streaming_passive_total_ms(18_000, Some(2_000), Some(300), 900);
        assert!(stalled_eff > 5_000, "expected stalled stream to breach SLO, got {stalled_eff}ms");
        let dep_stalled = "test-passive-stalled-long-v1";
        record_passive_outcome_with_ttft(dep_stalled, 200, Some(stalled_eff), Some(2_000), now);
        assert!(is_deployment_passive_unhealthy_for_profile(
            dep_stalled,
            ModelTaskProfile::T1Standard,
            now + 5,
        ));
    }
}
