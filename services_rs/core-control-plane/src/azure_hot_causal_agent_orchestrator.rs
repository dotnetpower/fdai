//! Autonomous Multi-Agent HOT × Causality Protection Orchestrator for Azure Deployed Resources.
//!
//! Coordinates FDAI's accountable agents across a strictly read-only, shadow-mode, HIL-gated
//! closed loop (`execution_authority = false`, `self_reward = 0.0`, `phenomenal_consciousness_proven = false`):
//! 1. **Heimdall** (Observer): Checks HOT observer coverage & telemetry freshness (`incomplete_unverified` vs `verified_empty`).
//! 2. **Odin** (HOT × Causality Predictor): Executes Sweep #1 (`evaluate_azure_resource_hot_causal_shield`)
//!    with Two-Phase forecast ticket pre-registration, detects FoK/ToT gaps and `Unknown` guards, and plans
//!    zero-mutation Azure read-only probes.
//! 3. **Vidar** (Read-Only Probe Executor): Autonomously runs up to `MAX_AUTONOMOUS_PROBES_PER_CYCLE`
//!    zero-mutation Azure ARM/NSG/RBAC/Diagnostic probes (`execute_azure_readonly_probes_live`), computing
//!    `sha256:` evidence digests and trusted provider authority tags.
//! 4. **Forseti** (HOT H2 Re-Convergence & Subtractive Risk Gate): Executes Sweep #2 re-convergence with
//!    verified probe outcomes, computes Pearl Rung-2 `do(guard)` ITE + Greedy K-Cut (`k=1..3`) coverage bundles,
//!    and enforces constitutional invariants (`report.invariants_hold()`).
//! 5. **Norns → Mimir → Var** (Self-Evolving Candidate Rule Loop): Synthesizes `origin = "candidate"` rules
//!    only against pre-registered tickets when independent probes confirm an unknown vulnerability pattern.
//! 6. **Saga** (Audit Trail & Operator Projection Sync): Produces canonical handoff receipts and pushes
//!    read-only projections to `operator-service` (`/api/v1/operator/security/subscription-shield/hot-causal/sync`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use crate::ai_mcp_and_rule_evolution::{
    register_candidate_for_governance_workbench, synthesize_unknown_vuln_rule_candidate_with_hot,
    GovernanceCandidateRecord,
};
use crate::subscription_shield_collector::execute_azure_readonly_probes_live;
use fdai_contracts::azure_resource_hot_causal::{
    AzureHotCausalDriftContract, AzureReadOnlyProbeOutcomeContract,
    AzureResourceHotCausalReportContract,
};
use fdai_contracts::subscription_security::SubscriptionSecuritySnapshot;
use fdai_domain_core::azure_resource_hot_causal_shield::{
    diff_azure_hot_causal_reports, evaluate_azure_resource_hot_causal_shield,
    AzureResourceHotCausalInput, AzureSecurityCausalPairInput,
};
use fdai_domain_core::higher_order_monitor::{
    compute_hot_canonical_digest_hex, HotDomainCalibrationState, NegativeConformanceLedger,
};
use fdai_http_runtime::http_body_util::Full;
use fdai_http_runtime::hyper::{body::Bytes, Method, Request};
use fdai_http_runtime::hyper_rustls::HttpsConnectorBuilder;
use fdai_http_runtime::hyper_util::{client::legacy::Client, rt::TokioExecutor};
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const OPERATOR_SYNC_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_OPERATOR_SYNC_BODY_BYTES: usize = 4 * 1024 * 1024;
const HEADER_OPERATOR_TOKEN: &str = "x-fdai-operator-token";

/// One accountable Pantheon agent handoff step recorded along the autonomous protection cycle.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AgentHandoffReceipt {
    pub step_index: u8,
    pub subscription_id: String,
    pub recorded_at_ms: u64,
    pub agent_name: String,
    pub role_slug: String,
    pub event_topic: String,
    pub summary_ko: String,
    pub execution_authority: bool,
    pub self_reward_zero: bool,
}

/// Optional replay backtest evidence supplied to trigger `Norns -> Mimir -> Var` rule synthesis
/// when independent read-only probes confirm a zero-day Azure resource exposure.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AutonomousReplayBacktestInput {
    pub episode_id: String,
    pub replay_true_positives: usize,
    pub replay_false_positives: usize,
    pub replay_total_benign: usize,
}

/// Request payload for `run_autonomous_hot_causal_protection_cycle`.
#[derive(Clone, Debug)]
pub struct AutonomousHotCausalCycleRequest {
    pub snapshot: SubscriptionSecuritySnapshot,
    pub guard_states: BTreeMap<String, Option<bool>>,
    pub telemetry_pairs: Vec<AzureSecurityCausalPairInput>,
    pub seed_probe_outcomes: Vec<AzureReadOnlyProbeOutcomeContract>,
    pub observer_elapsed_seconds: f64,
    pub observer_covered_seconds: f64,
    pub observer_poll_interval_seconds: f64,
    pub observer_has_error: bool,
    pub observer_lineage_valid: bool,
    pub historical_residuals: Vec<f64>,
    /// When true, executes planned read-only Azure ARM probes automatically in Sweep #2 (`Vidar`).
    pub execute_live_probes: bool,
    pub arm_base_override: Option<String>,
    pub allow_loopback_arm: bool,
    /// Optional Operator Service base URL (`http://...` or `https://...`) to push the verified projection.
    pub operator_base_url: Option<String>,
    pub operator_sync_token: Option<String>,
    pub replay_backtest: Option<AutonomousReplayBacktestInput>,
}

/// Complete audit receipt returned by one autonomous 6-agent HOT × Causality protection cycle.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AutonomousHotCausalCycleResult {
    pub subscription_id: String,
    pub sweeps_executed: u8,
    pub sweep1_predictions_count: usize,
    pub probes_planned_count: usize,
    pub probes_executed_count: usize,
    pub probe_budget_exhausted: bool,
    pub final_report: AzureResourceHotCausalReportContract,
    pub sweep_drift: AzureHotCausalDriftContract,
    pub synthesized_candidate: Option<GovernanceCandidateRecord>,
    pub operator_projection_synced: bool,
    pub agent_handoffs: Vec<AgentHandoffReceipt>,
    pub cycle_digest: String,
    pub execution_authority: bool,
    pub self_reward: f64,
    pub phenomenal_consciousness_proven: bool,
}

impl AutonomousHotCausalCycleResult {
    #[must_use]
    pub fn invariants_hold(&self) -> bool {
        !self.execution_authority
            && self.self_reward.is_finite()
            && self.self_reward == 0.0
            && !self.phenomenal_consciousness_proven
            && self.sweeps_executed >= 1
            && self.final_report.invariants_hold()
            && self
                .agent_handoffs
                .iter()
                .all(|h| !h.execution_authority && h.self_reward_zero)
    }
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Strict SSRF-hardened Operator sync URL validator (`AZHC-W2-05`):
/// rejects userinfo (`@`), query/fragment (`?`/`#`), cloud metadata IPs (`169.254.169.254`,
/// `168.63.129.16`, `metadata.google.internal`), and plain HTTP to non-loopback hosts.
pub fn validate_operator_sync_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty()
        || trimmed.len() > 256
        || trimmed.contains('@')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains('\\')
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if let Some(r) = lower.strip_prefix("http://") {
        // Plain HTTP is strictly limited to loopback origins with an explicit port or host boundary.
        let is_loopback = r.starts_with("127.0.0.1:")
            || r == "127.0.0.1"
            || r.starts_with("localhost:")
            || r == "localhost"
            || r.starts_with("[::1]:")
            || r == "[::1]";
        if !is_loopback {
            return None;
        }
        r
    } else {
        return None;
    };
    let authority = rest.split('/').next().unwrap_or("");
    let host = if authority.starts_with('[') {
        authority
            .split(']')
            .next()
            .unwrap_or("")
            .trim_start_matches('[')
    } else {
        authority.split(':').next().unwrap_or("")
    };
    let is_plain_loopback =
        matches!(host, "127.0.0.1" | "localhost" | "::1");
    if host.is_empty()
        || (!is_plain_loopback
            && fdai_domain_core::azure_resource_hot_causal_shield::is_obfuscated_private_or_metadata_ip(
                host,
            ))
        || host == "169.254.169.254"
        || host == "168.63.129.16"
        || host == "metadata.google.internal"
        || host.starts_with("169.254.")
        || host == "0.0.0.0"
        || host == "::"
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// Pushes a verified, invariant-checked HOT × Causality report to `operator-service`
/// (`/api/v1/operator/security/subscription-shield/hot-causal/sync`). Never fails the local cycle.
pub async fn push_hot_causal_report_to_operator(
    operator_base_url: &str,
    sync_token: &str,
    report: &AzureResourceHotCausalReportContract,
) -> bool {
    if !report.invariants_hold() || sync_token.trim().is_empty() {
        return false;
    }
    let Some(base) = validate_operator_sync_url(operator_base_url) else {
        return false;
    };
    let url = format!("{base}/api/v1/operator/security/subscription-shield/hot-causal/sync");
    let Ok(body_bytes) = fdai_http_runtime::serde_json::to_vec(report) else {
        return false;
    };
    if body_bytes.len() > MAX_OPERATOR_SYNC_BODY_BYTES {
        return false;
    }
    let https = HttpsConnectorBuilder::new()
        .with_webpki_roots()
        .https_or_http()
        .enable_http1()
        .build();
    let client: Client<_, Full<Bytes>> = Client::builder(TokioExecutor::new()).build(https);
    let Ok(req) = Request::builder()
        .method(Method::POST)
        .uri(&url)
        .header("content-type", "application/json")
        .header(HEADER_OPERATOR_TOKEN, sync_token.trim())
        .body(Full::new(Bytes::from(body_bytes)))
    else {
        return false;
    };
    matches!(
        tokio::time::timeout(OPERATOR_SYNC_TIMEOUT, client.request(req)).await,
        Ok(Ok(resp)) if resp.status() == fdai_http_runtime::axum::http::StatusCode::OK
    )
}

/// Executes the full autonomous 6-agent HOT × Causality prediction → read-only probe verification →
/// H2 re-convergence → Pearl Rung-2 Min-Cut coverage → candidate synthesis → Operator sync cycle.
pub async fn run_autonomous_hot_causal_protection_cycle(
    req: AutonomousHotCausalCycleRequest,
    calibration: &mut HotDomainCalibrationState,
    negative_ledger: &mut NegativeConformanceLedger,
    next_ticket_id: &mut u64,
) -> AutonomousHotCausalCycleResult {
    let now_ms = now_unix_ms();
    let sub_id = req.snapshot.subscription_id.clone();
    let mut handoffs: Vec<AgentHandoffReceipt> = Vec::with_capacity(6);

    // Pre-allocate Two-Phase HOT forecast ticket before Sweep #1
    let sweep1_ticket_id = *next_ticket_id;
    *next_ticket_id = next_ticket_id.saturating_add(1).max(1);

    // Step 1: Heimdall (Observer Health) + Step 2: Odin (Sweep #1 HOT x Causality Prediction)
    let sweep1_input = AzureResourceHotCausalInput {
        snapshot: req.snapshot.clone(),
        guard_states: req.guard_states.clone(),
        telemetry_pairs: req.telemetry_pairs.clone(),
        probe_outcomes: req.seed_probe_outcomes.clone(),
        observer_elapsed_seconds: req.observer_elapsed_seconds,
        observer_covered_seconds: req.observer_covered_seconds,
        observer_poll_interval_seconds: req.observer_poll_interval_seconds,
        observer_has_error: req.observer_has_error,
        observer_lineage_valid: req.observer_lineage_valid,
        historical_residuals: req.historical_residuals.clone(),
        pre_register_ticket_id: Some(sweep1_ticket_id),
        now_unix_ms: now_ms,
    };
    let sweep1_report =
        evaluate_azure_resource_hot_causal_shield(&sweep1_input, calibration, negative_ledger);

    handoffs.push(AgentHandoffReceipt {
        step_index: 1,
        subscription_id: sub_id.clone(),
        recorded_at_ms: now_ms,
        agent_name: String::from("Heimdall"),
        role_slug: String::from("observer_health_watchdog"),
        event_topic: String::from("fdai.security.azure.observer.health.v1"),
        summary_ko: format!(
            "구독 `{sub_id}` Azure 리소스 {}건 관측 건강도 검사 완료 (epistemic={}, coverage={:.1}%).",
            sweep1_report.evaluated_resources_count,
            sweep1_report.epistemic_empty_status,
            sweep1_report.observer_health.coverage_ratio * 100.0
        ),
        execution_authority: false,
        self_reward_zero: true,
    });

    handoffs.push(AgentHandoffReceipt {
        step_index: 2,
        subscription_id: sub_id.clone(),
        recorded_at_ms: now_ms,
        agent_name: String::from("Odin"),
        role_slug: String::from("hot_causal_predictor"),
        event_topic: String::from("fdai.security.azure.hot_causal.predicted.v1"),
        summary_ko: format!(
            "Sweep #1 HOTx인과 예측 {}건 도출 (ToT 활성 {}건, 사전등록 티켓 #{sweep1_ticket_id}, 읽기전용 프로브 {}건 자동 계획).",
            sweep1_report.predictions.len(),
            sweep1_report.tot_triggered_count,
            sweep1_report.probe_plans.len()
        ),
        execution_authority: false,
        self_reward_zero: true,
    });

    // Step 3: Vidar (Autonomous Zero-Mutation Read-Only Probe Execution)
    let mut combined_probes = req.seed_probe_outcomes;
    let (executed_live_probes, probe_budget_exhausted) =
        if req.execute_live_probes && !sweep1_report.probe_plans.is_empty() {
            execute_azure_readonly_probes_live(
                &sub_id,
                &sweep1_report.probe_plans,
                req.arm_base_override.as_deref(),
                req.allow_loopback_arm,
            )
            .await
        } else {
            (Vec::new(), false)
        };
    let probes_executed_count = executed_live_probes.len();
    combined_probes.extend(executed_live_probes);

    handoffs.push(AgentHandoffReceipt {
        step_index: 3,
        subscription_id: sub_id.clone(),
        recorded_at_ms: now_unix_ms(),
        agent_name: String::from("Vidar"),
        role_slug: String::from("readonly_probe_verifier"),
        event_topic: String::from("fdai.security.azure.readonly_probes.observed.v1"),
        summary_ko: format!(
            "무변경 읽기전용 프로브 {}건 실행 완료 (총 관측 증적 {}건, budget_exhausted={}, 쓰기 권한 0%).",
            probes_executed_count,
            combined_probes.len(),
            probe_budget_exhausted
        ),
        execution_authority: false,
        self_reward_zero: true,
    });

    // Step 4: Forseti (Sweep #2 HOT H2 Re-Convergence + Pearl Rung-2 Min-Cut Coverage)
    let (sweeps_executed, final_report) = if probes_executed_count > 0 {
        // Hardened (`AZHC-W2-10`): cancel Sweep #1's superseded inflight ticket so the 16-slot ring never starves.
        let _ = calibration.cancel_pre_step_ticket(sweep1_ticket_id);
        let sweep2_now_u64 = now_unix_ms();
        let sweep2_now_i64 = i64::try_from(sweep2_now_u64).unwrap_or(i64::MAX);
        let mut sweep2_snapshot = req.snapshot;
        // Advance `as_of` cutoff to current post-probe verification wall clock (never trusting future timestamps)
        if sweep2_now_i64 > sweep2_snapshot.observed_at_ms {
            sweep2_snapshot.observed_at_ms = sweep2_now_i64;
        }
        let sweep2_ticket_id = *next_ticket_id;
        *next_ticket_id = next_ticket_id.saturating_add(1).max(1);
        let sweep2_input = AzureResourceHotCausalInput {
            snapshot: sweep2_snapshot,
            guard_states: req.guard_states,
            telemetry_pairs: req.telemetry_pairs,
            probe_outcomes: combined_probes,
            observer_elapsed_seconds: req.observer_elapsed_seconds,
            observer_covered_seconds: req.observer_covered_seconds,
            observer_poll_interval_seconds: req.observer_poll_interval_seconds,
            observer_has_error: req.observer_has_error,
            observer_lineage_valid: req.observer_lineage_valid,
            historical_residuals: req.historical_residuals,
            pre_register_ticket_id: Some(sweep2_ticket_id),
            now_unix_ms: sweep2_now_u64,
        };
        (
            2_u8,
            evaluate_azure_resource_hot_causal_shield(&sweep2_input, calibration, negative_ledger),
        )
    } else {
        (1_u8, sweep1_report.clone())
    };
    let sweep_drift = diff_azure_hot_causal_reports(&sweep1_report, &final_report);

    handoffs.push(AgentHandoffReceipt {
        step_index: 4,
        subscription_id: sub_id.clone(),
        recorded_at_ms: now_unix_ms(),
        agent_name: String::from("Forseti"),
        role_slug: String::from("hot_h2_risk_gate_and_mincut"),
        event_topic: String::from("fdai.security.azure.hot_causal.converged.v1"),
        summary_ko: format!(
            "Sweep #{sweeps_executed} H2 재수렴 완료: 프로브 확정 {}건, 반증 {}건, Pearl Rung-2 Min-Cut 최대 위험 감축 {:.1}% (Shadow·HIL 전용).",
            final_report.probe_confirmed_count,
            final_report.probe_falsified_count,
            final_report.predicted_coverage_ratio_pct
        ),
        execution_authority: false,
        self_reward_zero: true,
    });

    // Step 5: Norns -> Mimir -> Var (Self-Evolving Candidate Rule Synthesis with dedicated pre-registered backtest ticket)
    let mut synthesized_candidate: Option<GovernanceCandidateRecord> = None;
    if let Some(bt) = req.replay_backtest {
        let ep_safe = !bt.episode_id.trim().is_empty()
            && bt.episode_id.len() <= 128
            && !bt.episode_id.contains("..")
            && bt
                .episode_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
        if final_report.probe_confirmed_count > 0 && ep_safe {
            let confirmed_conf = final_report
                .predictions
                .iter()
                .filter(|p| p.probe_verified_confirmed)
                .map(|p| p.s1_confidence)
                .fold(0.80_f64, f64::max)
                .clamp(0.55, 0.95);
            let cand_ticket_id = *next_ticket_id;
            *next_ticket_id = next_ticket_id.saturating_add(1).max(1);
            let backtest_now_ms = now_unix_ms();
            let backtest_ticket =
                fdai_contracts::higher_order_monitor::HotPreRegistrationTicketContract {
                    ticket_id: cand_ticket_id,
                    domain_slug: calibration.domain_slug.clone(),
                    target_scope: sub_id.clone(),
                    action_type_id: String::from("rule.candidate.shadow_backtest"),
                    pre_registered_s1_conf: confirmed_conf,
                    predicted_rel_gain: 0.85,
                    scenario_digest: final_report.receipt_digest.clone(),
                    registered_unix_ms: backtest_now_ms,
                    ttl_ms: 1_800_000,
                    execution_authority: false,
                };
            if calibration.register_pre_step_ticket(backtest_ticket, backtest_now_ms) {
                let (cand, _settle) = synthesize_unknown_vuln_rule_candidate_with_hot(
                    &bt.episode_id,
                    &["azure_resource", "hot_metacognition", "temporal_causality"],
                    &sub_id,
                    bt.replay_true_positives,
                    bt.replay_false_positives,
                    bt.replay_total_benign,
                    cand_ticket_id,
                    confirmed_conf,
                    backtest_now_ms,
                    calibration,
                    negative_ledger,
                );
                if let Ok(rec) = register_candidate_for_governance_workbench(
                    &cand,
                    &bt.episode_id,
                    &sub_id,
                    i64::try_from(backtest_now_ms).unwrap_or(1),
                ) {
                    synthesized_candidate = Some(rec);
                }
            }
        }
    }

    handoffs.push(AgentHandoffReceipt {
        step_index: 5,
        subscription_id: sub_id.clone(),
        recorded_at_ms: now_unix_ms(),
        agent_name: String::from("Norns->Mimir->Var"),
        role_slug: String::from("candidate_rule_synthesizer"),
        event_topic: String::from("fdai.governance.rule_candidate.evaluated.v1"),
        summary_ko: if let Some(ref c) = synthesized_candidate {
            format!(
                "백테스트 검증 완료 미지 취약점 후보 규칙 `{}` (`origin=candidate`, Shadow) 생성 - Var HIL 심사 대기.",
                c.candidate_id
            )
        } else {
            String::from("신규 후보 규칙 승격 조건 미해당 또는 백테스트 대기 (자동 승격 금지 준수).")
        },
        execution_authority: false,
        self_reward_zero: true,
    });

    // Step 6: Saga (Audit Receipt & Read-Only Operator Projection Sync)
    let operator_projection_synced = match (
        req.operator_base_url.as_deref(),
        req.operator_sync_token.as_deref(),
    ) {
        (Some(base), Some(tok)) => {
            push_hot_causal_report_to_operator(base, tok, &final_report).await
        }
        _ => false,
    };

    handoffs.push(AgentHandoffReceipt {
        step_index: 6,
        subscription_id: sub_id.clone(),
        recorded_at_ms: now_unix_ms(),
        agent_name: String::from("Saga"),
        role_slug: String::from("audit_and_projection_ledger"),
        event_topic: String::from("fdai.audit.azure.hot_causal.cycle_recorded.v1"),
        summary_ko: format!(
            "불변식 검증({}) 및 Operator 읽기전용 투영 동기화({}) 기록 완료.",
            final_report.invariants_hold(),
            operator_projection_synced
        ),
        execution_authority: false,
        self_reward_zero: true,
    });

    let cycle_digest = compute_hot_canonical_digest_hex(&[
        ("sub", &sub_id),
        ("sweeps", &sweeps_executed.to_string()),
        ("probes_exec", &probes_executed_count.to_string()),
        ("final_receipt", &final_report.receipt_digest),
    ]);

    AutonomousHotCausalCycleResult {
        subscription_id: sub_id,
        sweeps_executed,
        sweep1_predictions_count: sweep1_report.predictions.len(),
        probes_planned_count: sweep1_report.probe_plans.len(),
        probes_executed_count,
        probe_budget_exhausted,
        final_report,
        sweep_drift,
        synthesized_candidate,
        operator_projection_synced,
        agent_handoffs: handoffs,
        cycle_digest,
        execution_authority: false,
        self_reward: 0.0,
        phenomenal_consciousness_proven: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::subscription_security::{SecurityEdge, SecurityNode, SecurityNodeKind, SecurityRelation};
    use fdai_domain_core::azure_resource_hot_causal_shield::AZURE_HOT_CAUSAL_DOMAIN_SLUG;
    use fdai_http_runtime::axum::{routing::get, Json, Router};
    use fdai_http_runtime::serde_json::json;

    #[tokio::test]
    async fn autonomous_6_agent_cycle_predicts_executes_live_readonly_probes_and_syncs_operator(
    ) -> Result<(), String> {
        // Spin up a loopback mock Azure ARM read-only server confirming Key Vault purgeProtection=false
        let mock_arm = Router::new()
            .route(
                "/subscriptions/sub-live-01/resourceGroups/rg-sec/providers/Microsoft.KeyVault/vaults/kv-prod-01",
                get(|| async {
                    Json(json!({
                        "properties": {
                            "enablePurgeProtection": false,
                            "publicNetworkAccess": "Enabled"
                        }
                    }))
                }),
            )
            .fallback(get(|| async { Json(json!({ "value": [] })) }));

        let arm_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("arm bind: {e}"))?;
        let arm_addr = arm_listener.local_addr().map_err(|e| e.to_string())?;
        tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(arm_listener, mock_arm).await;
        });

        // Spin up a loopback mock Operator Service projection sync endpoint
        let mock_op = Router::new().route(
            "/api/v1/operator/security/subscription-shield/hot-causal/sync",
            fdai_http_runtime::axum::routing::post(|| async { Json(json!({ "status": "synced" })) }),
        );
        let op_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| format!("op bind: {e}"))?;
        let op_addr = op_listener.local_addr().map_err(|e| e.to_string())?;
        tokio::spawn(async move {
            let _ = fdai_http_runtime::axum::serve(op_listener, mock_op).await;
        });

        let mut snap = SubscriptionSecuritySnapshot::new("sub-live-01", i64::try_from(now_unix_ms()).unwrap_or(1_760_000_000_000));
        snap.freshness_seconds = 10;
        let kv_id = "/subscriptions/sub-live-01/resourceGroups/rg-sec/providers/Microsoft.KeyVault/vaults/kv-prod-01";
        snap.nodes = vec![
            SecurityNode {
                is_crown_jewel: true,
                purge_protection_enabled: true,
                resource_lock_can_not_delete: true,
                public_network_access_enabled: false,
                azure_policy_guardrail_enabled: false,
                ..SecurityNode::hardened_default(
                    kv_id,
                    SecurityNodeKind::KeyVault,
                    "security.key-vault",
                    "rg-sec",
                    "kv-prod-01",
                )
            },
        ];
        snap.edges = vec![SecurityEdge {
            from: String::from(kv_id),
            to: String::from(kv_id),
            relation: SecurityRelation::CanReadSecret,
            detail: String::from("Self-check edge"),
            port: None,
            privilege_level: String::from("secret_read"),
        }];

        // Mark guard as Unknown so HOT ToT triggers autonomous read-only Key Vault probe!
        let mut guards = BTreeMap::new();
        guards.insert(format!("{kv_id}::kv_purge_protection_and_pe"), None);

        let req = AutonomousHotCausalCycleRequest {
            snapshot: snap,
            guard_states: guards,
            telemetry_pairs: Vec::new(),
            seed_probe_outcomes: Vec::new(),
            observer_elapsed_seconds: 3600.0,
            observer_covered_seconds: 3600.0,
            observer_poll_interval_seconds: 60.0,
            observer_has_error: false,
            observer_lineage_valid: true,
            historical_residuals: vec![0.05, 0.08, 0.09, 0.11],
            execute_live_probes: true,
            arm_base_override: Some(format!("http://{arm_addr}")),
            allow_loopback_arm: true,
            operator_base_url: Some(format!("http://{op_addr}")),
            operator_sync_token: Some(String::from("op-sync-secret")),
            replay_backtest: Some(AutonomousReplayBacktestInput {
                episode_id: String::from("ep-live-kv-01"),
                replay_true_positives: 12,
                replay_false_positives: 0,
                replay_total_benign: 35,
            }),
        };

        let mut cal = HotDomainCalibrationState::new(AZURE_HOT_CAUSAL_DOMAIN_SLUG);
        let mut neg = NegativeConformanceLedger::default();
        let mut next_tid = 1_u64;

        let res = run_autonomous_hot_causal_protection_cycle(
            req,
            &mut cal,
            &mut neg,
            &mut next_tid,
        )
        .await;

        assert!(res.invariants_hold());
        assert_eq!(res.sweeps_executed, 2);
        assert!(res.probes_executed_count >= 1);
        assert_eq!(res.agent_handoffs.len(), 6);
        assert!(res.final_report.probe_confirmed_count >= 1);
        assert!(res
            .final_report
            .predictions
            .iter()
            .any(|p| p.target_resource_id == kv_id
                && p.probe_verified_confirmed
                && p.causal_grade == "interventional_verified"));
        assert!(res.synthesized_candidate.is_some());
        assert!(res.operator_projection_synced);
        assert!(!res.probe_budget_exhausted);
        // AZHC-W2-10: Sweep #1 ticket (#1) was cancelled when Sweep #2 superseded it (no ring leak)
        assert!(!cal.inflight_tickets.iter().any(|t| t.ticket_id == 1));
        // AZHC-W2-14: Every handoff carries subscription_id + recorded_at_ms
        assert!(res
            .agent_handoffs
            .iter()
            .all(|h| h.subscription_id == "sub-live-01" && h.recorded_at_ms > 0));
        // AZHC-W2-05: SSRF guard blocks IMDS, WireServer, userinfo `@`, query/fragment, and non-loopback HTTP
        assert!(validate_operator_sync_url("http://169.254.169.254").is_none());
        assert!(validate_operator_sync_url("https://169.254.169.254").is_none());
        assert!(validate_operator_sync_url("https://168.63.129.16").is_none());
        assert!(validate_operator_sync_url("https://metadata.google.internal").is_none());
        assert!(validate_operator_sync_url("https://127.0.0.1@169.254.169.254").is_none());
        assert!(validate_operator_sync_url("http://evil.example.com").is_none());
        assert!(validate_operator_sync_url("http://127.0.0.1:8080").is_some());
        assert!(validate_operator_sync_url("https://operator.fdai.internal").is_some());
        Ok(())
    }
}
