// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
        // The names of these alerts in the Console, so a question about one of them finds it.
        "azure 서비스 장애",
        "애저 서비스 장애",
        "azure service outage",
        "azure 서비스 공지",
        "azure service advisory",
        "azure 예정 점검",
        "azure 조치 요청",
        "azure action required",
        "service issue",
        "planned maintenance",
        "계획된 유지",
        "health advisory",
        "security advisory",
        "security advisories",
        "보안 공지",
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
    owner: &str,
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
        async { load_safe_versioned_memory(db, owner).await.unwrap_or_default() },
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
            "title": "네트워크 · CIDR · NSG · PE 규칙 기반 심층 분석",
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
            "AKS: 클러스터 {}개 (실행 중 {} · 중지 {}) · Pod {}개 (이상 {}개) · Warning 이벤트 {}건",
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
            "네트워크: VNet {}건(CIDR 겹침 {}쌍) · NSG SSH/RDP 인터넷 개방 {}건 · PE 실패 {}/연결끊김 {}/타구독 {}",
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
            "수집한 리소스: 전체 {}건({}개 유형) · 실패 {}건 · 중지/할당해제 {}건 · 최근 24h 변경 {}건",
            db_ev.resources_total,
            db_ev.resource_type_counts.len(),
            db_ev.failed_resources_total,
            db_ev.stopped_or_deallocated_total,
            db_ev.resources_updated_24h
        ));
    }
    // Nothing was read, so nothing can be confirmed by the records.
    let is_empty = findings.is_empty() && tools.tool_cards.is_empty();
    let epistemic_mode = if epistemic_mode == "ungrounded_general" || (epistemic_mode == "observed_fact" && is_empty) { "no_records" } else { epistemic_mode };
    let epistemic_ko = match epistemic_mode {
        "no_records" => "확인된 기록 없음",
        "verified_absence" => "해당 기록 없음을 확인",
        "ontology_inference" => "기록으로 추론",
        "ontology_forecast" => "추세로 예측",
        _ => "기록으로 확인",
    };
    let verify_ko = match v_status {
        "v_claim_passed" | "verified" => "대조 통과",
        "v_claim_retried_passed" => "고쳐 쓴 뒤 대조 통과",
        "fail_closed_verified_evidence" => "확인된 기록만 표시",
        "denied_read_only" => "변경은 실행하지 않음",
        "l0_meta_grounded" => "제품 안내 기준",
        "l0_meta_grounded_ops_unavailable" => "제품 안내 기준, 기록 연결 안 됨",
        _ => "대조하지 않음",
    };
    json!({
        "headline": if epistemic_mode == "no_records" { String::from(epistemic_ko) } else { format!("{epistemic_ko} · {verify_ko}") },
        "epistemic_mode": epistemic_mode,
        "verification_status": v_status,
        "tools_executed": tools.tool_cards,
        "key_findings": findings,
        "coverage_note": "FDAI가 수집해 둔 기록을 기준으로 했습니다. 수집하지 않은 값은 0으로 바꾸지 않습니다.",
        "memory_status": {
            "version": tools.memory_version,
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
             | `/trace` | 불변 감사 로그(audit_log) 최신 시퀀스와 최근 기록 |\n\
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
                return Some((fc_md.clone(), "verified_absence"));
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
    if explicit_t0 || explicit_network_topology_query {
        let answer = tools.network_report.as_ref().and_then(|net| network_answer(&req.prompt, net));
        if let Some(md) = answer {
            return Some((md, "observed_fact"));
        }
    }

    // Case 2: Explicit `tier == "t0"` with live K8s/AKS workload report or ontology snapshot
    if explicit_t0 {
        if let Some(k8s) = tools.k8s_report.as_ref() {
            let blk = k8s.to_evidence_block(&req.prompt);
            if !blk.is_empty() {
                let md = format!(
                    "### T0 규칙 기반 즉답: AKS · Kubernetes 워크로드 실측 (LLM 호출 0회)\n\n```text\n{blk}\n```"
                );
                return Some((md, "observed_fact"));
            }
        }

        if let Some(db_ev) = ev {
            let is_en_snap = is_english_dominant_prompt(&req.raw_prompt);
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
                    "### T0 규칙 기반 즉답: 온톨로지 실시간 스냅샷 (LLM 호출 0회)\n\n\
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
    let named: Vec<String> = ev
        .map_or(&[][..], |e| e.census.named_targets.as_slice())
        .iter()
        .filter_map(|t| t.resource.as_ref().map(|r| r.id.clone()))
        .take(4)
        .collect();
    if !named.is_empty() {
        return named;
    }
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
