//! SRP submodule extracted from `domains::chat` (`chat_surfaces`).

use super::*;

/// Determine whether the 3-hop Resource Relationship Graph (`topo-3hop`) is contextually relevant
/// to this turn. Prevents dumping an unrelated topology graph onto IAM user-account, HIL approval,
/// cost/telemetry, governance-rule, audit-log, code-security, blocked, or simple count questions.
pub(super) fn should_render_topology_graph_for_turn(
    req: &ParsedStreamRequest,
    ev: Option<&ChatDbEvidence>,
    tools: &AutonomousToolBundle,
) -> bool {
    if !req.include_visuals
        || req.mutation_blocked
        || is_clean_conversational_or_meta_prompt(&req.prompt)
    {
        return false;
    }
    let prompt = req.prompt.trim();
    if prompt.is_empty() {
        return false;
    }
    let low = prompt.to_ascii_lowercase();

    // 0. Unmeasured live telemetry & non-Azure clouds NEVER warrant a resource relationship graph.
    let is_unmeasured_telemetry_or_non_azure = is_non_azure_cloud_query(prompt)
        || prompt.contains("실시간")
        || prompt.contains("대역폭")
        || prompt.contains("커넥션 풀")
        || prompt.contains("이그레스")
        || prompt.contains("비용")
        || prompt.contains("과금")
        || prompt.contains("청구")
        || prompt.contains("예산")
        || prompt.contains("가용률")
        || prompt.contains("에러율")
        || prompt.contains("복제 지연")
        || prompt.contains("사용률")
        || prompt.contains("저장 용량")
        || prompt.contains("데이터 용량")
        || prompt.contains("잔여 용량")
        || prompt.contains("패킷 드롭")
        || prompt.contains("스로틀링")
        || prompt.contains("타임아웃")
        || prompt.contains("왕복 지연")
        || prompt.contains("오토스케일")
        || low.contains("egress")
        || low.contains("cost")
        || low.contains("billing")
        || low.contains("spend")
        || low.contains("budget")
        || low.contains("invoice")
        || low.contains("iops")
        || low.contains("mbps")
        || low.contains("gbps")
        || low.contains("bandwidth")
        || low.contains("qps")
        || low.contains("latency")
        || low.contains("p99")
        || low.contains("p50")
        || low.contains("response time")
        || low.contains("sla")
        || low.contains("vram")
        || low.contains("free disk")
        || low.contains("disk space")
        || low.contains("packet drop")
        || low.contains("retransmission")
        || low.contains("query execution duration")
        || low.contains("query duration")
        || low.contains("container restarts")
        || low.contains("pod restart")
        || low.contains("timeout")
        || low.contains("requests per second")
        || low.contains("pull latency")
        || low.contains("throttl")
        || low
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| matches!(w, "rps" | "rtt" | "tps"))
        || low.contains("replication lag")
        || low.contains("connection count");
    if is_unmeasured_telemetry_or_non_azure {
        return false;
    }

    // 1. Explicit topology / relationship / lineage / blast-radius / RCA intent always warrants the graph.
    let explicit_topo_intent = [
        "관계",
        "계통",
        "연결",
        "토폴로지",
        "그래프",
        "의존",
        "종속",
        "영향 범위",
        "영향도",
        "연쇄",
        "파급",
        "영향 경로",
        "전파 경로",
        "통신 경로",
        "네트워크 경로",
        "아키텍처",
        "구성도",
        "시각화",
        "피어링",
        "네트워크 토폴로지",
        "네트워크 구조",
        "네트워크 영향",
        "네트워크 문제",
        "서브넷",
        "브이넷",
        "대역 겹치",
        "고립",
        "단절",
        "원인 분석",
        "근본 원인",
    ]
    .iter()
    .any(|k| prompt.contains(k))
        || [
            "topology",
            "graph",
            "lineage",
            "relationship",
            "dependenc",
            "connected",
            "isolated",
            "broken link",
            "blast radius",
            "cascade",
            "peering",
            "vnet",
            "subnet",
            "cidr",
            "architecture",
            "diagram",
            "visual",
            "root cause",
            "rca",
            "/ontology",
        ]
        .iter()
        .any(|k| low.contains(k));

    if explicit_topo_intent {
        // If K8s workload probe already renders its dedicated `k8s-workload-topo`, avoid duplicate graph
        // unless user explicitly asked for multi-hop / ontology graph.
        if tools.k8s_report.is_some()
            && !prompt.contains("온톨로지")
            && !low.contains("ontology")
            && !low.contains("3-hop")
        {
            return false;
        }
        return true;
    }

    // 2. Deep network posture probe warrants a topology graph ONLY when not a plain list/name/count query.
    let is_plain_name_or_list_query = (prompt.contains("이름")
        || prompt.contains("목록")
        || prompt.contains("몇 개")
        || prompt.contains("몇개")
        || prompt.contains("무엇이야")
        || prompt.contains("뭐야")
        || prompt.contains("제외하고")
        || low.contains("list the ")
        || low.contains("name the ")
        || low.contains("names")
        || low.contains("how many"))
        && !prompt.contains("영향")
        && !prompt.contains("피어링")
        && !prompt.contains("브이넷")
        && !prompt.contains("대역 겹치")
        && !low.contains("cidr")
        && !low.contains("vnet")
        && !low.contains("overlap")
        && !low.contains("impact");
    if tools.network_report.is_some() && !is_plain_name_or_list_query {
        return true;
    }

    // 3. Dedicated K8s workload topology already handles K8s graph rendering.
    if tools.k8s_report.is_some() {
        return false;
    }

    // 4. Non-topology operational ledgers & boundaries should NEVER show a resource relationship graph.
    let is_non_topo_ledger = is_iam_identity_prompt(prompt)
        || is_code_security_prompt(prompt)
        || is_governance_rag_prompt(prompt)
        || is_rule_prompt(prompt)
        || is_non_azure_cloud_query(prompt)
        || prompt.contains("승인 대기")
        || prompt.contains("승인대기")
        || prompt.contains("안전장치")
        || prompt.contains("비용")
        || prompt.contains("과금")
        || prompt.contains("요금")
        || prompt.contains("예산")
        || prompt.contains("감사")
        || prompt.contains("시퀀스")
        || prompt.contains("프레임워크")
        || prompt.contains("실시간")
        || low.contains("hil")
        || low.contains("approval")
        || low.contains("safeguard")
        || low.contains("cost")
        || low.contains("billing")
        || low.contains("spend")
        || low.contains("finops")
        || low.contains("audit")
        || low.contains("sequence")
        || low.contains("/trace")
        || low.contains("/approvals")
        || low.contains("framework control")
        || low.contains("latency")
        || low.contains("p99")
        || low.contains("cpu")
        || low.contains("memory");
    if is_non_topo_ledger {
        return false;
    }

    // 5. Simple count/inventory-number questions do not need a node-edge graph.
    let is_count_only = (prompt.contains("몇 개")
        || prompt.contains("몇개")
        || prompt.contains("몇 건")
        || prompt.contains("몇건")
        || prompt.contains("몇 대")
        || prompt.contains("몇대")
        || prompt.contains("총 개수")
        || prompt.contains("총 몇")
        || low.contains("how many")
        || low.contains("total count"))
        && !prompt.contains("영향")
        && !low.contains("impact");
    if is_count_only {
        return false;
    }

    // 6. Concrete named RG / incident / resource drill-down with impact or structural context.
    //    If an explicit RG name was asked but does NOT exist in observed_resource_groups (e.g. rg-ghost-prod-404), never show a graph.
    let explicit_rgs = extract_explicit_rg_filters(prompt);
    if !explicit_rgs.is_empty() {
        let rg_exists = ev.is_some_and(|e| {
            explicit_rgs.iter().any(|req_rg| {
                e.observed_resource_groups
                    .iter()
                    .any(|g| g.name.eq_ignore_ascii_case(req_rg))
            })
        });
        if !rg_exists {
            return false;
        }
    }
    let has_specific_rg = !explicit_rgs.is_empty() && !is_plain_name_or_list_query;
    let has_specific_entity = !is_plain_name_or_list_query
        && low
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
            .any(|tok| {
                [
                    "aks-", "pe-", "psql-", "kv-", "vm-", "vnet-", "afw-", "nsg-", "ca-",
                ]
                .iter()
                .any(|pfx| tok.starts_with(pfx))
            });
    if (has_specific_rg || has_specific_entity)
        && ev.is_some_and(|e| {
            !e.matched_resources.is_empty()
                || !e.scoped_rg_resources.is_empty()
                || !e.state_anomalies.is_empty()
        })
    {
        return true;
    }

    false
}

pub(super) fn should_render_bitemporal_timeline_for_turn(req: &ParsedStreamRequest) -> bool {
    if !req.include_visuals || req.mutation_blocked {
        return false;
    }
    if is_rule_prompt(&req.prompt)
        || is_iam_identity_prompt(&req.prompt)
        || req.prompt.contains("승인 대기")
        || req.prompt.contains("감사 로그")
        || req.prompt.contains("비용")
        || req.prompt.contains("예산")
    {
        return false;
    }
    let q_low = req.prompt.to_ascii_lowercase();
    is_change_or_freshness_prompt(&req.prompt)
        || req.prompt.contains("변경")
        || req.prompt.contains("최근")
        || req.prompt.contains("이력")
        || req.prompt.contains("타임라인")
        || req.prompt.contains("신선도")
        || q_low.contains("diff")
        || q_low.contains("change")
        || q_low.contains("recent")
        || q_low.contains("timeline")
        || q_low.contains("freshness")
}

/// Assemble the 7-pillar FDAI Constitutional Control Plane bundle for SSE `constitutional` & persistence.
/// Skips expensive DB graph/bitemporal queries on non-operational greetings/identity turns (`constitutional_scope_skipped`).
pub(super) async fn build_constitutional_control_plane_bundle(
    db: &crate::db::DbHandle,
    req: &ParsedStreamRequest,
    answer_text: &str,
    ev: Option<&ChatDbEvidence>,
    tools: &AutonomousToolBundle,
    v_status: &str,
    t0_fast_path_used: bool,
) -> Value {
    if (ev.is_none() || is_clean_conversational_or_meta_prompt(&req.prompt))
        && tools.network_report.is_none()
        && tools.k8s_report.is_none()
        && !req.mutation_blocked
        && !req.tier.eq_ignore_ascii_case("t0")
    {
        let epistemic_ledger = build_epistemic_claim_ledger(0, 0, false, false, true);
        let accounting = build_complete_accounting_cursor(0, 0, &req.session_id);
        return json!({
            "constitution_version": "fdai-constitutional-command-deck-v1",
            "constitutional_scope_skipped": true,
            "execution_authority": false,
            "t0_fast_path_used": t0_fast_path_used,
            "epistemic_ledger": epistemic_ledger.to_json(),
            "accounting": accounting.to_json()
        });
    }

    let overlap_count = tools
        .network_report
        .as_ref()
        .map(|n| n.cidr_overlaps.len())
        .unwrap_or(0);
    let failed_pe_count = tools
        .network_report
        .as_ref()
        .map(|n| n.pe_failed.len() + n.pe_disconnected.len())
        .unwrap_or(0);
    let unprotected_subnet_count = tools
        .network_report
        .as_ref()
        .map(|n| {
            n.subnets_without_nsg
                .iter()
                .filter(|s| !s.is_azure_exempt)
                .count()
        })
        .unwrap_or(0);

    // Pillar 1: 3-hop recursive ontology graph + bitemporal 24h topology diff.
    // Only query and emit the Resource Relationship Graph / bitemporal timeline when situationally relevant.
    let want_topo_graph = should_render_topology_graph_for_turn(req, ev, tools);
    let want_bitemporal = should_render_bitemporal_timeline_for_turn(req);
    let seed_ids = if want_topo_graph {
        select_topology_seed_ids(&req.prompt, answer_text, ev, tools)
    } else {
        Vec::new()
    };
    let multihop_graph = if want_topo_graph && !seed_ids.is_empty() {
        query_multihop_ontology_graph(db, &seed_ids, 3).await
    } else {
        json!({ "available": false, "skipped_by_context_policy": true, "edges": [], "node_count": 0, "edge_count": 0 })
    };
    let bitemporal_diff = if want_bitemporal {
        query_bitemporal_topology_diff(db, 24).await
    } else {
        json!({ "available": false, "skipped_by_context_policy": true, "changed_resource_count": 0, "recent_changes": [] })
    };

    // Pillar 2: Pearl Rung 2/3 causal SCM + Copy-on-Write Digital Twin
    let causal_twin = run_causal_and_twin_analysis(
        &req.prompt,
        overlap_count,
        failed_pe_count,
        unprotected_subnet_count,
    );

    // Pillar 5: EpistemicClaimCategory7 + Source-Lineage Dedup + Subtractive Rubric + Accounting Cursor
    let observed_count = ev.map(|e| e.resources_total as usize).unwrap_or(0);
    let rule_verdict_count = tools.tool_cards.len();
    let v_passed = matches!(
        v_status,
        "v_claim_passed" | "v_claim_retried_passed" | "v_claim_soft_annotated" | "verified"
    );
    let mut epistemic_ledger = build_epistemic_claim_ledger(
        observed_count,
        rule_verdict_count,
        true,
        !causal_twin.twin_simulation.branches.is_empty(),
        v_passed,
    );
    let processed = ev.map(|e| e.matched_resources.len()).unwrap_or(0);
    let total = ev.map(|e| e.resources_total as usize).unwrap_or(processed);
    let accounting = build_complete_accounting_cursor(processed, total, &req.session_id);

    // Pillar 6: Scope-aware 6-agent Pantheon deliberation with genuine inter-domain trade-offs
    let pantheon_deliberation = run_real_pantheon_deliberation_with_scope(
        &req.prompt,
        overlap_count,
        failed_pe_count,
        unprotected_subnet_count,
        req.mutation_blocked,
        observed_count,
    );

    // Pillar 3: 7-Safeguard closed-loop ActionProposal (`execution_authority = false`)
    let blast_radius = overlap_count + failed_pe_count + unprotected_subnet_count;
    let action_summary = if blast_radius > 0 {
        format!(
            "Remediate verified posture drift (CIDR overlaps={overlap_count}, PE anomalies={failed_pe_count}, unprotected subnets={unprotected_subnet_count}) under HIL canary"
        )
    } else if req.mutation_blocked {
        format!(
            "Review operator mutation request in read-only proposal gate: {}",
            req.raw_prompt.chars().take(120).collect::<String>()
        )
    } else {
        String::from("Maintain continuous observation & attach Norns T0 shadow guard")
    };
    let action_proposal = build_seven_safeguard_action_proposal(
        &req.context,
        &action_summary,
        blast_radius,
        if req.mutation_blocked || blast_radius >= 10 {
            "A3"
        } else if blast_radius > 0 {
            "A2"
        } else {
            "A1"
        },
    );

    // Pillar 4: Norns T2->T0 OPA Rego Shadow rule distillation candidate
    let (rule_slug, rule_title, resource_kind, cond_summary) = if overlap_count > 0 {
        (
            "vnet-cidr-overlap-guard",
            "VNet CIDR Overlap Drift Guard",
            "microsoft.network/virtualnetworks",
            format!("cidr_overlaps == {overlap_count} > 0"),
        )
    } else if failed_pe_count > 0 {
        (
            "private-endpoint-health-guard",
            "Private Endpoint Disconnected/Failed Guard",
            "microsoft.network/privateendpoints",
            format!("failed_or_disconnected_pe == {failed_pe_count} > 0"),
        )
    } else if unprotected_subnet_count > 0 {
        (
            "subnet-nsg-coverage-guard",
            "Unprotected Subnet NSG Guard",
            "microsoft.network/virtualnetworks/subnets",
            format!("unprotected_subnets == {unprotected_subnet_count} > 0"),
        )
    } else {
        (
            "topology-drift-watch",
            "Bitemporal Topology Drift Watch",
            "ontology-resource",
            String::from("bitemporal_changed_24h > 0"),
        )
    };
    let norns_candidate =
        distill_norns_t0_rego_shadow_rule(rule_slug, rule_title, resource_kind, &cond_summary);

    // Higher-Order Thought (HOT) metacognitive binding for this turn (`execution_authority = false`).
    let observed_edges = multihop_graph
        .get("edge_count")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize
        + rule_verdict_count;
    let domain_brier_est = if v_passed { 0.10 } else { 0.32 };
    let hot_pre = evaluate_pre_reasoning_meta(
        &format!("s1-deck-{}", req.session_id),
        usize::from(observed_count > 0),
        1,
        observed_edges.min(4),
        if causal_twin.twin_simulation.branches.is_empty() {
            2
        } else {
            4
        },
        domain_brier_est,
        if req.tier.eq_ignore_ascii_case("t2") {
            3
        } else {
            1
        },
    );
    let turn_vclaim = VClaimVerdict {
        passed: v_passed,
        epistemic_mode: req.mode.clone(),
        violations: if v_passed {
            Vec::new()
        } else {
            vec![format!("vclaim_status:{v_status}")]
        },
        retry_guidance: String::new(),
        execution_authority: false,
    };
    let hot_seq = REQUEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let hot_binding = bind_turn_hot_verdict(
        &hot_pre,
        &turn_vclaim,
        epistemic_ledger.aggregate_confidence,
        usize::from(hot_pre.recommended_sweeps),
        domain_brier_est,
        hot_seq,
    );
    // Actively fold epistemic_ledger confidence/decision via subtractive HOT guard (non-cosmetic).
    epistemic_ledger.folded_confidence = epistemic_ledger
        .folded_confidence
        .min(hot_binding.calibrated_confidence);
    if hot_binding.misrepresentation_blocked {
        epistemic_ledger.rubric_decision = String::from("abstain");
        for reason in &hot_binding.reasons {
            if !epistemic_ledger.rubric_reasons.contains(reason) {
                epistemic_ledger.rubric_reasons.push(reason.clone());
            }
        }
    }
    let delib_conflicts = usize::from(pantheon_deliberation.has_tradeoff_conflict);
    let delib_hot = evaluate_deliberation_hot_meta(
        &req.session_id,
        pantheon_deliberation.agents.len(),
        delib_conflicts,
        epistemic_ledger.unique_claim_count,
        epistemic_ledger.claims.len().max(1),
        0,
        hot_pre.recommended_sweeps,
    );

    let preflight_cog = chat_ontology_cognitive_bridge::evaluate_chat_preflight_hot_and_rl(
        None,
        req,
        ev,
        tools,
        &multihop_graph,
    );

    json!({
        "constitution_version": "fdai-constitutional-command-deck-v1",
        "execution_authority": false,
        "t0_fast_path_used": t0_fast_path_used,
        "multihop_graph": multihop_graph,
        "bitemporal_diff": bitemporal_diff,
        "causal_twin": causal_twin.to_json(),
        "ontology_causal_graph": preflight_cog.ontology_causal.to_json(),
        "epistemic_ledger": epistemic_ledger.to_json(),
        "hot_monitor": {
            "preflight": preflight_cog.preflight_hot_json,
            "binding": hot_binding,
            "deliberation": delib_hot,
            "execution_authority": false,
            "phenomenal_consciousness_proven": false,
        },
        "sutton_rl_advisory": preflight_cog.sutton_rl_json,
        "accounting": accounting.to_json(),
        "pantheon_deliberation": pantheon_deliberation.to_json(),
        "action_proposal": action_proposal.to_json(),
        "norns_distill_candidate": norns_candidate.to_json(),
    })
}

pub(super) fn parse_graph_edges_from_value(graph: &Value) -> Vec<GraphEdgeInput> {
    graph
        .get("edges")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    let from_id = e.get("from_id").and_then(Value::as_str)?.trim().to_string();
                    let to_id = e.get("to_id").and_then(Value::as_str)?.trim().to_string();
                    if from_id.is_empty() || to_id.is_empty() {
                        return None;
                    }
                    Some(GraphEdgeInput {
                        root_id: e
                            .get("root_id")
                            .and_then(Value::as_str)
                            .unwrap_or(&from_id)
                            .to_string(),
                        from_id,
                        to_id,
                        link_type: e
                            .get("link_type")
                            .and_then(Value::as_str)
                            .unwrap_or("related")
                            .to_string(),
                        direction: e
                            .get("direction")
                            .and_then(Value::as_str)
                            .unwrap_or("outbound")
                            .to_string(),
                        hop_depth: e.get("hop_depth").and_then(Value::as_u64).unwrap_or(1) as usize,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Assemble Zero-Dependency Declarative AG-UI inline visual surfaces strictly from grounded
/// DB & deterministic analyzer receipts (never from LLM output; `execution_authority = false`).
pub(super) fn build_ag_ui_surfaces_for_turn(
    req: &ParsedStreamRequest,
    ev: Option<&ChatDbEvidence>,
    tools: &AutonomousToolBundle,
    constitutional: &Value,
) -> Vec<Value> {
    if !req.include_visuals
        || req.mutation_blocked
        || is_clean_conversational_or_meta_prompt(&req.prompt)
    {
        return Vec::new();
    }
    if constitutional
        .get("constitutional_scope_skipped")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Vec::new();
    }
    let now_kst = format_iso_utc_to_kst(&now_utc_iso());
    let mut surfaces: Vec<Value> = Vec::new();
    let p_low = req.prompt.to_ascii_lowercase();
    let is_non_inventory_ledger = is_iam_identity_prompt(&req.prompt)
        || is_code_security_prompt(&req.prompt)
        || is_governance_rag_prompt(&req.prompt)
        || is_rule_prompt(&req.prompt)
        || is_non_azure_cloud_query(&req.prompt)
        || req.prompt.contains("승인 대기")
        || req.prompt.contains("승인대기")
        || req.prompt.contains("비용")
        || req.prompt.contains("과금")
        || req.prompt.contains("청구")
        || req.prompt.contains("예산")
        || req.prompt.contains("대역폭")
        || req.prompt.contains("커넥션 풀")
        || req.prompt.contains("감사")
        || req.prompt.contains("인시던트")
        || req.prompt.contains("실시간")
        || req.prompt.contains("저장 용량")
        || req.prompt.contains("데이터 용량")
        || req.prompt.contains("잔여 용량")
        || req.prompt.contains("패킷 드롭")
        || req.prompt.contains("스로틀링")
        || req.prompt.contains("타임아웃")
        || req.prompt.contains("왕복 지연")
        || req.prompt.contains("오토스케일")
        || p_low.contains("hil")
        || p_low.contains("approval")
        || p_low.contains("cost")
        || p_low.contains("billing")
        || p_low.contains("budget")
        || p_low.contains("invoice")
        || p_low.contains("spend")
        || p_low.contains("audit")
        || p_low.contains("incident")
        || p_low.contains("latency")
        || p_low.contains("p99")
        || p_low.contains("iops")
        || p_low.contains("mbps")
        || p_low.contains("bandwidth")
        || p_low.contains("qps")
        || p_low.contains("free disk")
        || p_low.contains("disk space")
        || p_low.contains("packet drop")
        || p_low.contains("retransmission")
        || p_low.contains("query execution duration")
        || p_low.contains("query duration")
        || p_low.contains("container restarts")
        || p_low.contains("pod restart")
        || p_low.contains("timeout")
        || p_low.contains("requests per second")
        || p_low.contains("pull latency")
        || p_low.contains("throttl")
        || p_low.contains("connection count")
        || p_low.contains("cpu")
        || p_low.contains("memory");

    // 0. Kubernetes / AKS Workload Relationship Graph & Pod Posture Bars (when K8s probe ran
    //    AND the prompt explicitly asks about pods, workloads, topology, lineage, or cluster structure).
    let wants_k8s_topo = req.prompt.contains("파드")
        || req.prompt.contains("포드")
        || req.prompt.contains("디플로이먼트")
        || req.prompt.contains("관계")
        || req.prompt.contains("계통")
        || req.prompt.contains("토폴로지")
        || req.prompt.contains("연결")
        || req.prompt.contains("의존")
        || req.prompt.contains("구조")
        || p_low.contains("pod")
        || p_low.contains("deployment")
        || p_low.contains("topology")
        || p_low.contains("lineage")
        || p_low.contains("dependenc")
        || p_low.contains("crashloop")
        || p_low.contains("oomkill");
    if let Some(k8s) = tools.k8s_report.as_ref() {
        if !is_non_inventory_ledger && wants_k8s_topo {
            let k8s_edges = k8s.to_ag_ui_graph_edges(&req.prompt);
            if let Some(s) = build_topology_graph_surface("k8s-workload-topo", &k8s_edges, &now_kst)
            {
                surfaces.push(s.to_json());
            }
        }
        if !is_non_inventory_ledger {
            let k8s_bars = k8s.to_ag_ui_metric_bars();
            if let Some(s) = build_metric_bar_chart_surface(
                "k8s-workload-bars",
                "AKS · Kubernetes 워크로드 실측 분포",
                "AKS & Kubernetes Workload Posture",
                "PowerState(Running/Stopped) + Pod Ready/이상 실측 (중지 클러스터 Pod는 미관측 표시)",
                "Live AKS powerState + Pod readiness (pods on stopped clusters shown as unmeasured)",
                &k8s_bars,
                &now_kst,
            ) {
                surfaces.push(s.to_json());
            }
        }
    }

    // 1. 3-hop Resource Relationship Graph — ONLY when situationally relevant to the prompt.
    let render_topo_3hop = should_render_topology_graph_for_turn(req, ev, tools);
    if render_topo_3hop {
        if let Some(mg) = constitutional.get("multihop_graph") {
            let edges = parse_graph_edges_from_value(mg);
            if let Some(s) = build_topology_graph_surface("topo-3hop", &edges, &now_kst) {
                surfaces.push(s.to_json());
            }
        }
    }

    // 2. Network CIDR Overlap Map + Network/Inventory Metric Bar Chart
    if let Some(net) = tools
        .network_report
        .as_ref()
        .filter(|_| !is_non_inventory_ledger)
    {
        if render_topo_3hop {
            if let Some(s) =
                build_cidr_overlap_map_surface("cidr-overlap", &net.cidr_overlaps, &now_kst)
            {
                surfaces.push(s.to_json());
            }
        }
        let unprot_cnt = net
            .subnets_without_nsg
            .iter()
            .filter(|s| !s.is_azure_exempt)
            .count();
        let net_items = vec![
            MetricBarItem {
                id: String::from("vnets"),
                label: String::from("VNet 총계"),
                value: Some(net.vnets_total as f64),
                measured: true,
                unit: String::from("건"),
                tone: String::from("neutral"),
                detail: format!("DDoS 보호 {}건", net.vnets_ddos_enabled),
            },
            MetricBarItem {
                id: String::from("cidr_overlaps"),
                label: String::from("CIDR 중복 쌍"),
                value: Some(net.cidr_overlaps.len() as f64),
                measured: true,
                unit: String::from("쌍"),
                tone: if net.cidr_overlaps.is_empty() {
                    "ok"
                } else {
                    "bad"
                }
                .to_string(),
                detail: String::from("IPv4 비트마스크 실측"),
            },
            MetricBarItem {
                id: String::from("unprot_subnets"),
                label: String::from("NSG 미보호 서브넷"),
                value: Some(unprot_cnt as f64),
                measured: true,
                unit: String::from("개"),
                tone: if unprot_cnt == 0 { "ok" } else { "warn" }.to_string(),
                detail: String::from("Azure 예외 서브넷 제외"),
            },
            MetricBarItem {
                id: String::from("pe_anomalies"),
                label: String::from("PE 실패·끊김"),
                value: Some((net.pe_failed.len() + net.pe_disconnected.len()) as f64),
                measured: true,
                unit: String::from("건"),
                tone: if net.pe_failed.is_empty() && net.pe_disconnected.is_empty() {
                    "ok"
                } else {
                    "bad"
                }
                .to_string(),
                detail: format!(
                    "실패 {} · 끊김 {} · 타구독 {}",
                    net.pe_failed.len(),
                    net.pe_disconnected.len(),
                    net.pe_cross_subscription.len()
                ),
            },
            MetricBarItem {
                id: String::from("ssh_rdp_open"),
                label: String::from("NSG SSH/RDP 인터넷 개방"),
                value: Some(net.ssh_rdp_internet_open_count as f64),
                measured: true,
                unit: String::from("건"),
                tone: if net.ssh_rdp_internet_open_count == 0 {
                    "ok"
                } else {
                    "bad"
                }
                .to_string(),
                detail: String::from("priority 정렬 + shadow 제외"),
            },
        ];
        if let Some(s) = build_metric_bar_chart_surface(
            "net-posture-bars",
            "네트워크 포스처 실측 요약 차트",
            "Network Posture Measured Summary",
            "Pure-Rust network_posture_analyzer 실측 집계",
            "Deterministic network_posture_analyzer measurements",
            &net_items,
            &now_kst,
        ) {
            surfaces.push(s.to_json());
        }
    } else if let Some(db_ev) = ev {
        // Query-focused state breakdown when the user asked about a specific resource family/state
        // (e.g. "중지된 database 목록 알려줘") so we never show an unrelated 2,278-resource total chart.
        let type_hints = infer_prompt_resource_type_hints(&req.prompt);
        let state_filter = infer_prompt_state_filter(&req.prompt);
        let mut focused_rendered = false;
        if !type_hints.is_empty() || state_filter.is_some() {
            let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
            let mut state_buckets: std::collections::BTreeMap<(String, String), usize> =
                std::collections::BTreeMap::new();
            let mut total_matched = 0_usize;
            for row in db_ev
                .state_anomalies
                .iter()
                .chain(db_ev.key_workload_states.iter())
                .chain(db_ev.scoped_rg_resources.iter())
            {
                if row.id.trim().is_empty() || !seen_ids.insert(row.id.clone()) {
                    continue;
                }
                if !resource_matches_type_hints(&row.resource_type, &row.id, &row.name, &type_hints)
                {
                    continue;
                }
                let st_raw = if row.state.trim().is_empty() {
                    "Unknown"
                } else {
                    row.state.trim()
                };
                let rtype_label = if row.resource_type.trim().is_empty() {
                    "resource"
                } else {
                    row.resource_type.trim()
                };
                *state_buckets
                    .entry((rtype_label.to_string(), st_raw.to_string()))
                    .or_insert(0) += 1;
                total_matched += 1;
            }
            if !state_buckets.is_empty() {
                let mut rows_sorted: Vec<((String, String), usize)> =
                    state_buckets.into_iter().collect();
                rows_sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                let focused_items: Vec<MetricBarItem> = rows_sorted
                    .into_iter()
                    .take(8)
                    .map(|((rt, st), cnt)| {
                        let tone = if state_matches_filter(&st, "failed") {
                            "bad"
                        } else if state_matches_filter(&st, "stopped") {
                            "warn"
                        } else if state_matches_filter(&st, "running") {
                            "ok"
                        } else {
                            "neutral"
                        };
                        MetricBarItem {
                            id: format!("{rt}:{st}"),
                            label: format!("{rt} · {st}"),
                            value: Some(cnt as f64),
                            measured: true,
                            unit: String::from("건"),
                            tone: String::from(tone),
                            detail: format!("실측 상태: {st}"),
                        }
                    })
                    .collect();
                if let Some(s) = build_metric_bar_chart_surface(
                    "query-focused-state-bars",
                    "질의 대상 리소스 상태 분포 (실측)",
                    "Query-Focused Resource State Distribution",
                    &format!("질의 조건 일치 워크로드 {}건 실측 집계", total_matched),
                    &format!(
                        "Measured state breakdown across {} matching workloads",
                        total_matched
                    ),
                    &focused_items,
                    &now_kst,
                ) {
                    surfaces.push(s.to_json());
                    focused_rendered = true;
                }
            }
        }
        let wants_inventory_dist = !is_non_inventory_ledger
            && (is_inventory_summary_prompt(&req.prompt)
                || is_resource_group_prompt(&req.prompt)
                || req.prompt.contains("전체 현황")
                || req.prompt.contains("인벤토리")
                || p_low.contains("inventory")
                || p_low.contains("overview"));
        if !focused_rendered
            && type_hints.is_empty()
            && state_filter.is_none()
            && wants_inventory_dist
        {
            // General operational inventory distribution bar chart
            let mut items: Vec<MetricBarItem> = db_ev
                .resource_type_counts
                .iter()
                .take(8)
                .map(|(rtype, cnt)| MetricBarItem {
                    id: rtype.clone(),
                    label: human_object_type_ko(rtype).to_string(),
                    value: Some(*cnt as f64),
                    measured: true,
                    unit: String::from("건"),
                    tone: String::from("neutral"),
                    detail: rtype.clone(),
                })
                .collect();
            if db_ev.failed_resources_total > 0 {
                items.insert(
                    0,
                    MetricBarItem {
                        id: String::from("failed_total"),
                        label: String::from("실패(Failed) 리소스"),
                        value: Some(db_ev.failed_resources_total as f64),
                        measured: true,
                        unit: String::from("건"),
                        tone: String::from("bad"),
                        detail: String::from("즉시 점검 대상"),
                    },
                );
            }
            if let Some(s) = build_metric_bar_chart_surface(
                "inventory-dist-bars",
                "온톨로지 리소스 유형 분포 (실측)",
                "Ontology Resource Type Distribution",
                &format!("전체 {}건 중 상위 유형 실측", db_ev.resources_total),
                &format!(
                    "Top types across {} observed resources",
                    db_ev.resources_total
                ),
                &items,
                &now_kst,
            ) {
                surfaces.push(s.to_json());
            }
        }
    }

    // 3. Bitemporal 24h Topology Change Timeline (ONLY when user asks about changes/freshness/history)
    if let Some(bt) = constitutional.get("bitemporal_diff") {
        let changed_total = bt
            .get("changed_resource_count")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        let wants_change_view = should_render_bitemporal_timeline_for_turn(req);
        if changed_total > 0 && wants_change_view {
            let newly = bt
                .get("newly_recorded_count")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            let multi_rev = bt
                .get("multi_revision_total")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            let changes: Vec<BitemporalChangeInput> = bt
                .get("recent_changes")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .map(|c| BitemporalChangeInput {
                            id: c
                                .get("id")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            name: c
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            resource_type: c
                                .get("resource_type")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            recorded_at: c
                                .get("recorded_at")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            valid_at: c
                                .get("valid_at")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            change_kind: c
                                .get("change_kind")
                                .and_then(Value::as_str)
                                .unwrap_or("updated")
                                .to_string(),
                            revision: c.get("revision").and_then(Value::as_i64).unwrap_or(1),
                        })
                        .collect()
                })
                .unwrap_or_default();
            if let Some(s) = build_bitemporal_timeline_surface(
                "bitemporal-24h",
                24,
                changed_total,
                newly,
                multi_rev,
                &changes,
                &now_kst,
            ) {
                surfaces.push(s.to_json());
            }
        }
    }

    // 4. Digital Twin Conformal 90% Interval Chart (when anomalies or causal/forecast asked)
    let overlap_cnt = tools
        .network_report
        .as_ref()
        .map(|n| n.cidr_overlaps.len())
        .unwrap_or(0);
    let failed_pe_cnt = tools
        .network_report
        .as_ref()
        .map(|n| n.pe_failed.len() + n.pe_disconnected.len())
        .unwrap_or(0);
    let unprot_cnt = tools
        .network_report
        .as_ref()
        .map(|n| {
            n.subnets_without_nsg
                .iter()
                .filter(|s| !s.is_azure_exempt)
                .count()
        })
        .unwrap_or(0);
    let q_low = req.prompt.to_ascii_lowercase();
    let wants_twin = !is_non_inventory_ledger
        && (overlap_cnt > 0
            || failed_pe_cnt > 0
            || unprot_cnt > 0
            || req.prompt.contains("예측")
            || req.prompt.contains("시뮬레이션")
            || req.prompt.contains("영향 범위")
            || q_low.contains("forecast")
            || q_low.contains("what-if")
            || q_low.contains("twin")
            || q_low.contains("simulat"));
    if wants_twin && surfaces.len() < 4 {
        let causal =
            run_causal_and_twin_analysis(&req.prompt, overlap_cnt, failed_pe_cnt, unprot_cnt);
        if let Some(s) = build_twin_conformal_chart_surface("twin-conformal", &causal, &now_kst) {
            surfaces.push(s.to_json());
        }
    }

    surfaces.truncate(4);
    surfaces
}

/// Redact sensitive tokens from persisted session summary titles before returning in `/api/v4/chat/sessions`.
pub(super) fn redact_session_summary_title(summary_val: &mut Value) {
    if let Some(obj) = summary_val.as_object_mut() {
        for key in ["title", "display_title"] {
            if let Some(raw) = obj.get(key).and_then(Value::as_str).map(String::from) {
                obj.insert(
                    String::from(key),
                    Value::String(redact_sensitive_text(&raw)),
                );
            }
        }
    }
}

/// Deterministically distinguish system/agent/automation audit actors from human user principals.
pub(super) fn is_system_audit_actor(actor: &str) -> bool {
    let low = actor.trim().to_ascii_lowercase();
    if low.is_empty() || low == "unknown" {
        return true;
    }
    const SYSTEM_MARKERS: &[&str] = &[
        "fdai.",
        "agent",
        "observer",
        "system",
        "console-",
        "worker",
        "scheduler",
        "bot",
        "service",
        "controller",
        "operator-service",
        "core-control-plane",
        "sync",
        "cron",
        "msi",
        "managed-identity",
        "github-actions",
        "terraform",
        "forseti",
        "huginn",
        "heimdall",
        "thor",
        "vidar",
        "bragi",
        "mimir",
        "muninn",
        "saga",
        "odin",
        "var",
        "njord",
        "freyr",
        "loki",
        "norns",
    ];
    SYSTEM_MARKERS.iter().any(|m| low.contains(m))
}

/// Redact secrets (JWT/Bearer/SAS/PEM/passwords) from DB-hydrated session turns before returning.
pub(super) fn redact_db_session_turns(session_val: &mut Value) {
    if let Some(title) = session_val
        .get("title")
        .and_then(Value::as_str)
        .map(String::from)
    {
        if let Some(obj) = session_val.as_object_mut() {
            obj.insert(
                String::from("title"),
                Value::String(redact_sensitive_text(&title)),
            );
        }
    }
    if let Some(turns) = session_val.get_mut("turns").and_then(Value::as_array_mut) {
        for turn in turns {
            if let Some(obj) = turn.as_object_mut() {
                for key in ["user_message", "assistant_answer"] {
                    if let Some(raw) = obj.get(key).and_then(Value::as_str).map(String::from) {
                        obj.insert(
                            String::from(key),
                            Value::String(redact_sensitive_text(&raw)),
                        );
                    }
                }
            }
        }
    }
}
