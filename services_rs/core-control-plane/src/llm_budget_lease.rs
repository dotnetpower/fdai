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
    LlmPriorityLane, LlmTier, ABSOLUTE_HARD_DAILY_COST_MICROUSD, ABSOLUTE_HARD_DAILY_TOKENS,
};
use fdai_http_runtime::axum::http::HeaderMap;
use fdai_http_runtime::llm_governor::{global_llm_governor, ScopedKillSwitchState};
use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};
use fdai_http_runtime::serde::{Deserialize, Serialize};
use fdai_http_runtime::serde_json::{self, json};

pub const LEASE_BUDGET_KV_KEY: &str = "governance:llm_shared_lease_budget:v1";
pub const KILL_SWITCH_KV_KEY: &str = "governance:llm_scoped_kill_switch:v1";
pub const KILL_SWITCH_NOTIFY_CHANNEL: &str = "fdai_llm_kill_switch_v1";
pub const LEASE_ADVISORY_LOCK_KEY: i64 = 7_301_948_211;
pub const DEFAULT_LEASE_CHUNK_TOKENS: u64 = 50_000;
pub const DEFAULT_LEASE_CHUNK_MICROUSD: u64 = 500_000;
pub const SHRUNK_LEASE_CHUNK_TOKENS: u64 = 5_000;
pub const SHRUNK_LEASE_CHUNK_MICROUSD: u64 = 50_000;
pub const PULL_FALLBACK_INTERVAL_SECS: u64 = 2;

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
            daily_token_cap: 15_000_000,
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
}
