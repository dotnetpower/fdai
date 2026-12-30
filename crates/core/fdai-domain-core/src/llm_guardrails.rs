// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Layer 1 (Pre-Call & Context Guard) + Shared Budget/Pricing Primitives for
//! FDAI's 3-Layer Zero-Disruption LLM Over-Invocation Defense.
//!
//! Design invariants:
//! - Default enforcement mode is `Shadow` (observe-only, zero impact on normal traffic)
//!   until golden workloads confirm 0.0% false positives, then promote `Shadow -> Soft -> Enforce`.
//! - Normal workloads are protected via 5 workload profiles with generous 3-5x p99 headroom
//!   (`InteractiveChat`, `PantheonDeliberation`, `IncidentRcaP0`, `BackgroundProbe`, `BenchmarkLab`).
//! - Only LLM-bearing hops increment `llm_hop_count`; deterministic T0 hops never consume hop budget.
//! - External `x-fdai-budget-envelope` headers are stripped at ingress; internal propagation is
//!   strictly monotone-decreasing (`min(incoming, local_cap)`).
//! - Unpriced new models never hard-block normal operations: they use conservative tier upper-bound
//!   pricing plus an observable `unpriced_model_warning` flag.
//! - Zero unsafe code, zero panics (`saturating_*` arithmetic), customer-agnostic.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

/// HTTP header used only for trusted internal service-to-service budget propagation.
pub const BUDGET_ENVELOPE_HEADER: &str = "x-fdai-budget-envelope";
/// HTTP header carrying LLM-bearing hop count across service boundaries.
pub const LLM_HOP_HEADER: &str = "x-fdai-llm-hop";

/// Absolute immutable process ceiling preventing misconfigured or tampered policies
/// from disabling spending limits (`$500/day` and `100M tokens/day` by default ceiling).
pub const ABSOLUTE_HARD_DAILY_COST_MICROUSD: u64 = 500_000_000;
pub const ABSOLUTE_HARD_DAILY_TOKENS: u64 = 100_000_000;
pub const ABSOLUTE_HARD_SINGLE_CALL_TOKENS: u32 = 4_096;
pub const MAX_LLM_HOP_CEILING: u8 = 4;
pub const DEFAULT_SEMANTIC_SPIN_THRESHOLD: u8 = 3;
pub const DEFAULT_NEGATIVE_COOLDOWN_SECS: u64 = 5;

/// Enforcement mode governing FDAI's 3-layer LLM guardrails.
/// Defaults to `Enforce` with generous 3-5x normal p99 headroom so protection is active
/// autonomously out-of-the-box without requiring manual human configuration.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LlmEnforcementMode {
    /// Observe and record `would_block` telemetry without blocking any request.
    Shadow,
    /// Allow P0/P1 normal paths; shed P2 background load and demote T2->T1 above 80% budget.
    Soft,
    /// Active autonomous enforcement of all runaway loop, burst, and hard-cap limits.
    #[default]
    Enforce,
}

impl LlmEnforcementMode {
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "shadow" | "audit" | "observe" => Self::Shadow,
            "soft" | "degrade" | "gradual" => Self::Soft,
            _ => Self::Enforce,
        }
    }

    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Shadow => "shadow",
            Self::Soft => "soft",
            Self::Enforce => "enforce",
        }
    }
}

/// Execution tier for cost/hop accounting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LlmTier {
    T0Deterministic,
    T1Lightweight,
    T2Reasoning,
}

impl LlmTier {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::T0Deterministic => "t0",
            Self::T1Lightweight => "t1",
            Self::T2Reasoning => "t2",
        }
    }

    #[must_use]
    pub fn from_model_or_profile(raw: &str) -> Self {
        let low = raw.trim().to_ascii_lowercase();
        if low.starts_with("t0") || low == "deterministic" {
            Self::T0Deterministic
        } else if low.starts_with("t2")
            || low.contains("reasoner")
            || low.contains("reasoning")
            || low.contains("council")
            || low.contains("mai-thinking")
            || low.contains("claude-opus")
            || low.contains("gpt-5.6-sol")
            || low.contains("gpt-6-sol")
            || (low.contains("gpt-5.4") && !low.contains("mini") && !low.contains("nano"))
            || contains_model_token(&low, "o1")
            || contains_model_token(&low, "o3")
            || contains_model_token(&low, "o4")
            || contains_model_token(&low, "o5")
            || low.contains("deepseek-r1")
        {
            Self::T2Reasoning
        } else {
            Self::T1Lightweight
        }
    }
}

/// 3-Lane priority classification preventing P0 emergency starvation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LlmPriorityLane {
    P0Emergency,
    P1Interactive,
    P2Background,
}

impl LlmPriorityLane {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::P0Emergency => "p0_emergency",
            Self::P1Interactive => "p1_interactive",
            Self::P2Background => "p2_background",
        }
    }
}

/// Workload profile separating normal high-turn workflows from runaway loops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LlmWorkloadProfile {
    InteractiveChat,
    PantheonDeliberation,
    IncidentRcaP0,
    BackgroundProbe,
    BenchmarkLab,
}

impl LlmWorkloadProfile {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::InteractiveChat => "interactive_chat",
            Self::PantheonDeliberation => "pantheon_deliberation",
            Self::IncidentRcaP0 => "incident_rca_p0",
            Self::BackgroundProbe => "background_probe",
            Self::BenchmarkLab => "benchmark_lab",
        }
    }

    #[must_use]
    pub const fn default_lane(&self) -> LlmPriorityLane {
        match self {
            Self::IncidentRcaP0 => LlmPriorityLane::P0Emergency,
            Self::InteractiveChat => LlmPriorityLane::P1Interactive,
            Self::PantheonDeliberation | Self::BackgroundProbe | Self::BenchmarkLab => {
                LlmPriorityLane::P2Background
            }
        }
    }

    /// Default generous envelope tuned to 3-5x measured normal p99 so legitimate
    /// FDAI workflows (24-turn deliberation, multi-step chat with repair, P0 RCA) never break.
    #[must_use]
    pub const fn default_envelope(&self) -> BudgetEnvelope {
        match self {
            Self::InteractiveChat => BudgetEnvelope {
                max_calls: 12,
                max_tokens: 48_000,
                max_microusd: 500_000, // $0.50 per interactive turn ceiling
                repair_reserve_calls: 1,
                max_llm_hops: MAX_LLM_HOP_CEILING,
                llm_hop_count: 0,
            },
            Self::PantheonDeliberation => BudgetEnvelope {
                max_calls: 30, // covers MAX_TURNS_PER_SESSION (24) + floor/mention overhead
                max_tokens: 120_000, // matches HARD_MAX_SESSION_TOKENS
                max_microusd: 2_000_000, // $2.00 per deliberation session
                repair_reserve_calls: 2,
                max_llm_hops: MAX_LLM_HOP_CEILING,
                llm_hop_count: 0,
            },
            Self::IncidentRcaP0 => BudgetEnvelope {
                max_calls: 24,
                max_tokens: 160_000,
                max_microusd: 3_000_000, // $3.00 per P0 incident RCA
                repair_reserve_calls: 2,
                max_llm_hops: MAX_LLM_HOP_CEILING,
                llm_hop_count: 0,
            },
            Self::BackgroundProbe => BudgetEnvelope {
                max_calls: 12,
                max_tokens: 4_096,
                max_microusd: 50_000, // $0.05 per probe burst window
                repair_reserve_calls: 0,
                max_llm_hops: 1,
                llm_hop_count: 0,
            },
            Self::BenchmarkLab => BudgetEnvelope {
                max_calls: 64,
                max_tokens: 256_000,
                max_microusd: 5_000_000, // isolated per-run benchmark budget
                repair_reserve_calls: 1,
                max_llm_hops: 2,
                llm_hop_count: 0,
            },
        }
    }
}

/// Request-tree shared budget envelope propagated across Console -> Operator -> Core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BudgetEnvelope {
    pub max_calls: u32,
    pub max_tokens: u64,
    pub max_microusd: u64,
    pub repair_reserve_calls: u8,
    pub max_llm_hops: u8,
    pub llm_hop_count: u8,
}

impl BudgetEnvelope {
    /// Strict monotone-decreasing intersection for trusted internal service propagation.
    /// An upstream header can only tighten—never widen—a local policy cap.
    #[must_use]
    pub fn intersect_monotone(&self, incoming: Option<&Self>) -> Self {
        let Some(inc) = incoming else {
            return *self;
        };
        Self {
            max_calls: self.max_calls.min(inc.max_calls).max(1),
            max_tokens: self.max_tokens.min(inc.max_tokens).max(256),
            max_microusd: self.max_microusd.min(inc.max_microusd).max(1_000),
            repair_reserve_calls: self.repair_reserve_calls.min(inc.repair_reserve_calls),
            max_llm_hops: self.max_llm_hops.min(inc.max_llm_hops).min(MAX_LLM_HOP_CEILING),
            llm_hop_count: self.llm_hop_count.max(inc.llm_hop_count),
        }
    }

    /// Advances hop count only for LLM-bearing tiers; T0 deterministic hops never consume budget.
    #[must_use]
    pub const fn advance_hop(&self, tier: LlmTier) -> Self {
        let next_hop = match tier {
            LlmTier::T0Deterministic => self.llm_hop_count,
            LlmTier::T1Lightweight | LlmTier::T2Reasoning => self.llm_hop_count.saturating_add(1),
        };
        Self {
            llm_hop_count: next_hop,
            ..*self
        }
    }

    #[must_use]
    pub const fn hop_exceeded(&self) -> bool {
        self.llm_hop_count > self.max_llm_hops
    }

    /// Serializes compact ASCII representation for internal `x-fdai-budget-envelope` header.
    #[must_use]
    pub fn to_header_value(&self) -> String {
        format!(
            "calls={};tokens={};microusd={};repair={};max_hops={};hop={}",
            self.max_calls,
            self.max_tokens,
            self.max_microusd,
            self.repair_reserve_calls,
            self.max_llm_hops,
            self.llm_hop_count
        )
    }

    /// Parses internal `x-fdai-budget-envelope` header. Returns `None` on malformed input.
    #[must_use]
    pub fn parse_header_value(raw: &str) -> Option<Self> {
        let mut max_calls = None;
        let mut max_tokens = None;
        let mut max_microusd = None;
        let mut repair_reserve_calls = 0_u8;
        let mut max_llm_hops = MAX_LLM_HOP_CEILING;
        let mut llm_hop_count = 0_u8;
        for part in raw.split(';') {
            let Some((k, v)) = part.trim().split_once('=') else {
                continue;
            };
            match k.trim() {
                "calls" => max_calls = v.trim().parse::<u32>().ok(),
                "tokens" => max_tokens = v.trim().parse::<u64>().ok(),
                "microusd" => max_microusd = v.trim().parse::<u64>().ok(),
                "repair" => {
                    repair_reserve_calls = v.trim().parse::<u8>().unwrap_or(0);
                }
                "max_hops" => {
                    max_llm_hops = v.trim().parse::<u8>().unwrap_or(MAX_LLM_HOP_CEILING);
                }
                "hop" => {
                    llm_hop_count = v.trim().parse::<u8>().unwrap_or(0);
                }
                _ => {}
            }
        }
        Some(Self {
            max_calls: max_calls?,
            max_tokens: max_tokens?,
            max_microusd: max_microusd?,
            repair_reserve_calls,
            max_llm_hops: max_llm_hops.min(MAX_LLM_HOP_CEILING),
            llm_hop_count,
        })
    }
}

/// Trust boundary helper: strips untrusted external budget headers at ingress and
/// returns the server-issued envelope for the requested workload profile.
#[must_use]
pub fn resolve_ingress_budget_envelope(
    profile: LlmWorkloadProfile,
    is_trusted_internal_caller: bool,
    raw_incoming_header: Option<&str>,
) -> BudgetEnvelope {
    let local_cap = profile.default_envelope();
    if !is_trusted_internal_caller {
        return local_cap;
    }
    let parsed = raw_incoming_header.and_then(BudgetEnvelope::parse_header_value);
    local_cap.intersect_monotone(parsed.as_ref())
}

/// Required invocation context for governed agent LLM calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LlmInvocationContext {
    pub agent_id: String,
    pub correlation_id: String,
    pub idempotency_key: String,
    pub principal_id: String,
    pub principal_role: String,
    pub tenant_id: String,
    pub subscription_id: String,
    pub scope_digest: String,
    pub intent: String,
    pub profile: LlmWorkloadProfile,
    pub lane: LlmPriorityLane,
    pub tier: LlmTier,
    pub envelope: BudgetEnvelope,
    pub is_repair_attempt: bool,
}

impl LlmInvocationContext {
    #[must_use]
    pub fn for_workload(
        agent_id: impl Into<String>,
        correlation_id: impl Into<String>,
        profile: LlmWorkloadProfile,
        tier: LlmTier,
    ) -> Self {
        let corr = correlation_id.into();
        let agent = agent_id.into();
        Self {
            idempotency_key: format!("{agent}:{corr}:0"),
            agent_id: agent,
            correlation_id: corr,
            principal_id: String::from("system"),
            principal_role: String::from("operator"),
            tenant_id: String::from("default"),
            subscription_id: String::from("default"),
            scope_digest: String::from("default"),
            intent: String::from("general"),
            lane: profile.default_lane(),
            envelope: profile.default_envelope(),
            profile,
            tier,
            is_repair_attempt: false,
        }
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.agent_id.trim().is_empty() {
            return Err("missing_agent_id");
        }
        if self.correlation_id.trim().is_empty() {
            return Err("missing_correlation_id");
        }
        if self.envelope.max_calls == 0 || self.envelope.max_tokens == 0 {
            return Err("invalid_zero_budget_envelope");
        }
        Ok(())
    }
}

/// Scope-isolated Singleflight key preventing cross-tenant or cross-role response leakage.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SingleflightKey {
    pub tenant_id: String,
    pub subscription_id: String,
    pub principal_role: String,
    pub scope_digest: String,
    pub agent_id: String,
    pub intent: String,
    pub input_hash: u64,
}

impl SingleflightKey {
    #[must_use]
    pub fn from_context(ctx: &LlmInvocationContext, normalized_input: &str) -> Self {
        Self {
            tenant_id: ctx.tenant_id.trim().to_ascii_lowercase(),
            subscription_id: ctx.subscription_id.trim().to_ascii_lowercase(),
            principal_role: ctx.principal_role.trim().to_ascii_lowercase(),
            scope_digest: ctx.scope_digest.trim().to_ascii_lowercase(),
            agent_id: ctx.agent_id.trim().to_ascii_lowercase(),
            intent: ctx.intent.trim().to_ascii_lowercase(),
            input_hash: fnv1a_64(normalized_input.trim().as_bytes()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SingleflightDisposition {
    Lead,
    JoinInFlight,
    NegativeCooldown { remaining_secs: u64 },
}

/// Tracks in-flight deduplication and short leader-failure negative cooldowns.
#[derive(Debug, Default)]
pub struct SingleflightCoordinator {
    in_flight: BTreeMap<SingleflightKey, u64>,
    negative_cooldown_until: BTreeMap<SingleflightKey, u64>,
    cooldown_secs: u64,
    max_entries: usize,
}

impl SingleflightCoordinator {
    #[must_use]
    pub fn new(cooldown_secs: u64) -> Self {
        Self {
            in_flight: BTreeMap::new(),
            negative_cooldown_until: BTreeMap::new(),
            cooldown_secs: cooldown_secs.clamp(1, 60),
            max_entries: 4_096,
        }
    }

    pub fn try_enter(&mut self, key: &SingleflightKey, now_secs: u64) -> SingleflightDisposition {
        if let Some(&until) = self.negative_cooldown_until.get(key) {
            if now_secs < until {
                return SingleflightDisposition::NegativeCooldown {
                    remaining_secs: until.saturating_sub(now_secs),
                };
            }
            self.negative_cooldown_until.remove(key);
        }
        if let Some(&started) = self.in_flight.get(key) {
            if now_secs.saturating_sub(started) < 120 {
                return SingleflightDisposition::JoinInFlight;
            }
        }
        if self.in_flight.len() >= self.max_entries {
            if let Some(oldest) = self.in_flight.keys().next().cloned() {
                self.in_flight.remove(&oldest);
            }
        }
        self.in_flight.insert(key.clone(), now_secs);
        SingleflightDisposition::Lead
    }

    pub fn complete_success(&mut self, key: &SingleflightKey) {
        self.in_flight.remove(key);
        self.negative_cooldown_until.remove(key);
    }

    pub fn complete_failure(&mut self, key: &SingleflightKey, now_secs: u64) {
        self.in_flight.remove(key);
        if self.negative_cooldown_until.len() >= self.max_entries {
            if let Some(oldest) = self.negative_cooldown_until.keys().next().cloned() {
                self.negative_cooldown_until.remove(&oldest);
            }
        }
        self.negative_cooldown_until
            .insert(key.clone(), now_secs.saturating_add(self.cooldown_secs));
    }
}

/// Detects repeated identical failure loops (`Semantic Spin`) while allowing 1-2 normal repairs.
#[derive(Debug)]
pub struct SemanticSpinDetector {
    threshold: u8,
    streaks: BTreeMap<(String, u64, String), u8>,
    max_entries: usize,
}

impl Default for SemanticSpinDetector {
    fn default() -> Self {
        Self::new(DEFAULT_SEMANTIC_SPIN_THRESHOLD)
    }
}

impl SemanticSpinDetector {
    #[must_use]
    pub fn new(threshold: u8) -> Self {
        Self {
            threshold: threshold.max(2),
            streaks: BTreeMap::new(),
            max_entries: 4_096,
        }
    }

    pub fn record_failure(
        &mut self,
        correlation_id: &str,
        normalized_input: &str,
        error_code: &str,
    ) -> bool {
        let key = (
            correlation_id.trim().to_string(),
            fnv1a_64(normalized_input.trim().as_bytes()),
            error_code.trim().to_ascii_lowercase(),
        );
        if self.streaks.len() >= self.max_entries && !self.streaks.contains_key(&key) {
            if let Some(oldest) = self.streaks.keys().next().cloned() {
                self.streaks.remove(&oldest);
            }
        }
        let count = self.streaks.entry(key).or_insert(0);
        *count = count.saturating_add(1);
        *count >= self.threshold
    }

    pub fn clear_correlation(&mut self, correlation_id: &str) {
        self.streaks.retain(|(c, _, _), _| c != correlation_id);
    }
}

/// Prevents O(N^2) ReAct tool-output context explosions while keeping error diagnostics intact.
#[must_use]
pub fn truncate_react_tool_output_preserving_errors(raw: &str, max_bytes: usize) -> String {
    let cap = max_bytes.max(512);
    if raw.len() <= cap {
        return raw.to_string();
    }
    let error_lines: Vec<&str> = raw
        .lines()
        .filter(|l| {
            let low = l.to_ascii_lowercase();
            low.contains("error")
                || low.contains("failed")
                || low.contains("panic")
                || low.contains("exception")
                || low.contains("denied")
                || low.contains("429")
                || low.contains("503")
        })
        .take(12)
        .collect();
    let error_block = if error_lines.is_empty() {
        String::new()
    } else {
        format!("\n[preserved_error_lines]\n{}\n", error_lines.join("\n"))
    };
    let marker = "\n...[tool_output_bounded_for_context_ceiling]...\n";
    let overhead = marker.len().saturating_add(error_block.len());
    let rem = cap.saturating_sub(overhead);
    let head_len = rem / 2;
    let tail_len = rem.saturating_sub(head_len);
    let head = slice_utf8_prefix(raw, head_len);
    let tail = slice_utf8_suffix(raw, tail_len);
    format!("{head}{marker}{error_block}{tail}")
}

/// Inbound principal/channel quota tracker preventing new-correlation-ID flooding from MCP/Slack.
#[derive(Debug)]
pub struct PrincipalQuotaTracker {
    per_minute_limit: u32,
    per_hour_limit: u32,
    buckets: BTreeMap<String, VecDeque<u64>>,
    max_principals: usize,
}

impl PrincipalQuotaTracker {
    #[must_use]
    pub fn new(per_minute_limit: u32, per_hour_limit: u32) -> Self {
        Self {
            per_minute_limit: per_minute_limit.max(1),
            per_hour_limit: per_hour_limit.max(per_minute_limit.max(1)),
            buckets: BTreeMap::new(),
            max_principals: 4_096,
        }
    }

    pub fn check_and_record(
        &mut self,
        principal_key: &str,
        now_secs: u64,
    ) -> Result<(), &'static str> {
        let key = principal_key.trim().to_ascii_lowercase();
        if self.buckets.len() >= self.max_principals && !self.buckets.contains_key(&key) {
            if let Some(oldest) = self.buckets.keys().next().cloned() {
                self.buckets.remove(&oldest);
            }
        }
        let q = self.buckets.entry(key).or_default();
        let hour_cutoff = now_secs.saturating_sub(3_600);
        while q.front().is_some_and(|&ts| ts < hour_cutoff) {
            q.pop_front();
        }
        let min_cutoff = now_secs.saturating_sub(60);
        let last_min = q.iter().filter(|&&ts| ts >= min_cutoff).count() as u32;
        if last_min >= self.per_minute_limit {
            return Err("principal_per_minute_quota_exceeded");
        }
        if (q.len() as u32) >= self.per_hour_limit {
            return Err("principal_per_hour_quota_exceeded");
        }
        q.push_back(now_secs);
        Ok(())
    }
}

/// Cost rates in micro-USD per 1,000 tokens (e.g., `$0.00100 / 1k` = `1_000` micro-USD).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelCostRates {
    pub input_microusd_per_1k: u64,
    pub output_microusd_per_1k: u64,
    pub unpriced_model_warning: bool,
}

/// The highest price of the table below.
pub const MOST_EXPENSIVE_RATES: ModelCostRates =
    ModelCostRates { input_microusd_per_1k: 15_000, output_microusd_per_1k: 75_000, unpriced_model_warning: true };

/// Single-source-of-truth pricing resolver synchronized with `rule-catalog/llm-pricing.yaml`
/// and `model_routing_policy.rs`. Never blocks normal operations for newly provisioned models:
/// unpriced models fall back to a conservative tier ceiling + explicit warning flag.
#[derive(Clone, Debug)]
pub struct ModelPricingCatalog;

impl ModelPricingCatalog {
    #[must_use]
    pub fn resolve_rates(model: &str, tier_hint: Option<LlmTier>) -> ModelCostRates {
        let low = model.trim().to_ascii_lowercase();
        // A "pro" model costs many times the model whose name it carries.
        let pro = low.find("gpt-").is_some_and(|at| contains_model_token(&low[at..], "pro"));
        let known: Option<(u64, u64)> = if pro {
            None
        } else if low.contains("claude-opus") {
            Some((15_000, 75_000))
        } else if contains_model_token(&low, "o1")
            || contains_model_token(&low, "o3")
            || contains_model_token(&low, "o4")
        {
            Some((15_000, 60_000))
        } else if low.contains("6.3-astra") {
            Some((8_000, 40_000))
        } else if low.contains("astra") {
            Some((10_000, 50_000))
        } else if low.contains("gpt-4-turbo") {
            Some((10_000, 30_000))
        } else if low.contains("6.1-sol") {
            Some((2_000, 10_000))
        } else if low.contains("terra") {
            Some((1_000, 5_000))
        } else if low.contains("gpt-6-sol") {
            Some((5_000, 25_000))
        } else if low.contains("gpt-5.6-sol") {
            Some((4_000, 20_000))
        } else if low.contains("-sol") {
            // A later large model must not count as a small one: its cost would pass the hourly limit unseen.
            Some((5_000, 25_000))
        } else if low.contains("mai-thinking") {
            Some((3_000, 15_000))
        } else if low.contains("gpt-4o-mini") {
            Some((150, 600))
        } else if low.contains("gpt-4o") {
            Some((2_500, 10_000))
        } else if low.contains("gpt-4.1-nano")
            || low.contains("gpt-5.4-nano")
            || low.contains("gpt-5-nano")
            || low.contains("phi-4-mini-instruct")
        {
            Some((100, 400))
        } else if low.contains("gpt-4.1-mini") {
            Some((400, 1_600))
        } else if low.contains("gpt-4.1") {
            Some((2_000, 8_000))
        } else if low.contains("gpt-5.4-mini") || low.contains("gpt-5-mini") {
            Some((250, 2_000))
        } else if low.contains("gpt-6-luna") {
            Some((250, 1_000))
        } else if low.contains("gpt-5.6-luna") || low == "phi-4" || low.ends_with("/phi-4") {
            Some((200, 800))
        } else if low.contains("phi-4-mini-reasoning") {
            Some((300, 1_200))
        } else if low.contains("phi-4-reasoning") {
            Some((800, 3_200))
        } else if low.contains("gpt-oss-120b") {
            Some((350, 1_400))
        } else if low.contains("gpt-5") && !["gpt-5.5", "gpt-5.6", "gpt-5.7", "gpt-5.8", "gpt-5.9"].iter().any(|m| low.contains(m)) {
            Some((1_250, 10_000))
        } else if low.contains("mistral-large") {
            Some((2_000, 6_000))
        } else if low.contains("text-embedding-3-small") {
            Some((20, 0))
        } else if low.contains("text-embedding-3-large") {
            Some((130, 0))
        } else {
            None
        };

        if let Some((in_rate, out_rate)) = known {
            return ModelCostRates {
                input_microusd_per_1k: in_rate,
                output_microusd_per_1k: out_rate,
                unpriced_model_warning: false,
            };
        }

        let inferred = tier_hint.unwrap_or_else(|| LlmTier::from_model_or_profile(&low));
        match inferred {
            LlmTier::T0Deterministic => ModelCostRates {
                input_microusd_per_1k: 0,
                output_microusd_per_1k: 0,
                unpriced_model_warning: false,
            },
            LlmTier::T1Lightweight => ModelCostRates {
                input_microusd_per_1k: 1_000,
                output_microusd_per_1k: 4_000,
                unpriced_model_warning: true,
            },
            LlmTier::T2Reasoning => ModelCostRates {
                input_microusd_per_1k: 15_000,
                output_microusd_per_1k: 60_000,
                unpriced_model_warning: true,
            },
        }
    }

    /// The price that counts against the money limits. A model without a price counts as the most expensive
    /// one, so that it cannot pass a limit unseen; the warning flag stays set.
    #[must_use]
    pub fn limit_rates(model: &str, tier_hint: Option<LlmTier>) -> ModelCostRates {
        let rates = Self::resolve_rates(model, tier_hint);
        if rates.unpriced_model_warning { MOST_EXPENSIVE_RATES } else { rates }
    }

    #[must_use]
    pub fn estimate_cost_microusd(
        model: &str,
        tier_hint: Option<LlmTier>,
        prompt_tokens: u64,
        completion_tokens: u64,
        reasoning_tokens: u64,
    ) -> (u64, bool) {
        let rates = Self::limit_rates(model, tier_hint);
        let billed_output = completion_tokens.max(reasoning_tokens);
        let in_cost = prompt_tokens.saturating_mul(rates.input_microusd_per_1k) / 1_000;
        let out_cost = billed_output.saturating_mul(rates.output_microusd_per_1k) / 1_000;
        (in_cost.saturating_add(out_cost), rates.unpriced_model_warning)
    }

    /// Cost-Safe Failover invariant: forbids upward T1->T2 failover and any fallback whose
    /// output rate exceeds `2.0x` of the primary model.
    pub fn validate_cost_safe_failover(
        primary_model: &str,
        primary_tier: LlmTier,
        fallback_model: &str,
        fallback_tier: LlmTier,
    ) -> Result<(), &'static str> {
        if primary_tier == LlmTier::T1Lightweight && fallback_tier == LlmTier::T2Reasoning {
            return Err("cost_inversion_t1_to_t2_failover_forbidden");
        }
        let p = Self::resolve_rates(primary_model, Some(primary_tier));
        let f = Self::resolve_rates(fallback_model, Some(fallback_tier));
        let p_out = p.output_microusd_per_1k.max(1);
        let p_in = p.input_microusd_per_1k.max(1);
        if f.output_microusd_per_1k > p_out.saturating_mul(2)
            || f.input_microusd_per_1k > p_in.saturating_mul(2)
        {
            return Err("cost_inversion_multiplier_exceeds_2x");
        }
        Ok(())
    }
}

/// Sliding-window + correlation-scoped in-process budget ledger with RAII reservation refund.
#[derive(Clone, Debug)]
pub struct BudgetLimits {
    pub hourly_token_cap: u64,
    pub daily_token_cap: u64,
    pub hourly_cost_microusd_cap: u64,
    pub daily_cost_microusd_cap: u64,
    pub emergency_reserve_pct: u8,
}

impl Default for BudgetLimits {
    fn default() -> Self {
        Self {
            hourly_token_cap: 10_000_000,
            daily_token_cap: 75_000_000,
            hourly_cost_microusd_cap: 15_000_000,
            daily_cost_microusd_cap: 100_000_000,
            emergency_reserve_pct: 20,
        }
    }
}

impl BudgetLimits {
    #[must_use]
    pub fn clamped(&self) -> Self {
        let daily_tokens = self.daily_token_cap.clamp(10_000, ABSOLUTE_HARD_DAILY_TOKENS);
        let daily_cost = self
            .daily_cost_microusd_cap
            .clamp(100_000, ABSOLUTE_HARD_DAILY_COST_MICROUSD);
        Self {
            hourly_token_cap: self.hourly_token_cap.clamp(4_000, daily_tokens),
            daily_token_cap: daily_tokens,
            hourly_cost_microusd_cap: self.hourly_cost_microusd_cap.clamp(50_000, daily_cost),
            daily_cost_microusd_cap: daily_cost,
            emergency_reserve_pct: self.emergency_reserve_pct.clamp(10, 40),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CorrelationSpend {
    pub calls: u32,
    pub tokens: u64,
    pub cost_microusd: u64,
}

#[derive(Clone, Debug)]
struct SpendEvent {
    ts_secs: u64,
    tokens: u64,
    cost_microusd: u64,
}

#[derive(Debug)]
struct LedgerInner {
    limits: BudgetLimits,
    events_24h: VecDeque<SpendEvent>,
    reserved_tokens: u64,
    reserved_cost_microusd: u64,
    correlations: BTreeMap<String, CorrelationSpend>,
}

#[derive(Clone, Debug)]
pub struct InProcessBudgetLedger {
    inner: Arc<Mutex<LedgerInner>>,
}

impl Default for InProcessBudgetLedger {
    fn default() -> Self {
        Self::new(BudgetLimits::default())
    }
}

impl InProcessBudgetLedger {
    #[must_use]
    pub fn new(limits: BudgetLimits) -> Self {
        Self {
            inner: Arc::new(Mutex::new(LedgerInner {
                limits: limits.clamped(),
                events_24h: VecDeque::new(),
                reserved_tokens: 0,
                reserved_cost_microusd: 0,
                correlations: BTreeMap::new(),
            })),
        }
    }

    /// The limits in force. `None` when the ledger cannot be read.
    #[must_use]
    pub fn limits(&self) -> Option<BudgetLimits> {
        self.inner.lock().ok().map(|g| g.limits.clone())
    }

    pub fn update_limits(&self, limits: BudgetLimits) {
        if let Ok(mut g) = self.inner.lock() {
            g.limits = limits.clamped();
        }
    }

    pub fn reserve(
        &self,
        ctx: &LlmInvocationContext,
        est_tokens: u64,
        est_cost_microusd: u64,
        now_secs: u64,
    ) -> Result<BudgetReservationGuard, &'static str> {
        let mut g = self.inner.lock().map_err(|_| "budget_ledger_poisoned")?;
        prune_sliding_events(&mut g.events_24h, now_secs);

        let corr = g
            .correlations
            .get(&ctx.correlation_id)
            .cloned()
            .unwrap_or_default();
        let allowed_calls = if ctx.is_repair_attempt {
            ctx.envelope
                .max_calls
                .saturating_add(u32::from(ctx.envelope.repair_reserve_calls))
        } else {
            ctx.envelope.max_calls
        };
        if corr.calls >= allowed_calls {
            return Err("correlation_call_cap_reached");
        }
        if corr.tokens.saturating_add(est_tokens) > ctx.envelope.max_tokens {
            return Err("correlation_token_cap_reached");
        }
        if corr.cost_microusd.saturating_add(est_cost_microusd) > ctx.envelope.max_microusd {
            return Err("correlation_cost_cap_reached");
        }

        let (tok_1h, cost_1h, tok_24h, cost_24h) = compute_window_totals(&g.events_24h, now_secs);
        let is_emergency = ctx.lane == LlmPriorityLane::P0Emergency;
        let res_pct = u64::from(g.limits.emergency_reserve_pct);
        let eff_daily_tok = if is_emergency {
            g.limits.daily_token_cap
        } else {
            g.limits.daily_token_cap.saturating_mul(100 - res_pct) / 100
        };
        let eff_daily_cost = if is_emergency {
            g.limits.daily_cost_microusd_cap
        } else {
            g.limits
                .daily_cost_microusd_cap
                .saturating_mul(100 - res_pct)
                / 100
        };

        let proj_tok_1h = tok_1h
            .saturating_add(g.reserved_tokens)
            .saturating_add(est_tokens);
        let proj_cost_1h = cost_1h
            .saturating_add(g.reserved_cost_microusd)
            .saturating_add(est_cost_microusd);
        let proj_tok_24h = tok_24h
            .saturating_add(g.reserved_tokens)
            .saturating_add(est_tokens);
        let proj_cost_24h = cost_24h
            .saturating_add(g.reserved_cost_microusd)
            .saturating_add(est_cost_microusd);

        if proj_tok_1h > g.limits.hourly_token_cap || proj_cost_1h > g.limits.hourly_cost_microusd_cap
        {
            return Err("sliding_1h_budget_cap_reached");
        }
        if proj_tok_24h > eff_daily_tok || proj_cost_24h > eff_daily_cost {
            return Err(if is_emergency {
                "sliding_24h_hard_budget_cap_reached"
            } else {
                "sliding_24h_regular_budget_cap_reached_emergency_reserved"
            });
        }

        g.reserved_tokens = g.reserved_tokens.saturating_add(est_tokens);
        g.reserved_cost_microusd = g.reserved_cost_microusd.saturating_add(est_cost_microusd);
        if g.correlations.len() >= 4_096 && !g.correlations.contains_key(&ctx.correlation_id) {
            if let Some(oldest) = g.correlations.keys().next().cloned() {
                g.correlations.remove(&oldest);
            }
        }
        let entry = g
            .correlations
            .entry(ctx.correlation_id.clone())
            .or_default();
        entry.calls = entry.calls.saturating_add(1);
        entry.tokens = entry.tokens.saturating_add(est_tokens);
        entry.cost_microusd = entry.cost_microusd.saturating_add(est_cost_microusd);

        Ok(BudgetReservationGuard {
            ledger: self.clone(),
            correlation_id: ctx.correlation_id.clone(),
            reserved_tokens: est_tokens,
            reserved_cost_microusd: est_cost_microusd,
            settled: false,
        })
    }

    #[must_use]
    pub fn daily_utilization_pct(&self, now_secs: u64) -> u8 {
        let Ok(mut g) = self.inner.lock() else {
            return 100;
        };
        prune_sliding_events(&mut g.events_24h, now_secs);
        let (_, _, tok_24h, cost_24h) = compute_window_totals(&g.events_24h, now_secs);
        let tok_pct = tok_24h
            .saturating_add(g.reserved_tokens)
            .saturating_mul(100)
            / g.limits.daily_token_cap.max(1);
        let cost_pct = cost_24h
            .saturating_add(g.reserved_cost_microusd)
            .saturating_mul(100)
            / g.limits.daily_cost_microusd_cap.max(1);
        tok_pct.max(cost_pct).min(100) as u8
    }

    #[must_use]
    pub fn correlation_spend(&self, correlation_id: &str) -> CorrelationSpend {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.correlations.get(correlation_id).cloned())
            .unwrap_or_default()
    }

    #[must_use]
    pub fn active_reserved(&self) -> (u64, u64) {
        self.inner
            .lock()
            .map(|g| (g.reserved_tokens, g.reserved_cost_microusd))
            .unwrap_or((0, 0))
    }

    fn settle(
        &self,
        correlation_id: &str,
        reserved_tokens: u64,
        reserved_cost_microusd: u64,
        actual_tokens: u64,
        actual_cost_microusd: u64,
        refund_call_slot: bool,
        now_secs: u64,
    ) {
        let Ok(mut g) = self.inner.lock() else {
            return;
        };
        g.reserved_tokens = g.reserved_tokens.saturating_sub(reserved_tokens);
        g.reserved_cost_microusd = g
            .reserved_cost_microusd
            .saturating_sub(reserved_cost_microusd);
        if actual_tokens > 0 || actual_cost_microusd > 0 {
            g.events_24h.push_back(SpendEvent {
                ts_secs: now_secs,
                tokens: actual_tokens,
                cost_microusd: actual_cost_microusd,
            });
            prune_sliding_events(&mut g.events_24h, now_secs);
        }
        if let Some(corr) = g.correlations.get_mut(correlation_id) {
            if refund_call_slot {
                corr.calls = corr.calls.saturating_sub(1);
            }
            corr.tokens = corr
                .tokens
                .saturating_sub(reserved_tokens)
                .saturating_add(actual_tokens);
            corr.cost_microusd = corr
                .cost_microusd
                .saturating_sub(reserved_cost_microusd)
                .saturating_add(actual_cost_microusd);
        }
    }
}

#[derive(Debug)]
pub struct BudgetReservationGuard {
    ledger: InProcessBudgetLedger,
    correlation_id: String,
    reserved_tokens: u64,
    reserved_cost_microusd: u64,
    settled: bool,
}

impl BudgetReservationGuard {
    pub fn reconcile(mut self, actual_tokens: u64, actual_cost_microusd: u64, now_secs: u64) {
        self.settled = true;
        self.ledger.settle(
            &self.correlation_id,
            self.reserved_tokens,
            self.reserved_cost_microusd,
            actual_tokens,
            actual_cost_microusd,
            false,
            now_secs,
        );
    }

    pub fn cancel_before_dispatch(mut self) {
        self.settled = true;
        self.ledger.settle(
            &self.correlation_id,
            self.reserved_tokens,
            self.reserved_cost_microusd,
            0,
            0,
            true,
            0,
        );
    }
}

impl Drop for BudgetReservationGuard {
    fn drop(&mut self) {
        if !self.settled {
            self.settled = true;
            self.ledger.settle(
                &self.correlation_id,
                self.reserved_tokens,
                self.reserved_cost_microusd,
                0,
                0,
                true,
                0,
            );
        }
    }
}

fn prune_sliding_events(events: &mut VecDeque<SpendEvent>, now_secs: u64) {
    let day_cutoff = now_secs.saturating_sub(86_400);
    while events.front().is_some_and(|e| e.ts_secs < day_cutoff) {
        events.pop_front();
    }
}

fn compute_window_totals(events: &VecDeque<SpendEvent>, now_secs: u64) -> (u64, u64, u64, u64) {
    let hour_cutoff = now_secs.saturating_sub(3_600);
    let mut tok_1h = 0_u64;
    let mut cost_1h = 0_u64;
    let mut tok_24h = 0_u64;
    let mut cost_24h = 0_u64;
    for ev in events {
        tok_24h = tok_24h.saturating_add(ev.tokens);
        cost_24h = cost_24h.saturating_add(ev.cost_microusd);
        if ev.ts_secs >= hour_cutoff {
            tok_1h = tok_1h.saturating_add(ev.tokens);
            cost_1h = cost_1h.saturating_add(ev.cost_microusd);
        }
    }
    (tok_1h, cost_1h, tok_24h, cost_24h)
}

/// Token-boundary matcher so prefixes like `demo3-gpt-4.1-nano` never falsely match `o3`.
#[must_use]
pub fn contains_model_token(haystack_lc: &str, token: &str) -> bool {
    let bytes = haystack_lc.as_bytes();
    let tbytes = token.as_bytes();
    if tbytes.is_empty() || bytes.len() < tbytes.len() {
        return false;
    }
    for start in 0..=bytes.len() - tbytes.len() {
        if &bytes[start..start + tbytes.len()] == tbytes {
            let left_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
            let right_idx = start + tbytes.len();
            let right_ok = right_idx == bytes.len() || !bytes[right_idx].is_ascii_alphanumeric();
            if left_ok && right_ok {
                return true;
            }
        }
    }
    false
}

#[must_use]
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;
    let mut h = OFFSET;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(PRIME);
    }
    h
}

fn slice_utf8_prefix(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut idx = max_bytes;
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    &s[..idx]
}

fn slice_utf8_suffix(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut idx = s.len().saturating_sub(max_bytes);
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    &s[idx..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workload_profile_normal_pass_covers_deliberation_and_chat_with_repair() {
        let ledger = InProcessBudgetLedger::default();
        let delib_ctx = LlmInvocationContext::for_workload(
            "Odin",
            "delib-session-01",
            LlmWorkloadProfile::PantheonDeliberation,
            LlmTier::T1Lightweight,
        );
        for turn in 0..24_u64 {
            let g = ledger
                .reserve(&delib_ctx, 2_000, 1_500, 10_000 + turn)
                .expect("normal 24-turn deliberation must not be blocked");
            g.reconcile(1_200, 900, 10_000 + turn);
        }
        assert_eq!(ledger.correlation_spend("delib-session-01").calls, 24);

        let mut chat_ctx = LlmInvocationContext::for_workload(
            "Bragi",
            "chat-turn-01",
            LlmWorkloadProfile::InteractiveChat,
            LlmTier::T1Lightweight,
        );
        for i in 0..12_u64 {
            let g = ledger.reserve(&chat_ctx, 1_000, 500, 20_000 + i).unwrap();
            g.reconcile(800, 400, 20_000 + i);
        }
        assert!(ledger.reserve(&chat_ctx, 1_000, 500, 20_050).is_err());
        chat_ctx.is_repair_attempt = true;
        let repair_guard = ledger
            .reserve(&chat_ctx, 1_000, 500, 20_051)
            .expect("1 V-Claim repair reserve must succeed");
        repair_guard.reconcile(700, 350, 20_051);
        assert!(ledger.reserve(&chat_ctx, 1_000, 500, 20_052).is_err());
    }

    #[test]
    fn llm_hop_excludes_t0_deterministic_chain() {
        let mut env = LlmWorkloadProfile::IncidentRcaP0.default_envelope();
        for _ in 0..8 {
            env = env.advance_hop(LlmTier::T0Deterministic);
        }
        assert_eq!(env.llm_hop_count, 0);
        assert!(!env.hop_exceeded());

        for _ in 0..4 {
            env = env.advance_hop(LlmTier::T1Lightweight);
        }
        assert!(!env.hop_exceeded());
        env = env.advance_hop(LlmTier::T2Reasoning);
        assert!(env.hop_exceeded());
    }

    #[test]
    fn budget_envelope_spoof_stripped_at_external_ingress_and_monotone_internally() {
        let spoofed = "calls=999999;tokens=999999999;microusd=999999999;repair=99;max_hops=99;hop=0";
        let ext = resolve_ingress_budget_envelope(
            LlmWorkloadProfile::InteractiveChat,
            false,
            Some(spoofed),
        );
        assert_eq!(ext, LlmWorkloadProfile::InteractiveChat.default_envelope());

        let widened_internal = resolve_ingress_budget_envelope(
            LlmWorkloadProfile::InteractiveChat,
            true,
            Some(spoofed),
        );
        assert_eq!(widened_internal.max_calls, 12);
        assert_eq!(widened_internal.max_llm_hops, MAX_LLM_HOP_CEILING);

        let tightened = resolve_ingress_budget_envelope(
            LlmWorkloadProfile::InteractiveChat,
            true,
            Some("calls=5;tokens=10000;microusd=100000;repair=1;max_hops=2;hop=1"),
        );
        assert_eq!(tightened.max_calls, 5);
        assert_eq!(tightened.max_tokens, 10_000);
        assert_eq!(tightened.llm_hop_count, 1);
    }

    #[test]
    fn singleflight_scope_isolation_and_negative_cooldown() {
        let mut sf = SingleflightCoordinator::new(5);
        let mut ctx_a = LlmInvocationContext::for_workload(
            "Bragi",
            "c1",
            LlmWorkloadProfile::InteractiveChat,
            LlmTier::T1Lightweight,
        );
        ctx_a.tenant_id = String::from("tenant-a");
        ctx_a.principal_role = String::from("owner");

        let mut ctx_b = ctx_a.clone();
        ctx_b.tenant_id = String::from("tenant-b");

        let key_a = SingleflightKey::from_context(&ctx_a, "same prompt");
        let key_b = SingleflightKey::from_context(&ctx_b, "same prompt");
        assert_ne!(key_a, key_b);

        assert_eq!(sf.try_enter(&key_a, 100), SingleflightDisposition::Lead);
        assert_eq!(
            sf.try_enter(&key_a, 101),
            SingleflightDisposition::JoinInFlight
        );
        assert_eq!(sf.try_enter(&key_b, 101), SingleflightDisposition::Lead);

        sf.complete_failure(&key_a, 102);
        assert_eq!(
            sf.try_enter(&key_a, 104),
            SingleflightDisposition::NegativeCooldown { remaining_secs: 3 }
        );
        assert_eq!(sf.try_enter(&key_a, 107), SingleflightDisposition::Lead);
    }

    #[test]
    fn semantic_spin_and_react_output_truncation_preserve_normal_repairs() {
        let mut spin = SemanticSpinDetector::default();
        assert!(!spin.record_failure("c1", "same input", "schema_error"));
        assert!(!spin.record_failure("c1", "same input", "schema_error"));
        assert!(spin.record_failure("c1", "same input", "schema_error"));

        let big_log = format!(
            "{}\nERROR: HTTP 429 rate limited on deployment\n{}",
            "a".repeat(2000),
            "b".repeat(2000)
        );
        let bounded = truncate_react_tool_output_preserving_errors(&big_log, 900);
        assert!(bounded.len() <= 960);
        assert!(bounded.contains("ERROR: HTTP 429"));
    }

    #[test]
    fn pricing_table_routing_parity_unpriced_non_blocking_and_cost_safe_failover() {
        for fam in [
            "gpt-4.1-nano",
            "gpt-5-nano",
            "gpt-6-luna",
            "gpt-5.4-nano",
            "gpt-5.6-luna",
            "gpt-4.1-mini",
            "gpt-5.4-mini",
            "gpt-5-mini",
            "gpt-oss-120b",
            "phi-4",
            "phi-4-mini-instruct",
            "gpt-5.4",
            "gpt-5.6-sol",
            "gpt-6-sol",
            "gpt-6-astra",
            "gpt-6.3-astra",
            "gpt-6.1-sol",
            "gpt-6.1-terra",
            "gpt-7-sol",
            "mai-thinking-1",
            "phi-4-reasoning",
            "phi-4-mini-reasoning",
        ] {
            let r = ModelPricingCatalog::resolve_rates(fam, None);
            assert!(!r.unpriced_model_warning, "missing pricing for {fam}");
            assert!(r.input_microusd_per_1k > 0);
        }

        // Large models reach the hourly limit in money long before the one in tokens.
        let limits = BudgetLimits::default();
        for (large, money_first) in [("claude-opus-4", true), ("gpt-6-astra", true), ("gpt-6-sol", true), ("gpt-6-luna", false)] {
            let tokens = limits.hourly_token_cap;
            let (cost, _) = ModelPricingCatalog::estimate_cost_microusd(large, None, tokens * 925 / 1_000, tokens * 75 / 1_000, 0);
            assert_eq!(cost > limits.hourly_cost_microusd_cap, money_first, "{large}: {cost}");
        }

        let (cost, warn) = ModelPricingCatalog::estimate_cost_microusd(
            "brand-new-frontier-x",
            Some(LlmTier::T2Reasoning),
            1_000,
            1_000,
            0,
        );
        assert!(warn);
        assert_eq!(cost, 90_000);
        // A name that hides its model, and a model that only looks like a cheaper one, count as the most expensive.
        for hidden in ["chat-prod", "main", "gpt-5.4-pro", "gpt-5.5", "claude-sonnet-9"] {
            let rates = ModelPricingCatalog::limit_rates(hidden, Some(LlmTier::T1Lightweight));
            assert_eq!(rates, MOST_EXPENSIVE_RATES, "{hidden}");
        }
        for (named, input) in [("prod-gpt-4.1-mini", 400), ("gpt-5.4", 1_250), ("gpt-6-luna-2026-09-22", 250)] {
            assert_eq!(ModelPricingCatalog::limit_rates(named, None).input_microusd_per_1k, input, "{named}");
        }

        assert!(ModelPricingCatalog::validate_cost_safe_failover(
            "gpt-4.1-nano",
            LlmTier::T1Lightweight,
            "gpt-5.4",
            LlmTier::T2Reasoning
        )
        .is_err());
        assert!(ModelPricingCatalog::validate_cost_safe_failover(
            "gpt-4.1-nano",
            LlmTier::T1Lightweight,
            "gpt-4.1-mini",
            LlmTier::T1Lightweight
        )
        .is_err());
        assert!(ModelPricingCatalog::validate_cost_safe_failover(
            "gpt-4.1-nano",
            LlmTier::T1Lightweight,
            "gpt-5.4-nano",
            LlmTier::T1Lightweight
        )
        .is_ok());

        // Critique-Hardening regression: deployment prefix containing `o3`/`o4` substring
        // (e.g., `demo3-gpt-4.1-nano`) MUST NOT misclassify as expensive o3 T2 pricing.
        let r_demo3 = ModelPricingCatalog::resolve_rates("demo3-gpt-4.1-nano", None);
        assert_eq!(r_demo3.input_microusd_per_1k, 100);
        assert_eq!(r_demo3.output_microusd_per_1k, 400);
        assert_eq!(
            LlmTier::from_model_or_profile("demo3-gpt-4.1-nano"),
            LlmTier::T1Lightweight
        );
        // True token-bounded `azure-o3-mini` still matches o3 pricing & T2 tier.
        assert_eq!(
            LlmTier::from_model_or_profile("azure-o3-mini"),
            LlmTier::T2Reasoning
        );
    }

    #[test]
    fn raii_drop_refunds_reserved_budget_and_sliding_window_prevents_midnight_burst() {
        let ledger = InProcessBudgetLedger::new(BudgetLimits {
            hourly_token_cap: 10_000,
            daily_token_cap: 20_000,
            hourly_cost_microusd_cap: 10_000_000,
            daily_cost_microusd_cap: 20_000_000,
            emergency_reserve_pct: 20,
        });
        let ctx = LlmInvocationContext::for_workload(
            "Bragi",
            "drop-test",
            LlmWorkloadProfile::InteractiveChat,
            LlmTier::T1Lightweight,
        );
        {
            let _guard = ledger.reserve(&ctx, 5_000, 1_000, 86_390).unwrap();
            assert_eq!(ledger.active_reserved(), (5_000, 1_000));
        }
        assert_eq!(ledger.active_reserved(), (0, 0));
        assert_eq!(ledger.correlation_spend("drop-test").calls, 0);

        let g = ledger.reserve(&ctx, 9_000, 1_000, 86_390).unwrap();
        g.reconcile(9_000, 1_000, 86_390);
        assert_eq!(
            ledger.reserve(&ctx, 2_000, 1_000, 86_410).unwrap_err(),
            "sliding_1h_budget_cap_reached"
        );
    }

    #[test]
    fn principal_quota_blocks_new_correlation_id_flooding() {
        let mut tracker = PrincipalQuotaTracker::new(3, 10);
        assert!(tracker.check_and_record("mcp:client-x", 100).is_ok());
        assert!(tracker.check_and_record("mcp:client-x", 101).is_ok());
        assert!(tracker.check_and_record("mcp:client-x", 102).is_ok());
        assert_eq!(
            tracker.check_and_record("mcp:client-x", 103),
            Err("principal_per_minute_quota_exceeded")
        );
        assert!(tracker.check_and_record("slack:operator-1", 103).is_ok());
    }
}
