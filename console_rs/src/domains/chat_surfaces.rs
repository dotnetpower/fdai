//! SRP submodule extracted from `domains::chat` (`chat_surfaces`).

use super::*;

/// Words that ask how things hang together, or what a failure reaches.
pub(super) fn asks_about_relations(prompt: &str, low: &str) -> bool {
    [
        "관계", "계통", "토폴로지", "의존", "종속", "영향 범위", "영향도", "영향 경로", "연쇄", "파급",
        "전파 경로", "통신 경로", "네트워크 경로", "아키텍처", "구성도", "피어링", "네트워크 구조", "연결 구조",
        "고립", "연결된 리소스", "연결된 노드",
    ]
    .iter()
    .any(|k| prompt.contains(k))
        || [
            "topology", "lineage", "relationship", "dependenc", "connected to", "blast radius",
            "cascade", "peering", "architecture", "diagram", "/ontology",
        ]
        .iter()
        .any(|k| low.contains(k))
}

/// Words that ask about one resource's surroundings only when the question names that resource.
fn asks_what_happens_to_a_target(prompt: &str, low: &str) -> bool {
    [
        "그래프", "연결", "영향", "죽으면", "삭제하면", "멈추면", "중지하면", "없어지면", "장애가 나면", "시뮬레이션",
        "근본 원인", "원인 분석",
    ]
    .iter()
    .any(|k| prompt.contains(k))
        || ["graph", "impact", "root cause", "what if", "what happens", "simulat", "connected"]
            .iter()
            .any(|k| low.contains(k))
}

/// Whether the resource relationship graph (`topo-3hop`) answers this question. A graph under a
/// question about counts, approvals, costs or metrics would show unrelated resources.
pub(super) fn should_render_topology_graph_for_turn(
    req: &ParsedStreamRequest,
    ev: Option<&ChatDbEvidence>,
    tools: &AutonomousToolBundle,
) -> bool {
    let prompt = req.prompt.trim();
    if !req.include_visuals
        || req.mutation_blocked
        || prompt.is_empty()
        || is_clean_conversational_or_meta_prompt(prompt)
    {
        return false;
    }
    let low = prompt.to_ascii_lowercase();
    if is_about_another_ledger(prompt, &low) || prompt.contains("승인") {
        return false;
    }
    let targets = ev.map_or(&[][..], |e| e.census.named_targets.as_slice());
    if !targets.is_empty() && targets.iter().all(|t| t.resource.is_none()) {
        return false;
    }
    if targets.is_empty() && ev.is_some_and(|e| question_axis(req, e).is_some()) {
        return false;
    }
    let relations = asks_about_relations(prompt, &low);
    // The workload graph of the Kubernetes probe covers the same question.
    if tools.k8s_report.is_some() && !prompt.contains("온톨로지") && !low.contains("ontology") {
        return false;
    }
    // A resource group that does not exist has no graph.
    let groups = extract_explicit_rg_filters(prompt);
    if targets.is_empty() && !groups.is_empty() {
        let exists = ev.is_some_and(|e| {
            e.observed_resource_groups.is_empty()
                || e.observed_resource_groups.iter().any(|g| groups.iter().any(|asked| g.name.eq_ignore_ascii_case(asked)))
        });
        if !exists {
            return false;
        }
    }
    relations || (!targets.is_empty() && asks_what_happens_to_a_target(prompt, &low))
}

/// A question about the network as a whole, for which the summary bars are an answer.
fn asks_for_network_overview(prompt: &str, low: &str) -> bool {
    (prompt.contains("네트워크") || low.contains("network"))
        && (["현황", "요약", "점검", "전반", "전체", "차트", "보안 상태"].iter().any(|k| prompt.contains(k))
            || ["overview", "summary", "posture", "chart"].iter().any(|k| low.contains(k)))
}

fn asks_about_address_overlap(prompt: &str, low: &str) -> bool {
    ["겹치", "겹침", "중첩", "중복", "충돌"].iter().any(|k| prompt.contains(k))
        || low.contains("cidr")
        || low.contains("overlap")
}

fn network_overview_bars(net: &NetworkDeepPostureReport, en: bool) -> Vec<MetricBarItem> {
    let unprotected = net.subnets_without_nsg.iter().filter(|s| !s.is_azure_exempt).count();
    let failed = net.pe_failed.len() + net.pe_disconnected.len();
    let bar = |id: &str, ko: &str, en_label: &str, value: usize, bad: &str, detail: (String, String)| {
        MetricBarItem {
            id: id.to_string(),
            label: if en { en_label.to_string() } else { ko.to_string() },
            value: Some(value as f64),
            measured: true,
            unit: if en { String::new() } else { String::from("개") },
            tone: if value == 0 { "ok" } else { bad }.to_string(),
            detail: if en { detail.1 } else { detail.0 },
        }
    };
    vec![
        bar("vnets", "가상 네트워크", "Virtual networks", net.vnets_total, "neutral", Default::default()),
        bar(
            "cidr_overlaps",
            "주소 대역이 겹치는 쌍",
            "Overlapping address pairs",
            net.cidr_overlaps.len(),
            "bad",
            Default::default(),
        ),
        bar(
            "unprot_subnets",
            "NSG가 없는 서브넷",
            "Subnets without an NSG",
            unprotected,
            "warn",
            Default::default(),
        ),
        bar(
            "pe_anomalies",
            "실패·끊긴 프라이빗 엔드포인트",
            "Failed or disconnected private endpoints",
            failed,
            "bad",
            (
                format!("전체 {}개 중", net.private_endpoints_total),
                format!("of {}", net.private_endpoints_total),
            ),
        ),
        bar(
            "ssh_rdp_open",
            "인터넷에 열린 SSH·RDP 규칙",
            "SSH or RDP rules open to the internet",
            net.ssh_rdp_internet_open_count,
            "bad",
            Default::default(),
        ),
    ]
}

/// Assemble the 7-pillar FDAI Constitutional Control Plane bundle for SSE `constitutional` & persistence.
/// Skips expensive DB graph queries on non-operational greetings/identity turns (`constitutional_scope_skipped`).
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

    // Pillar 1: 3-hop recursive ontology graph, only when the question asks for relations.
    let want_topo_graph = should_render_topology_graph_for_turn(req, ev, tools);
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

/// The relationship graph with the recorded names and types, and with a note when the inventory
/// holds more relations of the asked resource than the drawing.
pub(super) fn relationship_surface(surface_id: &str, graph: &Value, as_of: &str) -> Option<Value> {
    let edges = parse_graph_edges_from_value(graph);
    let mut surface = build_topology_graph_surface(surface_id, &edges, as_of)?.to_json();
    let mut seeds: Vec<String> = Vec::new();
    for node in surface["payload"]["nodes"].as_array_mut().into_iter().flatten() {
        let id = node["id"].as_str().unwrap_or("").to_string();
        if node["is_seed"] == true {
            seeds.push(id.clone());
        }
        let fact = &graph["node_facts"][id.as_str()];
        let (name, kind) = (fact["name"].as_str().unwrap_or(""), fact["type"].as_str().unwrap_or(""));
        if !name.is_empty() && !id.contains('/') {
            node["label"] = json!(redact_sensitive_text(name));
        }
        if node["kind"] == "resource" && !kind.is_empty() {
            let (ko, en) = resource_type_names(kind);
            node["kind_label_ko"] = json!(ko);
            node["kind_label_en"] = json!(en.strip_suffix('s').unwrap_or(&en));
        }
        match kind {
            "subscription" => node["icon"] = json!("/azure-icons/subscriptions.svg"),
            "workflow.logic-app" => node["icon"] = json!("/azure-icons/logic-apps.svg"),
            "compute.container-app-environment" => node["icon"] = json!("/azure-icons/container-apps.svg"),
            _ => {}
        }
    }
    let is_seed = |v: &Value| v.as_str().is_some_and(|id| seeds.iter().any(|s| s == id));
    let drawn = surface["payload"]["edges"]
        .as_array()
        .map_or(0, |all| all.iter().filter(|e| is_seed(&e["from"]) || is_seed(&e["to"])).count());
    let total = graph["direct_links_total"].as_u64().unwrap_or(0) as usize;
    if total > drawn {
        surface["subtitle_ko"] =
            json!(format!("기록된 직접 관계 {total}건 중 {drawn}건만 그렸습니다"));
        surface["subtitle_en"] = json!(format!("Shows {drawn} of {total} recorded direct relations"));
    }
    Some(surface)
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
    let low = req.prompt.to_ascii_lowercase();
    let en = is_english_dominant_prompt(&req.prompt);
    let relations = asks_about_relations(&req.prompt, &low);

    // 1. The count that the question asks for, or the changes of its period.
    surfaces.extend(ev.and_then(|e| question_surface(req, e, tools.open_alerts.as_ref(), &now_kst)));

    // 2. Relationship graph around the resources of the question.
    if should_render_topology_graph_for_turn(req, ev, tools) {
        if let Some(mg) = constitutional.get("multihop_graph") {
            surfaces.extend(relationship_surface("topo-3hop", mg, &now_kst));
        }
    }

    if is_about_another_ledger(&req.prompt, &low) {
        return surfaces;
    }

    // 3. Kubernetes clusters and pods.
    if let Some(k8s) = tools.k8s_report.as_ref() {
        if relations {
            let edges = k8s.to_ag_ui_graph_edges(&req.prompt);
            if let Some(s) = build_topology_graph_surface("k8s-workload-topo", &edges, &now_kst) {
                surfaces.push(s.to_json());
            }
        }
        surfaces.retain(|s| s["surface_id"] != "resources-by-state");
        if let Some(s) = build_metric_bar_chart_surface(
            "k8s-workload-bars",
            "AKS 클러스터와 파드 상태",
            "AKS clusters and pods",
            &format!("클러스터 {}개 · 확인하지 못한 값은 0이 아니라 미측정", k8s.clusters.len()),
            &format!("{} clusters · a value that was not read is unmeasured, not 0", k8s.clusters.len()),
            &k8s.to_ag_ui_metric_bars(en),
            &now_kst,
        ) {
            surfaces.push(s.to_json());
        }
    }

    // 4. Address overlaps and the network summary.
    if let Some(net) = tools.network_report.as_ref() {
        if asks_about_address_overlap(&req.prompt, &low) {
            if let Some(s) = build_cidr_overlap_map_surface("cidr-overlap", &net.cidr_overlaps, &now_kst) {
                surfaces.push(s.to_json());
            }
        }
        if surfaces.is_empty() && asks_for_network_overview(&req.prompt, &low) {
            if let Some(s) = build_metric_bar_chart_surface(
                "net-posture-bars",
                "네트워크 점검 요약",
                "Network check summary",
                "인벤토리에 저장된 설정 기준",
                "From the settings stored in the inventory",
                &network_overview_bars(net, en),
                &now_kst,
            ) {
                surfaces.push(s.to_json());
            }
        }
    }

    surfaces.truncate(4);
    for surface in &mut surfaces {
        speak_one_language(surface, en);
    }
    surfaces
}

/// The bar labels are in the language of the question, so the titles and the other texts are too,
/// whatever the language of the console is.
fn speak_one_language(value: &mut Value, en: bool) {
    match value {
        Value::Object(map) => {
            let (from, to) = if en { ("_en", "_ko") } else { ("_ko", "_en") };
            let texts: Vec<(String, Value)> = map
                .iter()
                .filter_map(|(k, v)| Some((format!("{}{to}", k.strip_suffix(from)?), v.clone())))
                .filter(|(k, _)| map.contains_key(k))
                .collect();
            map.extend(texts);
            map.values_mut().for_each(|v| speak_one_language(v, en));
        }
        Value::Array(items) => items.iter_mut().for_each(|v| speak_one_language(v, en)),
        _ => {}
    }
}

/// Redact sensitive tokens from persisted session summary titles before returning in `/api/v1/chat/sessions`.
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
