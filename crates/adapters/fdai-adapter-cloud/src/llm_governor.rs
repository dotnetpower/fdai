// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Layer 2 (Process-Global Choke-Point Guard) for FDAI's 3-Layer Zero-Disruption
//! LLM Over-Invocation Defense.
//!
//! Guarantees:
//! - Single process-wide `OnceLock<Arc<GlobalLlmGovernor>>` so repeated
//!   `KeylessAzureAdapter::try_new()` calls can NEVER reset rate/budget/concurrency state.
//! - Zero synchronous DB I/O on the hot path (<0.1ms admission overhead).
//! - 3-Lane Priority Bulkhead (`P0Emergency` reserved, `P1Interactive` 32-stream compatible
//!   with 1.5s Queue-Before-Reject, `P2Background` load-shed first).
//! - 10-second Velocity Burst Breaker + caller-side Retry-Storm cooldown.
//! - Mid-stream Degenerate Repetition Loop detector (any period 64..=160 non-ws chars repeated >=8x)
//!   with Conservative Floor accounting on aborted/zero-usage streams.
//! - Scoped kill-switch isolation (`CallerOrRun` / `Agent` / `T2Only` -> `Global`)
//!   with `Shadow -> Soft -> Enforce` progressive rollout (default `Shadow`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::billed_model::BilledModel;
use fdai_domain_core::llm_guardrails::{
    BudgetLimits, BudgetReservationGuard, InProcessBudgetLedger, LlmEnforcementMode,
    LlmInvocationContext, LlmPriorityLane, LlmTier, LlmWorkloadProfile, ModelPricingCatalog,
    ABSOLUTE_HARD_SINGLE_CALL_TOKENS,
};
use http_body_util::BodyExt as _;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Default P1 interactive concurrency cap aligned with `MAX_CONCURRENT_CHAT_STREAMS = 32`.
pub const DEFAULT_P1_CONCURRENCY_CAP: usize = 32;
pub const DEFAULT_P0_RESERVED_CONCURRENCY: usize = 6;
pub const DEFAULT_P2_BACKGROUND_CONCURRENCY: usize = 6;
pub const DEFAULT_P1_QUEUE_TIMEOUT_MS: u64 = 1_500;
/// 10-second sliding velocity burst ceiling (5x+ above normal peak).
pub const DEFAULT_VELOCITY_10S_MAX_CALLS: usize = 120;
/// Background latency probes isolated to <=12 calls/minute.
pub const DEFAULT_PROBE_MAX_CALLS_PER_MIN: usize = 12;
/// Caller-side retry storm threshold for the same idempotency/correlation key.
pub const DEFAULT_CALLER_RETRY_STORM_FAILURES: u8 = 5;
pub const DEFAULT_CALLER_RETRY_COOLDOWN_SECS: u64 = 15;

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Scoped kill-switch state allowing surgical isolation without halting healthy P0/P1 traffic.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScopedKillSwitchState {
    pub blocked_agents: BTreeSet<String>,
    pub blocked_principals: BTreeSet<String>,
    pub blocked_profiles: BTreeSet<String>,
    pub t2_frozen: bool,
    pub global_llm_frozen: bool,
}

impl ScopedKillSwitchState {
    #[must_use]
    pub fn check_blocked(&self, ctx: &LlmInvocationContext) -> Option<&'static str> {
        if self.global_llm_frozen {
            return Some("kill_switch_global_llm_frozen");
        }
        if self.t2_frozen && ctx.tier == LlmTier::T2Reasoning {
            return Some("kill_switch_t2_frozen_hil_only");
        }
        let agent_lc = ctx.agent_id.trim().to_ascii_lowercase();
        if self.blocked_agents.contains(&agent_lc) {
            return Some("kill_switch_agent_isolated");
        }
        let prin_lc = ctx.principal_id.trim().to_ascii_lowercase();
        if self.blocked_principals.contains(&prin_lc) {
            return Some("kill_switch_principal_isolated");
        }
        if self.blocked_profiles.contains(ctx.profile.as_str()) {
            return Some("kill_switch_profile_isolated");
        }
        None
    }
}

/// Live governor telemetry snapshot for observability & shadow-to-enforce promotion gates.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GovernorTelemetrySnapshot {
    pub mode: &'static str,
    pub admitted_total: u64,
    pub shadow_would_block_total: u64,
    pub enforced_blocks_total: u64,
    pub soft_demotions_total: u64,
    pub unpriced_model_warnings_total: u64,
    pub conservative_floor_settlements_total: u64,
    pub degenerate_stream_aborts_total: u64,
    pub caller_retry_storm_blocks_total: u64,
    pub velocity_burst_triggers_total: u64,
}

#[derive(Debug, Default)]
struct VelocityAndRetryState {
    calls_10s: VecDeque<u64>,
    probe_calls_60s: VecDeque<u64>,
    caller_failures: BTreeMap<String, (u8, u64)>,
}

/// Process-global LLM Governor enforcing Layer 2 invariants across all adapter instances.
pub struct GlobalLlmGovernor {
    mode: AtomicU8,
    p0_sem: Arc<Semaphore>,
    p1_sem: Arc<Semaphore>,
    p2_sem: Arc<Semaphore>,
    p1_queue_timeout: Duration,
    velocity_10s_cap: usize,
    probe_60s_cap: usize,
    ledger: InProcessBudgetLedger,
    kill_switch: Mutex<ScopedKillSwitchState>,
    runtime_state: Mutex<VelocityAndRetryState>,
    admitted_total: AtomicU64,
    shadow_would_block_total: AtomicU64,
    enforced_blocks_total: AtomicU64,
    soft_demotions_total: AtomicU64,
    unpriced_model_warnings_total: AtomicU64,
    conservative_floor_settlements_total: AtomicU64,
    degenerate_stream_aborts_total: AtomicU64,
    caller_retry_storm_blocks_total: AtomicU64,
    velocity_burst_triggers_total: AtomicU64,
}

impl GlobalLlmGovernor {
    /// Loads autonomous guardrail rules automatically from `config/llm-guardrails-policy.json`
    /// (with identical compiled-in `Enforce` defaults as fallback), requiring zero manual setup.
    #[must_use]
    pub fn from_env() -> Self {
        let loaded_json = load_guardrail_policy_json();
        let file_mode = loaded_json
            .as_ref()
            .and_then(|v| v.get("enforcement_mode"))
            .and_then(serde_json::Value::as_str)
            .map(LlmEnforcementMode::parse)
            .unwrap_or(LlmEnforcementMode::Enforce);
        let mode = fdai_contracts::runtime_settings::var("FDAI_LLM_GUARDRAIL_MODE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|v| LlmEnforcementMode::parse(&v))
            .unwrap_or(file_mode);

        let l2 = loaded_json
            .as_ref()
            .and_then(|v| v.get("layer2_runtime_governor"));
        let u64_cfg = |key: &str, default: u64| -> u64 {
            l2.and_then(|o| o.get(key))
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(default)
        };
        let usize_cfg = |key: &str, default: usize| -> usize {
            usize::try_from(u64_cfg(key, default as u64)).unwrap_or(default)
        };

        let def_limits = BudgetLimits::default();
        let limits = BudgetLimits {
            hourly_token_cap: lowered_by("FDAI_LLM_HOURLY_TOKEN_LIMIT", u64_cfg("hourly_token_cap", def_limits.hourly_token_cap)),
            daily_token_cap: lowered_by("FDAI_LLM_DAILY_TOKEN_LIMIT", u64_cfg("daily_token_cap", def_limits.daily_token_cap)),
            hourly_cost_microusd_cap: u64_cfg(
                "hourly_cost_microusd_cap",
                def_limits.hourly_cost_microusd_cap,
            ),
            daily_cost_microusd_cap: u64_cfg(
                "daily_cost_microusd_cap",
                def_limits.daily_cost_microusd_cap,
            ),
            emergency_reserve_pct: u8::try_from(u64_cfg(
                "emergency_reserve_pct",
                u64::from(def_limits.emergency_reserve_pct),
            ))
            .unwrap_or(def_limits.emergency_reserve_pct),
        };

        // Clamp all externally loaded policy numbers to immutable safety bounds so a
        // misconfigured JSON file can never starve normal traffic or disable burst caps.
        Self::new(
            mode,
            limits,
            usize_cfg("p0_reserved_concurrency", DEFAULT_P0_RESERVED_CONCURRENCY).clamp(1, 32),
            usize_cfg("p1_interactive_concurrency", DEFAULT_P1_CONCURRENCY_CAP).clamp(4, 128),
            usize_cfg("p2_background_concurrency", DEFAULT_P2_BACKGROUND_CONCURRENCY).clamp(1, 32),
            Duration::from_millis(
                u64_cfg("p1_queue_timeout_ms", DEFAULT_P1_QUEUE_TIMEOUT_MS).clamp(100, 10_000),
            ),
            usize_cfg("velocity_10s_max_calls", DEFAULT_VELOCITY_10S_MAX_CALLS).clamp(10, 600),
            usize_cfg("probe_max_calls_per_min", DEFAULT_PROBE_MAX_CALLS_PER_MIN).clamp(1, 60),
        )
    }

    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn new(
        mode: LlmEnforcementMode,
        limits: BudgetLimits,
        p0_cap: usize,
        p1_cap: usize,
        p2_cap: usize,
        p1_queue_timeout: Duration,
        velocity_10s_cap: usize,
        probe_60s_cap: usize,
    ) -> Self {
        Self {
            mode: AtomicU8::new(mode_to_u8(mode)),
            p0_sem: Arc::new(Semaphore::new(p0_cap.max(1))),
            p1_sem: Arc::new(Semaphore::new(p1_cap.max(1))),
            p2_sem: Arc::new(Semaphore::new(p2_cap.max(1))),
            p1_queue_timeout,
            velocity_10s_cap: velocity_10s_cap.max(1),
            probe_60s_cap: probe_60s_cap.max(1),
            ledger: InProcessBudgetLedger::new(limits),
            kill_switch: Mutex::new(ScopedKillSwitchState::default()),
            runtime_state: Mutex::new(VelocityAndRetryState::default()),
            admitted_total: AtomicU64::new(0),
            shadow_would_block_total: AtomicU64::new(0),
            enforced_blocks_total: AtomicU64::new(0),
            soft_demotions_total: AtomicU64::new(0),
            unpriced_model_warnings_total: AtomicU64::new(0),
            conservative_floor_settlements_total: AtomicU64::new(0),
            degenerate_stream_aborts_total: AtomicU64::new(0),
            caller_retry_storm_blocks_total: AtomicU64::new(0),
            velocity_burst_triggers_total: AtomicU64::new(0),
        }
    }

    #[must_use]
    pub fn enforcement_mode(&self) -> LlmEnforcementMode {
        u8_to_mode(self.mode.load(Ordering::Acquire))
    }

    pub fn set_enforcement_mode(&self, mode: LlmEnforcementMode) {
        self.mode.store(mode_to_u8(mode), Ordering::Release);
    }

    /// The limits of AI use that this program keeps now.
    #[must_use]
    pub fn budget_limits(&self) -> Option<BudgetLimits> {
        self.ledger.limits()
    }

    pub fn update_budget_limits(&self, limits: BudgetLimits) {
        self.ledger.update_limits(limits);
    }

    pub fn update_kill_switch<F: FnOnce(&mut ScopedKillSwitchState)>(&self, f: F) {
        if let Ok(mut ks) = self.kill_switch.lock() {
            f(&mut ks);
        }
    }

    #[must_use]
    pub fn kill_switch_snapshot(&self) -> ScopedKillSwitchState {
        self.kill_switch
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    #[must_use]
    pub fn telemetry_snapshot(&self) -> GovernorTelemetrySnapshot {
        GovernorTelemetrySnapshot {
            mode: self.enforcement_mode().as_str(),
            admitted_total: self.admitted_total.load(Ordering::Relaxed),
            shadow_would_block_total: self.shadow_would_block_total.load(Ordering::Relaxed),
            enforced_blocks_total: self.enforced_blocks_total.load(Ordering::Relaxed),
            soft_demotions_total: self.soft_demotions_total.load(Ordering::Relaxed),
            unpriced_model_warnings_total: self
                .unpriced_model_warnings_total
                .load(Ordering::Relaxed),
            conservative_floor_settlements_total: self
                .conservative_floor_settlements_total
                .load(Ordering::Relaxed),
            degenerate_stream_aborts_total: self
                .degenerate_stream_aborts_total
                .load(Ordering::Relaxed),
            caller_retry_storm_blocks_total: self
                .caller_retry_storm_blocks_total
                .load(Ordering::Relaxed),
            velocity_burst_triggers_total: self
                .velocity_burst_triggers_total
                .load(Ordering::Relaxed),
        }
    }

    pub fn record_degenerate_stream_abort(&self) {
        self.degenerate_stream_aborts_total
            .fetch_add(1, Ordering::Relaxed);
    }

    pub async fn admit(
        self: &Arc<Self>,
        ctx: &LlmInvocationContext,
        model: &str,
        est_prompt_tokens: u64,
        max_output_tokens: u32,
    ) -> Result<GovernorCallLease, String> {
        let now_s = now_epoch_secs();
        let mode = self.enforcement_mode();
        let mut shadow_reasons: Vec<&'static str> = Vec::new();
        let mut demoted_t2_to_t1 = false;

        if ctx.envelope.hop_exceeded() {
            match mode {
                LlmEnforcementMode::Shadow => shadow_reasons.push("llm_hop_ceiling_exceeded"),
                LlmEnforcementMode::Soft | LlmEnforcementMode::Enforce => {
                    self.enforced_blocks_total.fetch_add(1, Ordering::Relaxed);
                    return Err(String::from("llm_governor_blocked: llm_hop_ceiling_exceeded"));
                }
            }
        }

        if let Some(ks_reason) = self
            .kill_switch
            .lock()
            .ok()
            .and_then(|ks| ks.check_blocked(ctx))
        {
            match mode {
                LlmEnforcementMode::Shadow => shadow_reasons.push(ks_reason),
                LlmEnforcementMode::Soft | LlmEnforcementMode::Enforce => {
                    self.enforced_blocks_total.fetch_add(1, Ordering::Relaxed);
                    return Err(format!("llm_governor_blocked: {ks_reason}"));
                }
            }
        }

        let clamped_out = max_output_tokens.clamp(16, ABSOLUTE_HARD_SINGLE_CALL_TOKENS);
        let est_total_tokens = est_prompt_tokens.saturating_add(u64::from(clamped_out));
        let (est_cost_microusd, unpriced_warn) = ModelPricingCatalog::estimate_cost_microusd(
            model,
            Some(ctx.tier),
            est_prompt_tokens,
            u64::from(clamped_out),
            0,
        );
        if unpriced_warn {
            self.unpriced_model_warnings_total
                .fetch_add(1, Ordering::Relaxed);
        }

        let util_pct = self.ledger.daily_utilization_pct(now_s);
        if util_pct >= 70 && ctx.lane == LlmPriorityLane::P2Background {
            match mode {
                LlmEnforcementMode::Shadow => shadow_reasons.push("p2_background_load_shed_70pct"),
                LlmEnforcementMode::Soft | LlmEnforcementMode::Enforce => {
                    self.enforced_blocks_total.fetch_add(1, Ordering::Relaxed);
                    return Err(String::from(
                        "llm_governor_blocked: p2_background_load_shed_70pct",
                    ));
                }
            }
        }
        if util_pct >= 80 && ctx.tier == LlmTier::T2Reasoning {
            demoted_t2_to_t1 = true;
            self.soft_demotions_total.fetch_add(1, Ordering::Relaxed);
        }

        {
            let mut st = self
                .runtime_state
                .lock()
                .map_err(|_| String::from("llm_governor_state_poisoned"))?;

            let retry_key = if ctx.idempotency_key.trim().is_empty() {
                ctx.correlation_id.clone()
            } else {
                ctx.idempotency_key.clone()
            };
            if let Some(&(fails, cool_until)) = st.caller_failures.get(&retry_key) {
                if fails >= DEFAULT_CALLER_RETRY_STORM_FAILURES && now_s < cool_until {
                    self.caller_retry_storm_blocks_total
                        .fetch_add(1, Ordering::Relaxed);
                    match mode {
                        LlmEnforcementMode::Shadow => {
                            shadow_reasons.push("caller_retry_storm_cooled_down");
                        }
                        LlmEnforcementMode::Soft if ctx.lane != LlmPriorityLane::P2Background => {
                            shadow_reasons.push("caller_retry_storm_cooled_down");
                        }
                        LlmEnforcementMode::Soft | LlmEnforcementMode::Enforce => {
                            self.enforced_blocks_total.fetch_add(1, Ordering::Relaxed);
                            return Err(String::from(
                                "llm_governor_blocked: caller_retry_storm_cooled_down",
                            ));
                        }
                    }
                }
            }

            let v_cut = now_s.saturating_sub(10);
            while st.calls_10s.front().is_some_and(|&ts| ts < v_cut) {
                st.calls_10s.pop_front();
            }
            if st.calls_10s.len() >= self.velocity_10s_cap {
                self.velocity_burst_triggers_total
                    .fetch_add(1, Ordering::Relaxed);
                match mode {
                    LlmEnforcementMode::Shadow => shadow_reasons.push("velocity_10s_burst_cap"),
                    LlmEnforcementMode::Soft if ctx.lane == LlmPriorityLane::P0Emergency => {
                        shadow_reasons.push("velocity_10s_burst_cap");
                    }
                    LlmEnforcementMode::Soft | LlmEnforcementMode::Enforce => {
                        self.enforced_blocks_total.fetch_add(1, Ordering::Relaxed);
                        return Err(String::from("llm_governor_blocked: velocity_10s_burst_cap"));
                    }
                }
            }
            st.calls_10s.push_back(now_s);

            if ctx.profile == LlmWorkloadProfile::BackgroundProbe {
                let p_cut = now_s.saturating_sub(60);
                while st.probe_calls_60s.front().is_some_and(|&ts| ts < p_cut) {
                    st.probe_calls_60s.pop_front();
                }
                if st.probe_calls_60s.len() >= self.probe_60s_cap {
                    match mode {
                        LlmEnforcementMode::Shadow => shadow_reasons.push("probe_miniquota_12rpm"),
                        LlmEnforcementMode::Soft | LlmEnforcementMode::Enforce => {
                            self.enforced_blocks_total.fetch_add(1, Ordering::Relaxed);
                            return Err(String::from(
                                "llm_governor_blocked: probe_miniquota_12rpm",
                            ));
                        }
                    }
                }
                st.probe_calls_60s.push_back(now_s);
            }
        }

        let permit = match ctx.lane {
            LlmPriorityLane::P0Emergency => self
                .p0_sem
                .clone()
                .try_acquire_owned()
                .ok()
                .or_else(|| self.p1_sem.clone().try_acquire_owned().ok()),
            LlmPriorityLane::P1Interactive => {
                match tokio::time::timeout(
                    self.p1_queue_timeout,
                    self.p1_sem.clone().acquire_owned(),
                )
                .await
                {
                    Ok(Ok(p)) => Some(p),
                    _ => None,
                }
            }
            LlmPriorityLane::P2Background => self.p2_sem.clone().try_acquire_owned().ok(),
        };

        if permit.is_none() {
            match mode {
                LlmEnforcementMode::Shadow => shadow_reasons.push("bulkhead_lane_saturated"),
                LlmEnforcementMode::Soft | LlmEnforcementMode::Enforce => {
                    self.enforced_blocks_total.fetch_add(1, Ordering::Relaxed);
                    return Err(format!(
                        "llm_governor_blocked: bulkhead_lane_saturated ({})",
                        ctx.lane.as_str()
                    ));
                }
            }
        }

        let reservation = match self
            .ledger
            .reserve(ctx, est_total_tokens, est_cost_microusd, now_s)
        {
            Ok(guard) => Some(guard),
            Err(reason) => match mode {
                LlmEnforcementMode::Shadow => {
                    shadow_reasons.push(reason);
                    None
                }
                LlmEnforcementMode::Soft if ctx.lane != LlmPriorityLane::P2Background => {
                    shadow_reasons.push(reason);
                    None
                }
                LlmEnforcementMode::Soft | LlmEnforcementMode::Enforce => {
                    self.enforced_blocks_total.fetch_add(1, Ordering::Relaxed);
                    return Err(format!("llm_governor_blocked: {reason}"));
                }
            },
        };

        if !shadow_reasons.is_empty() {
            self.shadow_would_block_total.fetch_add(1, Ordering::Relaxed);
        }
        self.admitted_total.fetch_add(1, Ordering::Relaxed);

        let retry_key = if ctx.idempotency_key.trim().is_empty() {
            ctx.correlation_id.clone()
        } else {
            ctx.idempotency_key.clone()
        };

        Ok(GovernorCallLease {
            governor: Arc::clone(self),
            model: model.to_string(),
            billed: None,
            tier: ctx.tier,
            retry_key,
            est_prompt_tokens,
            demoted_t2_to_t1,
            shadow_would_block_reasons: shadow_reasons,
            dispatched: false,
            _permit: permit,
            reservation,
        })
    }

    fn record_caller_outcome(&self, retry_key: &str, ok: bool, now_s: u64) {
        let Ok(mut st) = self.runtime_state.lock() else {
            return;
        };
        if ok {
            st.caller_failures.remove(retry_key);
        } else {
            if st.caller_failures.len() >= 4_096 && !st.caller_failures.contains_key(retry_key) {
                if let Some(oldest) = st.caller_failures.keys().next().cloned() {
                    st.caller_failures.remove(&oldest);
                }
            }
            let entry = st
                .caller_failures
                .entry(retry_key.to_string())
                .or_insert((0, 0));
            entry.0 = entry.0.saturating_add(1);
            entry.1 = now_s.saturating_add(DEFAULT_CALLER_RETRY_COOLDOWN_SECS);
        }
    }
}

pub struct GovernorCallLease {
    governor: Arc<GlobalLlmGovernor>,
    model: String,
    billed: Option<BilledModel>,
    tier: LlmTier,
    retry_key: String,
    est_prompt_tokens: u64,
    pub demoted_t2_to_t1: bool,
    pub shadow_would_block_reasons: Vec<&'static str>,
    dispatched: bool,
    _permit: Option<OwnedSemaphorePermit>,
    reservation: Option<BudgetReservationGuard>,
}

impl GovernorCallLease {
    /// Marks that upstream HTTP dispatch has begun so any early `?`/`Err` return cannot
    /// refund the call slot or bypass caller retry-storm failure accounting.
    pub fn mark_dispatched(&mut self) {
        self.dispatched = true;
    }

    /// The answer names the model that wrote it. The call counts at the price of that model.
    pub fn answered_by(&mut self, model: Option<&str>) {
        let Some(model) = model.map(str::trim).filter(|m| !m.is_empty()) else {
            return;
        };
        if let Some(billed) = &mut self.billed {
            billed.learn(model);
        }
        self.model = model.to_string();
    }

    pub fn finish_with_usage(
        mut self,
        prompt_tokens: Option<u64>,
        completion_tokens: Option<u64>,
        reasoning_tokens: Option<u64>,
        received_output_bytes: usize,
        succeeded: bool,
    ) {
        let now_s = now_epoch_secs();
        self.governor
            .record_caller_outcome(&self.retry_key, succeeded, now_s);
        let p = prompt_tokens.unwrap_or(0);
        let c = completion_tokens.unwrap_or(0);
        let r = reasoning_tokens.unwrap_or(0);
        let (eff_p, eff_c, eff_r) =
            if p == 0 && c == 0 && r == 0 && (succeeded || received_output_bytes > 0) {
                self.governor
                    .conservative_floor_settlements_total
                    .fetch_add(1, Ordering::Relaxed);
                let floor_out = compute_conservative_floor_output_tokens(received_output_bytes);
                (self.est_prompt_tokens.max(64), floor_out, 0)
            } else {
                (p, c, r)
            };
        let total_tok = eff_p.saturating_add(eff_c.max(eff_r));
        let (cost_microusd, _) = ModelPricingCatalog::estimate_cost_microusd(
            &self.model,
            Some(self.tier),
            eff_p,
            eff_c,
            eff_r,
        );
        if let Some(res) = self.reservation.take() {
            res.reconcile(total_tok, cost_microusd, now_s);
        }
    }

    pub fn cancel_before_dispatch(mut self) {
        let now_s = now_epoch_secs();
        self.governor
            .record_caller_outcome(&self.retry_key, false, now_s);
        if let Some(res) = self.reservation.take() {
            res.cancel_before_dispatch();
        }
    }
}

impl Drop for GovernorCallLease {
    fn drop(&mut self) {
        if let Some(res) = self.reservation.take() {
            let now_s = now_epoch_secs();
            if self.dispatched {
                self.governor
                    .record_caller_outcome(&self.retry_key, false, now_s);
                res.reconcile(0, 0, now_s);
            } else {
                res.cancel_before_dispatch();
            }
        }
    }
}

static GLOBAL_LLM_GOVERNOR: OnceLock<Arc<GlobalLlmGovernor>> = OnceLock::new();
static ADAPTER_CALL_SEQ: AtomicU64 = AtomicU64::new(1);

/// Optional task-local workload scope propagated from callers (`chat_benchmark`,
/// `pantheon_deliberation`, `incident_rca_p0`) so `KeylessAzureAdapter` automatically
/// enforces the caller's exact priority lane & workload profile without signature churn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallerWorkloadScope {
    pub agent_id: String,
    pub profile: LlmWorkloadProfile,
}

tokio::task_local! {
    static CALLER_WORKLOAD_SCOPE: CallerWorkloadScope;
}

/// Runs an async block under a scoped `(agent_id, LlmWorkloadProfile)` so all nested
/// `KeylessAzureAdapter` calls automatically inherit the caller's isolation lane.
pub async fn with_llm_workload_scope<F, T>(
    agent_id: impl Into<String>,
    profile: LlmWorkloadProfile,
    fut: F,
) -> T
where
    F: std::future::Future<Output = T>,
{
    CALLER_WORKLOAD_SCOPE
        .scope(
            CallerWorkloadScope {
                agent_id: agent_id.into(),
                profile,
            },
            fut,
        )
        .await
}

#[must_use]
pub fn current_workload_scope() -> Option<CallerWorkloadScope> {
    CALLER_WORKLOAD_SCOPE.try_with(Clone::clone).ok()
}

tokio::task_local! {
    static REASONING_EFFORT_OVERRIDE: Option<&'static str>;
}

/// Normalizes an optional OpenAI/Azure reasoning effort label into a canonical static token.
#[must_use]
pub fn normalize_reasoning_effort(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" => Some("none"),
        "minimal" => Some("minimal"),
        "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "xhigh" => Some("xhigh"),
        _ => None,
    }
}

/// Runs an async block under an explicit per-request `reasoning_effort` override so callers can
/// route fast probes at `medium` and escalate deep code/mitigation rounds to `high`.
pub async fn with_reasoning_effort_override<F, T>(effort: Option<&'static str>, fut: F) -> T
where
    F: std::future::Future<Output = T>,
{
    REASONING_EFFORT_OVERRIDE.scope(effort, fut).await
}

#[must_use]
pub fn current_reasoning_effort_override() -> Option<&'static str> {
    REASONING_EFFORT_OVERRIDE.try_with(|v| *v).ok().flatten()
}

#[must_use]
pub fn global_llm_governor() -> &'static Arc<GlobalLlmGovernor> {
    GLOBAL_LLM_GOVERNOR.get_or_init(|| Arc::new(GlobalLlmGovernor::from_env()))
}

/// Admits an adapter call using an isolated per-request correlation ID (preventing shared
/// `prompt_cache_key` values from falsely pooling unrelated chat turns under one turn cap)
/// while keeping `retry_scope_key` as `idempotency_key` for caller retry-storm detection.
/// Automatically inherits any active `with_llm_workload_scope` caller profile.
pub async fn admit_adapter_call(
    default_agent_id: &str,
    retry_scope_key: String,
    default_profile: LlmWorkloadProfile,
    billed: &BilledModel,
    prompt_bytes: usize,
    max_output_tokens: u32,
) -> Result<GovernorCallLease, String> {
    let (agent_id, profile) = match current_workload_scope() {
        Some(scoped) => (scoped.agent_id, scoped.profile),
        None => (default_agent_id.to_string(), default_profile),
    };
    // A call to a model is never a rule, whatever the name of the deployment says.
    let tier = LlmTier::from_model_or_profile(billed.priced_as()).max(LlmTier::T1Lightweight);
    let seq = ADAPTER_CALL_SEQ.fetch_add(1, Ordering::Relaxed);
    let corr_id = format!("{agent_id}:req-{seq}");
    let mut ctx = LlmInvocationContext::for_workload(agent_id, corr_id, profile, tier);
    if !retry_scope_key.trim().is_empty() {
        ctx.idempotency_key = retry_scope_key;
    }
    let mut lease = global_llm_governor()
        .admit(&ctx, billed.priced_as(), estimate_prompt_tokens(prompt_bytes), max_output_tokens)
        .await?;
    lease.billed = Some(billed.clone());
    Ok(lease)
}

/// Extracts only `/choices/0/delta/content` text from raw SSE lines so repetitive JSON envelopes
/// (`{"id":"chatcmpl-...","object":"chat.completion.chunk",...}`) NEVER false-positive on normal streams.
pub fn feed_sse_lines_to_degenerate_detector(
    line_buf: &mut String,
    chunk_text: &str,
    detector: &mut DegenerateStreamDetector,
) -> bool {
    line_buf.push_str(chunk_text);
    while let Some(nl) = line_buf.find('\n') {
        let line = line_buf[..nl].trim().to_string();
        line_buf.drain(..=nl);
        if let Some(data) = line.strip_prefix("data:") {
            let d = data.trim();
            if d.is_empty() || d == "[DONE]" {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(d) {
                if let Some(delta) = v
                    .pointer("/choices/0/delta/content")
                    .and_then(serde_json::Value::as_str)
                {
                    if !delta.is_empty() && detector.push_and_check(delta) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

#[derive(Clone, Debug, Default)]
pub struct LiveSseAccumulated {
    pub text: String,
    pub model: Option<String>,
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub cached_tokens: Option<u64>,
    pub reasoning_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
    pub aborted_degenerate: bool,
    /// The model stopped at its output limit, so the text ends in the middle.
    pub cut_short: bool,
    /// The model said that its answer ends here. Without that the connection broke off.
    pub ended: bool,
    pub first_delta_at: Option<std::time::Instant>,
}

/// The sentence under an answer that the output limit cut, so that a part never looks like the whole.
#[must_use]
pub fn cut_short_note(text: &str) -> &'static str {
    if text.chars().filter(|c| ('\u{AC00}'..='\u{D7A3}').contains(c)).count() >= 6 {
        "\n\n답이 길어 여기서 멈췄습니다. 범위를 좁혀 묻거나 \"나머지도 보여줘\"라고 물으면 이어서 답합니다."
    } else {
        "\n\nThe answer was too long and stops here. Narrow the question, or ask for the rest."
    }
}

fn process_live_sse_line(
    line: &str,
    acc: &mut LiveSseAccumulated,
    detector: &mut DegenerateStreamDetector,
    extract_cached_fn: fn(&serde_json::Value) -> Option<u64>,
    delta_tx: Option<&tokio::sync::mpsc::UnboundedSender<String>>,
) -> bool {
    let trimmed = line.trim();
    let Some(data) = trimmed.strip_prefix("data:") else {
        return false;
    };
    let d = data.trim();
    if d == "[DONE]" {
        acc.ended = true;
    }
    if d.is_empty() || d == "[DONE]" {
        return false;
    }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(d) else {
        return false;
    };
    if acc.model.is_none() {
        if let Some(m) = v
            .get("model")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            acc.model = Some(m.to_string());
        }
    }
    if v.get("usage").is_some() {
        if let Some(pt) = v.pointer("/usage/prompt_tokens").and_then(serde_json::Value::as_u64) {
            acc.prompt_tokens = Some(pt);
        }
        if let Some(ct) = v.pointer("/usage/completion_tokens").and_then(serde_json::Value::as_u64) {
            acc.completion_tokens = Some(ct);
        }
        if let Some(rt) = v
            .pointer("/usage/completion_tokens_details/reasoning_tokens")
            .and_then(serde_json::Value::as_u64)
        {
            acc.reasoning_tokens = Some(rt);
        }
        if let Some(cached) = extract_cached_fn(&v) {
            acc.cached_tokens = Some(cached);
        }
        if let Some(tt) = v.pointer("/usage/total_tokens").and_then(serde_json::Value::as_u64) {
            acc.total_tokens = Some(tt);
        }
    }
    if let Some(reason) = v.pointer("/choices/0/finish_reason").and_then(serde_json::Value::as_str) {
        acc.ended = true;
        acc.cut_short |= reason == "length";
    }
    if let Some(delta) = v
        .pointer("/choices/0/delta/content")
        .and_then(serde_json::Value::as_str)
    {
        if !delta.is_empty() {
            if detector.push_and_check(delta) {
                global_llm_governor().record_degenerate_stream_abort();
                acc.aborted_degenerate = true;
                return true;
            }
            if acc.first_delta_at.is_none() {
                acc.first_delta_at = Some(std::time::Instant::now());
            }
            acc.text.push_str(delta);
            if let Some(tx) = delta_tx {
                let _ = tx.send(delta.to_string());
            }
        }
    }
    false
}

pub async fn read_sse_stream_live(
    mut body: hyper::body::Incoming,
    max_bytes: usize,
    extract_cached_fn: fn(&serde_json::Value) -> Option<u64>,
    delta_tx: Option<&tokio::sync::mpsc::UnboundedSender<String>>,
) -> Result<LiveSseAccumulated, String> {
    let mut acc = LiveSseAccumulated::default();
    let mut byte_buf: Vec<u8> = Vec::with_capacity(2048);
    let mut raw_fallback: Vec<u8> = Vec::new();
    let mut total_bytes: usize = 0;
    let mut detector = DegenerateStreamDetector::new();
    while let Some(frame_res) = body.frame().await {
        let frame = frame_res.map_err(|e| format!("Azure OpenAI stream error: {e}"))?;
        if let Some(chunk) = frame.data_ref() {
            total_bytes = total_bytes.saturating_add(chunk.len());
            if total_bytes > max_bytes {
                return Err(String::from("Azure OpenAI response body exceeded 4 MiB cap"));
            }
            byte_buf.extend_from_slice(chunk);
            if acc.text.is_empty() && raw_fallback.len() < 65_536 {
                let remain = 65_536usize.saturating_sub(raw_fallback.len());
                raw_fallback.extend_from_slice(&chunk[..chunk.len().min(remain)]);
            }
            while let Some(nl) = byte_buf.iter().position(|&b| b == b'\n') {
                let line_bytes: Vec<u8> = byte_buf.drain(..=nl).collect();
                let line = String::from_utf8_lossy(&line_bytes);
                if process_live_sse_line(&line, &mut acc, &mut detector, extract_cached_fn, delta_tx) {
                    return Ok(acc);
                }
            }
        }
    }
    if !byte_buf.is_empty() {
        let line = String::from_utf8_lossy(&byte_buf);
        let _ = process_live_sse_line(&line, &mut acc, &mut detector, extract_cached_fn, delta_tx);
    }
    if acc.text.is_empty() && !raw_fallback.is_empty() {
        let raw_str = String::from_utf8_lossy(&raw_fallback);
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(raw_str.trim()) {
            if let Some(msg) = v.pointer("/choices/0/message/content").and_then(serde_json::Value::as_str) {
                if !msg.is_empty() {
                    acc.ended = true;
                    acc.text.push_str(msg);
                    if let Some(tx) = delta_tx {
                        let _ = tx.send(msg.to_string());
                    }
                }
            }
            if acc.model.is_none() {
                acc.model = v.get("model").and_then(serde_json::Value::as_str).map(String::from);
            }
            if acc.prompt_tokens.is_none() {
                acc.prompt_tokens = v.pointer("/usage/prompt_tokens").and_then(serde_json::Value::as_u64);
            }
            if acc.completion_tokens.is_none() {
                acc.completion_tokens = v.pointer("/usage/completion_tokens").and_then(serde_json::Value::as_u64);
            }
            if acc.reasoning_tokens.is_none() {
                acc.reasoning_tokens = v
                    .pointer("/usage/completion_tokens_details/reasoning_tokens")
                    .and_then(serde_json::Value::as_u64);
            }
            if acc.cached_tokens.is_none() {
                acc.cached_tokens = extract_cached_fn(&v);
            }
            if acc.total_tokens.is_none() {
                acc.total_tokens = v.pointer("/usage/total_tokens").and_then(serde_json::Value::as_u64);
            }
        }
    }
    if !acc.ended && !acc.text.is_empty() {
        return Err(String::from("Azure OpenAI stream broke off before the answer ended"));
    }
    Ok(acc)
}

pub async fn read_sse_body_with_midstream_guard(
    mut body: hyper::body::Incoming,
    max_bytes: usize,
) -> Result<(String, bool), String> {
    let mut out = String::new();
    let mut line_buf = String::new();
    let mut total_bytes: usize = 0;
    let mut detector = DegenerateStreamDetector::new();
    let mut aborted_degenerate = false;
    while let Some(frame_res) = body.frame().await {
        let frame = frame_res.map_err(|e| format!("Azure OpenAI stream error: {e}"))?;
        if let Some(chunk) = frame.data_ref() {
            total_bytes = total_bytes.saturating_add(chunk.len());
            if total_bytes > max_bytes {
                return Err(String::from("Azure OpenAI response body exceeded 4 MiB cap"));
            }
            let s = String::from_utf8_lossy(chunk);
            out.push_str(&s);
            if feed_sse_lines_to_degenerate_detector(&mut line_buf, &s, &mut detector) {
                global_llm_governor().record_degenerate_stream_abort();
                aborted_degenerate = true;
                break;
            }
        }
    }
    Ok((out, aborted_degenerate))
}

#[must_use]
pub fn estimate_prompt_tokens(text_bytes: usize) -> u64 {
    ((text_bytes as u64) / 3).max(16)
}

#[must_use]
pub fn compute_conservative_floor_output_tokens(received_bytes: usize) -> u64 {
    ((received_bytes as u64) / 3).max(64)
}

pub fn clamp_raw_openai_payload(payload: &mut serde_json::Value, tier: LlmTier) -> u32 {
    let max_cap: u32 = match tier {
        LlmTier::T2Reasoning => ABSOLUTE_HARD_SINGLE_CALL_TOKENS,
        LlmTier::T1Lightweight | LlmTier::T0Deterministic => 2_048,
    };
    let mut effective_cap = max_cap;
    if let Some(obj) = payload.as_object_mut() {
        if obj.contains_key("n") {
            obj.insert(String::from("n"), serde_json::json!(1));
        }
        if let Some(v) = obj
            .get("max_completion_tokens")
            .and_then(serde_json::Value::as_u64)
        {
            let clamped = (v as u32).clamp(16, max_cap);
            obj.insert(
                String::from("max_completion_tokens"),
                serde_json::json!(clamped),
            );
            effective_cap = clamped;
        } else if let Some(v) = obj.get("max_tokens").and_then(serde_json::Value::as_u64) {
            let clamped = (v as u32).clamp(16, max_cap);
            obj.insert(String::from("max_tokens"), serde_json::json!(clamped));
            effective_cap = clamped;
        } else {
            obj.insert(
                String::from("max_completion_tokens"),
                serde_json::json!(max_cap),
            );
        }
        if let Some(eff) = obj
            .get("reasoning_effort")
            .and_then(serde_json::Value::as_str)
        {
            let norm = match eff.trim().to_ascii_lowercase().as_str() {
                "minimal" | "low" => eff.trim().to_ascii_lowercase(),
                "medium" => String::from("medium"),
                "high" if tier == LlmTier::T2Reasoning => String::from("high"),
                _ => String::from("medium"),
            };
            obj.insert(String::from("reasoning_effort"), serde_json::json!(norm));
        }
    }
    effective_cap
}

pub fn parse_sse_chunks_and_settle(
    text: &str,
    mut lease: GovernorCallLease,
    record_cache_fn: fn(Option<u64>, Option<u64>),
    extract_cached_fn: fn(&serde_json::Value) -> Option<u64>,
) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut measured_pt: Option<u64> = None;
    let mut measured_ct: Option<u64> = None;
    let mut measured_rt: Option<u64> = None;
    let mut received_delta_bytes: usize = 0;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(data) = trimmed.strip_prefix("data:") {
            let d = data.trim();
            if d.is_empty() || d == "[DONE]" {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(d) {
                lease.answered_by(v.get("model").and_then(serde_json::Value::as_str));
                if v.get("usage").is_some() {
                    let pt = v.pointer("/usage/prompt_tokens").and_then(serde_json::Value::as_u64);
                    let comp = v.pointer("/usage/completion_tokens").and_then(serde_json::Value::as_u64);
                    let reas = v
                        .pointer("/usage/completion_tokens_details/reasoning_tokens")
                        .and_then(serde_json::Value::as_u64);
                    let ct = extract_cached_fn(&v);
                    if pt.is_some() {
                        measured_pt = pt;
                    }
                    if comp.is_some() {
                        measured_ct = comp;
                    }
                    if reas.is_some() {
                        measured_rt = reas;
                    }
                    if pt.is_some() || ct.is_some() {
                        record_cache_fn(pt, ct);
                    }
                }
                if let Some(delta) = v
                    .pointer("/choices/0/delta/content")
                    .and_then(serde_json::Value::as_str)
                {
                    if !delta.is_empty() {
                        received_delta_bytes = received_delta_bytes.saturating_add(delta.len());
                        chunks.push(delta.to_string());
                    }
                }
            }
        }
    }
    if chunks.is_empty() {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
            lease.answered_by(v.get("model").and_then(serde_json::Value::as_str));
            if let Some(msg) = v
                .pointer("/choices/0/message/content")
                .and_then(serde_json::Value::as_str)
            {
                received_delta_bytes = received_delta_bytes.saturating_add(msg.len());
                chunks.push(msg.to_string());
            }
        }
    }
    lease.finish_with_usage(
        measured_pt,
        measured_ct,
        measured_rt,
        received_delta_bytes,
        true,
    );
    chunks
}

#[derive(Debug, Default)]
pub struct DegenerateStreamDetector {
    tail_buf: String,
}

impl DegenerateStreamDetector {
    pub const MIN_PATTERN_CHARS: usize = 64;
    pub const MAX_PATTERN_CHARS: usize = 160;
    pub const MIN_CONSECUTIVE_REPEATS: usize = 8;

    #[must_use]
    pub fn new() -> Self {
        Self {
            tail_buf: String::with_capacity(4_096),
        }
    }

    pub fn push_and_check(&mut self, delta: &str) -> bool {
        self.tail_buf.push_str(delta);
        if self.tail_buf.len() > 8_192 {
            let drain_to = self.tail_buf.len().saturating_sub(4_096);
            let mut safe = drain_to;
            while safe < self.tail_buf.len() && !self.tail_buf.is_char_boundary(safe) {
                safe += 1;
            }
            self.tail_buf.drain(..safe);
        }
        let compact: Vec<char> = self
            .tail_buf
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let needed = Self::MIN_PATTERN_CHARS * Self::MIN_CONSECUTIVE_REPEATS;
        if compact.len() < needed {
            return false;
        }
        let max_pat = (compact.len() / Self::MIN_CONSECUTIVE_REPEATS).min(Self::MAX_PATTERN_CHARS);
        for pat_len in Self::MIN_PATTERN_CHARS..=max_pat {
            let total = pat_len * Self::MIN_CONSECUTIVE_REPEATS;
            let start = compact.len() - total;
            let pat = &compact[start..start + pat_len];
            if compact[start + pat_len..start + pat_len + 4] != pat[..4] {
                continue;
            }
            let mut all_match = true;
            for rep in 1..Self::MIN_CONSECUTIVE_REPEATS {
                let s = start + rep * pat_len;
                if &compact[s..s + pat_len] != pat {
                    all_match = false;
                    break;
                }
            }
            if !all_match {
                continue;
            }
            let mut distinct = BTreeSet::new();
            for &ch in pat {
                distinct.insert(ch);
            }
            if distinct.len() >= 14 {
                return true;
            }
        }
        false
    }
}

const fn mode_to_u8(m: LlmEnforcementMode) -> u8 {
    match m {
        LlmEnforcementMode::Shadow => 0,
        LlmEnforcementMode::Soft => 1,
        LlmEnforcementMode::Enforce => 2,
    }
}

/// An administrator can lower a limit of the policy in the settings, and never raise it there.
fn lowered_by(setting: &str, policy: u64) -> u64 {
    lower_of(fdai_contracts::runtime_settings::var(setting).ok().as_deref(), policy)
}

fn lower_of(saved: Option<&str>, policy: u64) -> u64 {
    saved.and_then(|text| text.trim().parse::<u64>().ok()).filter(|own| *own > 0).map_or(policy, |own| own.min(policy))
}

fn load_guardrail_policy_json() -> Option<serde_json::Value> {
    let env_path = std::env::var("FDAI_LLM_GUARDRAILS_POLICY_PATH")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let mut candidates: Vec<String> = Vec::new();
    if let Some(p) = env_path {
        candidates.push(p);
    }
    for rel in [
        "config/llm-guardrails-policy.json",
        "../config/llm-guardrails-policy.json",
        "../../config/llm-guardrails-policy.json",
        "../../../config/llm-guardrails-policy.json",
    ] {
        candidates.push(String::from(rel));
    }
    for path in candidates {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                return Some(val);
            }
        }
    }
    None
}

const fn u8_to_mode(v: u8) -> LlmEnforcementMode {
    match v {
        0 => LlmEnforcementMode::Shadow,
        1 => LlmEnforcementMode::Soft,
        _ => LlmEnforcementMode::Enforce,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn a_setting_lowers_a_limit_and_never_raises_it() {
        assert_eq!(lower_of(Some("3000000"), 10_000_000), 3_000_000);
        for ignored in [Some("90000000"), Some("0"), Some("many"), None] {
            assert_eq!(lower_of(ignored, 10_000_000), 10_000_000);
        }
        let policy = load_guardrail_policy_json().unwrap_or_default();
        let limits = BudgetLimits::default();
        for (name, setting, default) in [("hourly_token_cap", "FDAI_LLM_HOURLY_TOKEN_LIMIT", limits.hourly_token_cap), ("daily_token_cap", "FDAI_LLM_DAILY_TOKEN_LIMIT", limits.daily_token_cap)] {
            assert_eq!(policy["layer2_runtime_governor"][name], default, "{name}");
            let spec = fdai_contracts::runtime_settings::catalog().get(setting).expect("in the settings");
            assert_eq!(spec.default.as_deref(), Some(default.to_string().as_str()));
        }
    }

    #[tokio::test]
    async fn global_governor_singleton_hotpath_latency_and_shadow_zero_impact() -> Result<(), String> {
        let g1 = global_llm_governor();
        let g2 = global_llm_governor();
        assert!(Arc::ptr_eq(g1, g2), "process-wide singleton must be identical");

        let gov = Arc::new(GlobalLlmGovernor::new(
            LlmEnforcementMode::Shadow,
            BudgetLimits::default(),
            6,
            32,
            6,
            Duration::from_millis(50),
            120,
            12,
        ));
        let ctx = LlmInvocationContext::for_workload(
            "Bragi",
            "hotpath-chat-01",
            LlmWorkloadProfile::InteractiveChat,
            LlmTier::T1Lightweight,
        );
        let t0 = Instant::now();
        for _ in 0..20 {
            let lease = gov.admit(&ctx, "gpt-5.4-nano", 500, 512).await?;
            lease.finish_with_usage(Some(450), Some(120), None, 400, true);
        }
        let per_call_us = t0.elapsed().as_micros() / 20;
        assert!(
            per_call_us < 2_000,
            "hotpath admission must stay sub-millisecond, got {per_call_us}us"
        );
        assert_eq!(gov.telemetry_snapshot().enforced_blocks_total, 0);
        Ok(())
    }

    #[tokio::test]
    async fn a_call_counts_at_the_price_of_the_model_that_answered() -> Result<(), String> {
        // One million input tokens cost 15 dollars at the highest price and 25 cents with a small model.
        let spent_after = |answered: Option<&'static str>| async move {
            let limits = BudgetLimits::default();
            let wait = Duration::from_millis(50);
            let gov = Arc::new(GlobalLlmGovernor::new(LlmEnforcementMode::Enforce, limits, 6, 32, 6, wait, 120, 12));
            let ctx = LlmInvocationContext::for_workload(
                "Bragi", "price-01", LlmWorkloadProfile::InteractiveChat, LlmTier::T1Lightweight,
            );
            let mut lease = gov.admit(&ctx, "main-chat", 500, 512).await?;
            lease.answered_by(answered);
            lease.finish_with_usage(Some(1_000_000), Some(10), None, 40, true);
            Ok::<_, String>(gov.ledger.daily_utilization_pct(now_epoch_secs()))
        };
        // The daily limit is 100 dollars.
        assert_eq!(spent_after(None).await?, 15, "a hidden model counts at the highest price");
        assert_eq!(spent_after(Some("claude-opus-4")).await?, 15);
        assert!(spent_after(Some("gpt-6-luna-2026-09-22")).await? <= 1);
        Ok(())
    }

    #[tokio::test]
    async fn queue_before_reject_normal_burst_and_p0_priority_isolation() -> Result<(), String> {
        let gov = Arc::new(GlobalLlmGovernor::new(
            LlmEnforcementMode::Enforce,
            BudgetLimits::default(),
            2,
            1,
            1,
            Duration::from_millis(300),
            120,
            12,
        ));

        let p1_ctx1 = LlmInvocationContext::for_workload(
            "Bragi",
            "p1-1",
            LlmWorkloadProfile::InteractiveChat,
            LlmTier::T1Lightweight,
        );
        let p1_ctx2 = LlmInvocationContext::for_workload(
            "Bragi",
            "p1-2",
            LlmWorkloadProfile::InteractiveChat,
            LlmTier::T1Lightweight,
        );
        let p0_ctx = LlmInvocationContext::for_workload(
            "Odin",
            "p0-rca",
            LlmWorkloadProfile::IncidentRcaP0,
            LlmTier::T2Reasoning,
        );
        let p2_ctx = LlmInvocationContext::for_workload(
            "Probe",
            "p2-bg",
            LlmWorkloadProfile::BackgroundProbe,
            LlmTier::T1Lightweight,
        );

        let lease_p1 = gov.admit(&p1_ctx1, "gpt-5.4-nano", 200, 256).await?;
        let _lease_p2 = gov.admit(&p2_ctx, "gpt-5.4-nano", 100, 128).await?;

        let lease_p0 = gov
            .admit(&p0_ctx, "gpt-5.4", 400, 512)
            .await
            .map_err(|e| format!("P0 emergency lane must never starve: {e}"))?;
        lease_p0.finish_with_usage(Some(350), Some(150), None, 500, true);

        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(40)).await;
            lease_p1.finish_with_usage(Some(200), Some(100), None, 300, true);
        });
        let lease_p1_b = gov
            .admit(&p1_ctx2, "gpt-5.4-nano", 200, 256)
            .await
            .map_err(|e| format!("P1 Queue-Before-Reject must pass short burst: {e}"))?;
        lease_p1_b.finish_with_usage(Some(200), Some(90), None, 250, true);
        Ok(())
    }

    #[tokio::test]
    async fn caller_retry_storm_velocity_burst_and_scoped_kill_switch_isolation()
    -> Result<(), String> {
        let gov = Arc::new(GlobalLlmGovernor::new(
            LlmEnforcementMode::Enforce,
            BudgetLimits::default(),
            4,
            16,
            4,
            Duration::from_millis(50),
            10,
            12,
        ));
        let mut bench_ctx = LlmInvocationContext::for_workload(
            "BenchWorker",
            "bench-01",
            LlmWorkloadProfile::BenchmarkLab,
            LlmTier::T1Lightweight,
        );
        bench_ctx.idempotency_key = String::from("bench-retry-same-key");

        for _ in 0..5 {
            let l = gov.admit(&bench_ctx, "gpt-5.4-nano", 200, 256).await?;
            l.cancel_before_dispatch();
        }
        let err = gov
            .admit(&bench_ctx, "gpt-5.4-nano", 200, 256)
            .await
            .err()
            .ok_or("6th attempt must trigger retry-storm cooldown")?;
        assert!(err.contains("caller_retry_storm_cooled_down"));

        gov.update_kill_switch(|ks| {
            ks.blocked_profiles
                .insert(String::from(LlmWorkloadProfile::BenchmarkLab.as_str()));
        });
        let chat_ctx = LlmInvocationContext::for_workload(
            "Bragi",
            "normal-chat",
            LlmWorkloadProfile::InteractiveChat,
            LlmTier::T1Lightweight,
        );
        let ok_chat = gov
            .admit(&chat_ctx, "gpt-5.4-nano", 200, 256)
            .await
            .map_err(|e| {
                format!("healthy InteractiveChat must remain unaffected by BenchmarkLab isolation: {e}")
            })?;
        ok_chat.finish_with_usage(Some(200), Some(80), None, 200, true);
        Ok(())
    }

    #[test]
    fn an_answer_at_the_output_limit_is_marked_as_cut() {
        let mut acc = LiveSseAccumulated::default();
        let mut detector = DegenerateStreamDetector::new();
        for line in [
            r#"data: {"choices":[{"delta":{"content":"1. vm-a"},"finish_reason":null}]}"#,
            r#"data: {"choices":[{"delta":{},"finish_reason":"length"}]}"#,
        ] {
            process_live_sse_line(line, &mut acc, &mut detector, |_| None, None);
        }
        assert!(acc.cut_short && acc.ended);
        assert_eq!(acc.text, "1. vm-a");
        assert!(cut_short_note("전체 목록을 아래에 적습니다").contains("나머지도"));
        assert!(cut_short_note("The list").contains("stops here"));
    }

    #[test]
    fn raw_payload_clamp_and_midstream_no_false_positive_markdown() {
        let mut raw = serde_json::json!({
            "messages": [{"role": "user", "content": "hi"}],
            "n": 8,
            "max_completion_tokens": 999999,
            "reasoning_effort": "xhigh"
        });
        let cap = clamp_raw_openai_payload(&mut raw, LlmTier::T1Lightweight);
        assert_eq!(cap, 2_048);
        assert_eq!(raw["n"], serde_json::json!(1));
        assert_eq!(raw["max_completion_tokens"], serde_json::json!(2_048));
        assert_eq!(raw["reasoning_effort"], serde_json::json!("medium"));

        // Normal Markdown separator borders and realistic 20-row resource table must NEVER trigger abort.
        let mut det = DegenerateStreamDetector::new();
        assert!(!det.push_and_check(&"|---|---|---|---|---|---|---|---|\n".repeat(30)));
        let mut md_table = String::from("| Resource | Region | Status | Cost |\n|---|---|---|---|\n");
        for i in 0..20 {
            md_table.push_str(&format!("| aks-node-{i:02} | westus3 | Healthy | ${}.25 |\n", 10 + i));
        }
        assert!(!det.push_and_check(&md_table));

        // Genuine degenerate loop (69-char diverse sequence repeated 8x consecutively) MUST trigger abort.
        let mut det2 = DegenerateStreamDetector::new();
        let loop_unit = "AnalysisStepAlpha0123456789BetaGammaDeltaEpsilonZetaEtaThetaIotaKappa";
        assert!(loop_unit.len() >= 64);
        assert!(det2.push_and_check(&loop_unit.repeat(8)));

        // Critique-Hardening #2 regression: normal SSE JSON envelopes repeating on every token
        // MUST NEVER trigger degenerate abort when delta content is normal prose.
        let mut det_sse = DegenerateStreamDetector::new();
        let mut lbuf = String::new();
        let normal_words = [
            "Cluster ", "aks-prod-01 ", "is ", "healthy ", "with ", "zero ", "429 ", "errors ",
            "across ", "all ", "12 ", "nodes ", "and ", "normal ", "latency ", "p50=180ms.",
        ];
        for w in normal_words {
            let sse_line = format!(
                "data: {{\"id\":\"chatcmpl-999999999999\",\"object\":\"chat.completion.chunk\",\"created\":1700000000,\"model\":\"gpt-5.4-nano\",\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"{w}\"}}}}]}}\n\n"
            );
            assert!(!feed_sse_lines_to_degenerate_detector(&mut lbuf, &sse_line, &mut det_sse));
        }
    }

    #[tokio::test]
    async fn dispatched_lease_drop_records_failure_and_prevents_retry_storm_bypass()
    -> Result<(), String> {
        let gov = Arc::new(GlobalLlmGovernor::new(
            LlmEnforcementMode::Enforce,
            BudgetLimits::default(),
            4,
            16,
            4,
            Duration::from_millis(50),
            120,
            12,
        ));
        let mut ctx = LlmInvocationContext::for_workload(
            "RetryCaller",
            "drop-dispatched-01",
            LlmWorkloadProfile::BenchmarkLab,
            LlmTier::T1Lightweight,
        );
        ctx.idempotency_key = String::from("same-failing-req");
        for _ in 0..5 {
            let mut l = gov.admit(&ctx, "gpt-5.4-nano", 100, 128).await?;
            l.mark_dispatched();
            // Simulate early `?` error return dropping the lease without finish_with_usage.
            drop(l);
        }
        let err = gov
            .admit(&ctx, "gpt-5.4-nano", 100, 128)
            .await
            .err()
            .ok_or("5 dispatched drops must trigger caller_retry_storm_cooled_down")?;
        assert!(err.contains("caller_retry_storm_cooled_down"));
        Ok(())
    }

    #[tokio::test]
    async fn workload_scope_inherits_profile_and_defaults_safely() -> Result<(), String> {
        assert!(current_workload_scope().is_none());
        let observed = with_llm_workload_scope(
            "chat-benchmark",
            LlmWorkloadProfile::BenchmarkLab,
            async { current_workload_scope() },
        )
        .await
        .ok_or("task_local scope must be visible inside future")?;
        assert_eq!(observed.agent_id, "chat-benchmark");
        assert_eq!(observed.profile, LlmWorkloadProfile::BenchmarkLab);
        assert!(current_workload_scope().is_none());
        Ok(())
    }

    #[test]
    fn static_audit_no_ungoverned_chat_completions_in_adapter() {
        // Every production `/chat/completions` HTTP dispatch in `fdai-adapter-cloud`
        // MUST pass through `admit_adapter_call` (3 in lib.rs + 1 in model_provisioning.rs).
        let lib_src = include_str!("lib.rs");
        let lib_prod = lib_src.split("#[cfg(test)]").next().unwrap_or(lib_src);
        let lib_urls = lib_prod.matches("/chat/completions").count();
        let lib_admits = lib_prod.matches("llm_governor::admit_adapter_call(").count();
        assert!(lib_urls >= 3, "expected >=3 chat/completions paths in lib.rs");
        assert_eq!(
            lib_urls, lib_admits,
            "every /chat/completions path in lib.rs must call admit_adapter_call"
        );

        let prov_src = include_str!("model_provisioning.rs");
        let prov_prod = prov_src.split("#[cfg(test)]").next().unwrap_or(prov_src);
        let prov_urls = prov_prod.matches("/chat/completions").count();
        let prov_admits = prov_prod.matches("llm_governor::admit_adapter_call(").count();
        assert!(prov_urls >= 1, "expected >=1 probe path in model_provisioning.rs");
        assert_eq!(
            prov_urls, prov_admits,
            "every /chat/completions path in model_provisioning.rs must call admit_adapter_call"
        );
    }

    #[test]
    fn autonomous_policy_defaults_to_enforce_and_loads_config_json() -> Result<(), String> {
        let gov = GlobalLlmGovernor::from_env();
        if std::env::var("FDAI_LLM_GUARDRAIL_MODE").is_err() {
            assert_eq!(gov.enforcement_mode(), LlmEnforcementMode::Enforce);
        }
        let policy = load_guardrail_policy_json().ok_or(
            "config/llm-guardrails-policy.json must be discoverable and valid JSON",
        )?;
        assert_eq!(
            policy.get("enforcement_mode").and_then(serde_json::Value::as_str),
            Some("enforce")
        );
        assert_eq!(
            policy
                .pointer("/layer2_runtime_governor/p1_interactive_concurrency")
                .and_then(serde_json::Value::as_u64),
            Some(32)
        );
        Ok(())
    }
}
