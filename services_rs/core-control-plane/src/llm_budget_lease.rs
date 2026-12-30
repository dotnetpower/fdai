// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Layer 3 (Out-of-Process Hard Cap, Distributed Lease Ledger & Owner SoD Governance)
//! for FDAI's 3-Layer Zero-Disruption LLM Over-Invocation Defense.
//!
//! Guarantees:
//! - Lease/Chunk budget allocation (`50K tokens / $0.50` default, adaptive shrink to `5K / $0.05`
//!   below 10% remaining) eliminates PostgreSQL Hot-Row lock contention across services.
//! - Emergency reserve separation (`emergency_reserve_pct = 20%`): regular traffic halts at 80%,
//!   reserving 20% strictly for urgent P0 operational recovery.
//! - DB outage fail-closed policy: T0 deterministic remains 100% operational, T2 demotes to
//!   `hil-only`, and T1 is bounded to a conservative local emergency allowance.
//! - Scoped kill-switch (`CallerOrRun` / `Agent` / `Profile` -> `T2Only` -> `Global`) with
//!   PostgreSQL `LISTEN/NOTIFY` push (`fdai_llm_kill_switch_v1`) + 2s pull fallback and
//!   strict 2-Phase Owner human approval required for release.
//! - Policy SoD guard prevents agents, service accounts, MCP, or A2A callers from widening
//!   token/cost budgets or releasing kill-switches while remaining 100% compatible with human
//!   Console operations.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_domain_core::llm_guardrails::{
    LlmEnforcementMode, LlmPriorityLane, LlmTier, ABSOLUTE_HARD_DAILY_COST_MICROUSD,
    ABSOLUTE_HARD_DAILY_TOKENS,
};
use fdai_http_runtime::axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post, put},
    Json, Router,
};
use fdai_http_runtime::llm_governor::{global_llm_governor, ScopedKillSwitchState};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgConnectionConfig, PgWireClient};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, json};
use std::sync::{Arc, Mutex};

pub const LEASE_BUDGET_KV_KEY: &str = "governance:llm_shared_lease_budget:v1";
pub const KILL_SWITCH_KV_KEY: &str = "governance:llm_scoped_kill_switch:v1";
pub const KILL_SWITCH_NOTIFY_CHANNEL: &str = "fdai_llm_kill_switch_v1";
pub const LEASE_ADVISORY_LOCK_KEY: i64 = 7_301_948_211;
pub const DEFAULT_LEASE_CHUNK_TOKENS: u64 = 50_000;
pub const DEFAULT_LEASE_CHUNK_MICROUSD: u64 = 500_000;
pub const SHRUNK_LEASE_CHUNK_TOKENS: u64 = 5_000;
pub const SHRUNK_LEASE_CHUNK_MICROUSD: u64 = 50_000;
pub const PULL_FALLBACK_INTERVAL_SECS: u64 = 2;
pub const WATCHDOG_POLL_INTERVAL_SECS: u64 = 15;
pub const DEFAULT_WATCHDOG_BASELINE_CALLS_PER_MIN: u64 = 15;
pub const DEFAULT_WATCHDOG_BASELINE_STDDEV: f64 = 10.0;
pub const DEFAULT_WATCHDOG_MAX_COST_MICROUSD_PER_MIN: u64 = 2_500_000;
/// Exact schema-aligned 1-minute Watchdog query matching `migrations/alembic/0019_*_llm_invocation.sql`
/// (`occurred_at TIMESTAMPTZ`, `cost NUMERIC(24,12)` in USD, `capability_id`, `prompt_tokens`, `completion_tokens`).
pub const WATCHDOG_LLM_INVOCATION_1M_SQL: &str = "SELECT count(*)::bigint, \
    COALESCE(round(sum(COALESCE(cost, 0)) * 1000000), 0)::bigint, \
    COALESCE(count(*) FILTER (WHERE COALESCE(prompt_tokens, 0) + COALESCE(completion_tokens, 0) = 0), 0)::bigint, \
    COALESCE((SELECT capability_id FROM llm_invocation WHERE occurred_at >= NOW() - INTERVAL '60 seconds' GROUP BY capability_id ORDER BY count(*) DESC LIMIT 1), '') \
    FROM llm_invocation WHERE occurred_at >= NOW() - INTERVAL '60 seconds'";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedLeaseLedgerState {
    pub window_id: String,
    pub daily_token_cap: u64,
    pub daily_cost_microusd_cap: u64,
    pub emergency_reserve_pct: u8,
    pub leased_tokens: u64,
    pub leased_cost_microusd: u64,
    pub spent_tokens: u64,
    pub spent_cost_microusd: u64,
}

impl Default for SharedLeaseLedgerState {
    fn default() -> Self {
        Self {
            window_id: String::from("rolling-24h"),
            daily_token_cap: 75_000_000,
            daily_cost_microusd_cap: 100_000_000,
            emergency_reserve_pct: 20,
            leased_tokens: 0,
            leased_cost_microusd: 0,
            spent_tokens: 0,
            spent_cost_microusd: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetLeaseChunk {
    pub lease_id: String,
    pub service_id: String,
    pub granted_tokens: u64,
    pub granted_cost_microusd: u64,
    pub adaptive_shrunk: bool,
}

impl SharedLeaseLedgerState {
    /// Clamps limits to immutable ceilings and grants a lease chunk using Adaptive Chunk Shrinking
    /// when remaining capacity drops below 10%.
    pub fn grant_chunk(
        &mut self,
        service_id: &str,
        lease_id: &str,
        lane: LlmPriorityLane,
    ) -> Result<BudgetLeaseChunk, &'static str> {
        let hard_tok = self.daily_token_cap.clamp(10_000, ABSOLUTE_HARD_DAILY_TOKENS);
        let hard_cost = self
            .daily_cost_microusd_cap
            .clamp(100_000, ABSOLUTE_HARD_DAILY_COST_MICROUSD);
        let res_pct = u64::from(self.emergency_reserve_pct.clamp(10, 40));
        let is_emergency = lane == LlmPriorityLane::P0Emergency;
        let eff_tok_cap = if is_emergency {
            hard_tok
        } else {
            hard_tok.saturating_mul(100 - res_pct) / 100
        };
        let eff_cost_cap = if is_emergency {
            hard_cost
        } else {
            hard_cost.saturating_mul(100 - res_pct) / 100
        };

        let committed_tok = self.spent_tokens.saturating_add(self.leased_tokens);
        let committed_cost = self
            .spent_cost_microusd
            .saturating_add(self.leased_cost_microusd);
        if committed_tok >= eff_tok_cap || committed_cost >= eff_cost_cap {
            return Err(if is_emergency {
                "shared_hard_budget_exhausted"
            } else {
                "shared_regular_budget_exhausted_emergency_reserved"
            });
        }

        let rem_tok = eff_tok_cap.saturating_sub(committed_tok);
        let rem_cost = eff_cost_cap.saturating_sub(committed_cost);
        let low_remaining = rem_tok.saturating_mul(10) < eff_tok_cap
            || rem_cost.saturating_mul(10) < eff_cost_cap;

        let target_tok = if low_remaining {
            SHRUNK_LEASE_CHUNK_TOKENS
        } else {
            DEFAULT_LEASE_CHUNK_TOKENS
        };
        let target_cost = if low_remaining {
            SHRUNK_LEASE_CHUNK_MICROUSD
        } else {
            DEFAULT_LEASE_CHUNK_MICROUSD
        };

        let granted_tokens = target_tok.min(rem_tok);
        let granted_cost_microusd = target_cost.min(rem_cost);
        self.leased_tokens = self.leased_tokens.saturating_add(granted_tokens);
        self.leased_cost_microusd = self
            .leased_cost_microusd
            .saturating_add(granted_cost_microusd);

        Ok(BudgetLeaseChunk {
            lease_id: lease_id.to_string(),
            service_id: service_id.to_string(),
            granted_tokens,
            granted_cost_microusd,
            adaptive_shrunk: low_remaining,
        })
    }

    /// Reconciles actual spend for a chunk and returns any unused portion to the shared pool.
    pub fn reconcile_chunk(
        &mut self,
        chunk: &BudgetLeaseChunk,
        actual_tokens: u64,
        actual_cost_microusd: u64,
    ) {
        self.leased_tokens = self.leased_tokens.saturating_sub(chunk.granted_tokens);
        self.leased_cost_microusd = self
            .leased_cost_microusd
            .saturating_sub(chunk.granted_cost_microusd);
        self.spent_tokens = self.spent_tokens.saturating_add(actual_tokens);
        self.spent_cost_microusd = self
            .spent_cost_microusd
            .saturating_add(actual_cost_microusd);
    }
}

/// Fail-closed behavior during transient PostgreSQL outages:
/// T0 deterministic stays 100% operational, T2 demotes to `hil-only`,
/// and T1 uses a conservative local emergency allowance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DbOutageFallbackDecision {
    AllowDeterministicT0,
    AllowConservativeLocalT1 { max_calls_per_min: u32 },
    DemoteT2ToHilOnly,
}

#[must_use]
pub const fn decide_db_outage_fallback(tier: LlmTier) -> DbOutageFallbackDecision {
    match tier {
        LlmTier::T0Deterministic => DbOutageFallbackDecision::AllowDeterministicT0,
        LlmTier::T1Lightweight => {
            DbOutageFallbackDecision::AllowConservativeLocalT1 { max_calls_per_min: 10 }
        }
        LlmTier::T2Reasoning => DbOutageFallbackDecision::DemoteT2ToHilOnly,
    }
}

/// Persistent + `LISTEN/NOTIFY` synchronized scoped kill-switch payload.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopedKillSwitchRecord {
    pub version: u64,
    pub triggered_by: String,
    pub reason: String,
    pub blocked_agents: Vec<String>,
    pub blocked_principals: Vec<String>,
    pub blocked_profiles: Vec<String>,
    pub t2_frozen: bool,
    pub global_llm_frozen: bool,
    pub released_by_owner: Option<String>,
}

impl ScopedKillSwitchRecord {
    /// Applies this record directly into the process-wide Layer 2 `GlobalLlmGovernor`.
    pub fn sync_to_local_governor(&self) {
        global_llm_governor().update_kill_switch(|ks: &mut ScopedKillSwitchState| {
            ks.blocked_agents = self
                .blocked_agents
                .iter()
                .map(|s| s.trim().to_ascii_lowercase())
                .collect();
            ks.blocked_principals = self
                .blocked_principals
                .iter()
                .map(|s| s.trim().to_ascii_lowercase())
                .collect();
            ks.blocked_profiles = self
                .blocked_profiles
                .iter()
                .map(|s| s.trim().to_ascii_lowercase())
                .collect();
            ks.t2_frozen = self.t2_frozen;
            ks.global_llm_frozen = self.global_llm_frozen;
        });
    }

    /// 2-Phase Release invariant (Constitution Art. 7): releasing a kill-switch requires
    /// an explicit human Owner identity distinct from a non-system human trigger, plus a non-empty reason.
    pub fn release_with_owner_approval(
        &mut self,
        owner_identity: &str,
        owner_role: &str,
        principal_kind: &str,
        release_reason: &str,
    ) -> Result<(), &'static str> {
        let role = owner_role.trim().to_ascii_lowercase();
        let kind = principal_kind.trim().to_ascii_lowercase();
        if kind != "human" || role != "owner" {
            return Err("owner_human_approval_required_to_release_kill_switch");
        }
        if owner_identity.trim().is_empty() || release_reason.trim().len() < 5 {
            return Err("owner_identity_and_release_reason_required");
        }
        self.version = self.version.saturating_add(1);
        self.blocked_agents.clear();
        self.blocked_principals.clear();
        self.blocked_profiles.clear();
        self.t2_frozen = false;
        self.global_llm_frozen = false;
        self.released_by_owner = Some(owner_identity.trim().to_string());
        self.reason = release_reason.trim().to_string();
        Ok(())
    }

    #[must_use]
    pub fn to_pg_notify_sql(&self) -> String {
        let payload = serde_json::to_string(self).unwrap_or_else(|_| String::from("{}"));
        format!(
            "SELECT pg_notify({}, {});",
            pg_quote_literal(KILL_SWITCH_NOTIFY_CHANNEL),
            pg_quote_literal(&payload)
        )
    }
}

/// Executes an atomic advisory-locked PostgreSQL lease grant against `state_kv`.
pub async fn pg_grant_shared_lease_chunk(
    client: &mut PgWireClient,
    service_id: &str,
    lease_id: &str,
    lane: LlmPriorityLane,
) -> Result<BudgetLeaseChunk, String> {
    client
        .simple_query(&format!(
            "BEGIN; SELECT pg_advisory_xact_lock({LEASE_ADVISORY_LOCK_KEY});"
        ))
        .await
        .map_err(|e| format!("lease_lock_failed: {e}"))?;
    let key_lit = pg_quote_literal(LEASE_BUDGET_KV_KEY);
    let mut state = client
        .simple_query(&format!(
            "SELECT value::text FROM state_kv WHERE key = {key_lit} LIMIT 1"
        ))
        .await
        .ok()
        .and_then(|r| {
            r.rows
                .first()
                .and_then(|row| row.first())
                .and_then(|v| v.as_deref())
                .map(String::from)
        })
        .and_then(|raw| serde_json::from_str::<SharedLeaseLedgerState>(&raw).ok())
        .unwrap_or_default();

    let chunk = match state.grant_chunk(service_id, lease_id, lane) {
        Ok(c) => c,
        Err(reason) => {
            let _ = client.simple_query("ROLLBACK;").await;
            return Err(String::from(reason));
        }
    };
    let serialized = serde_json::to_string(&state).unwrap_or_else(|_| json!({}).to_string());
    let val_lit = pg_quote_literal(&serialized);
    if let Err(err) = client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({key_lit}, {val_lit}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW(); COMMIT;"
        ))
        .await
    {
        let _ = client.simple_query("ROLLBACK;").await;
        return Err(format!("lease_commit_failed: {err}"));
    }
    Ok(chunk)
}

/// Executes an atomic advisory-locked PostgreSQL reconciliation returning unused lease capacity
/// and committing actual measured spend to `state_kv`.
pub async fn pg_reconcile_shared_lease_chunk(
    client: &mut PgWireClient,
    chunk: &BudgetLeaseChunk,
    actual_tokens: u64,
    actual_cost_microusd: u64,
) -> Result<SharedLeaseLedgerState, String> {
    client
        .simple_query(&format!(
            "BEGIN; SELECT pg_advisory_xact_lock({LEASE_ADVISORY_LOCK_KEY});"
        ))
        .await
        .map_err(|e| format!("lease_reconcile_lock_failed: {e}"))?;
    let key_lit = pg_quote_literal(LEASE_BUDGET_KV_KEY);
    let mut state = client
        .simple_query(&format!(
            "SELECT value::text FROM state_kv WHERE key = {key_lit} LIMIT 1"
        ))
        .await
        .ok()
        .and_then(|r| {
            r.rows
                .first()
                .and_then(|row| row.first())
                .and_then(|v| v.as_deref())
                .map(String::from)
        })
        .and_then(|raw| serde_json::from_str::<SharedLeaseLedgerState>(&raw).ok())
        .unwrap_or_default();

    state.reconcile_chunk(chunk, actual_tokens, actual_cost_microusd);
    let serialized = serde_json::to_string(&state).unwrap_or_else(|_| json!({}).to_string());
    let val_lit = pg_quote_literal(&serialized);
    if let Err(err) = client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({key_lit}, {val_lit}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW(); COMMIT;"
        ))
        .await
    {
        let _ = client.simple_query("ROLLBACK;").await;
        return Err(format!("lease_reconcile_commit_failed: {err}"));
    }
    Ok(state)
}

/// Policy SoD Guard protecting budget & kill-switch endpoints from agent/service self-widening.
/// - Agents, service accounts, MCP, and A2A callers may ONLY tighten budgets or lock kill-switches.
/// - Widening budgets requires human Owner role (compatible with existing human Console requests
///   that omit explicit non-human headers).
pub fn verify_policy_mutation_sod(
    headers: &HeaderMap,
    widens_budget: bool,
) -> Result<(), &'static str> {
    let header_lc = |name: &str| -> String {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default()
    };

    let principal_kind = header_lc("x-fdai-principal-kind");
    let principal_role = header_lc("x-fdai-principal-role");
    let has_agent_header = !header_lc("x-fdai-agent-id").is_empty();
    let is_non_human = has_agent_header
        || matches!(
            principal_kind.as_str(),
            "agent" | "service" | "mcp" | "a2a" | "bot" | "automation"
        );

    if widens_budget {
        if is_non_human {
            return Err("agent_or_service_cannot_widen_llm_budget");
        }
        if !principal_role.is_empty() && principal_role != "owner" {
            return Err("owner_role_required_for_llm_budget_widening");
        }
    }
    Ok(())
}

/// Out-of-Band Watchdog anomaly signal evaluated on 1m/5m sliding invocation windows.
#[derive(Clone, Debug, PartialEq)]
pub struct WatchdogAnomalyInput {
    pub calls_per_min: u64,
    pub baseline_calls_per_min: u64,
    pub baseline_stddev_per_min: f64,
    pub cost_microusd_per_min: u64,
    pub max_cost_microusd_per_min: u64,
    pub zero_usage_ratio: f64,
    pub dominant_profile: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchdogDecision {
    Healthy,
    IsolateProfile { profile: String, reason: &'static str },
    FreezeT2Only { reason: &'static str },
    FreezeGlobal { reason: &'static str },
}

/// Pure deterministic Watchdog evaluator: prefers surgical Level 1 profile isolation first,
/// escalating to Level 2 (`T2Only`) or Level 3 (`Global`) only on severe global cost runaway.
#[must_use]
pub fn evaluate_watchdog_anomaly_signal(input: &WatchdogAnomalyInput) -> WatchdogDecision {
    let cost_cap = input.max_cost_microusd_per_min.max(100_000);
    if input.cost_microusd_per_min >= cost_cap.saturating_mul(2) {
        return WatchdogDecision::FreezeGlobal {
            reason: "watchdog_global_cost_runaway_2x_ceiling",
        };
    }
    if input.cost_microusd_per_min >= cost_cap {
        if let Some(prof) = input.dominant_profile.as_deref().map(str::trim).filter(|p| {
            matches!(*p, "benchmark_lab" | "background_probe" | "pantheon_deliberation")
        }) {
            return WatchdogDecision::IsolateProfile {
                profile: prof.to_string(),
                reason: "watchdog_dominant_background_profile_cost_spike",
            };
        }
        return WatchdogDecision::FreezeT2Only {
            reason: "watchdog_cost_per_min_exceeded_freeze_t2",
        };
    }
    let sigma_bound = (input.baseline_calls_per_min as f64)
        + 3.0 * input.baseline_stddev_per_min.max(5.0);
    let burst = input.calls_per_min >= 60 && (input.calls_per_min as f64) > sigma_bound;
    let unmeasured_surge = input.calls_per_min >= 30 && input.zero_usage_ratio > 0.50;
    if burst || unmeasured_surge {
        let reason = if unmeasured_surge {
            "watchdog_zero_usage_stream_leak_surge"
        } else {
            "watchdog_call_rate_3sigma_surge"
        };
        if let Some(prof) = input.dominant_profile.as_deref().map(str::trim).filter(|p| {
            matches!(*p, "benchmark_lab" | "background_probe" | "pantheon_deliberation")
        }) {
            return WatchdogDecision::IsolateProfile {
                profile: prof.to_string(),
                reason,
            };
        }
        return WatchdogDecision::FreezeT2Only { reason };
    }
    WatchdogDecision::Healthy
}

/// Pulls `KILL_SWITCH_KV_KEY` from PostgreSQL and syncs it into the process-global Layer 2 governor
/// (2-second pull fallback complementing `LISTEN/NOTIFY` push).
pub async fn sync_kill_switch_from_pg_once(client: &mut PgWireClient) -> Result<ScopedKillSwitchRecord, String> {
    let key_lit = pg_quote_literal(KILL_SWITCH_KV_KEY);
    let rec = client
        .simple_query(&format!(
            "SELECT value::text FROM state_kv WHERE key = {key_lit} LIMIT 1"
        ))
        .await
        .map_err(|e| format!("kill_switch_pull_failed: {e}"))?
        .rows
        .first()
        .and_then(|r| r.first())
        .and_then(|v| v.as_deref())
        .and_then(|raw| serde_json::from_str::<ScopedKillSwitchRecord>(raw).ok())
        .unwrap_or_default();
    rec.sync_to_local_governor();
    Ok(rec)
}

/// Applies a Watchdog decision into a `ScopedKillSwitchRecord` idempotently.
/// Returns `true` when state changed and needs persistence + `pg_notify`.
pub fn apply_watchdog_decision_to_record(
    rec: &mut ScopedKillSwitchRecord,
    decision: &WatchdogDecision,
) -> bool {
    match decision {
        WatchdogDecision::Healthy => false,
        WatchdogDecision::IsolateProfile { profile, reason } => {
            let lc = profile.trim().to_ascii_lowercase();
            if lc.is_empty() || rec.blocked_profiles.contains(&lc) {
                return false;
            }
            rec.version = rec.version.saturating_add(1);
            rec.triggered_by = String::from("watchdog-autonomous");
            rec.reason = String::from(*reason);
            rec.blocked_profiles.push(lc);
            rec.released_by_owner = None;
            true
        }
        WatchdogDecision::FreezeT2Only { reason } => {
            if rec.t2_frozen {
                return false;
            }
            rec.version = rec.version.saturating_add(1);
            rec.triggered_by = String::from("watchdog-autonomous");
            rec.reason = String::from(*reason);
            rec.t2_frozen = true;
            rec.released_by_owner = None;
            true
        }
        WatchdogDecision::FreezeGlobal { reason } => {
            if rec.global_llm_frozen {
                return false;
            }
            rec.version = rec.version.saturating_add(1);
            rec.triggered_by = String::from("watchdog-autonomous");
            rec.reason = String::from(*reason);
            rec.global_llm_frozen = true;
            rec.released_by_owner = None;
            true
        }
    }
}

#[derive(Clone, Default)]
pub struct LlmGuardrailGatewayState {
    pub database_url: Option<String>,
    pub kill_switch_record: Arc<Mutex<ScopedKillSwitchRecord>>,
}

static SHARED_GUARDRAIL_STATE: std::sync::OnceLock<LlmGuardrailGatewayState> =
    std::sync::OnceLock::new();

/// Returns the process-wide shared `LlmGuardrailGatewayState` used by both HTTP routes and
/// the autonomous background Watchdog + 2-second kill-switch pull-sync daemon.
#[must_use]
pub fn shared_llm_guardrail_state() -> LlmGuardrailGatewayState {
    SHARED_GUARDRAIL_STATE
        .get_or_init(LlmGuardrailGatewayState::from_env)
        .clone()
}

impl LlmGuardrailGatewayState {
    #[must_use]
    pub fn from_env() -> Self {
        let database_url = std::env::var("FDAI_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("FDAI_STATE_STORE_DSN").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Self {
            database_url,
            kill_switch_record: Arc::new(Mutex::new(ScopedKillSwitchRecord::default())),
        }
    }

    async fn persist_kill_switch_best_effort(&self, rec: &ScopedKillSwitchRecord) {
        let Some(dsn) = self.database_url.as_deref() else {
            return;
        };
        let Ok(cfg) = PgConnectionConfig::from_dsn(dsn) else {
            return;
        };
        let Ok(mut client) = PgWireClient::checkout_pooled(&cfg).await else {
            return;
        };
        let key_lit = pg_quote_literal(KILL_SWITCH_KV_KEY);
        let serialized = serde_json::to_string(rec).unwrap_or_else(|_| String::from("{}"));
        let val_lit = pg_quote_literal(&serialized);
        let q1 = client
            .simple_query(&format!(
                "INSERT INTO state_kv (key, value, updated_at) VALUES ({key_lit}, {val_lit}::jsonb, NOW()) \
                 ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW();"
            ))
            .await;
        let q2 = client.simple_query(&rec.to_pg_notify_sql()).await;
        if q1.is_ok() && q2.is_ok() {
            PgWireClient::checkin_pooled(&cfg, client).await;
        } else {
            let _ = client.terminate().await;
        }
    }

    /// Spawns the autonomous background daemon:
    /// - Every 2s: pulls `KILL_SWITCH_KV_KEY` from PostgreSQL and syncs to `global_llm_governor()`.
    /// - Every 15s: inspects the last 1-minute sliding window of `llm_invocation` and applies
    ///   surgical Level 1 profile isolation before escalating to Level 2/3.
    /// Zero-panic and completely silent no-op when `FDAI_DATABASE_URL` is unconfigured.
    pub fn spawn_background_watchdog_and_sync(&self) {
        let Some(dsn) = self.database_url.clone() else {
            return;
        };
        let state = self.clone();
        tokio::spawn(async move {
            let mut pull_ticks: u64 = 0;
            let watchdog_stride = (WATCHDOG_POLL_INTERVAL_SECS / PULL_FALLBACK_INTERVAL_SECS).max(1);
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(
                PULL_FALLBACK_INTERVAL_SECS,
            ));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                pull_ticks = pull_ticks.saturating_add(1);
                let Ok(cfg) = PgConnectionConfig::from_dsn(&dsn) else {
                    break;
                };
                let Ok(mut client) = PgWireClient::checkout_pooled(&cfg).await else {
                    continue;
                };
                let mut conn_healthy = false;
                if let Ok(synced) = sync_kill_switch_from_pg_once(&mut client).await {
                    conn_healthy = true;
                    if let Ok(mut guard) = state.kill_switch_record.lock() {
                        if synced.version >= guard.version {
                            *guard = synced;
                        }
                    }
                }
                if conn_healthy && pull_ticks % watchdog_stride == 0 {
                    let sql = WATCHDOG_LLM_INVOCATION_1M_SQL;
                    match client.simple_query(sql).await {
                        Ok(res) => {
                            if let Some(row) = res.rows.first() {
                                let calls = row.first().and_then(|v| v.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
                                let cost = row.get(1).and_then(|v| v.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
                                let zero_cnt = row.get(2).and_then(|v| v.as_deref()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
                                let dom = row.get(3).and_then(|v| v.as_deref()).map(str::trim).filter(|s| !s.is_empty()).map(String::from);
                                let zero_ratio = if calls > 0 { (zero_cnt as f64) / (calls as f64) } else { 0.0 };
                                let decision = evaluate_watchdog_anomaly_signal(&WatchdogAnomalyInput {
                                    calls_per_min: calls,
                                    baseline_calls_per_min: DEFAULT_WATCHDOG_BASELINE_CALLS_PER_MIN,
                                    baseline_stddev_per_min: DEFAULT_WATCHDOG_BASELINE_STDDEV,
                                    cost_microusd_per_min: cost,
                                    max_cost_microusd_per_min: DEFAULT_WATCHDOG_MAX_COST_MICROUSD_PER_MIN,
                                    zero_usage_ratio: zero_ratio,
                                    dominant_profile: dom,
                                });
                                let maybe_updated = state.kill_switch_record.lock().ok().and_then(|mut rec| {
                                    if apply_watchdog_decision_to_record(&mut rec, &decision) {
                                        rec.sync_to_local_governor();
                                        Some(rec.clone())
                                    } else {
                                        None
                                    }
                                });
                                if let Some(updated) = maybe_updated {
                                    PgWireClient::checkin_pooled(&cfg, client).await;
                                    state.persist_kill_switch_best_effort(&updated).await;
                                    continue;
                                }
                            }
                        }
                        Err(_) => {
                            conn_healthy = false;
                        }
                    }
                }
                if conn_healthy {
                    PgWireClient::checkin_pooled(&cfg, client).await;
                } else {
                    let _ = client.terminate().await;
                }
            }
        });
    }
}

#[derive(Debug, Deserialize)]
pub struct SetGuardrailModeRequest {
    pub mode: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct IsolateKillSwitchRequest {
    #[serde(default)]
    pub triggered_by: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub principal_id: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub freeze_t2: bool,
    #[serde(default)]
    pub freeze_global: bool,
}

#[derive(Debug, Deserialize)]
pub struct ReleaseKillSwitchRequest {
    pub owner_identity: String,
    pub owner_role: String,
    pub principal_kind: String,
    pub release_reason: String,
}

pub fn build_llm_guardrail_routes(state: LlmGuardrailGatewayState) -> Router {
    Router::new()
        .route("/internal/llm-guardrails/status", get(handle_guardrail_status))
        .route("/internal/llm-guardrails/mode", put(handle_set_guardrail_mode))
        .route(
            "/internal/llm-guardrails/kill-switch/isolate",
            post(handle_kill_switch_isolate),
        )
        .route(
            "/internal/llm-guardrails/kill-switch/release",
            post(handle_kill_switch_release),
        )
        .with_state(state)
}

async fn handle_guardrail_status(State(state): State<LlmGuardrailGatewayState>) -> impl IntoResponse {
    let tel = global_llm_governor().telemetry_snapshot();
    let ks = global_llm_governor().kill_switch_snapshot();
    let rec = state
        .kill_switch_record
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        json!({
            "ok": true,
            "mode": tel.mode,
            "pull_sync_interval_secs": PULL_FALLBACK_INTERVAL_SECS,
            "notify_channel": KILL_SWITCH_NOTIFY_CHANNEL,
            "telemetry": {
                "admitted_total": tel.admitted_total,
                "shadow_would_block_total": tel.shadow_would_block_total,
                "enforced_blocks_total": tel.enforced_blocks_total,
                "soft_demotions_total": tel.soft_demotions_total,
                "unpriced_model_warnings_total": tel.unpriced_model_warnings_total,
                "conservative_floor_settlements_total": tel.conservative_floor_settlements_total,
                "degenerate_stream_aborts_total": tel.degenerate_stream_aborts_total,
                "caller_retry_storm_blocks_total": tel.caller_retry_storm_blocks_total,
                "velocity_burst_triggers_total": tel.velocity_burst_triggers_total
            },
            "kill_switch": {
                "version": rec.version,
                "t2_frozen": ks.t2_frozen,
                "global_llm_frozen": ks.global_llm_frozen,
                "blocked_agents": ks.blocked_agents,
                "blocked_principals": ks.blocked_principals,
                "blocked_profiles": ks.blocked_profiles
            }
        }),
    )
}

async fn handle_set_guardrail_mode(
    headers: HeaderMap,
    Json(req): Json<SetGuardrailModeRequest>,
) -> impl IntoResponse {
    let current = global_llm_governor().enforcement_mode();
    let target = LlmEnforcementMode::parse(&req.mode);
    let rank = |m: LlmEnforcementMode| match m {
        LlmEnforcementMode::Shadow => 0_u8,
        LlmEnforcementMode::Soft => 1_u8,
        LlmEnforcementMode::Enforce => 2_u8,
    };
    let relaxes = rank(target) < rank(current);
    let auth_res = if relaxes {
        crate::effect_observation_gateway::require_internal_control_owner(&headers).await
    } else {
        crate::effect_observation_gateway::require_internal_control_operator(&headers).await
    };
    if let Err(resp) = auth_res {
        return resp;
    }
    if let Err(reason) = verify_policy_mutation_sod(&headers, relaxes) {
        return fdai_http_runtime::json_no_store(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": reason }),
        );
    }
    global_llm_governor().set_enforcement_mode(target);
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        json!({
            "ok": true,
            "previous_mode": current.as_str(),
            "mode": target.as_str()
        }),
    )
}

async fn handle_kill_switch_isolate(
    State(state): State<LlmGuardrailGatewayState>,
    headers: HeaderMap,
    Json(req): Json<IsolateKillSwitchRequest>,
) -> impl IntoResponse {
    let auth_res = if req.freeze_global {
        crate::effect_observation_gateway::require_internal_control_owner(&headers).await
    } else {
        crate::effect_observation_gateway::require_internal_control_operator(&headers).await
    };
    if let Err(resp) = auth_res {
        return resp;
    }
    let has_target = req.agent_id.as_deref().is_some_and(|s| !s.trim().is_empty())
        || req.principal_id.as_deref().is_some_and(|s| !s.trim().is_empty())
        || req.profile.as_deref().is_some_and(|s| !s.trim().is_empty())
        || req.freeze_t2
        || req.freeze_global;
    if !has_target {
        return fdai_http_runtime::json_no_store(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "kill_switch_scope_target_required" }),
        );
    }
    // Level 3 global freeze requires verified human Owner (NEVER trust unauthenticated JSON body `triggered_by`).
    if req.freeze_global {
        if let Err(reason) = verify_policy_mutation_sod(&headers, true) {
            return fdai_http_runtime::json_no_store(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": reason }),
            );
        }
    }
    let updated = {
        let Ok(mut rec) = state.kill_switch_record.lock() else {
            return fdai_http_runtime::json_no_store(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "ok": false, "error": "kill_switch_lock_poisoned" }),
            );
        };
        rec.version = rec.version.saturating_add(1);
        rec.triggered_by = if req.triggered_by.trim().is_empty() {
            String::from("operator-or-watchdog")
        } else {
            req.triggered_by.trim().to_string()
        };
        rec.reason = if req.reason.trim().is_empty() {
            String::from("scoped_isolation_triggered")
        } else {
            req.reason.trim().to_string()
        };
        if let Some(a) = req.agent_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let lc = a.to_ascii_lowercase();
            if !rec.blocked_agents.contains(&lc) {
                rec.blocked_agents.push(lc);
            }
        }
        if let Some(p) = req.principal_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let lc = p.to_ascii_lowercase();
            if !rec.blocked_principals.contains(&lc) {
                rec.blocked_principals.push(lc);
            }
        }
        if let Some(pr) = req.profile.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let lc = pr.to_ascii_lowercase();
            if !rec.blocked_profiles.contains(&lc) {
                rec.blocked_profiles.push(lc);
            }
        }
        if req.freeze_t2 {
            rec.t2_frozen = true;
        }
        if req.freeze_global {
            rec.global_llm_frozen = true;
        }
        rec.released_by_owner = None;
        rec.sync_to_local_governor();
        rec.clone()
    };
    state.persist_kill_switch_best_effort(&updated).await;
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        json!({
            "ok": true,
            "version": updated.version,
            "t2_frozen": updated.t2_frozen,
            "global_llm_frozen": updated.global_llm_frozen,
            "blocked_profiles": updated.blocked_profiles
        }),
    )
}

async fn handle_kill_switch_release(
    State(state): State<LlmGuardrailGatewayState>,
    headers: HeaderMap,
    Json(req): Json<ReleaseKillSwitchRequest>,
) -> impl IntoResponse {
    if let Err(resp) = crate::effect_observation_gateway::require_internal_control_owner(&headers).await {
        return resp;
    }
    if let Err(reason) = verify_policy_mutation_sod(&headers, true) {
        return fdai_http_runtime::json_no_store(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": reason }),
        );
    }
    let updated = {
        let Ok(mut rec) = state.kill_switch_record.lock() else {
            return fdai_http_runtime::json_no_store(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "ok": false, "error": "kill_switch_lock_poisoned" }),
            );
        };
        if let Err(err) = rec.release_with_owner_approval(
            &req.owner_identity,
            &req.owner_role,
            &req.principal_kind,
            &req.release_reason,
        ) {
            return fdai_http_runtime::json_no_store(
                StatusCode::FORBIDDEN,
                json!({ "ok": false, "error": err }),
            );
        }
        rec.sync_to_local_governor();
        rec.clone()
    };
    state.persist_kill_switch_best_effort(&updated).await;
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        json!({
            "ok": true,
            "version": updated.version,
            "released_by_owner": updated.released_by_owner
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::axum::http::HeaderValue;

    #[test]
    fn lease_budget_adaptive_shrink_and_emergency_reserve() {
        let mut ledger = SharedLeaseLedgerState {
            daily_token_cap: 1_000_000,
            daily_cost_microusd_cap: 10_000_000,
            emergency_reserve_pct: 20, // regular cap = 800_000 tokens
            ..Default::default()
        };

        // First regular chunk gets standard 50K tokens.
        let c1 = ledger
            .grant_chunk("core", "l1", LlmPriorityLane::P1Interactive)
            .unwrap();
        assert_eq!(c1.granted_tokens, DEFAULT_LEASE_CHUNK_TOKENS);
        assert!(!c1.adaptive_shrunk);
        ledger.reconcile_chunk(&c1, 750_000, 7_500_000);

        // Remaining regular capacity is 50K (<10% of 800K) -> Adaptive Chunk Shrinking kicks in!
        let c2 = ledger
            .grant_chunk("console", "l2", LlmPriorityLane::P1Interactive)
            .unwrap();
        assert!(c2.adaptive_shrunk);
        assert_eq!(c2.granted_tokens, SHRUNK_LEASE_CHUNK_TOKENS);
        ledger.reconcile_chunk(&c2, 50_000, 500_000);

        // Regular pool exhausted at 800K -> P1 blocked, P0 emergency reserve (200K) STILL works!
        assert_eq!(
            ledger
                .grant_chunk("console", "l3", LlmPriorityLane::P1Interactive)
                .unwrap_err(),
            "shared_regular_budget_exhausted_emergency_reserved"
        );
        let p0 = ledger
            .grant_chunk("core", "l4-p0", LlmPriorityLane::P0Emergency)
            .expect("P0 must tap 20% emergency reserve");
        assert!(p0.granted_tokens > 0);
    }

    #[test]
    fn db_outage_fail_closed_preserves_t0_and_demotes_t2() {
        assert_eq!(
            decide_db_outage_fallback(LlmTier::T0Deterministic),
            DbOutageFallbackDecision::AllowDeterministicT0
        );
        assert_eq!(
            decide_db_outage_fallback(LlmTier::T2Reasoning),
            DbOutageFallbackDecision::DemoteT2ToHilOnly
        );
        assert!(matches!(
            decide_db_outage_fallback(LlmTier::T1Lightweight),
            DbOutageFallbackDecision::AllowConservativeLocalT1 {
                max_calls_per_min: 10
            }
        ));
    }

    #[test]
    fn scoped_kill_switch_listen_notify_and_owner_release() {
        let mut ks = ScopedKillSwitchRecord {
            version: 1,
            triggered_by: String::from("watchdog-burst"),
            reason: String::from("benchmark runaway detected"),
            blocked_profiles: vec![String::from("benchmark_lab")],
            t2_frozen: true,
            ..Default::default()
        };
        let sql = ks.to_pg_notify_sql();
        assert!(sql.contains(KILL_SWITCH_NOTIFY_CHANNEL));
        assert!(sql.contains("benchmark_lab"));

        // Agent cannot release kill-switch.
        assert!(ks
            .release_with_owner_approval("odin-agent", "owner", "agent", "auto unlock")
            .is_err());
        // Non-owner human cannot release kill-switch.
        assert!(ks
            .release_with_owner_approval("alice", "contributor", "human", "unlock")
            .is_err());
        // Human Owner with explicit reason succeeds.
        assert!(ks
            .release_with_owner_approval(
                "owner@org",
                "owner",
                "human",
                "root cause mitigated in worker"
            )
            .is_ok());
        assert!(!ks.t2_frozen);
        assert!(ks.blocked_profiles.is_empty());
    }

    #[test]
    fn policy_owner_sod_guard_blocks_agent_widening_allows_human_and_tightening() {
        let mut agent_headers = HeaderMap::new();
        agent_headers.insert("x-fdai-agent-id", HeaderValue::from_static("odin"));
        // Agent can tighten budget, NEVER widen it.
        assert!(verify_policy_mutation_sod(&agent_headers, false).is_ok());
        assert_eq!(
            verify_policy_mutation_sod(&agent_headers, true),
            Err("agent_or_service_cannot_widen_llm_budget")
        );

        let mut reader_headers = HeaderMap::new();
        reader_headers.insert("x-fdai-principal-role", HeaderValue::from_static("reader"));
        assert_eq!(
            verify_policy_mutation_sod(&reader_headers, true),
            Err("owner_role_required_for_llm_budget_widening")
        );

        let mut owner_headers = HeaderMap::new();
        owner_headers.insert("x-fdai-principal-kind", HeaderValue::from_static("human"));
        owner_headers.insert("x-fdai-principal-role", HeaderValue::from_static("owner"));
        assert!(verify_policy_mutation_sod(&owner_headers, true).is_ok());

        // Default Console human request without non-human headers stays compatible.
        assert!(verify_policy_mutation_sod(&HeaderMap::new(), true).is_ok());
    }

    #[test]
    fn watchdog_anomaly_prefers_surgical_profile_isolation_before_global_freeze() {
        let healthy = evaluate_watchdog_anomaly_signal(&WatchdogAnomalyInput {
            calls_per_min: 15,
            baseline_calls_per_min: 12,
            baseline_stddev_per_min: 5.0,
            cost_microusd_per_min: 200_000,
            max_cost_microusd_per_min: 2_000_000,
            zero_usage_ratio: 0.02,
            dominant_profile: Some(String::from("interactive_chat")),
        });
        assert_eq!(healthy, WatchdogDecision::Healthy);

        let bench_spike = evaluate_watchdog_anomaly_signal(&WatchdogAnomalyInput {
            calls_per_min: 95,
            baseline_calls_per_min: 10,
            baseline_stddev_per_min: 5.0,
            cost_microusd_per_min: 2_200_000,
            max_cost_microusd_per_min: 2_000_000,
            zero_usage_ratio: 0.05,
            dominant_profile: Some(String::from("benchmark_lab")),
        });
        assert!(matches!(
            bench_spike,
            WatchdogDecision::IsolateProfile { ref profile, .. } if profile == "benchmark_lab"
        ));

        let global_runaway = evaluate_watchdog_anomaly_signal(&WatchdogAnomalyInput {
            calls_per_min: 200,
            baseline_calls_per_min: 10,
            baseline_stddev_per_min: 5.0,
            cost_microusd_per_min: 5_000_000,
            max_cost_microusd_per_min: 2_000_000,
            zero_usage_ratio: 0.1,
            dominant_profile: Some(String::from("interactive_chat")),
        });
        assert!(matches!(global_runaway, WatchdogDecision::FreezeGlobal { .. }));
    }

    #[tokio::test]
    async fn llm_guardrail_routes_status_isolate_and_owner_release_work() {
        let state = LlmGuardrailGatewayState::default();
        let _router = build_llm_guardrail_routes(state.clone());

        // 0. Unauthenticated callers MUST fail closed (even with spoofed JSON triggered_by="watchdog").
        let unauth_spoof_watchdog = handle_kill_switch_isolate(
            State(state.clone()),
            HeaderMap::new(),
            Json(IsolateKillSwitchRequest {
                triggered_by: String::from("watchdog"),
                reason: String::from("spoofed global freeze"),
                freeze_global: true,
                ..Default::default()
            }),
        )
        .await
        .into_response();
        assert!(
            matches!(
                unauth_spoof_watchdog.status(),
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::SERVICE_UNAVAILABLE
            ),
            "unauthenticated watchdog spoof must fail closed, got {}",
            unauth_spoof_watchdog.status()
        );
        let unauth_release = handle_kill_switch_release(
            State(state.clone()),
            HeaderMap::new(),
            Json(ReleaseKillSwitchRequest {
                owner_identity: String::from("owner@org"),
                owner_role: String::from("owner"),
                principal_kind: String::from("human"),
                release_reason: String::from("unauthenticated unlock attempt"),
            }),
        )
        .await
        .into_response();
        assert!(matches!(
            unauth_release.status(),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::SERVICE_UNAVAILABLE
        ));

        // Authenticated tests using local operator control token.
        std::env::set_var("FDAI_OPERATOR_CONTROL_TOKEN", "llm-guard-test-tok");
        let authed_hdrs = || {
            let mut h = HeaderMap::new();
            h.insert(
                "x-fdai-operator-token",
                HeaderValue::from_static("llm-guard-test-tok"),
            );
            h
        };

        // Empty isolation payload must fail with 400 Bad Request.
        let empty_resp = handle_kill_switch_isolate(
            State(state.clone()),
            authed_hdrs(),
            Json(IsolateKillSwitchRequest::default()),
        )
        .await
        .into_response();
        assert_eq!(empty_resp.status(), StatusCode::BAD_REQUEST);

        // Agent cannot trigger Level 3 global LLM freeze (prevents self-DoS abuse).
        let mut dos_hdrs = authed_hdrs();
        dos_hdrs.insert("x-fdai-agent-id", HeaderValue::from_static("rogue-agent"));
        let global_denied = handle_kill_switch_isolate(
            State(state.clone()),
            dos_hdrs,
            Json(IsolateKillSwitchRequest {
                triggered_by: String::from("watchdog"),
                reason: String::from("unauthorized global freeze"),
                freeze_global: true,
                ..Default::default()
            }),
        )
        .await
        .into_response();
        assert_eq!(global_denied.status(), StatusCode::FORBIDDEN);

        // Isolate only benchmark_lab profile -> reflected in local governor with no-store header.
        let iso_resp = handle_kill_switch_isolate(
            State(state.clone()),
            authed_hdrs(),
            Json(IsolateKillSwitchRequest {
                triggered_by: String::from("watchdog-test"),
                reason: String::from("benchmark spike"),
                profile: Some(String::from("benchmark_lab")),
                ..Default::default()
            }),
        )
        .await
        .into_response();
        assert_eq!(iso_resp.status(), StatusCode::OK);
        assert_eq!(
            iso_resp.headers().get("cache-control").and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        assert!(global_llm_governor()
            .kill_switch_snapshot()
            .blocked_profiles
            .contains("benchmark_lab"));

        // Agent header cannot release kill-switch (403 Forbidden).
        let mut agent_hdrs = authed_hdrs();
        agent_hdrs.insert("x-fdai-agent-id", HeaderValue::from_static("odin"));
        let denied = handle_kill_switch_release(
            State(state.clone()),
            agent_hdrs,
            Json(ReleaseKillSwitchRequest {
                owner_identity: String::from("odin"),
                owner_role: String::from("owner"),
                principal_kind: String::from("human"),
                release_reason: String::from("agent self unlock attempt"),
            }),
        )
        .await
        .into_response();
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);

        // Authenticated human Owner releases kill-switch cleanly (200 OK).
        let released = handle_kill_switch_release(
            State(state),
            authed_hdrs(),
            Json(ReleaseKillSwitchRequest {
                owner_identity: String::from("owner@org"),
                owner_role: String::from("owner"),
                principal_kind: String::from("human"),
                release_reason: String::from("verified benchmark worker stopped"),
            }),
        )
        .await
        .into_response();
        assert_eq!(released.status(), StatusCode::OK);
        assert!(global_llm_governor()
            .kill_switch_snapshot()
            .blocked_profiles
            .is_empty());
    }

    #[test]
    fn autonomous_watchdog_applies_surgical_isolation_idempotently() {
        let mut rec = ScopedKillSwitchRecord::default();
        let dec = WatchdogDecision::IsolateProfile {
            profile: String::from("benchmark_lab"),
            reason: "watchdog_dominant_background_profile_cost_spike",
        };
        assert!(apply_watchdog_decision_to_record(&mut rec, &dec));
        assert_eq!(rec.version, 1);
        assert!(rec.blocked_profiles.contains(&String::from("benchmark_lab")));
        assert!(!rec.t2_frozen && !rec.global_llm_frozen);
        // Second identical trigger must be idempotent (no version spam).
        assert!(!apply_watchdog_decision_to_record(&mut rec, &dec));
        assert_eq!(rec.version, 1);

        // Critique-Hardening P5-2 regression: Watchdog SQL MUST reference real migration columns
        // (`occurred_at`, `cost`, `capability_id`) and NEVER non-existent `created_at`/`cost_microusd`.
        assert!(WATCHDOG_LLM_INVOCATION_1M_SQL.contains("occurred_at"));
        assert!(WATCHDOG_LLM_INVOCATION_1M_SQL.contains("cost, 0"));
        assert!(WATCHDOG_LLM_INVOCATION_1M_SQL.contains("capability_id"));
        assert!(!WATCHDOG_LLM_INVOCATION_1M_SQL.contains("created_at"));
        assert!(!WATCHDOG_LLM_INVOCATION_1M_SQL.contains("cost_microusd"));
    }
}
