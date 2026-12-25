//! SRP submodule extracted from `domains::chat` (`chat_autonomous_tools`).

use super::*;

pub(super) fn wants_deep_network_tool(prompt: &str) -> bool {
    if is_clean_conversational_or_meta_prompt(prompt) {
        return false;
    }
    let lc = prompt.to_ascii_lowercase();
    [
        "네트워크",
        "방화벽",
        "서브넷",
        "피어링",
        "인바운드",
        "포트",
        "프라이빗",
        "엔드포인트",
        "대역",
        "보안 그룹",
        "경로 테이블",
        "라우팅",
        "network",
        "vnet",
        "cidr",
        "subnet",
        "peering",
        "nsg",
        "firewall",
        "private endpoint",
        "inbound",
        "ssh",
        "rdp",
        "overlap",
        "route table",
    ]
    .iter()
    .any(|k| prompt.contains(k) || lc.contains(k))
}

pub(super) fn wants_live_arg_health_tool(prompt: &str) -> bool {
    if is_clean_conversational_or_meta_prompt(prompt) {
        return false;
    }
    let lc = prompt.to_ascii_lowercase();
    [
        "resource health",
        "서비스 헬스",
        "비정상",
        "가용성",
        "unavailable",
        "degraded",
        "health summary",
        "service health",
        "타 구독",
        "다른 구독",
        "cross-subscription",
    ]
    .iter()
    .any(|k| prompt.contains(k) || lc.contains(k))
}

pub(super) fn wants_service_health_tool(prompt: &str) -> bool {
    if is_clean_conversational_or_meta_prompt(prompt) {
        return false;
    }
    let lc = prompt.to_lowercase();
    [
        "service health",
        "서비스 헬스",
        "azure 서비스 상태",
        "애저 서비스 상태",
        "azure 장애",
        "애저 장애",
        "azure outage",
        "service issue",
        "planned maintenance",
        "계획된 유지",
        "health advisory",
        "security advisory",
        "security advisories",
        "보안 권고",
    ]
    .iter()
    .any(|k| lc.contains(k))
}

/// The model receives the section as evidence; an answer composed by the console does not.
pub(super) fn prepend_service_health_section(
    tools: &AutonomousToolBundle,
    upstream: &UpstreamStreamResult,
    answer_text: &mut String,
) {
    let Some(section) = tools.service_health_summary.as_deref() else {
        return;
    };
    let replaced = upstream
        .verification
        .as_ref()
        .and_then(|v| v.get("answer_replaced"))
        .and_then(Value::as_bool)
        == Some(true);
    let console_only = upstream.source.as_deref() == Some("fdai-l0-meta-self-knowledge");
    if upstream.answer.is_none() || replaced || console_only {
        *answer_text = format!("{}\n\n{answer_text}", redact_sensitive_text(section));
    }
}

/// Run bounded read-only autonomous investigation tools (Network Bitmask Analyzer + Safe Memory
/// + optional Read-Only Azure Resource Graph Health KQL) concurrently with zero mutation authority.
pub(super) async fn run_autonomous_readonly_investigation_tools(
    db: &crate::db::DbHandle,
    prompt: &str,
) -> AutonomousToolBundle {
    let mut out = AutonomousToolBundle::default();
    if !db.is_configured() {
        return out;
    }
    let run_net = wants_deep_network_tool(prompt);
    let run_k8s = is_k8s_workload_prompt(prompt);
    let run_arg = wants_live_arg_health_tool(prompt);
    let arg_kql = "HealthResources | where type =~ 'microsoft.resourcehealth/availabilitystatuses' \
                   | where tostring(properties.availabilityState) != 'Available' \
                   | project name, resourceGroup, state=tostring(properties.availabilityState), \
                     reason=tostring(properties.reasonType), occurredTime=tostring(properties.occurredTime)";

    let run_service_health = wants_service_health_tool(prompt);

    let ((net_opt, net_ms), (k8s_opt, k8s_ms), mem_val, (arg_opt, arg_ms), (sh_opt, sh_ms)) = tokio::join!(
        async {
            if run_net {
                let t0 = Instant::now();
                let r = query_network_deep_posture(db).await;
                let ms = u64::try_from(t0.elapsed().as_millis()).unwrap_or(1).max(1);
                (r, ms)
            } else {
                (None, 0_u64)
            }
        },
        async {
            if run_k8s {
                let t0 = Instant::now();
                let r = query_k8s_workloads_readonly(db).await;
                let ms = u64::try_from(t0.elapsed().as_millis()).unwrap_or(1).max(1);
                (r, ms)
            } else {
                (None, 0_u64)
            }
        },
        load_safe_versioned_memory(db),
        async {
            if run_arg {
                let t0 = Instant::now();
                let r = query_azure_resource_graph_readonly(arg_kql).await;
                let ms = u64::try_from(t0.elapsed().as_millis()).unwrap_or(1).max(1);
                (r, ms)
            } else {
                (None, 0_u64)
            }
        },
        async {
            if run_service_health {
                let t0 = Instant::now();
                let r = crate::repos::service_health::fetch_service_health(db).await;
                let ms = u64::try_from(t0.elapsed().as_millis()).unwrap_or(1).max(1);
                (Some(r), ms)
            } else {
                (None, 0_u64)
            }
        }
    );

    if let Some(ref k8s) = k8s_opt {
        for id in &k8s.observed_identifiers {
            if !out
                .extra_identifiers
                .iter()
                .any(|x| x.eq_ignore_ascii_case(id))
            {
                out.extra_identifiers.push(id.clone());
            }
        }
        let run_c = k8s
            .clusters
            .iter()
            .filter(|c| c.power_state.eq_ignore_ascii_case("Running"))
            .count();
        let stop_c = k8s
            .clusters
            .iter()
            .filter(|c| c.power_state.eq_ignore_ascii_case("Stopped"))
            .count();
        let bad_pods = k8s.pods.iter().filter(|p| !p.healthy).count();
        out.tool_cards.push(json!({
            "tool": "k8s_workload_readonly_probe",
            "title": "AKS PowerState · Kubernetes 워크로드 실측 점검",
            "status": "done",
            "duration_ms": k8s_ms,
            "summary": format!(
                "AKS 클러스터 {}개 (Running {} · Stopped {}) · Pod {}개 (이상 {}개) · Warning 이벤트 {}건",
                k8s.clusters.len(),
                run_c,
                stop_c,
                k8s.pods.len(),
                bad_pods,
                k8s.warning_events.len()
            ),
            "query": "kubernetes_lifecycle_cursor + ontology_resource(aks) + background read-only az/kubectl cache"
        }));
    }
    out.k8s_report = k8s_opt;

    if let Some(ref net) = net_opt {
        for id in &net.observed_identifiers {
            if !out
                .extra_identifiers
                .iter()
                .any(|x| x.eq_ignore_ascii_case(id))
            {
                out.extra_identifiers.push(id.clone());
            }
        }
        out.tool_cards.push(json!({
            "tool": "network_deep_posture_analyzer",
            "title": "네트워크 · CIDR · NSG · PE 결정론적 심층 분석",
            "status": "done",
            "duration_ms": net_ms,
            "summary": format!(
                "VNet {}건(CIDR 겹침 {}쌍 · 피어링 {}/{}) · 서브넷 {}건 · NSG {}건(SSH/RDP 인터넷 개방 {}건) · PE {}건(실패 {} · 연결끊김 {} · 타구독 {})",
                net.vnets_total,
                net.cidr_overlaps.len(),
                net.peerings_connected_synced,
                net.peerings_total,
                net.subnets_total,
                net.nsgs_total,
                net.ssh_rdp_internet_open_count,
                net.private_endpoints_total,
                net.pe_failed.len(),
                net.pe_disconnected.len(),
                net.pe_cross_subscription.len()
            ),
            "query": "Pure-Rust Bitmask CIDR + NSG Inbound Rule + PrivateEndpoint Cross-Sub Analyzer"
        }));
    }
    out.network_report = net_opt;

    if let Some(arg_val) = arg_opt {
        if let Some(rows) = arg_val.get("data").and_then(Value::as_array) {
            let mut lines = vec![format!(
                "\n--- Live Azure Resource Graph Health Cross-Check (Read-Only KQL, {} non-Available row(s)) ---",
                rows.len()
            )];
            for r in rows.iter().take(12) {
                let nm = r.get("name").and_then(Value::as_str).unwrap_or("");
                let rg = r.get("resourceGroup").and_then(Value::as_str).unwrap_or("");
                let st = r.get("state").and_then(Value::as_str).unwrap_or("");
                let rs = r.get("reason").and_then(Value::as_str).unwrap_or("");
                let ot = r.get("occurredTime").and_then(Value::as_str).unwrap_or("");
                if !nm.is_empty() {
                    out.extra_identifiers.push(nm.to_string());
                }
                if !rg.is_empty() {
                    out.extra_identifiers.push(rg.to_string());
                }
                lines.push(format!(
                    "- {nm} (rg={rg}, state={st}, reason={rs}, occurred={ot})"
                ));
            }
            out.arg_health_summary = Some(lines.join("\n"));
            out.tool_cards.push(json!({
                "tool": "azure_resource_graph_readonly",
                "title": "라이브 Azure Resource Graph Health KQL 조회",
                "status": "done",
                "duration_ms": arg_ms,
                "summary": format!("실시간 Resource Health 비정상 {}건 교차 확인", rows.len()),
                "query": arg_kql
            }));
        }
    }

    if let Some(health) = sh_opt {
        let english = is_english_dominant_prompt(prompt);
        out.extra_identifiers
            .extend(health.events.iter().map(|e| e.event_id.clone()));
        out.tool_cards.push(json!({
            "tool": "service_health_events_readonly",
            "title": if english { "Azure Service Health events" } else { "Azure Service Health 이벤트 조회" },
            "status": "done",
            "duration_ms": sh_ms,
            "summary": health.message(english),
            "query": "state_kv observation-campaign:service-health + ontology_resource(ServiceHealthEvent)"
        }));
        out.service_health_summary = Some(health.chat_section(english));
    }

    out.memory_version = mem_val.get("version").and_then(Value::as_u64).unwrap_or(0);
    if let Some(entries) = mem_val.get("entries").and_then(Value::as_array) {
        if !entries.is_empty() {
            let mut mlines = vec![format!(
                "\n--- Safe Versioned Session Memory (v{}, read-before-write merged, reference only — live DB prevails) ---",
                out.memory_version
            )];
            for e in entries.iter().rev().take(5) {
                let t = e.get("topic").and_then(Value::as_str).unwrap_or("");
                let c = e.get("content").and_then(Value::as_str).unwrap_or("");
                if !t.is_empty() && !c.is_empty() {
                    mlines.push(format!("- [{t}] {c}"));
                }
            }
            out.memory_block = mlines.join("\n");
        }
    }

    out
}

/// Build structured Session Insight card returned in SSE `done` event (self-reflection + coverage + memory status).
pub(super) fn build_session_insight(
    ev: Option<&ChatDbEvidence>,
    tools: &AutonomousToolBundle,
    v_status: &str,
    epistemic_mode: &str,
    memory_merged: bool,
    followups: &[String],
) -> Value {
    let mut findings: Vec<String> = Vec::new();
    if let Some(k8s) = tools.k8s_report.as_ref() {
        let run_c = k8s
            .clusters
            .iter()
            .filter(|c| c.power_state.eq_ignore_ascii_case("Running"))
            .count();
        let stop_c = k8s
            .clusters
            .iter()
            .filter(|c| c.power_state.eq_ignore_ascii_case("Stopped"))
            .count();
        let bad_pods = k8s.pods.iter().filter(|p| !p.healthy).count();
        findings.push(format!(
            "AKS/Kubernetes 실측: 클러스터 {}개 (Running {} · Stopped {}) · Pod {}개 (이상 {}개) · Warning 이벤트 {}건",
            k8s.clusters.len(),
            run_c,
            stop_c,
            k8s.pods.len(),
            bad_pods,
            k8s.warning_events.len()
        ));
    }
    if let Some(net) = tools.network_report.as_ref() {
        findings.push(format!(
            "네트워크 심층 분석: VNet {}건(CIDR 겹침 {}쌍) · NSG SSH/RDP 인터넷 개방 {}건 · PE 실패 {}/연결끊김 {}/타구독 {}",
            net.vnets_total,
            net.cidr_overlaps.len(),
            net.ssh_rdp_internet_open_count,
            net.pe_failed.len(),
            net.pe_disconnected.len(),
            net.pe_cross_subscription.len()
        ));
    }
    if let Some(db_ev) = ev {
        findings.push(format!(
            "온톨로지 스냅샷 실측: 전체 {}건({}개 유형) · 실패 {}건 · 중지/할당해제 {}건 · 최근 24h 변경 {}건",
            db_ev.resources_total,
            db_ev.resource_type_counts.len(),
            db_ev.failed_resources_total,
            db_ev.stopped_or_deallocated_total,
            db_ev.resources_updated_24h
        ));
    }
    let epistemic_ko = match epistemic_mode {
        "verified_absence" => "실측 부재 확인 (0건)",
        "ontology_inference" => "온톨로지 기반 추론",
        "ontology_forecast" => "온톨로지 · 추세 기반 예측",
        _ => "실측 관측 사실",
    };
    let verify_ko = match v_status {
        "v_claim_passed" | "verified" => "근거 대조 통과",
        "v_claim_retried_passed" => "재확인 보완 통과",
        "fail_closed_verified_evidence" => "확인된 자료 요약 적용",
        "denied_read_only" => "조회 전용 차단",
        "l0_meta_grounded" => "내장 지식 근거 확인",
        "l0_meta_grounded_ops_unavailable" => "내장 지식 안내 (원장 미연결)",
        _ => "실측 확인",
    };
    let tool_summary_ko = if !tools.tool_cards.is_empty() {
        format!("보조 분석 도구 {}건", tools.tool_cards.len())
    } else if ev.is_some() {
        String::from("온톨로지 원장 직접 조회")
    } else {
        String::from("도구 실행 없음")
    };
    json!({
        "headline": format!("{epistemic_ko} · {verify_ko} · {tool_summary_ko}"),
        "epistemic_mode": epistemic_mode,
        "verification_status": v_status,
        "tools_executed": tools.tool_cards,
        "key_findings": findings,
        "coverage_note": "로컬 PostgreSQL 온톨로지 원장 + 결정론적 Pure-Rust 분석기 기준 (미수집 지표는 0 대체 금지, 조회 전용 경계 유지)",
        "memory_status": {
            "version": tools.memory_version + u64::from(memory_merged),
            "merged": memory_merged,
            "read_before_write": true,
            "overwritten_without_read": false
        },
        "next_checks": followups.iter().take(3).cloned().collect::<Vec<_>>()
    })
}

pub(super) fn merge_causal_ids_into_vclaim(
    v_in: &mut VClaimInput,
    v_ctx: &mut Value,
    extra_ids: &[String],
) {
    for id in extra_ids {
        let trimmed = id.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !v_in
            .allowed_identifiers
            .iter()
            .any(|x| x.eq_ignore_ascii_case(trimmed))
        {
            v_in.allowed_identifiers.push(trimmed.to_string());
        }
    }
    if let Some(arr) = v_ctx
        .get_mut("allowed_identifiers")
        .and_then(Value::as_array_mut)
    {
        for id in extra_ids {
            let trimmed = id.trim();
            if trimmed.is_empty() {
                continue;
            }
            let exists = arr
                .iter()
                .filter_map(Value::as_str)
                .any(|x| x.eq_ignore_ascii_case(trimmed));
            if !exists {
                arr.push(Value::String(trimmed.to_string()));
            }
        }
    }
}

/// Prepend deterministic Pearl Rung 2/3 & Copy-on-Write Twin evidence into LLM prompt context
/// and return the causal/twin identifiers to merge into V-CLAIM's whitelist.
pub(super) fn build_constitutional_causal_evidence_block(
    req: &ParsedStreamRequest,
    tools: &AutonomousToolBundle,
    form: Option<&SemanticQuestionForm>,
) -> Option<(String, Vec<String>)> {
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
    let needs_causal = form.is_some_and(|f| f.needs_inference || f.needs_forecast)
        || overlap_count > 0
        || failed_pe_count > 0
        || unprotected_subnet_count > 0;
    if !needs_causal {
        return None;
    }
    let c = run_causal_and_twin_analysis(
        &req.prompt,
        overlap_count,
        failed_pe_count,
        unprotected_subnet_count,
    );
    let rec = c
        .twin_simulation
        .recommended_branch_id
        .as_deref()
        .unwrap_or("abstained_unknown");
    let mut whitelist_ids = vec![c.treatment_node.clone(), c.outcome_node.clone()];
    for b in &c.twin_simulation.branches {
        whitelist_ids.push(b.branch_id.clone());
        whitelist_ids.push(b.action_type_id.clone());
    }
    let block = format!(
        "[CONSTITUTIONAL CAUSAL & TWIN ANALYSIS (execution_authority=false)]\n\
         - Pearl Rung 2 do({}=0.05) -> {}: severed_edges={}, post_outcome={}\n\
         - Pearl Rung 3 Counterfactual: factual={} -> counterfactual={} (ITE={}, PN_est={}, PS_est={})\n\
         - Copy-on-Write Digital Twin: recommended_branch={} (branches={})",
        c.treatment_node,
        c.outcome_node,
        c.rung2_severed_edges,
        c.rung2_post_intervention_outcome,
        c.rung3_factual_outcome,
        c.rung3_counterfactual_outcome,
        c.rung3_individual_treatment_effect,
        c.probability_of_necessity_est,
        c.probability_of_sufficiency_est,
        rec,
        c.twin_simulation.branches.len()
    );
    Some((block, whitelist_ids))
}

/// Pillar 7: T0 Deterministic 0ms / $0 fast-path for pure factual, network-posture, or verified-absence queries.
/// Never triggers for mutation intents, general open-ended chat, or multi-turn follow-ups unless `tier == "t0"`.
pub(super) fn try_build_t0_deterministic_fast_path(
    req: &ParsedStreamRequest,
    ev: Option<&ChatDbEvidence>,
    tools: &AutonomousToolBundle,
    form: Option<&SemanticQuestionForm>,
    local_v_guard: Option<&(VClaimInput, String)>,
    history_turns: usize,
) -> Option<(String, &'static str)> {
    let explicit_t0 = req.tier.eq_ignore_ascii_case("t0");
    if req.mutation_blocked {
        return None;
    }
    if let Some(f) = form {
        if (f.needs_inference || f.needs_forecast) && !explicit_t0 {
            return None;
        }
    }

    // Case 0: Deterministic `/help` slash command guide (0 LLM calls · 0ms)
    if req.prompt.trim().eq_ignore_ascii_case("/help") {
        let md = String::from(
            "### FDAI AI 채팅 슬래시 명령 안내 (조회 전용 · Read-Only)\n\n\
             | 명령 | 설명 |\n\
             | --- | --- |\n\
             | `/risks` | 진행 중인 인시던트 및 핵심 운영 리스크 요약 |\n\
             | `/approvals` | 사람 승인 대기열(HIL) 현황 및 7대 안전장치 경계 확인 |\n\
             | `/ontology` | 온톨로지 리소스 · 관계 링크 · 고립 노드 및 계통 구조 요약 |\n\
             | `/trace` | 불변 감사 로그(audit_log) 최신 시퀀스 및 무결성 해시 검증 |\n\
             | `/help` | 사용 가능한 조회 전용 슬래시 명령 안내 |\n\n\
             - AI 채팅은 **조회 전용**이며, 모든 상태 변경은 7대 안전장치 검증 후 승인 대기열(`/operations/hil-queue`)에서 승인해야 실행됩니다.",
        );
        return Some((md, "slash_help"));
    }

    // Case 0.5: Deterministic bare `/ontology` slash command summary (0 LLM calls · 0ms)
    if req.prompt.trim().eq_ignore_ascii_case("/ontology") {
        if let Some(e) = ev {
            let isolated = e.resources_total.saturating_sub(e.connected_nodes);
            let az_connected = if e.azure_connected_nodes > 0 || e.isolated_by_type.iter().any(|(t, _)| t == "Resource") {
                e.azure_connected_nodes.min(e.azure_resources_total)
            } else {
                e.connected_nodes.min(e.azure_resources_total)
            };
            let az_isolated = e.azure_resources_total.saturating_sub(az_connected);
            let iso_detail = if e.isolated_by_type.is_empty() {
                String::new()
            } else {
                let parts = e
                    .isolated_by_type
                    .iter()
                    .take(4)
                    .map(|(ot, cnt)| format!("{ot} {cnt}"))
                    .collect::<Vec<_>>()
                    .join(" · ");
                format!(" ({parts})")
            };
            let freshest_iso = super::select_freshest_observation_iso(
                &e.newest_resource_updated_at,
                &e.latest_snapshot_at,
            );
            let snap = format_iso_utc_to_kst(freshest_iso);
            let md = format!(
                "### 온톨로지 리소스 · 계통 구조 요약 (`/ontology` · {snap})\n\n\
                 | 항목 | 실측 수치 |\n\
                 | --- | ---: |\n\
                 | 전체 온톨로지 노드 | {}건 (연결 {}개 · 미연결 {}개{iso_detail}) |\n\
                 | Azure ARM 실측 리소스 | {}건 ({}개 리소스 그룹 · {}개 유형 · 연결 {}개 / 고립 {}개) |\n\
                 | 전체 관계 링크 / 단절 링크 | {}건 / {}건 |\n\
                 | 활성 규칙 / 정책 / 통제 항목 | {}개 / {}개 / {}개 |\n\n\
                 - 상세 계통 탐색은 거버넌스 온톨로지(`/governance/ontology`)에서 확인할 수 있습니다.",
                e.resources_total,
                e.connected_nodes,
                isolated,
                e.azure_resources_total,
                e.resource_groups_total,
                e.resource_type_counts.len(),
                az_connected,
                az_isolated,
                e.links_total,
                e.broken_links,
                e.rules_total,
                e.policies_total,
                e.framework_controls_total
            );
            return Some((md, "slash_ontology"));
        }
    }

    // The shortcuts below answer from inventory, where zero matches says nothing about events.
    if let Some(section) = tools.service_health_summary.as_ref() {
        return explicit_t0.then(|| (section.clone(), "observed_fact"));
    }

    // Case 1: Verified deterministic absence proof (0 matches in full snapshot),
    // guarded against multi-turn follow-up hijacking, incident queries, AND live K8s workload evidence.
    let is_incident_query = req.prompt.contains("인시던트")
        || req.prompt.contains("장애")
        || req.prompt.to_ascii_lowercase().contains("incident");
    if (history_turns == 0 || explicit_t0)
        && tools.k8s_report.is_none()
        && !is_incident_query
        && !is_rule_prompt(&req.prompt)
        && !is_security_prompt(&req.prompt)
        && !is_clean_conversational_or_meta_prompt(&req.prompt)
        && detect_epistemic_request_fallback(&req.prompt).is_none()
    {
        if let Some((vin, fc_md)) = local_v_guard {
            if vin.epistemic_mode == "verified_absence" && !fc_md.trim().is_empty() {
                let is_en_t0 = is_english_dominant_prompt(&req.prompt)
                    || is_english_dominant_prompt(&req.raw_prompt);
                let md = if is_en_t0 {
                    format!(
                        "### T0 Deterministic Answer: Verified Absence (0 LLM calls · 0ms)\n\n{fc_md}"
                    )
                } else {
                    format!("### T0 결정론 즉답: 실측 부재 확인 (LLM 호출 0회 · 0ms)\n\n{fc_md}")
                };
                return Some((md, "verified_absence"));
            }
        }
    }

    // Case 1.5: Deep network posture (CIDR overlap / VNet / Subnet / Peering) runs deterministically
    // from Pure-Rust `network_posture_analyzer` whenever explicitly requested.
    let low_prompt = req.prompt.to_ascii_lowercase();
    let is_live_net_telemetry_ask = req.prompt.contains("실시간")
        || req.prompt.contains("패킷 드롭")
        || req.prompt.contains("대역폭")
        || req.prompt.contains("왕복 지연")
        || low_prompt.contains("packet drop")
        || low_prompt.contains("retransmission")
        || low_prompt.contains("bandwidth")
        || low_prompt.contains("mbps")
        || low_prompt.contains("latency")
        || low_prompt
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| matches!(w, "rps" | "rtt"));
    let explicit_network_topology_query = !is_live_net_telemetry_ask
        && (low_prompt.contains("cidr")
            || low_prompt.contains("서브넷")
            || low_prompt.contains("subnet")
            || low_prompt.contains("vnet")
            || low_prompt.contains("피어링")
            || low_prompt.contains("peering")
            || low_prompt.contains("대역 겹침")
            || low_prompt.contains("대역 겹치"));
    if (explicit_t0 || explicit_network_topology_query) && tools.network_report.is_some() {
        if let Some(net) = tools.network_report.as_ref() {
            let is_en_net = is_english_dominant_prompt(&req.prompt);
            let unprotected_cnt = net
                .subnets_without_nsg
                .iter()
                .filter(|s| !s.is_azure_exempt)
                .count();
            let exempt_cnt = net
                .subnets_without_nsg
                .iter()
                .filter(|s| s.is_azure_exempt)
                .count();
            let lines = if is_en_net {
                vec![
                    String::from("### T0 Deterministic Audit: Deep Network Posture (VNet · CIDR · NSG · Private Endpoint)"),
                    String::new(),
                    String::from("| Metric | Observed Value | Status |"),
                    String::from("| --- | ---: | --- |"),
                    format!("| Total VNets | {} | Measured |", net.vnets_total),
                    format!(
                        "| CIDR Overlap Pairs | {} pairs | {} |",
                        net.cidr_overlaps.len(),
                        if net.cidr_overlaps.is_empty() { "Healthy" } else { "Action needed" }
                    ),
                    format!(
                        "| VNet Peerings | {} / {} Connected | Measured |",
                        net.peerings_connected_synced, net.peerings_total
                    ),
                    format!(
                        "| NSG SSH/RDP Internet Open | {} | {} |",
                        net.ssh_rdp_internet_open_count,
                        if net.ssh_rdp_internet_open_count == 0 { "Safe" } else { "Risk" }
                    ),
                    format!(
                        "| Subnets Without NSG | {} (exempt: {}) | {} |",
                        unprotected_cnt,
                        exempt_cnt,
                        if unprotected_cnt == 0 { "Safe" } else { "Review" }
                    ),
                    format!(
                        "| Private Endpoint Anomalies | failed {} / disconnected {} / cross-sub {} (total {}) | {} |",
                        net.pe_failed.len(),
                        net.pe_disconnected.len(),
                        net.pe_cross_subscription.len(),
                        net.private_endpoints_total,
                        if net.pe_failed.is_empty() && net.pe_disconnected.is_empty() {
                            "Healthy"
                        } else {
                            "Check required"
                        }
                    ),
                    String::new(),
                    String::from(
                        "> Computed deterministically from the local ontology ledger (`network_posture_analyzer`, `execution_authority = false`).",
                    ),
                ]
            } else {
                vec![
                    String::from("### T0 결정론 즉답: 네트워크 심층 감사 (VNet · CIDR · NSG · Private Endpoint)"),
                    String::new(),
                    String::from("| 항목 | 실측 수치 | 판정 |"),
                    String::from("| --- | ---: | --- |"),
                    format!("| VNet 총계 | {}건 | 실측 완료 |", net.vnets_total),
                    format!(
                        "| CIDR 중복 쌍 | {}쌍 | {} |",
                        net.cidr_overlaps.len(),
                        if net.cidr_overlaps.is_empty() { "정상" } else { "조치 필요" }
                    ),
                    format!(
                        "| VNet 피어링 | {} / {} Connected | {} |",
                        net.peerings_connected_synced, net.peerings_total, "실측"
                    ),
                    format!(
                        "| NSG SSH/RDP 인터넷 개방 | {}건 | {} |",
                        net.ssh_rdp_internet_open_count,
                        if net.ssh_rdp_internet_open_count == 0 { "안전" } else { "위험" }
                    ),
                    format!(
                        "| NSG 미보호 서브넷 | {unprotected_cnt}개 (예외 {exempt_cnt}개) | {} |",
                        if unprotected_cnt == 0 { "안전" } else { "보강 권장" }
                    ),
                    format!(
                        "| Private Endpoint 이상 | 실패 {} / 끊김 {} / 타구독 {} (총 {}건) | {} |",
                        net.pe_failed.len(),
                        net.pe_disconnected.len(),
                        net.pe_cross_subscription.len(),
                        net.private_endpoints_total,
                        if net.pe_failed.is_empty() && net.pe_disconnected.is_empty() {
                            "정상"
                        } else {
                            "점검 필요"
                        }
                    ),
                    String::new(),
                    String::from(
                        "> 결정론적 Pure-Rust 분석기(`network_posture_analyzer`)가 로컬 온톨로지 원장에서 직접 산출했습니다 (`execution_authority = false`).",
                    ),
                ]
            };
            return Some((lines.join("\n"), "observed_fact"));
        }
    }

    // Case 2: Explicit `tier == "t0"` with live K8s/AKS workload report or ontology snapshot
    if explicit_t0 {
        if let Some(k8s) = tools.k8s_report.as_ref() {
            let blk = k8s.to_evidence_block(&req.prompt);
            if !blk.is_empty() {
                let md = format!(
                    "### T0 결정론 즉답: AKS · Kubernetes 워크로드 실측 (LLM 호출 0회)\n\n```text\n{blk}\n```"
                );
                return Some((md, "observed_fact"));
            }
        }

        if let Some(db_ev) = ev {
            let is_en_snap = is_english_dominant_prompt(&req.prompt)
                || is_english_dominant_prompt(&req.raw_prompt);
            let md = if is_en_snap {
                format!(
                    "### T0 Deterministic Snapshot: Live Ontology Metrics (0 LLM Calls)\n\n\
                     | Metric | Observed Value |\n\
                     | --- | ---: |\n\
                     | Total Ontology Resources | {} ({} types) |\n\
                     | Ontology Links (`ontology_link`) | {} |\n\
                     | Failed Resources | {} |\n\
                     | Stopped / Deallocated Resources | {} |\n\
                     | Updated in Last 24h | {} |\n\
                     | Active Rules / Policies | {} / {} |\n\n\
                     > Directly aggregated from the local PostgreSQL ontology ledger (`execution_authority = false`).",
                    db_ev.resources_total,
                    db_ev.resource_type_counts.len(),
                    db_ev.links_total,
                    db_ev.failed_resources_total,
                    db_ev.stopped_or_deallocated_total,
                    db_ev.resources_updated_24h,
                    db_ev.rules_total,
                    db_ev.policies_total
                )
            } else {
                format!(
                    "### T0 결정론 즉답: 온톨로지 실시간 스냅샷 (LLM 호출 0회)\n\n\
                     | 지표 | 실측값 |\n\
                     | --- | ---: |\n\
                     | 전체 온톨로지 리소스 | {}건 ({}개 유형) |\n\
                     | 관계 링크 (`ontology_link`) | {}건 |\n\
                     | 실패(Failed) 리소스 | {}건 |\n\
                     | 중지/할당해제 리소스 | {}건 |\n\
                     | 최근 24시간 변경 리소스 | {}건 |\n\
                     | 활성 규칙 / 정책 | {}개 / {}개 |\n\n\
                     > 로컬 PostgreSQL 온톨로지 원장 직접 집계 (`execution_authority = false`).",
                    db_ev.resources_total,
                    db_ev.resource_type_counts.len(),
                    db_ev.links_total,
                    db_ev.failed_resources_total,
                    db_ev.stopped_or_deallocated_total,
                    db_ev.resources_updated_24h,
                    db_ev.rules_total,
                    db_ev.policies_total
                )
            };
            return Some((md, "observed_fact"));
        }
    }

    None
}

/// Infer domain-specific resource type token hints from the user's question via the unified
/// `RESOURCE_FAMILIES` registry so topology seeds, charts, and answers align across all Azure families.
pub(super) fn infer_prompt_resource_type_hints(prompt: &str) -> Vec<&'static str> {
    match_families_in_span(prompt)
}

pub(super) fn infer_prompt_state_filter(prompt: &str) -> Option<&'static str> {
    let low = prompt.to_ascii_lowercase();
    let asks_failed = low.contains("실패")
        || low.contains("failed")
        || low.contains("오류")
        || low.contains("저하")
        || low.contains("degraded")
        || low.contains("터진");
    let asks_stopped = low.contains("중지")
        || low.contains("정지")
        || low.contains("꺼진")
        || low.contains("꺼져")
        || low.contains("멈춘")
        || low.contains("멈춰")
        || low.contains("죽은")
        || low.contains("죽어있")
        || low.contains("할당 해제")
        || low.contains("할당해제")
        || low.contains("유휴")
        || low.contains("stopped")
        || low.contains("deallocated")
        || low.contains("disabled");
    let asks_running = low.contains("가동")
        || low.contains("실행 중")
        || low.contains("실행중")
        || low.contains("켜져")
        || low.contains("켜진")
        || low.contains("켜 있는")
        || low.contains("기동 중")
        || low.contains("기동중")
        || low.contains("동작 중")
        || low.contains("동작중")
        || low.contains("작동 중")
        || low.contains("작동중")
        || low.contains("살아있")
        || low.contains("running")
        || low.contains("ready");
    // Combined anomaly summary (e.g. "비정상·중지·실패 상태 리소스 전체 점검") keeps all anomalies
    if asks_failed && asks_stopped {
        None
    } else if asks_stopped {
        Some("stopped")
    } else if asks_failed {
        Some("failed")
    } else if asks_running {
        Some("running")
    } else {
        None
    }
}

pub(super) fn resource_matches_type_hints(
    resource_type: &str,
    id: &str,
    name: &str,
    hints: &[&str],
) -> bool {
    if hints.is_empty() {
        return true;
    }
    let rt = resource_type.trim().to_ascii_lowercase();
    let id_l = id.to_ascii_lowercase();
    let nm = name.to_ascii_lowercase();
    let has_specific_rt = !rt.is_empty() && rt != "resource";
    hints.iter().any(|h| {
        if *h == "vmss" {
            rt.contains("vmss")
                || rt.contains("vm-scale-set")
                || id_l.contains("virtualmachinescalesets")
        } else if *h == "virtual-machine" || *h == "virtualmachine" {
            (rt == "compute.vm"
                || rt.contains("virtual-machine")
                || rt.contains("virtualmachine")
                || (!has_specific_rt && id_l.contains("/virtualmachines/")))
                && !rt.contains("extension")
                && !id_l.contains("/extensions/")
                && !id_l.contains("/disks/")
                && !id_l.contains("/runcommands/")
        } else if matches!(*h, "aks" | "kubernetes" | "managedcluster" | "cluster") {
            let is_nodepool = rt.contains("node-pool")
                || rt.contains("nodepool")
                || id_l.contains("/agentpools/");
            !is_nodepool && (if has_specific_rt { rt.contains(h) } else { id_l.contains(h) || nm.contains(h) })
        } else if has_specific_rt {
            rt.contains(h)
        } else {
            id_l.contains(h) || nm.contains(h)
        }
    })
}

pub(super) fn state_matches_filter(state: &str, filter: &str) -> bool {
    let st = state.trim().to_ascii_lowercase();
    match filter {
        "stopped" => {
            st.contains("stop")
                || st.contains("dealloc")
                || st.contains("disable")
                || st.contains("off")
                || st.contains("pause")
        }
        "failed" => st.contains("fail") || st.contains("error") || st.contains("unhealthy"),
        // `Succeeded` says that provisioning finished, not that the resource runs.
        "running" => {
            st.contains("run")
                || matches!(st.trim(), "ready" | "active" | "online" | "available" | "started")
        }
        _ => true,
    }
}

/// Provisioning finished and no runtime state was collected, so whether it runs is unmeasured.
pub(super) fn is_provisioning_success(state: &str) -> bool {
    state.trim().eq_ignore_ascii_case("succeeded")
}

/// Select topology graph seed IDs strictly aligned with the user's question intent, resource family,
/// state filter, and observed answer entities. Enforces Fail-Closed behavior when a specific resource
/// family is requested and zero matching resources exist (never substitutes unrelated stopped VMs).
pub(super) fn select_topology_seed_ids(
    prompt: &str,
    answer_text: &str,
    ev: Option<&ChatDbEvidence>,
    tools: &AutonomousToolBundle,
) -> Vec<String> {
    let mut seed_ids: Vec<String> = Vec::new();
    if let Some(net) = tools.network_report.as_ref() {
        for ov in net.cidr_overlaps.iter().take(3) {
            if !seed_ids.contains(&ov.vnet_a) {
                seed_ids.push(ov.vnet_a.clone());
            }
            if !seed_ids.contains(&ov.vnet_b) && seed_ids.len() < 4 {
                seed_ids.push(ov.vnet_b.clone());
            }
        }
        for pe in net
            .pe_failed
            .iter()
            .chain(net.pe_disconnected.iter())
            .take(2)
        {
            if !seed_ids.contains(&pe.pe_name) && seed_ids.len() < 6 {
                seed_ids.push(pe.pe_name.clone());
            }
        }
        if seed_ids.is_empty() {
            seed_ids = net.observed_identifiers.iter().take(6).cloned().collect();
        }
        return seed_ids;
    }

    let Some(e) = ev else {
        return seed_ids;
    };

    let type_hints = infer_prompt_resource_type_hints(prompt);
    let state_filter = infer_prompt_state_filter(prompt);
    let ans_low = answer_text.to_ascii_lowercase();

    // Collect deduplicated scored candidates across state_anomalies, key_workload_states,
    // scoped_rg_resources, and matched_resources.
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut scored: Vec<(i32, String)> = Vec::new();

    let mut consider_state_row = |row: &crate::repos::chat::ChatResourceStateRow, base_pri: i32| {
        if row.id.trim().is_empty() || !seen.insert(row.id.clone()) {
            return;
        }
        if !resource_matches_type_hints(&row.resource_type, &row.id, &row.name, &type_hints) {
            return;
        }
        if let Some(sf) = state_filter {
            if !state_matches_filter(&row.state, sf) {
                return;
            }
        }
        let mut score = base_pri;
        let nm_low = row.name.trim().to_ascii_lowercase();
        if nm_low.len() >= 3 && ans_low.contains(&nm_low) {
            score += 100;
        }
        if !type_hints.is_empty() {
            score += 40;
        }
        if state_filter.is_some() {
            score += 20;
        }
        scored.push((score, row.id.clone()));
    };

    for row in &e.state_anomalies {
        consider_state_row(row, 30);
    }
    for row in &e.key_workload_states {
        consider_state_row(row, 25);
    }
    for row in &e.scoped_rg_resources {
        consider_state_row(row, 20);
    }

    // Also inspect matched_resources when no strict state filter excludes them (or if name is in answer).
    for row in &e.matched_resources {
        if row.id.trim().is_empty() || !seen.insert(row.id.clone()) {
            continue;
        }
        if !resource_matches_type_hints(&row.object_type, &row.id, &row.name, &type_hints) {
            continue;
        }
        let nm_low = row.name.trim().to_ascii_lowercase();
        let mentioned = nm_low.len() >= 3 && ans_low.contains(&nm_low);
        if state_filter.is_some() && !mentioned {
            continue;
        }
        let mut score = 15;
        if mentioned {
            score += 100;
        }
        if !type_hints.is_empty() {
            score += 35;
        }
        scored.push((score, row.id.clone()));
    }

    if !scored.is_empty() {
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        return scored.into_iter().take(6).map(|(_, id)| id).collect();
    }

    // Fail-Closed: when the user explicitly asked for a specific resource type or state filter
    // and zero matching resources exist in observed evidence, never fall back to unrelated VMs.
    if !type_hints.is_empty() || state_filter.is_some() {
        return Vec::new();
    }

    // Unscoped general operational query fallback
    seed_ids = e
        .matched_resources
        .iter()
        .map(|r| r.id.clone())
        .take(6)
        .collect();
    if seed_ids.is_empty() {
        seed_ids = e
            .state_anomalies
            .iter()
            .map(|r| r.id.clone())
            .take(6)
            .collect();
    }
    seed_ids
}
