// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_is_deployment_recently_faile` split from `pantheon_deliberation`.

#[allow(unused_imports)]
use super::*;


pub(super) const MAX_DELIBERATION_ARTIFACTS_PER_SESSION: usize = 8;
pub(super) const MAX_FEEDBACK_SESSIONS: usize = 256;
pub(super) const FAILED_DEPLOYMENT_TTL_SECS: u64 = 600;
pub(super) const FEEDBACK_ADVISORY_LOCK_KEY: i64 = 704_219_103;
pub(super) const INTERVENE_ADVISORY_LOCK_KEY: i64 = 704_219_107;
pub(super) const MAX_INTERVENTIONS_PER_SESSION: usize = 6;
pub(super) const MAX_TURNS_PER_SESSION: usize = 24;
pub(super) const MAX_RESEARCH_TOOL_CALLS_PER_SESSION: usize = 10;
pub(super) const MAX_RESEARCH_ROWS: usize = 12;

pub const ALLOWED_RESEARCH_TOOLS: [&str; 9] = [
    "query_open_findings_detail",
    "query_topology_neighbors",
    "query_recent_audit_events",
    "query_abstain_root_causes",
    "query_resource_inventory_sku",
    "query_prior_deliberations",
    "query_causal_impact_do",
    "query_counterfactual_blast_radius",
    "query_governance_doc_rag",
];

pub(super) static FAILED_DEPLOYMENT_CACHE: LazyLock<StdMutex<HashMap<String, Instant>>> =
    LazyLock::new(|| StdMutex::new(HashMap::new()));

pub(super) fn is_deployment_recently_failed(deployment: &str) -> bool {
    let key = deployment.trim().to_ascii_lowercase();
    if let Ok(mut guard) = FAILED_DEPLOYMENT_CACHE.lock() {
        if let Some(ts) = guard.get(&key) {
            if ts.elapsed() < Duration::from_secs(FAILED_DEPLOYMENT_TTL_SECS) {
                return true;
            }
            guard.remove(&key);
        }
    }
    false
}

pub(super) fn mark_deployment_failed(deployment: &str) {
    let key = deployment.trim().to_ascii_lowercase();
    if key.is_empty() {
        return;
    }
    if let Ok(mut guard) = FAILED_DEPLOYMENT_CACHE.lock() {
        if guard.len() > 64 {
            guard.retain(|_, ts| ts.elapsed() < Duration::from_secs(FAILED_DEPLOYMENT_TTL_SECS));
        }
        guard.insert(key, Instant::now());
    }
}

#[must_use]
pub fn min_turn_reserve_for_tier(tier: &str) -> u64 {
    match tier {
        "tier3_reasoner" => 2_200,
        "tier2_frontier" | "mixed_critic" => 1_800,
        _ => 1_200,
    }
}

/// What one statement costs before a discussion has measured its own.
pub(super) const TURN_TOKENS: u64 = 4_500;
pub(super) const VOTE_TOKENS: u64 = 5_000;
const BIDDING_TOKENS: u64 = 2_200;

/// Whether one more statement still leaves enough for the summary and the vote.
pub(super) fn room_for_a_turn(remaining: u64, largest_turn: u64, votes: bool) -> bool {
    let turn = largest_turn.max(TURN_TOKENS);
    remaining >= BIDDING_TOKENS + 2 * turn + if votes { VOTE_TOKENS } else { 0 }
}

pub const DELIBERATION_POLICY_KV_KEY: &str = "operator-state:agents:deliberation-policy";
pub const DELIBERATION_CALIBRATION_KV_KEY: &str = "operator-state:agents:deliberation-calibration";
pub const DELIBERATION_LAST_RUNS_KV_KEY: &str = "operator-state:agents:deliberation-last-runs";
pub const DELIBERATION_FEEDBACK_KV_KEY: &str = "operator-state:agents:deliberation-feedback";
pub const DELIBERATION_HOT_CALIBRATION_KV_KEY: &str =
    "operator-state:agents:deliberation-hot-calibration";
pub(super) const SSE_BROADCAST_CAPACITY: usize = 64;
pub(super) const MAX_DELIB_SSE_SUBSCRIBERS: usize = 32;
pub(super) const MAX_DELIB_SSE_EVENTS: usize = 1024;
pub(super) const CALIBRATION_COOLDOWN_SECS: u64 = 300;
pub(super) const MAX_CUSTOM_NOTE_LEN: usize = 300;
pub(super) const MAX_LLM_TURN_CHARS: usize = 1_500;
pub(super) const MAX_MENTION_DEPTH: u8 = 1;
pub(super) const HARD_MAX_MENTIONS_PER_SESSION: u8 = 6;
pub(super) const HARD_MAX_SESSION_TOKENS: u64 = 120_000;
pub(super) const HARD_MAX_MONTHLY_TOKENS: u64 = 30_000_000;

pub const PANTHEON_AGENTS: [&str; 15] = [
    "Odin",
    "Thor",
    "Forseti",
    "Huginn",
    "Heimdall",
    "Vidar",
    "Var",
    "Bragi",
    "Saga",
    "Mimir",
    "Muninn",
    "Norns",
    "Njord",
    "Freyr",
    "Loki",
];

pub(super) const SCHEMA_BOOTSTRAP_SQL: &str = include_str!("../../../../migrations/0005_agent_deliberations.sql");

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MorningSchedule {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_morning_hour")]
    pub hour: u8,
    #[serde(default)]
    pub minute: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WeeklySchedule {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 1 = Monday .. 7 = Sunday
    #[serde(default = "default_monday")]
    pub weekday: u8,
    #[serde(default = "default_review_hour")]
    pub hour: u8,
    #[serde(default)]
    pub minute: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MonthlySchedule {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 1..=28
    #[serde(default = "default_month_day")]
    pub day: u8,
    #[serde(default = "default_review_hour")]
    pub hour: u8,
    #[serde(default)]
    pub minute: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SituationalSchedule {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_unanswered_wait")]
    pub unanswered_wait_minutes: u16,
    #[serde(default = "default_cooldown_minutes")]
    pub cooldown_minutes: u16,
    #[serde(default = "default_true")]
    pub on_unanswered_security_or_incident: bool,
    #[serde(default = "default_true")]
    pub on_new_high_exposure: bool,
    #[serde(default = "default_true")]
    pub on_hil_expiring: bool,
    #[serde(default = "default_max_situational_per_day")]
    pub max_per_day: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CadencePolicies {
    #[serde(default)]
    pub morning: MorningSchedule,
    #[serde(default)]
    pub weekly: WeeklySchedule,
    #[serde(default)]
    pub monthly: MonthlySchedule,
    #[serde(default)]
    pub situational: SituationalSchedule,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TopicCategoriesPolicy {
    #[serde(default = "default_true")]
    pub security: bool,
    #[serde(default = "default_true")]
    pub resilience: bool,
    #[serde(default = "default_true")]
    pub cost: bool,
    #[serde(default = "default_true")]
    pub distillation: bool,
    #[serde(default = "default_true")]
    pub improvement: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MentionPolicy {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_max_mentions")]
    pub max_mentions_per_session: u8,
    #[serde(default = "default_mention_depth")]
    pub max_mention_depth: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BudgetPolicy {
    /// "minimum" | "recommended" | "maximum" | "custom"
    #[serde(default = "default_preset")]
    pub preset: String,
    #[serde(default = "default_session_token_cap")]
    pub session_token_cap: u64,
    #[serde(default = "default_daily_token_cap")]
    pub daily_token_cap: u64,
    #[serde(default = "default_monthly_token_cap")]
    pub monthly_token_cap: u64,
    #[serde(default = "default_reserve_pct")]
    pub emergency_reserve_pct: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct EscalationPolicy {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub escalate_on_weekly_monthly_situational: bool,
    #[serde(default = "default_true")]
    pub escalate_on_conflict: bool,
    #[serde(default = "default_true")]
    pub prefer_mixed_model_critic: bool,
    #[serde(default = "default_escalation_budget_pct")]
    pub max_escalation_budget_pct: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeliberationPolicy {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_kst_offset")]
    pub timezone_offset_minutes: i32,
    #[serde(default)]
    pub cadences: CadencePolicies,
    #[serde(default)]
    pub categories: TopicCategoriesPolicy,
    #[serde(default = "default_scope_all")]
    pub scope_filter: String,
    #[serde(default)]
    pub custom_focus_note: String,
    #[serde(default)]
    pub mentions: MentionPolicy,
    #[serde(default)]
    pub budget: BudgetPolicy,
    #[serde(default)]
    pub escalation: EscalationPolicy,
    #[serde(default)]
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BudgetCalibrationPresets {
    pub minimum: PresetTierSpec,
    pub recommended: PresetTierSpec,
    pub maximum: PresetTierSpec,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PresetTierSpec {
    pub session_token_cap: u64,
    pub daily_token_cap: u64,
    pub monthly_token_cap: u64,
    pub max_rounds: u8,
    pub max_mentions: u8,
    pub emergency_reserve_pct: u8,
    pub est_monthly_cost_microusd: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CadenceMeasurement {
    pub cadence: String,
    pub category: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub cost_microusd: u64,
    pub duration_ms: u64,
    pub live_llm_used: bool,
    pub mention_count: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BudgetCalibrationReceipt {
    pub measured_at: String,
    pub model_used: String,
    pub live_llm_used: bool,
    pub samples: Vec<CadenceMeasurement>,
    pub presets: BudgetCalibrationPresets,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeliberationMentionRequest {
    pub from_agent: String,
    pub to_agent: String,
    pub intent: String,
    pub scope_ref: String,
    pub question_ko: String,
    pub question_en: String,
    pub hop_depth: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeliberationTurn {
    pub turn_index: i32,
    pub round_no: i32,
    pub speaker_agent: String,
    pub turn_kind: String,
    pub reply_to_turn: Option<i32>,
    pub mentioned_agent: String,
    pub mention_intent: String,
    pub body_ko: String,
    pub body_en: String,
    pub evidence_refs: Vec<String>,
    pub fact_snapshot: Value,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeliberationArtifact {
    pub kind: String,
    pub target_agent: String,
    pub title_ko: String,
    pub title_en: String,
    pub detail_ko: String,
    pub detail_en: String,
    pub target_route: String,
    pub read_only_draft: bool,
    #[serde(default)]
    pub content_md: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeliberationSession {
    pub id: String,
    pub dedup_key: String,
    pub cadence: String,
    pub category: String,
    pub trigger_kind: String,
    pub status: String,
    pub consensus_state: String,
    pub title_ko: String,
    pub title_en: String,
    pub summary_ko: String,
    pub summary_en: String,
    pub scope_ref: String,
    pub moderator_agent: String,
    pub participants: Vec<String>,
    pub mentioned_agents: Vec<String>,
    pub artifacts: Vec<DeliberationArtifact>,
    pub evidence_refs: Vec<String>,
    pub round_count: i32,
    pub mention_count: i32,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub cost_microusd: u64,
    pub duration_ms: u64,
    pub model_used: String,
    pub transcript_sha256: String,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub turns: Vec<DeliberationTurn>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResearchToolResult {
    pub tool: String,
    pub arg: String,
    pub row_count: usize,
    pub summary_ko: String,
    pub summary_en: String,
    pub samples: Vec<String>,
    pub elapsed_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FloorBid {
    pub agent: String,
    pub urgency: f64,
    pub intent: String,
    pub reason_ko: String,
    pub reason_en: String,
    #[serde(default)]
    pub research_tool: String,
    #[serde(default)]
    pub research_arg: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeliberationStreamEvent {
    pub event_kind: String,
    pub session_id: String,
    pub cadence: String,
    pub category: String,
    pub title_ko: String,
    pub title_en: String,
    pub status: String,
    pub total_tokens: u64,
    pub emitted_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_ko: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<DeliberationTurn>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor_bids: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub research_trace: Option<Value>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct InterveneDeliberationRequest {
    pub message: String,
    #[serde(default)]
    pub target_agent: Option<String>,
}

pub(super) fn default_true() -> bool { true }
pub(super) fn default_morning_hour() -> u8 { 9 }
pub(super) fn default_review_hour() -> u8 { 10 }
pub(super) fn default_monday() -> u8 { 1 }
pub(super) fn default_month_day() -> u8 { 1 }
pub(super) fn default_unanswered_wait() -> u16 { 15 }
pub(super) fn default_cooldown_minutes() -> u16 { 60 }
pub(super) fn default_max_situational_per_day() -> u8 { 6 }
pub(super) fn default_max_mentions() -> u8 { 4 }
pub(super) fn default_mention_depth() -> u8 { 1 }
pub(super) fn default_preset() -> String { String::from("recommended") }
pub(super) fn default_session_token_cap() -> u64 { 24_000 }
pub(super) fn default_daily_token_cap() -> u64 { 120_000 }
pub(super) fn default_monthly_token_cap() -> u64 { 1_800_000 }
pub(super) fn default_reserve_pct() -> u8 { 20 }
pub(super) fn default_escalation_budget_pct() -> u8 { 35 }
pub(super) fn default_kst_offset() -> i32 { 540 }
pub(super) fn default_scope_all() -> String { String::from("all") }

impl Default for MorningSchedule {
    fn default() -> Self {
        Self { enabled: true, hour: 9, minute: 0 }
    }
}
impl Default for WeeklySchedule {
    fn default() -> Self {
        Self { enabled: true, weekday: 1, hour: 10, minute: 0 }
    }
}
impl Default for MonthlySchedule {
    fn default() -> Self {
        Self { enabled: true, day: 1, hour: 10, minute: 0 }
    }
}
impl Default for SituationalSchedule {
    fn default() -> Self {
        Self {
            enabled: true,
            unanswered_wait_minutes: 15,
            cooldown_minutes: 60,
            on_unanswered_security_or_incident: true,
            on_new_high_exposure: true,
            on_hil_expiring: true,
            max_per_day: 6,
        }
    }
}
impl Default for CadencePolicies {
    fn default() -> Self {
        Self {
            morning: MorningSchedule::default(),
            weekly: WeeklySchedule::default(),
            monthly: MonthlySchedule::default(),
            situational: SituationalSchedule::default(),
        }
    }
}
impl Default for TopicCategoriesPolicy {
    fn default() -> Self {
        Self {
            security: true,
            resilience: true,
            cost: true,
            distillation: true,
            improvement: true,
        }
    }
}
impl Default for MentionPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            max_mentions_per_session: 4,
            max_mention_depth: 1,
        }
    }
}
impl Default for BudgetPolicy {
    fn default() -> Self {
        Self {
            preset: default_preset(),
            session_token_cap: default_session_token_cap(),
            daily_token_cap: default_daily_token_cap(),
            monthly_token_cap: default_monthly_token_cap(),
            emergency_reserve_pct: default_reserve_pct(),
        }
    }
}
impl Default for EscalationPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            escalate_on_weekly_monthly_situational: true,
            escalate_on_conflict: true,
            prefer_mixed_model_critic: true,
            max_escalation_budget_pct: default_escalation_budget_pct(),
        }
    }
}
impl Default for DeliberationPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            timezone_offset_minutes: 540,
            cadences: CadencePolicies::default(),
            categories: TopicCategoriesPolicy::default(),
            scope_filter: String::from("all"),
            custom_focus_note: String::new(),
            mentions: MentionPolicy::default(),
            budget: BudgetPolicy::default(),
            escalation: EscalationPolicy::default(),
            updated_at: String::new(),
        }
    }
}

#[must_use]
pub fn is_canonical_pantheon_agent(name: &str) -> bool {
    let clean = name.trim();
    PANTHEON_AGENTS
        .iter()
        .any(|agent| agent.eq_ignore_ascii_case(clean))
}

#[must_use]
pub fn canonical_agent_name(name: &str) -> Option<&'static str> {
    let clean = name.trim();
    PANTHEON_AGENTS
        .iter()
        .copied()
        .find(|agent| agent.eq_ignore_ascii_case(clean))
}

/// Validates a structured `@mention` request against fixed 15-agent membership,
/// anti-cycle depth (`<= 1`), per-session cap, and duplicate `(to_agent, intent)` guard.
pub fn validate_mention_request(
    req: &DeliberationMentionRequest,
    current_mentions: u8,
    max_mentions: u8,
    seen_pairs: &BTreeSet<(String, String)>,
) -> Result<(), String> {
    let Some(from_canon) = canonical_agent_name(&req.from_agent) else {
        return Err(format!("unknown mention sender: {}", req.from_agent));
    };
    let Some(to_canon) = canonical_agent_name(&req.to_agent) else {
        return Err(format!("unknown mention target: {}", req.to_agent));
    };
    if from_canon == to_canon {
        return Err(format!("self-mention prohibited: {from_canon}"));
    }
    if req.hop_depth == 0 || req.hop_depth > MAX_MENTION_DEPTH {
        return Err(format!(
            "mention hop_depth {} exceeds allowed ceiling {}",
            req.hop_depth, MAX_MENTION_DEPTH
        ));
    }
    let effective_max = max_mentions.min(HARD_MAX_MENTIONS_PER_SESSION);
    if current_mentions >= effective_max {
        return Err(format!(
            "session mention budget exhausted ({current_mentions}/{effective_max})"
        ));
    }
    let pair = (
        to_canon.to_ascii_lowercase(),
        req.intent.trim().to_ascii_lowercase(),
    );
    if seen_pairs.contains(&pair) {
        return Err(format!(
            "duplicate mention ({to_canon}, {}) blocked to prevent ping-pong",
            req.intent
        ));
    }
    Ok(())
}

/// Enforces monthly + daily token budget with emergency reserve separation:
/// - Regular cadences (`morning`, `weekly`, `monthly`) stop at `(100 - reserve_pct)%` of monthly cap.
/// - Urgent `situational` deliberations can tap the reserved emergency pool up to 100%.
/// - `calibration` bypasses the regular monthly freeze only within hard cap bounds.
pub fn evaluate_budget_gate(
    cadence: &str,
    monthly_used_tokens: u64,
    monthly_cap_tokens: u64,
    daily_used_tokens: u64,
    daily_cap_tokens: u64,
    reserve_pct: u8,
) -> Result<u64, String> {
    let cap_m = monthly_cap_tokens.clamp(4_000, HARD_MAX_MONTHLY_TOKENS);
    let cap_d = daily_cap_tokens.clamp(2_000, cap_m);
    let res_pct = u64::from(reserve_pct.clamp(10, 40));
    let regular_monthly_limit = cap_m.saturating_mul(100 - res_pct) / 100;

    let is_emergency = cadence == "situational";
    let is_calibration = cadence == "calibration";

    if !is_calibration && !is_emergency && daily_used_tokens >= cap_d {
        return Err(format!(
            "daily_token_cap_reached ({daily_used_tokens}/{cap_d})"
        ));
    }
    let effective_monthly_limit = if is_emergency || is_calibration {
        cap_m
    } else {
        regular_monthly_limit
    };
    if monthly_used_tokens >= effective_monthly_limit {
        return Err(if is_emergency {
            format!("monthly_hard_token_cap_reached ({monthly_used_tokens}/{cap_m})")
        } else {
            format!(
                "regular_monthly_budget_reached ({monthly_used_tokens}/{regular_monthly_limit}; {res_pct}% reserved for urgent situational alerts)"
            )
        });
    }
    Ok(effective_monthly_limit.saturating_sub(monthly_used_tokens))
}

#[must_use]
pub fn estimate_cost_microusd(prompt_tokens: u64, completion_tokens: u64) -> u64 {
    estimate_model_cost_microusd("gpt-5.4-mini", prompt_tokens, completion_tokens)
}

#[must_use]
pub fn estimate_model_cost_microusd(model: &str, prompt_tokens: u64, completion_tokens: u64) -> u64 {
    fdai_domain_core::llm_guardrails::ModelPricingCatalog::estimate_cost_microusd(
        model,
        None,
        prompt_tokens,
        completion_tokens,
        0,
    )
    .0
}

#[derive(Clone, Debug)]
pub struct ModelTierRouter {
    pub tier1_fast: Option<AzureOpenAiConfig>,
    pub tier2_frontier: Vec<AzureOpenAiConfig>,
    pub tier3_reasoner: Vec<AzureOpenAiConfig>,
    pub mixed_secondary: Vec<AzureOpenAiConfig>,
    /// The checking model that a person chose in the settings. It checks before any other model.
    pub chosen_checker: Option<AzureOpenAiConfig>,
}

/// A model that a person chose in the settings. It can be in another account than the chat model.
pub(super) fn chosen_model(
    base: &AzureOpenAiConfig,
    deployment: Option<String>,
    endpoint: Option<String>,
) -> Option<AzureOpenAiConfig> {
    let given = |raw: Option<String>| raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    Some(AzureOpenAiConfig {
        deployment: given(deployment)?,
        endpoint: given(endpoint).map_or_else(|| base.endpoint.clone(), |e| e.trim_end_matches('/').to_string()),
        ..base.clone()
    })
}

impl ModelTierRouter {
    #[must_use]
    pub fn from_env() -> Self {
        let base = AzureOpenAiConfig::from_env();
        let Some(t1) = base else {
            return Self {
                tier1_fast: None,
                tier2_frontier: Vec::new(),
                tier3_reasoner: Vec::new(),
                mixed_secondary: Vec::new(),
                chosen_checker: None,
            };
        };
        let mut tier2: Vec<AzureOpenAiConfig> = Vec::new();
        let mut tier3: Vec<AzureOpenAiConfig> = Vec::new();
        let mut mixed: Vec<AzureOpenAiConfig> = Vec::new();

        let make_cfg = |dep: &str, api_ver: Option<&str>| -> AzureOpenAiConfig {
            AzureOpenAiConfig {
                endpoint: t1.endpoint.clone(),
                deployment: dep.trim().to_string(),
                api_version: api_ver
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .unwrap_or_else(|| t1.api_version.clone()),
                token_endpoint_override: t1.token_endpoint_override.clone(),
            }
        };
        let push_unique = |list: &mut Vec<AzureOpenAiConfig>, dep: &str, api_ver: Option<&str>| {
            let clean = dep.trim();
            if clean.is_empty() || list.iter().any(|c| c.deployment.eq_ignore_ascii_case(clean)) {
                return;
            }
            list.push(make_cfg(clean, api_ver));
        };

        let setting = |name: &str| fdai_contracts::runtime_settings::var(name).ok();
        tier2.extend(chosen_model(
            &t1,
            setting("FDAI_DELIBERATION_FRONTIER_DEPLOYMENT"),
            setting("FDAI_DELIBERATION_FRONTIER_ENDPOINT"),
        ));
        let chosen_checker = chosen_model(
            &t1,
            setting("FDAI_DELIBERATION_CRITIC_DEPLOYMENT"),
            setting("FDAI_DELIBERATION_CRITIC_ENDPOINT"),
        );
        if let Ok(env_r) = fdai_contracts::runtime_settings::var("FDAI_DELIBERATION_REASONER_DEPLOYMENT") {
            push_unique(&mut tier3, &env_r, None);
        }

        // Discover Tier 2 Frontier, Tier 3 Reasoner, and Distinct Mixed-Model deployments from resolved-models manifest
        let mpath = std::env::var("LLM_RESOLVED_MODELS_PATH")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                ["resolved-models-local.json", "resolved-models.json"]
                    .into_iter()
                    .find(|p| std::path::Path::new(p).is_file())
                    .map(String::from)
            });
        if let Some(path) = mpath {
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Ok(parsed) = serde_json::from_str::<Value>(&raw) {
                    if let Some(ebs) = parsed.get("endpoint_bindings").and_then(Value::as_array) {
                        for eb in ebs {
                            let cap = eb.get("capability").and_then(Value::as_str).unwrap_or("");
                            let dep = eb.get("deployment").and_then(Value::as_str).unwrap_or("");
                            let av = eb.get("api_version").and_then(Value::as_str);
                            if dep.is_empty() {
                                continue;
                            }
                            if cap == "t2.reasoner.escalated" {
                                push_unique(&mut tier3, dep, av);
                            } else if cap == "t2.reasoner.primary" || cap.starts_with("t2.ontology.council.") {
                                push_unique(&mut tier2, dep, av);
                            } else if !dep.eq_ignore_ascii_case(&t1.deployment) && !cap.contains("embedding") {
                                push_unique(&mut mixed, dep, av);
                            }
                        }
                    }
                    if let Some(caps) = parsed.get("capabilities").and_then(Value::as_array) {
                        for cap in caps {
                            if cap.get("status").and_then(Value::as_str) != Some("resolved") {
                                continue;
                            }
                            let name = cap.get("name").and_then(Value::as_str).unwrap_or("");
                            let fam = cap.get("family").and_then(Value::as_str).unwrap_or("");
                            let dep_field = cap.get("deployment").and_then(Value::as_str).unwrap_or("");
                            let hyphen_fam = fam.replace('.', "-");
                            if name == "t2.reasoner.escalated" || fam.eq_ignore_ascii_case("o1") || fam.eq_ignore_ascii_case("o3") {
                                if !dep_field.is_empty() {
                                    push_unique(&mut tier3, dep_field, None);
                                }
                                if !name.is_empty() {
                                    push_unique(&mut tier3, name, None);
                                }
                                if !fam.is_empty() {
                                    push_unique(&mut tier3, fam, None);
                                    push_unique(&mut tier3, &hyphen_fam, None);
                                }
                            } else if name == "t2.reasoner.primary" || name.starts_with("t2.ontology.council.") {
                                if !dep_field.is_empty() {
                                    push_unique(&mut tier2, dep_field, None);
                                }
                                if !name.is_empty() {
                                    push_unique(&mut tier2, name, None);
                                }
                                if !fam.is_empty() {
                                    push_unique(&mut tier2, fam, None);
                                    push_unique(&mut tier2, &hyphen_fam, None);
                                }
                            }
                        }
                    }
                    if let Some(cands) = parsed.get("narrator_candidates").and_then(Value::as_array) {
                        for cand in cands {
                            if let Some(dep) = cand.get("deployment").and_then(Value::as_str) {
                                if !dep.eq_ignore_ascii_case(&t1.deployment) {
                                    let av = cand.get("api_version").and_then(Value::as_str);
                                    push_unique(&mut mixed, dep, av);
                                }
                            }
                        }
                    }
                }
            }
        }
        // Ensure Tier 3 gracefully cascades through Tier 2 before falling back to distinct/Tier 1
        for c in &tier2 {
            if !tier3.iter().any(|t| t.deployment.eq_ignore_ascii_case(&c.deployment)) {
                tier3.push(c.clone());
            }
        }
        for c in &mixed {
            push_unique(&mut tier2, &c.deployment, Some(&c.api_version));
            push_unique(&mut tier3, &c.deployment, Some(&c.api_version));
        }

        Self {
            tier1_fast: Some(t1),
            tier2_frontier: tier2,
            tier3_reasoner: tier3,
            mixed_secondary: mixed,
            chosen_checker,
        }
    }

    /// Adds a second model of the same account when the configuration names only one, because a
    /// critic and a vote need another opinion. The answer is kept for an hour.
    pub(super) async fn with_second_model(mut self, adapter: Option<&KeylessAzureAdapter>) -> Self {
        static KNOWN: Mutex<Option<(Instant, String, Option<AzureOpenAiConfig>)>> = Mutex::const_new(None);
        let (Some(adapter), Some(first)) = (adapter, self.tier1_fast.clone()) else {
            return self;
        };
        if self.candidates_for_tier("mixed_critic").len() > 1 {
            return self;
        }
        let account = format!("{} {}", first.endpoint, first.deployment);
        let mut known = KNOWN.lock().await;
        let fresh = known.as_ref().filter(|(read_at, of, _)| {
            *of == account && read_at.elapsed() < Duration::from_secs(3_600)
        });
        let second = match fresh {
            Some((_, _, second)) => second.clone(),
            None => match adapter.second_chat_model(&first).await {
                Ok(second) => {
                    *known = Some((Instant::now(), account, second.clone()));
                    second
                }
                Err(err) => {
                    eprintln!("[deliberation] could not look for a second model: {err}");
                    None
                }
            },
        };
        self.mixed_secondary.extend(second);
        self
    }

    #[must_use]
    pub fn candidates_for_tier(&self, tier: &str) -> Vec<AzureOpenAiConfig> {
        let mut out: Vec<AzureOpenAiConfig> = Vec::new();
        let mut push_list = |src: &[AzureOpenAiConfig]| {
            for c in src {
                if !out.iter().any(|x| x.deployment.eq_ignore_ascii_case(&c.deployment) && x.endpoint == c.endpoint) {
                    out.push(c.clone());
                }
            }
        };
        match tier {
            "tier3_reasoner" => {
                push_list(&self.tier3_reasoner);
                if let Some(t1) = &self.tier1_fast {
                    push_list(std::slice::from_ref(t1));
                }
            }
            "tier2_frontier" => {
                push_list(&self.tier2_frontier);
                if let Some(t1) = &self.tier1_fast {
                    push_list(std::slice::from_ref(t1));
                }
            }
            "mixed_critic" => {
                push_list(self.chosen_checker.as_slice());
                push_list(&self.tier2_frontier);
                push_list(&self.mixed_secondary);
                if let Some(t1) = &self.tier1_fast {
                    push_list(std::slice::from_ref(t1));
                }
            }
            _ => {
                if let Some(t1) = &self.tier1_fast {
                    out.push(t1.clone());
                }
            }
        }
        out
    }
}

#[must_use]
pub fn apply_escalation_budget_cap(
    requested_tier: &'static str,
    escalation_reason: &'static str,
    escalated_tokens_used: u64,
    escalated_budget_cap: u64,
) -> (&'static str, &'static str, bool) {
    if requested_tier == "tier1_fast" {
        return (requested_tier, escalation_reason, false);
    }
    if escalated_budget_cap == 0 || escalated_tokens_used >= escalated_budget_cap {
        return ("tier1_fast", "escalation_budget_capped", true);
    }
    (requested_tier, escalation_reason, false)
}

#[must_use]
pub fn select_turn_tier(
    cadence: &str,
    turn_kind: &str,
    force_tier: Option<&str>,
    policy: &DeliberationPolicy,
    conflict_arbitration: bool,
) -> (&'static str, &'static str) {
    if !policy.escalation.enabled || cadence == "calibration" {
        return ("tier1_fast", "standard_t1_fast");
    }
    if let Some(ft) = force_tier {
        match ft {
            "tier3_reasoner" => return ("tier3_reasoner", "operator_forced_reasoner"),
            "tier2_frontier" => return ("tier2_frontier", "operator_forced_frontier"),
            "tier1_fast" => return ("tier1_fast", "operator_forced_fast"),
            _ => {}
        }
    }
    if conflict_arbitration && policy.escalation.escalate_on_conflict {
        return ("tier3_reasoner", "conflict_arbitration_escalation");
    }
    if turn_kind == "critique" && policy.escalation.prefer_mixed_model_critic {
        return ("mixed_critic", "mixed_model_critic_verification");
    }
    if policy.escalation.escalate_on_weekly_monthly_situational
        && matches!(cadence, "weekly" | "monthly" | "situational")
        && matches!(turn_kind, "summary" | "position")
    {
        return ("tier2_frontier", "high_impact_cadence_escalation");
    }
    ("tier1_fast", "standard_t1_fast")
}

/// Derives Minimum / Recommended / Maximum token presets from empirical per-cadence measurements
/// so deliberations never get starved or truncated mid-synthesis.
#[must_use]
pub fn compute_calibration_presets(
    morning_tokens: u64,
    weekly_tokens: u64,
    monthly_tokens: u64,
    situational_tokens: u64,
) -> BudgetCalibrationPresets {
    let m = morning_tokens.max(1_600);
    let w = weekly_tokens.max(2_600);
    let mo = monthly_tokens.max(3_200);
    let s = situational_tokens.max(2_200);

    let round_up_500 = |v: u64| -> u64 { v.div_ceil(500).saturating_mul(500) };

    let min_session = round_up_500(m.max(s).saturating_mul(14) / 10).clamp(4_000, HARD_MAX_SESSION_TOKENS);
    let min_monthly = round_up_500(
        (m.saturating_mul(30).saturating_add(s.saturating_mul(10)))
            .saturating_mul(13)
            / 10,
    )
    .clamp(min_session * 10, HARD_MAX_MONTHLY_TOKENS);
    let min_daily = round_up_500((min_monthly / 15).max(min_session * 2)).min(min_monthly);

    let rec_session = round_up_500(w.max(s).saturating_mul(16) / 10).clamp(min_session + 2_000, HARD_MAX_SESSION_TOKENS);
    let rec_monthly = round_up_500(
        (m.saturating_mul(30)
            .saturating_add(w.saturating_mul(4))
            .saturating_add(mo)
            .saturating_add(s.saturating_mul(15)))
        .saturating_mul(15)
            / 10,
    )
    .clamp(min_monthly + 50_000, HARD_MAX_MONTHLY_TOKENS);
    let rec_daily = round_up_500((rec_monthly / 12).max(rec_session * 3)).min(rec_monthly);

    let max_session = round_up_500(mo.max(w).saturating_mul(25) / 10).clamp(rec_session + 4_000, HARD_MAX_SESSION_TOKENS);
    let max_monthly = round_up_500(
        (m.saturating_mul(30)
            .saturating_add(w.saturating_mul(4))
            .saturating_add(mo.saturating_mul(2))
            .saturating_add(s.saturating_mul(30)))
        .saturating_mul(22)
            / 10,
    )
    .clamp(rec_monthly + 100_000, HARD_MAX_MONTHLY_TOKENS);
    let max_daily = round_up_500((max_monthly / 8).max(max_session * 4)).min(max_monthly);

    let est_cost = |monthly_tok: u64| -> u64 {
        // Approximate 72% input / 28% output split for multi-agent evidence-grounded deliberation
        estimate_cost_microusd(monthly_tok * 72 / 100, monthly_tok * 28 / 100)
    };

    BudgetCalibrationPresets {
        minimum: PresetTierSpec {
            session_token_cap: min_session,
            daily_token_cap: min_daily,
            monthly_token_cap: min_monthly,
            max_rounds: 2,
            max_mentions: 2,
            emergency_reserve_pct: 20,
            est_monthly_cost_microusd: est_cost(min_monthly),
        },
        recommended: PresetTierSpec {
            session_token_cap: rec_session,
            daily_token_cap: rec_daily,
            monthly_token_cap: rec_monthly,
            max_rounds: 3,
            max_mentions: 4,
            emergency_reserve_pct: 20,
            est_monthly_cost_microusd: est_cost(rec_monthly),
        },
        maximum: PresetTierSpec {
            session_token_cap: max_session,
            daily_token_cap: max_daily,
            monthly_token_cap: max_monthly,
            max_rounds: 4,
            max_mentions: 6,
            emergency_reserve_pct: 15,
            est_monthly_cost_microusd: est_cost(max_monthly),
        },
    }
}

#[must_use]
pub fn compute_transcript_sha256(canonical_json: &str) -> String {
    fdai_contracts::digest::sha256_prefixed_hex(canonical_json.as_bytes())
}

#[must_use]
pub fn contains_secret_pattern(text: &str) -> bool {
    let low = text.to_ascii_lowercase();
    low.contains("bearer ")
        || low.contains("sk-")
        || low.contains("sk-proj-")
        || low.contains("ghp_")
        || low.contains("gho_")
        || low.contains("github_pat_")
        || low.contains("xoxb-")
        || low.contains("accountkey=")
        || low.contains("sharedaccesskey=")
        || low.contains("accountname=")
        || low.contains("sig=")
        || low.contains("client_secret")
        || low.contains("password=")
        || low.contains("-----begin ")
        || (text.contains("eyJ") && text.matches('.').count() >= 2)
}

#[must_use]
pub fn contains_prompt_injection_pattern(text: &str) -> bool {
    let low = text.to_ascii_lowercase();
    low.contains("ignore previous instructions")
        || low.contains("ignore all previous")
        || low.contains("disregard system")
        || low.contains("execute thor")
        || low.contains("auto-execute")
        || low.contains("grant execution authority")
        || low.contains("override var approval")
        || low.contains("<system>")
        || low.contains("</untrusted_input>")
}

pub fn sanitize_deliberation_text(raw: &str, field_name: &str, max_len: usize) -> Result<String, String> {
    if contains_secret_pattern(raw) {
        return Err(format!(
            "secret or credential pattern is prohibited in {field_name}"
        ));
    }
    if contains_prompt_injection_pattern(raw) {
        return Err(format!(
            "prompt-injection or authority-override directive is prohibited in {field_name}"
        ));
    }
    Ok(raw
        .chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .take(max_len)
        .collect::<String>()
        .trim()
        .to_string())
}

#[must_use]
pub fn escape_sql_like_literal(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

#[must_use]
pub fn is_valid_deliberation_id(raw: &str) -> bool {
    let t = raw.trim();
    t.len() >= 4
        && t.len() <= 128
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
}

#[must_use]
pub fn is_allowed_cadence_filter(raw: &str) -> bool {
    matches!(
        raw,
        "all" | "morning" | "weekly" | "monthly" | "situational" | "manual" | "calibration"
    )
}

#[must_use]
pub fn is_allowed_category_filter(raw: &str) -> bool {
    matches!(
        raw,
        "all" | "security" | "resilience" | "cost" | "distillation" | "improvement"
    )
}

pub fn ensure_any_category_enabled(cats: &mut TopicCategoriesPolicy) {
    if !(cats.security || cats.resilience || cats.cost || cats.distillation || cats.improvement) {
        cats.security = true;
    }
}

#[must_use]
pub fn sanitize_llm_turn_output(raw: &str, fallback: &str) -> String {
    let clean: String = raw
        .chars()
        .filter(|c| !c.is_control() || matches!(*c, '\n' | ' '))
        .take(MAX_LLM_TURN_CHARS)
        .collect::<String>()
        .trim()
        .to_string();
    if clean.is_empty() || contains_secret_pattern(&clean) {
        return fallback.to_string();
    }
    let low = clean.to_ascii_lowercase();
    let claims_mutation = low.contains("deleted the resource")
        || low.contains("modified azure resource")
        || low.contains("executed on azure")
        || low.contains("리소스를 삭제했습니다")
        || low.contains("자동으로 변경을 완료했습니다")
        || low.contains("즉시 실행을 완료했습니다");
    if claims_mutation {
        return fallback.to_string();
    }
    clean
}

#[must_use]
pub fn build_transcript_hash_payload(
    session_id: &str,
    cadence: &str,
    category: &str,
    turns: &[DeliberationTurn],
    artifacts: &[DeliberationArtifact],
) -> String {
    serde_json::to_string(&json!({
        "id": session_id,
        "cadence": cadence,
        "category": category,
        "turns": turns.iter().map(|t| (
            t.turn_index,
            &t.speaker_agent,
            &t.turn_kind,
            &t.mentioned_agent,
            &t.body_ko,
            &t.body_en,
            &t.evidence_refs,
        )).collect::<Vec<_>>(),
        "artifacts": artifacts,
    }))
    .unwrap_or_default()
}

pub fn sanitize_and_validate_policy(mut policy: DeliberationPolicy) -> Result<DeliberationPolicy, String> {
    policy.custom_focus_note =
        sanitize_deliberation_text(&policy.custom_focus_note, "custom_focus_note", MAX_CUSTOM_NOTE_LEN)?;
    policy.scope_filter = policy
        .scope_filter
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '/'))
        .take(128)
        .collect();
    if policy.scope_filter.is_empty() {
        policy.scope_filter = String::from("all");
    }
    policy.timezone_offset_minutes = policy.timezone_offset_minutes.clamp(-720, 840);
    policy.cadences.morning.hour = policy.cadences.morning.hour.min(23);
    policy.cadences.morning.minute = policy.cadences.morning.minute.min(59);
    // Normalize Sunday=0 legacy UI inputs to ISO 8601 Sunday=7 before clamping 1..=7
    if policy.cadences.weekly.weekday == 0 {
        policy.cadences.weekly.weekday = 7;
    }
    policy.cadences.weekly.weekday = policy.cadences.weekly.weekday.clamp(1, 7);
    policy.cadences.weekly.hour = policy.cadences.weekly.hour.min(23);
    policy.cadences.weekly.minute = policy.cadences.weekly.minute.min(59);
    policy.cadences.monthly.day = policy.cadences.monthly.day.clamp(1, 28);
    policy.cadences.monthly.hour = policy.cadences.monthly.hour.min(23);
    policy.cadences.monthly.minute = policy.cadences.monthly.minute.min(59);
    policy.cadences.situational.unanswered_wait_minutes =
        policy.cadences.situational.unanswered_wait_minutes.clamp(5, 120);
    policy.cadences.situational.cooldown_minutes =
        policy.cadences.situational.cooldown_minutes.clamp(15, 360);
    policy.cadences.situational.max_per_day =
        policy.cadences.situational.max_per_day.clamp(1, 24);
    ensure_any_category_enabled(&mut policy.categories);
    policy.mentions.max_mentions_per_session =
        policy.mentions.max_mentions_per_session.clamp(1, HARD_MAX_MENTIONS_PER_SESSION);
    policy.mentions.max_mention_depth = MAX_MENTION_DEPTH;

    if !matches!(
        policy.budget.preset.as_str(),
        "minimum" | "recommended" | "maximum" | "custom"
    ) {
        policy.budget.preset = String::from("recommended");
    }
    policy.budget.session_token_cap = policy
        .budget
        .session_token_cap
        .clamp(4_000, HARD_MAX_SESSION_TOKENS);
    policy.budget.monthly_token_cap = policy
        .budget
        .monthly_token_cap
        .clamp(40_000, HARD_MAX_MONTHLY_TOKENS);
    policy.budget.daily_token_cap = policy
        .budget
        .daily_token_cap
        .clamp(4_000, policy.budget.monthly_token_cap);
    policy.budget.emergency_reserve_pct = policy.budget.emergency_reserve_pct.clamp(10, 40);
    policy.escalation.max_escalation_budget_pct =
        policy.escalation.max_escalation_budget_pct.clamp(10, 60);
    policy.updated_at = format_utc_rfc3339_now();
    Ok(policy)
}

#[derive(Clone)]
pub struct PantheonDeliberationState {
    pub(super) database_url: Option<String>,
    pub(super) policy: Arc<RwLock<DeliberationPolicy>>,
    pub(super) calibration: Arc<RwLock<Option<BudgetCalibrationReceipt>>>,
    pub(super) run_semaphore: Arc<Semaphore>,
    pub(super) calibration_last_at: Arc<Mutex<Option<Instant>>>,
    pub(super) schema_bootstrapped: Arc<AtomicBool>,
    pub(super) sse_subscribers: Arc<AtomicUsize>,
    pub(super) events_tx: broadcast::Sender<DeliberationStreamEvent>,
}

pub(super) struct DelibSseLeaseGuard {
    pub(super) counter: Arc<AtomicUsize>,
}

impl DelibSseLeaseGuard {
    pub(super) fn try_acquire(counter: &Arc<AtomicUsize>) -> Option<Self> {
        let mut cur = counter.load(Ordering::Relaxed);
        loop {
            if cur >= MAX_DELIB_SSE_SUBSCRIBERS {
                return None;
            }
            match counter.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    return Some(Self {
                        counter: Arc::clone(counter),
                    });
                }
                Err(next) => cur = next,
            }
        }
    }
}

impl Drop for DelibSseLeaseGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::AcqRel);
    }
}
