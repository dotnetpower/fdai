// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_rundeliberationrequest` split from `pantheon_deliberation`.

#[allow(unused_imports)]
use super::*;


/// Highest number of deliberations that the runtime policy screen allows at the same time.
const MAX_CONCURRENT_RUNS: usize = 4;

/// Time limit of one agent turn, if an operator saved one in the runtime policy screen.
pub(super) fn saved_turn_budget_secs() -> Option<u64> {
    runtime_policy_number("/changes/turn_budget_sec").filter(|secs| (10..=300).contains(secs))
}

fn runtime_policy_number(pointer: &str) -> Option<u64> {
    use fdai_contracts::runtime_settings::{menu_value, MENU_RUNTIME_KEY};
    menu_value(MENU_RUNTIME_KEY, pointer)?.as_u64()
}

/// Takes a run slot unless `limit` runs are active. Two starts at the same moment can both be
/// refused, but they can never exceed the limit.
fn try_take_slot(
    slots: &Arc<Semaphore>,
    limit: usize,
) -> Option<tokio::sync::OwnedSemaphorePermit> {
    let permit = slots.clone().try_acquire_owned().ok()?;
    (MAX_CONCURRENT_RUNS - slots.available_permits() <= limit).then_some(permit)
}

#[cfg(test)]
mod run_slot_tests {
    use super::*;

    #[test]
    fn the_saved_limit_bounds_concurrent_runs() {
        let slots = Arc::new(Semaphore::new(MAX_CONCURRENT_RUNS));
        let first = try_take_slot(&slots, 1).expect("first run");
        assert!(try_take_slot(&slots, 1).is_none());
        let second = try_take_slot(&slots, 2).expect("a higher limit allows a second run");
        drop((first, second));
        assert_eq!(slots.available_permits(), MAX_CONCURRENT_RUNS);
    }
}

impl PantheonDeliberationState {
    /// Starts a run if the runtime policy allows another one. One run at a time is the default.
    pub(super) fn try_start_run(&self) -> Option<tokio::sync::OwnedSemaphorePermit> {
        let limit = runtime_policy_number("/changes/batch_concurrency")
            .and_then(|runs| usize::try_from(runs).ok())
            .unwrap_or(1)
            .clamp(1, MAX_CONCURRENT_RUNS);
        try_take_slot(&self.run_semaphore, limit)
    }

    #[must_use]
    pub fn from_env() -> Self {
        let database_url = std::env::var("FDAI_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("FDAI_STATE_STORE_DSN").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let (events_tx, _) = broadcast::channel(SSE_BROADCAST_CAPACITY);
        Self {
            database_url,
            policy: Arc::new(RwLock::new(DeliberationPolicy::default())),
            calibration: Arc::new(RwLock::new(None)),
            run_semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_RUNS)),
            calibration_last_at: Arc::new(Mutex::new(None)),
            schema_bootstrapped: Arc::new(AtomicBool::new(false)),
            sse_subscribers: Arc::new(AtomicUsize::new(0)),
            events_tx,
        }
    }

    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<DeliberationStreamEvent> {
        self.events_tx.subscribe()
    }

    pub(super) async fn connect_db(&self) -> Result<PgWireClient, String> {
        let dsn = self
            .database_url
            .as_deref()
            .ok_or_else(|| String::from("FDAI_DATABASE_URL is not configured"))?;
        let cfg = PgConnectionConfig::from_dsn(dsn)?;
        let mut client = PgWireClient::connect(&cfg).await?;
        if !self.schema_bootstrapped.load(Ordering::Acquire)
            && client.simple_query(SCHEMA_BOOTSTRAP_SQL).await.is_ok()
        {
            self.schema_bootstrapped.store(true, Ordering::Release);
        }
        Ok(client)
    }

    pub async fn load_policy(&self) -> DeliberationPolicy {
        if let Ok(mut client) = self.connect_db().await {
            let key_lit = pg_quote_literal(DELIBERATION_POLICY_KV_KEY);
            if let Ok(res) = client
                .simple_query(&format!(
                    "SELECT value::text FROM state_kv WHERE key = {key_lit} LIMIT 1"
                ))
                .await
            {
                if let Some(raw) = res
                    .rows
                    .first()
                    .and_then(|r| r.first())
                    .and_then(|v| v.as_deref())
                {
                    if let Ok(parsed) = serde_json::from_str::<DeliberationPolicy>(raw) {
                        *self.policy.write().await = parsed.clone();
                        let _ = client.terminate().await;
                        return parsed;
                    }
                }
            }
            let _ = client.terminate().await;
        }
        self.policy.read().await.clone()
    }

    pub async fn save_policy(&self, policy: DeliberationPolicy) -> Result<DeliberationPolicy, String> {
        let clean = sanitize_and_validate_policy(policy)?;
        *self.policy.write().await = clean.clone();
        if let Ok(mut client) = self.connect_db().await {
            let key_lit = pg_quote_literal(DELIBERATION_POLICY_KV_KEY);
            let val_json = serde_json::to_string(&clean).unwrap_or_else(|_| String::from("{}"));
            let val_lit = pg_quote_literal(&val_json);
            client
                .simple_query(&format!(
                    "INSERT INTO state_kv (key, value, updated_at) VALUES ({key_lit}, {val_lit}::jsonb, NOW()) \
                     ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
                ))
                .await?;
            let _ = record_saga_audit_entry(
                &mut client,
                "deliberation-policy",
                "settings.deliberation_policy.patch",
                "enforce",
                json!({
                    "preset": clean.budget.preset,
                    "monthly_token_cap": clean.budget.monthly_token_cap,
                    "enabled": clean.enabled,
                    "emergency_reserve_pct": clean.budget.emergency_reserve_pct
                }),
            )
            .await;
            let _ = client.terminate().await;
        }
        Ok(clean)
    }

    pub async fn load_calibration(&self) -> Option<BudgetCalibrationReceipt> {
        if let Ok(mut client) = self.connect_db().await {
            let key_lit = pg_quote_literal(DELIBERATION_CALIBRATION_KV_KEY);
            if let Ok(res) = client
                .simple_query(&format!(
                    "SELECT value::text FROM state_kv WHERE key = {key_lit} LIMIT 1"
                ))
                .await
            {
                if let Some(raw) = res
                    .rows
                    .first()
                    .and_then(|r| r.first())
                    .and_then(|v| v.as_deref())
                {
                    if let Ok(parsed) = serde_json::from_str::<BudgetCalibrationReceipt>(raw) {
                        *self.calibration.write().await = Some(parsed.clone());
                        let _ = client.terminate().await;
                        return Some(parsed);
                    }
                }
            }
            let _ = client.terminate().await;
        }
        self.calibration.read().await.clone()
    }

    pub fn spawn_background_loop(&self) {
        if self.database_url.is_none() {
            return;
        }
        let state = self.clone();
        crate::keep_running::keep_running("deliberation", move || {
            let state = state.clone();
            async move {
            // Startup grace delay so hot-path observers complete initial sync first.
            tokio::time::sleep(Duration::from_secs(20)).await;
            loop {
                state.tick_scheduler().await;
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
        }
        });
    }

    pub(super) async fn tick_scheduler(&self) {
        let policy = self.load_policy().await;
        if !policy.enabled {
            return;
        }
        let Ok(mut client) = self.connect_db().await else {
            return;
        };

        // Hot-path non-interference: measure DB latency before scheduling any off-path work.
        let t0 = Instant::now();
        let ping_ok = client.simple_query("SELECT 1").await.is_ok();
        let db_ms = t0.elapsed().as_millis();
        if !ping_ok || db_ms > 500 {
            let _ = client.terminate().await;
            return;
        }

        let (local_year, local_month, local_day, local_weekday, local_hour, local_min) =
            current_local_parts(policy.timezone_offset_minutes);

        // 1. Check situational trigger first (unanswered alert / high exposure)
        if policy.cadences.situational.enabled {
            if let Some((trigger_kind, dedup_key, category)) =
                detect_situational_trigger(&mut client, &policy).await
            {
                let _ = client.terminate().await;
                let _ = self
                    .run_deliberation(RunDeliberationRequest {
                        cadence: Some(String::from("situational")),
                        category: Some(category),
                        trigger_kind: Some(trigger_kind),
                        dedup_key: Some(dedup_key),
                        ..Default::default()
                    })
                    .await;
                return;
            }
        }

        // 2. Check scheduled cadences (morning / weekly / monthly) using minute-of-day comparison + dedup
        let now_total_min = u16::from(local_hour) * 60 + u16::from(local_min);
        let mut due: Option<(&'static str, String)> = None;
        if policy.cadences.morning.enabled
            && now_total_min
                >= u16::from(policy.cadences.morning.hour) * 60
                    + u16::from(policy.cadences.morning.minute)
        {
            let key = format!("morning:{local_year:04}-{local_month:02}-{local_day:02}");
            if !session_dedup_exists(&mut client, &key, 18 * 60).await {
                due = Some(("morning", key));
            }
        }
        if due.is_none()
            && policy.cadences.weekly.enabled
            && local_weekday == policy.cadences.weekly.weekday
            && now_total_min
                >= u16::from(policy.cadences.weekly.hour) * 60
                    + u16::from(policy.cadences.weekly.minute)
        {
            let key = format!("weekly:{local_year:04}-{local_month:02}-{local_day:02}");
            if !session_dedup_exists(&mut client, &key, 6 * 24 * 60).await {
                due = Some(("weekly", key));
            }
        }
        if due.is_none()
            && policy.cadences.monthly.enabled
            && local_day == policy.cadences.monthly.day
            && now_total_min
                >= u16::from(policy.cadences.monthly.hour) * 60
                    + u16::from(policy.cadences.monthly.minute)
        {
            let key = format!("monthly:{local_year:04}-{local_month:02}");
            if !session_dedup_exists(&mut client, &key, 25 * 24 * 60).await {
                due = Some(("monthly", key));
            }
        }
        let _ = client.terminate().await;

        if let Some((cadence, dedup_key)) = due {
            let _ = self
                .run_deliberation(RunDeliberationRequest {
                    cadence: Some(String::from(cadence)),
                    category: None,
                    trigger_kind: Some(String::from("scheduled")),
                    dedup_key: Some(dedup_key),
                    ..Default::default()
                })
                .await;
        }
    }

    pub async fn run_deliberation(
        &self,
        req: RunDeliberationRequest,
    ) -> Result<DeliberationSession, String> {
        let Some(_permit) = self.try_start_run() else {
            return Err(String::from("another deliberation session is already running"));
        };
        let started = Instant::now();
        let policy = self.load_policy().await;
        let cadence = req
            .cadence
            .as_deref()
            .map(str::trim)
            .filter(|s| {
                matches!(
                    *s,
                    "morning" | "weekly" | "monthly" | "situational" | "manual" | "calibration"
                )
            })
            .unwrap_or("manual")
            .to_string();
        let trigger_kind = req
            .trigger_kind
            .as_deref()
            .map(str::trim)
            .filter(|s| {
                matches!(
                    *s,
                    "scheduled"
                        | "situational_unanswered_alert"
                        | "situational_exposure"
                        | "situational_hil_expiring"
                        | "manual"
                        | "calibration"
                )
            })
            .unwrap_or(if cadence == "calibration" {
                "calibration"
            } else {
                "manual"
            })
            .to_string();

        let clean_custom_topic = match req.custom_topic.as_deref() {
            Some(raw) if !raw.trim().is_empty() => {
                Some(sanitize_deliberation_text(raw, "custom_topic", 160)?)
            }
            _ => None,
        };

        let mut client = self.connect_db().await?;
        let (monthly_used, daily_used) =
            query_token_usage_local(&mut client, policy.timezone_offset_minutes).await;
        let remaining_budget = evaluate_budget_gate(
            &cadence,
            monthly_used,
            policy.budget.monthly_token_cap,
            daily_used,
            policy.budget.daily_token_cap,
            policy.budget.emergency_reserve_pct,
        )?;
        let effective_session_cap = policy.budget.session_token_cap.min(remaining_budget);

        let mut signals = gather_subscription_signals(&mut client, &policy.scope_filter).await;
        let question = match req.dedup_key.as_deref() {
            Some(key) => part6_unsolved_signals::question(&mut client, key).await,
            None => None,
        };
        let (category, topic) = match &question {
            Some(question) => {
                part6_unsolved_signals::only_this(question, &mut signals);
                let category = part6_unsolved_signals::category(question);
                (String::from(category), part6_unsolved_signals::topic(question))
            }
            None => {
                let category = select_category(req.category.as_deref(), &cadence, &policy, &signals);
                let topic = build_topic_plan(
                    &cadence,
                    &category,
                    &trigger_kind,
                    clean_custom_topic.as_deref(),
                    &policy.custom_focus_note,
                    &signals,
                );
                (category, topic)
            }
        };
        let now_ms = current_unix_ms();
        let session_id = format!("delib-{cadence}-{now_ms}");
        let dedup_key = req
            .dedup_key
            .unwrap_or_else(|| format!("{cadence}:{category}:{}", now_ms / 60_000));
        let created_at = format_utc_rfc3339_now();

        let tier_router = ModelTierRouter::from_env();
        let az_adapter = tier_router
            .tier1_fast
            .as_ref()
            .and_then(|_| KeylessAzureAdapter::try_new(None).ok());
        let tier_router = tier_router.with_second_model(az_adapter.as_ref()).await;
        let force_tier = match req.force_tier.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            None | Some("auto") => None,
            Some("tier1_fast") => Some("tier1_fast"),
            Some("tier2_frontier") => Some("tier2_frontier"),
            Some("tier3_reasoner") => Some("tier3_reasoner"),
            Some(_) => return Err(String::from("invalid_force_tier")),
        };
        let validated_parent_session_id = match req
            .parent_session_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            None => None,
            Some(pid) if is_valid_deliberation_id(pid) && pid != session_id => {
                Some(pid.to_string())
            }
            Some(_) => return Err(String::from("invalid_parent_session_id")),
        };
        let escalated_budget_cap = effective_session_cap
            .saturating_mul(u64::from(policy.escalation.max_escalation_budget_pct.clamp(10, 60)))
            / 100;
        let mut escalated_tokens_used: u64 = 0;
        let mut escalated_budget_cap_hits: u64 = 0;

        let mut turns: Vec<DeliberationTurn> = Vec::new();
        let mut seen_mentions: BTreeSet<(String, String)> = BTreeSet::new();
        let mut mentioned_agents: Vec<String> = Vec::new();
        let mut participants: Vec<String> = vec![String::from("Odin")];
        let mut models_used_set: BTreeSet<String> = BTreeSet::new();
        let mut total_prompt_tok: u64 = 0;
        let mut total_comp_tok: u64 = 0;
        let mut total_cost_microusd: u64 = 0;
        let mut model_used = String::from("t0-deterministic-grounded");
        let mut turn_idx: i32 = 0;
        let mut artifacts: Vec<DeliberationArtifact> = Vec::new();
        let mut has_conflict_stance = false;
        let mut abstain_turns: usize = 0;
        let mut llm_turns_count: usize = 0;
        let mut mention_count: u8 = 0;
        let mut research_calls_used: usize = 0;
        let mut bidding_rounds_run: usize = 0;
        let mut bidding_tokens: u64 = 0;
        let mut hot_downgrades_count: usize = 0;
        let mut speak_counts: HashMap<String, u8> = HashMap::new();
        let mut last_conflict_turn_idx: i32 = 0;
        let (hot_brier_ema, _) = load_hot_calibration_summary(&mut client).await;
        let repeated_unimproved =
            query_repeated_unimproved_sessions(&mut client, &category, &policy.scope_filter).await;
        let paradigm_shift_directive = repeated_unimproved >= 3;

        let push_bounded_artifact = |list: &mut Vec<DeliberationArtifact>, cand: DeliberationArtifact| {
            if list.len() >= MAX_DELIBERATION_ARTIFACTS_PER_SESSION {
                return;
            }
            if list
                .iter()
                .any(|existing| existing.title_ko.eq_ignore_ascii_case(&cand.title_ko))
            {
                return;
            }
            list.push(cand);
        };

        let emit_live = |event_kind: &str,
                         phase: &str,
                         agent: Option<&str>,
                         detail_ko: Option<String>,
                         detail_en: Option<String>,
                         turn: Option<DeliberationTurn>,
                         floor_bids: Option<Value>,
                         research_trace: Option<Value>,
                         toks: u64| {
            let _ = self.events_tx.send(DeliberationStreamEvent {
                event_kind: String::from(event_kind),
                session_id: session_id.clone(),
                cadence: cadence.clone(),
                category: category.clone(),
                title_ko: topic.title_ko.clone(),
                title_en: topic.title_en.clone(),
                status: String::from("running"),
                total_tokens: toks,
                emitted_at: format_utc_rfc3339_now(),
                phase: Some(String::from(phase)),
                agent: agent.map(String::from),
                detail_ko,
                detail_en,
                turn,
                floor_bids,
                research_trace,
            });
        };

        emit_live(
            "deliberation_started",
            "opening",
            Some("Odin"),
            Some(format!("자율 리서치 그룹챗 개회: {}", topic.title_ko)),
            Some(format!("Autonomous research roundtable opened: {}", topic.title_en)),
            None,
            None,
            None,
            0,
        );

        // Turn 0: Odin Opening (deterministic grounding + prior memory delta note, 0 LLM tokens)
        let opening_turn = DeliberationTurn {
            turn_index: turn_idx,
            round_no: 1,
            speaker_agent: String::from("Odin"),
            turn_kind: String::from("opening"),
            reply_to_turn: None,
            mentioned_agent: String::new(),
            mention_intent: String::new(),
            body_ko: topic.opening_ko.clone(),
            body_en: topic.opening_en.clone(),
            evidence_refs: topic.evidence_refs.clone(),
            fact_snapshot: json!({
                "deliberation_mode": "autonomous_research_groupchat_v3",
                "summary": signals.summary_json
            }),
            prompt_tokens: 0,
            completion_tokens: 0,
            created_at: format_utc_rfc3339_now(),
        };
        turns.push(opening_turn.clone());
        emit_live(
            "deliberation_turn",
            "opening",
            Some("Odin"),
            Some(String::from("Odin이 자율 리서치 토론을 개회했습니다.")),
            Some(String::from("Odin opened the autonomous research deliberation.")),
            Some(opening_turn),
            None,
            None,
            0,
        );
        turn_idx += 1;

        // Autonomous Research + Floor-Bidding Dynamic Group-Chat Loop (v3.0)
        let max_dynamic_steps: usize = match cadence.as_str() {
            "calibration" => 2,
            "morning" => 4,
            "monthly" => 8,
            _ => 6,
        };
        let mut pending_mentions: Vec<(i32, DeliberationMentionRequest)> = Vec::new();
        let mut seeded_planned_mentions: Vec<DeliberationMentionRequest> = topic.planned_mentions;
        let mut dynamic_turns_completed: usize = 0;
        let mut low_novelty_streak: usize = 0;
        let mut current_round_no: i32 = 1;
        let mut largest_turn: u64 = 0;
        let mut silent_turns: usize = 0;

        for step_idx in 0..max_dynamic_steps {
            let rem_budget = effective_session_cap.saturating_sub(total_prompt_tok + total_comp_tok);
            if (step_idx > 0 && !room_for_a_turn(rem_budget, largest_turn, question.is_some()))
                || silent_turns >= 2
            {
                break;
            }

            // Priority 1: Handle any autonomous @mention queued from a previous speaker (or 1 planned domain cross-check)
            if policy.mentions.enabled && pending_mentions.is_empty() && step_idx == 1 && !seeded_planned_mentions.is_empty() {
                let planned = seeded_planned_mentions.remove(0);
                pending_mentions.push((turn_idx.saturating_sub(1), planned));
            }
            if policy.mentions.enabled && !pending_mentions.is_empty() {
                let (parent_t_idx, m_req) = pending_mentions.remove(0);
                if validate_mention_request(
                    &m_req,
                    mention_count,
                    policy.mentions.max_mentions_per_session,
                    &seen_mentions,
                )
                .is_ok()
                {
                    current_round_no = current_round_no.max(2);
                    seen_mentions.insert((
                        m_req.to_agent.to_ascii_lowercase(),
                        m_req.intent.to_ascii_lowercase(),
                    ));
                    mention_count = mention_count.saturating_add(1);
                    if !mentioned_agents.iter().any(|p| p == &m_req.to_agent) {
                        mentioned_agents.push(m_req.to_agent.clone());
                    }
                    let req_turn_idx = turn_idx;
                    let req_turn = DeliberationTurn {
                        turn_index: req_turn_idx,
                        round_no: current_round_no,
                        speaker_agent: m_req.from_agent.clone(),
                        turn_kind: String::from("mention_request"),
                        reply_to_turn: Some(parent_t_idx),
                        mentioned_agent: m_req.to_agent.clone(),
                        mention_intent: m_req.intent.clone(),
                        body_ko: format!("@{} {}", m_req.to_agent, m_req.question_ko),
                        body_en: format!("@{} {}", m_req.to_agent, m_req.question_en),
                        evidence_refs: vec![m_req.scope_ref.clone()],
                        fact_snapshot: json!({
                            "mention_intent": m_req.intent,
                            "hop_depth": m_req.hop_depth,
                            "mediated_by": "Odin",
                            "deliberation_mode": "autonomous_research_groupchat_v3"
                        }),
                        prompt_tokens: 0,
                        completion_tokens: 0,
                        created_at: format_utc_rfc3339_now(),
                    };
                    turns.push(req_turn.clone());
                    emit_live(
                        "deliberation_turn",
                        "speaking",
                        Some(&m_req.from_agent),
                        Some(format!("{} → @{} 멘션 요청", m_req.from_agent, m_req.to_agent)),
                        Some(format!("{} mentioned @{}", m_req.from_agent, m_req.to_agent)),
                        Some(req_turn),
                        None,
                        None,
                        total_prompt_tok + total_comp_tok,
                    );
                    turn_idx += 1;

                    // Run read-only DB research tool for the mentioned specialist!
                    let mut research_list: Vec<ResearchToolResult> = Vec::new();
                    if research_calls_used < MAX_RESEARCH_TOOL_CALLS_PER_SESSION {
                        let (r_tool, r_arg) = default_research_plan_for_agent(&m_req.to_agent, &category, &signals);
                        emit_live(
                            "deliberation_research",
                            "research",
                            Some(&m_req.to_agent),
                            Some(format!("🔍 {}가 읽기 전용 리서치({})를 수행 중...", m_req.to_agent, r_tool)),
                            Some(format!("🔍 {} running read-only research ({})...", m_req.to_agent, r_tool)),
                            None,
                            None,
                            None,
                            total_prompt_tok + total_comp_tok,
                        );
                        let res_item = execute_research_tool(&mut client, r_tool, &r_arg).await;
                        research_calls_used += 1;
                        research_list.push(res_item);
                    }

                    let mut resp_facts = agent_facts(&m_req.to_agent, &m_req.intent, &signals);
                    if let Some(obj) = resp_facts.as_object_mut() {
                        obj.insert(String::from("deliberation_mode"), json!("autonomous_research_groupchat_v3"));
                        obj.insert(String::from("research_trace"), json!(research_list));
                    }
                    let (raw_m_tier, raw_m_reason) =
                        select_turn_tier(&cadence, "mention_response", force_tier, &policy, false);
                    let (m_tier, m_esc_reason, m_capped) = apply_escalation_budget_cap(
                        raw_m_tier,
                        raw_m_reason,
                        escalated_tokens_used,
                        escalated_budget_cap,
                    );
                    if m_capped {
                        escalated_budget_cap_hits = escalated_budget_cap_hits.saturating_add(1);
                    }
                    let resp_out = generate_agent_turn(
                        az_adapter.as_ref(),
                        &tier_router,
                        m_tier,
                        m_esc_reason,
                        &cadence,
                        &m_req.to_agent,
                        "mention_response",
                        &topic.title_ko,
                        &turns,
                        &signals.prior_deliberations,
                        &resp_facts,
                        effective_session_cap.saturating_sub(total_prompt_tok + total_comp_tok),
                    )
                    .await;
                    total_prompt_tok = total_prompt_tok.saturating_add(resp_out.prompt_tokens);
                    total_comp_tok = total_comp_tok.saturating_add(resp_out.completion_tokens);
                    if resp_out.prompt_audit.get("escalated").and_then(Value::as_bool) == Some(true) {
                        escalated_tokens_used = escalated_tokens_used
                            .saturating_add(resp_out.prompt_tokens + resp_out.completion_tokens);
                    }
                    total_cost_microusd = total_cost_microusd.saturating_add(
                        estimate_model_cost_microusd(
                            &resp_out.model,
                            resp_out.prompt_tokens,
                            resp_out.completion_tokens,
                        ),
                    );
                    largest_turn = largest_turn.max(resp_out.prompt_tokens + resp_out.completion_tokens);
                    if !resp_out.written {
                        silent_turns += 1;
                        continue;
                    }
                    model_used = resp_out.model.clone();
                    models_used_set.insert(resp_out.model.clone());
                    llm_turns_count += 1;
                    if resp_out.stance == "challenge" || resp_out.confidence < 0.65 {
                        has_conflict_stance = true;
                        last_conflict_turn_idx = turn_idx;
                    } else if resp_out.stance == "abstain" {
                        abstain_turns += 1;
                    }
                    if let Some(art) = resp_out.proposed_artifact {
                        push_bounded_artifact(&mut artifacts, art);
                    }
                    if !participants.iter().any(|p| p == &m_req.to_agent) {
                        participants.push(m_req.to_agent.clone());
                    }
                    *speak_counts.entry(m_req.to_agent.clone()).or_insert(0) += 1;
                    let resp_turn = DeliberationTurn {
                        turn_index: turn_idx,
                        round_no: current_round_no,
                        speaker_agent: m_req.to_agent.clone(),
                        turn_kind: String::from("mention_response"),
                        reply_to_turn: Some(req_turn_idx),
                        mentioned_agent: m_req.from_agent.clone(),
                        mention_intent: m_req.intent.clone(),
                        body_ko: resp_out.ko,
                        body_en: resp_out.en,
                        evidence_refs: topic.evidence_refs.clone(),
                        fact_snapshot: attach_prompt_audit(resp_facts, resp_out.prompt_audit),
                        prompt_tokens: resp_out.prompt_tokens,
                        completion_tokens: resp_out.completion_tokens,
                        created_at: format_utc_rfc3339_now(),
                    };
                    turns.push(resp_turn.clone());
                    emit_live(
                        "deliberation_turn",
                        "speaking",
                        Some(&m_req.to_agent),
                        Some(format!("{}가 리서치 기반 @멘션 응답을 완료했습니다.", m_req.to_agent)),
                        Some(format!("{} completed researched @mention response.", m_req.to_agent)),
                        Some(resp_turn),
                        None,
                        Some(json!(research_list)),
                        total_prompt_tok + total_comp_tok,
                    );
                    turn_idx += 1;
                    dynamic_turns_completed += 1;
                    continue;
                }
            }

            // Priority 2: Autonomous Floor-Bidding (15-agent Pantheon Raise-Hand Protocol!)
            emit_live(
                "deliberation_bidding",
                "bidding",
                Some("Odin"),
                Some(String::from("✋ FDAI 에이전트 15종 자율 발언권 입찰(Floor-Bidding) 진행 중...")),
                Some(String::from("✋ Evaluating autonomous floor bids across the 15-agent Pantheon...")),
                None,
                None,
                None,
                total_prompt_tok + total_comp_tok,
            );
            let (bids, should_converge, bid_pt, bid_ct, bid_model) = run_floor_bidding(
                az_adapter.as_ref(),
                &tier_router,
                &category,
                topic.lead_agent,
                topic.critic_agent,
                &topic.title_ko,
                &turns,
                &speak_counts,
                &signals,
                effective_session_cap.saturating_sub(total_prompt_tok + total_comp_tok),
                &cadence,
                paradigm_shift_directive,
            )
            .await;
            bidding_rounds_run += 1;
            bidding_tokens = bidding_tokens.saturating_add(bid_pt).saturating_add(bid_ct);
            total_prompt_tok = total_prompt_tok.saturating_add(bid_pt);
            total_comp_tok = total_comp_tok.saturating_add(bid_ct);
            if !bid_model.is_empty() {
                total_cost_microusd = total_cost_microusd.saturating_add(
                    estimate_model_cost_microusd(&bid_model, bid_pt, bid_ct),
                );
                models_used_set.insert(bid_model);
            }

            let Some(winner) = bids.first().cloned() else {
                break;
            };
            if dynamic_turns_completed >= 2 && (should_converge || winner.urgency < 0.45) {
                low_novelty_streak += 1;
                if should_converge || low_novelty_streak >= 2 {
                    break;
                }
            } else {
                low_novelty_streak = 0;
            }

            let winner_agent = winner.agent.clone();
            let is_critique_turn = winner.intent == "challenge" || dynamic_turns_completed >= 2;
            let turn_kind_str = if is_critique_turn { "critique" } else { "position" };
            current_round_no = if dynamic_turns_completed == 0 {
                1
            } else if is_critique_turn {
                3
            } else {
                2
            };

            // Execute winner's read-only DB research tool BEFORE speaking!
            // Plus Pre-Turn HOT (FoK/ToT) 2nd Sweep: auto-run Causal Ontology or Governance Doc RAG!
            let mut research_list: Vec<ResearchToolResult> = Vec::new();
            let mut turn_sutton_rl_advisory: Option<Value> = None;
            if research_calls_used < MAX_RESEARCH_TOOL_CALLS_PER_SESSION {
                let r_tool = if is_allowed_research_tool(&winner.research_tool) {
                    winner.research_tool.clone()
                } else {
                    String::from(default_research_plan_for_agent(&winner_agent, &category, &signals).0)
                };
                emit_live(
                    "deliberation_research",
                    "research",
                    Some(&winner_agent),
                    Some(format!("🔍 {}가 읽기 전용 리서치({})를 수행 중...", winner_agent, r_tool)),
                    Some(format!("🔍 {} running read-only research ({})...", winner_agent, r_tool)),
                    None,
                    Some(json!(bids)),
                    None,
                    total_prompt_tok + total_comp_tok,
                );
                let res_item = execute_research_tool(&mut client, &r_tool, &winner.research_arg).await;
                let first_rows = res_item.row_count;
                research_calls_used += 1;
                research_list.push(res_item);

                // RT-DELIB-85: Real Pre-Turn HOT (evaluate_pre_reasoning_meta) decides whether 2nd sweep is required!
                let pre_hot = fdai_domain_core::higher_order_monitor::evaluate_pre_reasoning_meta(
                    &format!("{session_id}-pre-t{turn_idx}"),
                    2,
                    2,
                    first_rows.min(4),
                    4,
                    hot_brier_ema,
                    if is_critique_turn || paradigm_shift_directive { 3 } else { 2 },
                );
                let pre_turn_hot_sweeps = pre_hot.recommended_sweeps;
                let sutton_rl_adv = select_deliberation_sutton_rl_advisory(
                    first_rows,
                    hot_brier_ema,
                    pre_hot.fok_score,
                    is_critique_turn,
                    r_tool == "query_causal_impact_do"
                        || r_tool == "query_counterfactual_blast_radius"
                        || r_tool == "query_governance_doc_rag",
                );
                turn_sutton_rl_advisory = Some(sutton_rl_adv.to_json());
                if pre_turn_hot_sweeps >= 2 && research_calls_used < MAX_RESEARCH_TOOL_CALLS_PER_SESSION && cadence != "calibration" {
                    let second_tool = if is_allowed_research_tool(&sutton_rl_adv.recommended_second_tool)
                        && sutton_rl_adv.recommended_second_tool != r_tool
                    {
                        sutton_rl_adv.recommended_second_tool.as_str()
                    } else {
                        match (winner_agent.as_str(), dynamic_turns_completed) {
                            ("Vidar", _) => "query_counterfactual_blast_radius",
                            ("Mimir" | "Forseti" | "Var" | "Norns", 0 | 2) => "query_governance_doc_rag",
                            ("Muninn" | "Heimdall" | "Freyr", _) => "query_causal_impact_do",
                            _ if is_critique_turn => "query_counterfactual_blast_radius",
                            _ => "query_governance_doc_rag",
                        }
                    };
                    if second_tool != r_tool {
                        let first_rule_hint = signals
                            .high_findings
                            .first()
                            .map(|(r, _, _)| r.clone())
                            .unwrap_or_else(|| category.clone());
                        let second_arg = if second_tool == "query_governance_doc_rag" {
                            first_rule_hint
                        } else {
                            winner.research_arg.clone()
                        };
                        let res2 = execute_research_tool(&mut client, second_tool, &second_arg).await;
                        research_calls_used += 1;
                        research_list.push(res2);
                    }
                }
            }

            let (raw_t_tier, raw_t_reason) =
                select_turn_tier(&cadence, turn_kind_str, force_tier, &policy, false);
            let (t_tier, t_esc_reason, t_capped) = apply_escalation_budget_cap(
                raw_t_tier,
                raw_t_reason,
                escalated_tokens_used,
                escalated_budget_cap,
            );
            if t_capped {
                escalated_budget_cap_hits = escalated_budget_cap_hits.saturating_add(1);
            }
            let mut turn_facts = signals.summary_json.clone();
            if let Some(obj) = turn_facts.as_object_mut() {
                obj.insert(String::from("deliberation_mode"), json!("autonomous_research_groupchat_v3"));
                obj.insert(String::from("floor_bids"), json!(bids));
                obj.insert(String::from("winning_bid_reason_ko"), json!(winner.reason_ko));
                obj.insert(String::from("winning_bid_reason_en"), json!(winner.reason_en));
                obj.insert(String::from("research_trace"), json!(research_list));
                if let Some(rl_adv_json) = turn_sutton_rl_advisory.take() {
                    obj.insert(String::from("sutton_rl_advisory"), rl_adv_json);
                }
            }

            let out = generate_agent_turn(
                az_adapter.as_ref(),
                &tier_router,
                t_tier,
                t_esc_reason,
                &cadence,
                &winner_agent,
                turn_kind_str,
                &topic.title_ko,
                &turns,
                &signals.prior_deliberations,
                &turn_facts,
                effective_session_cap.saturating_sub(total_prompt_tok + total_comp_tok),
            )
            .await;
            total_prompt_tok = total_prompt_tok.saturating_add(out.prompt_tokens);
            total_comp_tok = total_comp_tok.saturating_add(out.completion_tokens);
            if out.prompt_audit.get("escalated").and_then(Value::as_bool) == Some(true) {
                escalated_tokens_used = escalated_tokens_used
                    .saturating_add(out.prompt_tokens + out.completion_tokens);
            }
            total_cost_microusd = total_cost_microusd.saturating_add(estimate_model_cost_microusd(
                &out.model,
                out.prompt_tokens,
                out.completion_tokens,
            ));
            largest_turn = largest_turn.max(out.prompt_tokens + out.completion_tokens);
            if !out.written {
                // Nobody spoke, so the transcript shows nothing for this agent.
                silent_turns += 1;
                *speak_counts.entry(winner_agent.clone()).or_insert(0) += 1;
                continue;
            }
            model_used = out.model.clone();
            models_used_set.insert(out.model.clone());
            llm_turns_count += 1;
            // Intra-Turn HOT Binding & Subtractive-Only Overconfidence Guard (S1 vs H2)
            let total_research_rows: usize = research_list.iter().map(|r| r.row_count).sum();
            let has_causal_or_rag = research_list.iter().any(|r| {
                r.row_count > 0
                    && matches!(
                        r.tool.as_str(),
                        "query_causal_impact_do"
                            | "query_counterfactual_blast_radius"
                            | "query_governance_doc_rag"
                    )
            });
            let (hot_stance, hot_conf, hot_turn_binding) = evaluate_turn_hot_binding(
                &session_id,
                turn_idx,
                out.confidence,
                total_research_rows,
                has_causal_or_rag,
                hot_brier_ema,
                &out.stance,
            );
            if hot_turn_binding
                .get("subtractive_downgraded")
                .and_then(Value::as_bool)
                == Some(true)
            {
                hot_downgrades_count += 1;
            }
            if let Some(obj) = turn_facts.as_object_mut() {
                obj.insert(String::from("hot_turn_binding"), hot_turn_binding);
            }
            let mut audited_pa = out.prompt_audit;
            if let Some(obj) = audited_pa.as_object_mut() {
                obj.insert(String::from("stance"), json!(hot_stance));
                obj.insert(String::from("confidence"), json!(hot_conf));
            }

            if hot_stance == "challenge" || hot_conf < 0.65 {
                has_conflict_stance = true;
                last_conflict_turn_idx = turn_idx;
            } else if hot_stance == "abstain" {
                abstain_turns += 1;
            }
            if let Some(art) = out.proposed_artifact {
                push_bounded_artifact(&mut artifacts, art);
            }
            if let Some(dyn_m) = out.request_mention {
                pending_mentions.push((turn_idx, dyn_m));
            }
            if !participants.iter().any(|p| p == &winner_agent) {
                participants.push(winner_agent.clone());
            }
            *speak_counts.entry(winner_agent.clone()).or_insert(0) += 1;

            let reply_parent = turns.last().map(|t| t.turn_index);
            let new_turn = DeliberationTurn {
                turn_index: turn_idx,
                round_no: current_round_no,
                speaker_agent: winner_agent.clone(),
                turn_kind: String::from(turn_kind_str),
                reply_to_turn: reply_parent,
                mentioned_agent: String::new(),
                mention_intent: winner.intent.clone(),
                body_ko: out.ko,
                body_en: out.en,
                evidence_refs: topic.evidence_refs.clone(),
                fact_snapshot: attach_prompt_audit(turn_facts, audited_pa),
                prompt_tokens: out.prompt_tokens,
                completion_tokens: out.completion_tokens,
                created_at: format_utc_rfc3339_now(),
            };
            turns.push(new_turn.clone());
            emit_live(
                "deliberation_turn",
                "speaking",
                Some(&winner_agent),
                Some(format!("💬 {}가 자율 참여 발언을 완료했습니다.", winner_agent)),
                Some(format!("💬 {} completed autonomous turn.", winner_agent)),
                Some(new_turn),
                Some(json!(bids)),
                Some(json!(research_list)),
                total_prompt_tok + total_comp_tok,
            );
            turn_idx += 1;
            dynamic_turns_completed += 1;
        }
        let crit_turn_idx = if last_conflict_turn_idx > 0 {
            last_conflict_turn_idx
        } else {
            turn_idx.saturating_sub(1)
        };

        // Optional Round 4: Odin Escalated Conflict Arbitration when a peer challenges the proposal!
        let mut final_round_no = current_round_no.max(3);
        let rem_before_arb = effective_session_cap.saturating_sub(total_prompt_tok + total_comp_tok);
        if has_conflict_stance
            && policy.escalation.enabled
            && policy.escalation.escalate_on_conflict
            && cadence != "calibration"
            // For an unsolved signal the vote of two models decides.
            && question.is_none()
            && rem_before_arb >= 2 * largest_turn.max(TURN_TOKENS)
        {
            let (raw_arb_tier, raw_arb_reason) =
                select_turn_tier(&cadence, "critique", force_tier, &policy, true);
            let (arb_tier, arb_esc_reason, arb_capped) = apply_escalation_budget_cap(
                raw_arb_tier,
                raw_arb_reason,
                escalated_tokens_used,
                escalated_budget_cap,
            );
            if arb_capped {
                escalated_budget_cap_hits = escalated_budget_cap_hits.saturating_add(1);
            }
            let arb_out = generate_agent_turn(
                az_adapter.as_ref(),
                &tier_router,
                arb_tier,
                arb_esc_reason,
                &cadence,
                "Odin",
                "arbitration",
                &topic.title_ko,
                &turns,
                &signals.prior_deliberations,
                &signals.summary_json,
                rem_before_arb,
            )
            .await;
            total_prompt_tok = total_prompt_tok.saturating_add(arb_out.prompt_tokens);
            total_comp_tok = total_comp_tok.saturating_add(arb_out.completion_tokens);
            if arb_out.prompt_audit.get("escalated").and_then(Value::as_bool) == Some(true) {
                escalated_tokens_used = escalated_tokens_used
                    .saturating_add(arb_out.prompt_tokens + arb_out.completion_tokens);
            }
            total_cost_microusd = total_cost_microusd.saturating_add(
                estimate_model_cost_microusd(
                    &arb_out.model,
                    arb_out.prompt_tokens,
                    arb_out.completion_tokens,
                ),
            );
            if arb_out.written {
            final_round_no = 4;
            model_used = arb_out.model.clone();
            models_used_set.insert(arb_out.model.clone());
            llm_turns_count += 1;
            let mut arb_facts = attach_prompt_audit(
                json!({
                    "conflict_arbitration": true,
                    "grants_execution_authority": false
                }),
                arb_out.prompt_audit,
            );
            if let Some(obj) = arb_facts.as_object_mut() {
                obj.insert(String::from("conflict_arbitration"), json!(true));
            }
            turns.push(DeliberationTurn {
                turn_index: turn_idx,
                round_no: 4,
                speaker_agent: String::from("Odin"),
                turn_kind: String::from("critique"),
                reply_to_turn: Some(crit_turn_idx),
                mentioned_agent: String::new(),
                mention_intent: String::new(),
                body_ko: arb_out.ko,
                body_en: arb_out.en,
                evidence_refs: topic.evidence_refs.clone(),
                fact_snapshot: arb_facts,
                prompt_tokens: arb_out.prompt_tokens,
                completion_tokens: arb_out.completion_tokens,
                created_at: format_utc_rfc3339_now(),
            });
            turn_idx += 1;
            }
        }

        // Dynamic consensus_state derived from actual multi-agent stances
        let computed_consensus = if has_conflict_stance {
            "conflicting"
        } else if llm_turns_count > 0 && abstain_turns * 2 >= llm_turns_count {
            "insufficient_evidence"
        } else if llm_turns_count == 0 {
            // Prepared text is not an agreement between agents.
            "insufficient_evidence"
        } else {
            topic.consensus_state
        };

        // Final Turn: Bragi Executive Summary (reads the COMPLETE actual conversation transcript!)
        if !participants.iter().any(|p| p == "Bragi") {
            participants.push(String::from("Bragi"));
        }
        let (raw_sum_tier, raw_sum_reason) =
            select_turn_tier(&cadence, "summary", force_tier, &policy, false);
        let (sum_tier, sum_esc_reason, sum_capped) = apply_escalation_budget_cap(
            raw_sum_tier,
            raw_sum_reason,
            escalated_tokens_used,
            escalated_budget_cap,
        );
        if sum_capped {
            escalated_budget_cap_hits = escalated_budget_cap_hits.saturating_add(1);
        }
        let sum_out = generate_agent_turn(
            az_adapter.as_ref(),
            &tier_router,
            sum_tier,
            sum_esc_reason,
            &cadence,
            "Bragi",
            "summary",
            &topic.title_ko,
            &turns,
            &signals.prior_deliberations,
            &signals.summary_json,
            effective_session_cap.saturating_sub(total_prompt_tok + total_comp_tok),
        )
        .await;
        total_prompt_tok = total_prompt_tok.saturating_add(sum_out.prompt_tokens);
        total_comp_tok = total_comp_tok.saturating_add(sum_out.completion_tokens);
        if sum_out.prompt_audit.get("escalated").and_then(Value::as_bool) == Some(true) {
            escalated_tokens_used = escalated_tokens_used
                .saturating_add(sum_out.prompt_tokens + sum_out.completion_tokens);
        }
        total_cost_microusd = total_cost_microusd.saturating_add(estimate_model_cost_microusd(
            &sum_out.model,
            sum_out.prompt_tokens,
            sum_out.completion_tokens,
        ));
        let summary_by_model = sum_out.written;
        if summary_by_model {
            model_used = sum_out.model.clone();
            models_used_set.insert(sum_out.model.clone());
        }
        if let Some(art) = sum_out.proposed_artifact {
            push_bounded_artifact(&mut artifacts, art);
        }
        let mut sum_ko = sum_out.ko;
        let mut sum_en = sum_out.en;
        let mixed_model_verified = models_used_set.len() >= 2;
        if mixed_model_verified {
            let joined: Vec<String> = models_used_set.iter().cloned().collect();
            model_used = format!("{} (mixed)", joined.join(" + "));
        }
        let conflict_count_for_hot = if computed_consensus == "aligned" { 0 } else { 1 };
        let total_claims_for_hot = artifacts.len().max(topic.evidence_refs.len()).max(1);
        let backed_claims_for_hot = topic.evidence_refs.len().min(total_claims_for_hot);
        let session_hot_meta = evaluate_deliberation_hot_guard(
            &session_id,
            participants.len().max(1),
            conflict_count_for_hot.min(participants.len().max(1)),
            backed_claims_for_hot,
            total_claims_for_hot,
            repeated_unimproved,
            u8::try_from(final_round_no.clamp(1, 4)).unwrap_or(1),
        );
        turns.push(DeliberationTurn {
            turn_index: turn_idx,
            round_no: final_round_no,
            speaker_agent: String::from("Bragi"),
            turn_kind: String::from("summary"),
            reply_to_turn: Some(0),
            mentioned_agent: String::new(),
            mention_intent: String::new(),
            body_ko: sum_ko.clone(),
            body_en: sum_en.clone(),
            evidence_refs: topic.evidence_refs.clone(),
            fact_snapshot: attach_prompt_audit(
                json!({
                    "consensus_state": computed_consensus,
                    "artifacts_count": artifacts.len(),
                    "mixed_model_verified": mixed_model_verified,
                    "models_participated": models_used_set.iter().cloned().collect::<Vec<_>>(),
                    "parent_session_id": validated_parent_session_id,
                    "escalated_tokens_used": escalated_tokens_used,
                    "escalated_budget_cap": escalated_budget_cap,
                    "escalated_budget_cap_hits": escalated_budget_cap_hits,
                    "deliberation_mode": "autonomous_research_groupchat_v4",
                    "research_calls_executed": research_calls_used,
                    "autonomous_bidding_rounds": bidding_rounds_run,
                    "bidding_tokens": bidding_tokens,
                    "hot_downgrades_count": hot_downgrades_count,
                    "repeated_unimproved_sessions": repeated_unimproved,
                    "paradigm_shift_directive": paradigm_shift_directive,
                    "hot_rolling_brier_ema": hot_brier_ema,
                    "hot_meta": session_hot_meta,
                    "grants_execution_authority": false
                }),
                sum_out.prompt_audit,
            ),
            prompt_tokens: sum_out.prompt_tokens,
            completion_tokens: sum_out.completion_tokens,
            created_at: format_utc_rfc3339_now(),
        });

        let mut vote = Value::Null;
        if let Some(question) = &question {
            let votes = part6_unsolved_signals::vote(az_adapter.as_ref(), &tier_router, question, &turns).await;
            for (model, prompt, completion) in votes.used {
                total_prompt_tok = total_prompt_tok.saturating_add(prompt);
                total_comp_tok = total_comp_tok.saturating_add(completion);
                total_cost_microusd = total_cost_microusd
                    .saturating_add(estimate_model_cost_microusd(&model, prompt, completion));
            }
            vote = votes.result;
            let (ko, en) = part6_unsolved_signals::conclusion(&vote);
            sum_ko = format!("{ko}\n\n{sum_ko}");
            sum_en = format!("{en}\n\n{sum_en}");
            if let Some(summary) = turns.last_mut() {
                summary.body_ko.clone_from(&sum_ko);
                summary.body_en.clone_from(&sum_en);
                summary.fact_snapshot["vote"] = vote.clone();
            }
        }
        let total_tokens = total_prompt_tok.saturating_add(total_comp_tok);
        let cost_microusd = total_cost_microusd;
        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);
        let completed_at = format_utc_rfc3339_now();

        let canonical_for_hash = build_transcript_hash_payload(
            &session_id,
            &cadence,
            &category,
            &turns,
            &artifacts,
        );
        let transcript_sha256 = compute_transcript_sha256(&canonical_for_hash);

        let session = DeliberationSession {
            id: session_id.clone(),
            dedup_key,
            cadence: cadence.clone(),
            category: category.clone(),
            trigger_kind,
            status: String::from(session_status(llm_turns_count, summary_by_model)),
            consensus_state: String::from(computed_consensus),
            title_ko: topic.title_ko,
            title_en: topic.title_en,
            summary_ko: sum_ko,
            summary_en: sum_en,
            scope_ref: policy.scope_filter.clone(),
            moderator_agent: String::from("Odin"),
            participants,
            mentioned_agents,
            artifacts,
            evidence_refs: topic.evidence_refs,
            round_count: final_round_no,
            mention_count: i32::from(mention_count),
            prompt_tokens: total_prompt_tok,
            completion_tokens: total_comp_tok,
            total_tokens,
            cost_microusd,
            duration_ms,
            model_used,
            transcript_sha256,
            created_at,
            completed_at: Some(completed_at),
            turns,
        };

        persist_deliberation_session(&mut client, &session).await?;
        part6_unsolved_signals::answer(&mut client, &session, &vote).await?;
        let sealed_hot_audit = json!({
            "session_id": session.id,
            "cadence": session.cadence,
            "category": session.category,
            "participants": session.participants,
            "mentioned_agents": session.mentioned_agents,
            "total_tokens": session.total_tokens,
            "bidding_tokens": bidding_tokens,
            "research_calls_executed": research_calls_used,
            "hot_downgrades_count": hot_downgrades_count,
            "hot_zombie_habit_veto": session_hot_meta.hot_zombie_habit_veto,
            "transcript_sha256": session.transcript_sha256,
            "grants_execution_authority": false
        });
        let _ = record_saga_audit_entry(
            &mut client,
            &session.id,
            "pantheon.deliberation.sealed",
            "shadow",
            sealed_hot_audit,
        )
        .await;
        let _ = client.terminate().await;

        let _ = self.events_tx.send(DeliberationStreamEvent {
            event_kind: String::from("deliberation_completed"),
            session_id: session.id.clone(),
            cadence: session.cadence.clone(),
            category: session.category.clone(),
            title_ko: session.title_ko.clone(),
            title_en: session.title_en.clone(),
            status: session.status.clone(),
            total_tokens: session.total_tokens,
            emitted_at: format_utc_rfc3339_now(),
            phase: Some(String::from("completed")),
            agent: Some(String::from("Bragi")),
            detail_ko: Some(String::from("자율 리서치 토론 및 Bragi 최종 요약이 완료되었습니다.")),
            detail_en: Some(String::from("Autonomous research deliberation & Bragi synthesis completed.")),
            turn: session.turns.last().cloned(),
            floor_bids: None,
            research_trace: None,
        });

        Ok(session)
    }

    /// Runs an empirical 4-cadence calibration benchmark (morning, weekly, monthly, situational)
    /// against the active model and computes Minimum / Recommended / Maximum token presets.
    pub async fn run_calibration(&self) -> Result<BudgetCalibrationReceipt, String> {
        {
            let mut last_guard = self.calibration_last_at.lock().await;
            if let Some(prev) = *last_guard {
                let elapsed = prev.elapsed().as_secs();
                if elapsed < CALIBRATION_COOLDOWN_SECS {
                    return Err(format!(
                        "calibration_cooldown_active ({}s remaining)",
                        CALIBRATION_COOLDOWN_SECS.saturating_sub(elapsed)
                    ));
                }
            }
            *last_guard = Some(Instant::now());
        }
        let specs = [
            ("morning", "security"),
            ("weekly", "cost"),
            ("monthly", "distillation"),
            ("situational", "resilience"),
        ];
        let mut samples: Vec<CadenceMeasurement> = Vec::new();
        let mut model_used = String::from("t0-deterministic-grounded");
        let mut any_live_llm = false;

        for (cadence, cat) in specs {
            let session = self
                .run_deliberation(RunDeliberationRequest {
                    cadence: Some(String::from("calibration")),
                    category: Some(String::from(cat)),
                    trigger_kind: Some(String::from("calibration")),
                    dedup_key: Some(format!("calibration:{cadence}:{}", current_unix_ms())),
                    custom_topic: Some(format!("[캘리브레이션:{cadence}]")),
                    force_tier: Some(String::from("tier1_fast")),
                    parent_session_id: None,
                })
                .await?;
            let is_live = session.total_tokens > 0 && session.model_used != "t0-deterministic-grounded";
            if is_live {
                any_live_llm = true;
                model_used = session.model_used.clone();
            }
            // If LLM was not configured, compute honest character-based token estimate (~4 chars/token)
            // clearly flagged with `live_llm_used: false`.
            let (pt, ct) = if is_live {
                (session.prompt_tokens, session.completion_tokens)
            } else {
                let text_chars: u64 = session
                    .turns
                    .iter()
                    .map(|t| (t.body_ko.len() + t.body_en.len()) as u64)
                    .sum();
                let est_out = (text_chars / 3).max(900);
                let est_in = est_out.saturating_mul(2).max(1_800);
                (est_in, est_out)
            };
            let tot = pt.saturating_add(ct);
            samples.push(CadenceMeasurement {
                cadence: String::from(cadence),
                category: String::from(cat),
                prompt_tokens: pt,
                completion_tokens: ct,
                total_tokens: tot,
                cost_microusd: estimate_cost_microusd(pt, ct),
                duration_ms: session.duration_ms,
                live_llm_used: is_live,
                mention_count: u8::try_from(session.mention_count.max(0)).unwrap_or(0),
            });
        }

        let tok_for = |c: &str| -> u64 {
            samples
                .iter()
                .find(|s| s.cadence == c)
                .map_or(2_400, |s| s.total_tokens)
        };
        let presets = compute_calibration_presets(
            tok_for("morning"),
            tok_for("weekly"),
            tok_for("monthly"),
            tok_for("situational"),
        );
        let receipt = BudgetCalibrationReceipt {
            measured_at: format_utc_rfc3339_now(),
            model_used,
            live_llm_used: any_live_llm,
            samples,
            presets,
        };
        *self.calibration.write().await = Some(receipt.clone());

        if let Ok(mut client) = self.connect_db().await {
            let key_lit = pg_quote_literal(DELIBERATION_CALIBRATION_KV_KEY);
            let val_lit = pg_quote_literal(
                &serde_json::to_string(&receipt).unwrap_or_else(|_| String::from("{}")),
            );
            let _ = client
                .simple_query(&format!(
                    "INSERT INTO state_kv (key, value, updated_at) VALUES ({key_lit}, {val_lit}::jsonb, NOW()) \
                     ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
                ))
                .await;
            let _ = client.terminate().await;
        }
        Ok(receipt)
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct RunDeliberationRequest {
    pub cadence: Option<String>,
    pub category: Option<String>,
    pub trigger_kind: Option<String>,
    pub dedup_key: Option<String>,
    pub custom_topic: Option<String>,
    pub force_tier: Option<String>,
    pub parent_session_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct DeliberationFeedbackRequest {
    #[serde(default)]
    pub artifact_index: usize,
    pub decision: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct ListDeliberationsQuery {
    pub(super) category: Option<String>,
    pub(super) cadence: Option<String>,
    pub(super) limit: Option<usize>,
}

pub fn build_deliberation_routes(state: PantheonDeliberationState) -> Router {
    Router::new()
        .route("/internal/deliberations", get(handle_list_deliberations))
        .route(
            "/internal/deliberations/policy",
            get(handle_get_policy).put(handle_put_policy),
        )
        .route("/internal/deliberations/run", post(handle_run_deliberation))
        .route(
            "/internal/deliberations/calibrate",
            post(handle_run_calibration),
        )
        .route("/internal/deliberations/stream", get(handle_deliberation_stream))
        .route(
            "/internal/deliberations/{id}/feedback",
            post(handle_deliberation_feedback_authed),
        )
        .route(
            "/internal/deliberations/{id}/intervene",
            post(handle_deliberation_intervene_authed),
        )
        .route("/internal/deliberations/{id}", get(handle_get_deliberation))
        .with_state(state)
}

pub(super) async fn handle_list_deliberations(
    State(state): State<PantheonDeliberationState>,
    Query(q): Query<ListDeliberationsQuery>,
) -> impl IntoResponse {
    if let Some(cat) = q.category.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if !is_allowed_category_filter(cat) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "invalid_category_filter" })),
            );
        }
    }
    if let Some(cad) = q.cadence.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if !is_allowed_cadence_filter(cad) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "invalid_cadence_filter" })),
            );
        }
    }
    let lim = q.limit.unwrap_or(24).clamp(1, 100);
    let policy = state.load_policy().await;
    let calibration = state.load_calibration().await;
    let Ok(mut client) = state.connect_db().await else {
        return (
            StatusCode::OK,
            Json(json!({
                "measurement_status": "not-measured",
                "reason": "postgres_unreachable",
                "policy": policy,
                "calibration": calibration,
                "items": []
            })),
        );
    };
    let (monthly_used, daily_used) =
        query_token_usage_local(&mut client, policy.timezone_offset_minutes).await;
    let mut clauses: Vec<String> = Vec::new();
    if let Some(cat) = q.category.as_deref().map(str::trim).filter(|s| !s.is_empty() && *s != "all") {
        clauses.push(format!("category = {}", pg_quote_literal(cat)));
    }
    if let Some(cad) = q.cadence.as_deref().map(str::trim).filter(|s| !s.is_empty() && *s != "all") {
        clauses.push(format!("cadence = {}", pg_quote_literal(cad)));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let sql = format!(
        "SELECT id, cadence, category, trigger_kind, status, consensus_state, \
         title_ko, title_en, summary_ko, summary_en, scope_ref, moderator_agent, \
         participants::text, mentioned_agents::text, artifacts::text, evidence_refs::text, \
         round_count, mention_count, prompt_tokens, completion_tokens, total_tokens, \
         cost_microusd, duration_ms, model_used, transcript_sha256, \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         COALESCE(to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
         FROM agent_deliberation_session {where_sql} \
         ORDER BY created_at DESC LIMIT {lim}"
    );
    let items: Vec<Value> = match client.simple_query(&sql).await {
        Ok(res) => res.rows.iter().map(|r| row_to_session_summary(r)).collect(),
        Err(_) => Vec::new(),
    };
    let roi = query_deliberation_roi(&mut client).await;
    let _ = client.terminate().await;
    (
        StatusCode::OK,
        Json(json!({
            "measurement_status": "measured",
            "read_only_surface": true,
            "grants_execution_authority": false,
            "policy": policy,
            "calibration": calibration,
            "usage": {
                "monthly_tokens": monthly_used,
                "daily_tokens": daily_used
            },
            "roi": roi,
            "count": items.len(),
            "items": items
        })),
    )
}

pub(super) async fn query_repeated_unimproved_sessions(
    client: &mut PgWireClient,
    category: &str,
    scope_filter: &str,
) -> u32 {
    let cat_lit = pg_quote_literal(category);
    let scope_lit = pg_quote_literal(scope_filter);
    let recent_ids: Vec<String> = client
        .simple_query(&format!(
            "SELECT id FROM agent_deliberation_session \
             WHERE cadence != 'calibration' AND category = {cat_lit} AND scope_ref = {scope_lit} \
               AND created_at >= NOW() - INTERVAL '7 days' \
             ORDER BY created_at DESC LIMIT 32"
        ))
        .await
        .ok()
        .map(|r| r.rows.iter().map(|row| col_str(row, 0)).filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    if recent_ids.is_empty() {
        return 0;
    }
    let key_lit = pg_quote_literal(DELIBERATION_FEEDBACK_KV_KEY);
    let fb_map: serde_json::Map<String, Value> = client
        .simple_query(&format!(
            "SELECT value::text FROM state_kv WHERE key = {key_lit} LIMIT 1"
        ))
        .await
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| row.first()).and_then(|v| v.as_deref()).map(String::from))
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    // RT-DELIB-78: Count ONLY sessions in THIS (category, scope_ref) lacking any 'adopted' feedback
    let unimproved_session_ids: Vec<&String> = recent_ids
        .iter()
        .filter(|sid| {
            let has_adopted = fb_map
                .get(*sid)
                .and_then(Value::as_object)
                .is_some_and(|items| {
                    items
                        .values()
                        .any(|rec| rec.get("decision").and_then(Value::as_str) == Some("adopted"))
                });
            !has_adopted
        })
        .collect();
    u32::try_from(unimproved_session_ids.len()).unwrap_or(0)
}

/// A session counts as completed only when models wrote the discussion and its summary.
pub(super) fn session_status(model_turns: usize, summary_by_model: bool) -> &'static str {
    match (model_turns, summary_by_model) {
        (0, false) => "held",
        (0, true) | (_, false) => "partial",
        _ => "completed",
    }
}

pub(super) async fn load_hot_calibration_summary(client: &mut PgWireClient) -> (f64, u64) {
    let key_lit = pg_quote_literal(DELIBERATION_HOT_CALIBRATION_KV_KEY);
    let parsed: Option<Value> = client
        .simple_query(&format!(
            "SELECT value::text FROM state_kv WHERE key = {key_lit} LIMIT 1"
        ))
        .await
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| row.first()).and_then(|v| v.as_deref()).map(String::from))
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
    let brier = parsed
        .as_ref()
        .and_then(|v| v.get("rolling_brier_ema").and_then(Value::as_f64))
        .filter(|x| x.is_finite())
        .unwrap_or(0.18);
    let count = parsed
        .as_ref()
        .and_then(|v| v.get("settlement_count").and_then(Value::as_u64))
        .unwrap_or(0);
    (brier, count)
}

pub(super) async fn record_hot_external_settlement(
    client: &mut PgWireClient,
    session_id: &str,
    decision: &str,
) {
    let observed_outcome = match decision {
        "adopted" => 1.0_f64,
        "dismissed" => 0.0_f64,
        _ => return,
    };
    // RT-DELIB-79: Read actual session HOT recurrent_convergence as predicted_prob & serialize with advisory lock
    let id_lit = pg_quote_literal(session_id);
    let session_predicted: f64 = client
        .simple_query(&format!(
            "SELECT fact_snapshot->'hot_meta'->>'recurrent_convergence' \
             FROM agent_deliberation_turn WHERE session_id = {id_lit} \
               AND fact_snapshot ? 'hot_meta' ORDER BY turn_index DESC LIMIT 1"
        ))
        .await
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| row.first()).and_then(|v| v.as_deref()).and_then(|s| s.parse::<f64>().ok()))
        .filter(|v| v.is_finite())
        .map_or(0.75_f64, |v| v.clamp(0.05, 0.99));

    if client
        .simple_query(&format!("BEGIN; SELECT pg_advisory_xact_lock({FEEDBACK_ADVISORY_LOCK_KEY});"))
        .await
        .is_err()
    {
        return;
    }
    let (prev_brier, prev_count) = load_hot_calibration_summary(client).await;
    let brier_sample = (session_predicted - observed_outcome).powi(2);
    let alpha = if prev_count == 0 { 1.0 } else { 0.25 };
    let next_brier = ((1.0 - alpha) * prev_brier + alpha * brier_sample).clamp(0.0, 1.0);
    let next_count = prev_count.saturating_add(1);
    let cal_val = json!({
        "rolling_brier_ema": (next_brier * 10_000.0).round() / 10_000.0,
        "settlement_count": next_count,
        "last_session_id": session_id,
        "last_predicted_prob": (session_predicted * 10_000.0).round() / 10_000.0,
        "last_decision": decision,
        "self_reward": 0.0,
        "external_only": true,
        "updated_at": format_utc_rfc3339_now()
    });
    let key_lit = pg_quote_literal(DELIBERATION_HOT_CALIBRATION_KV_KEY);
    let val_lit = pg_quote_literal(&serde_json::to_string(&cal_val).unwrap_or_else(|_| String::from("{}")));
    if client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({key_lit}, {val_lit}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW(); COMMIT;"
        ))
        .await
        .is_err()
    {
        let _ = client.simple_query("ROLLBACK;").await;
    }
}
