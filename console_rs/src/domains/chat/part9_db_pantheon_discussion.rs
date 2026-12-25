//! SRP submodule `part9_db_pantheon_discussion` split from `chat`.

#[allow(unused_imports)]
use super::*;

pub(super) fn build_db_pantheon_discussion(
    req: &ParsedStreamRequest,
    ev: &ChatDbEvidence,
) -> Vec<Value> {
    let is_en =
        is_english_dominant_prompt(&req.prompt) || is_english_dominant_prompt(&req.raw_prompt);
    let top_res = ev
        .matched_resources
        .first()
        .map(|r| short_id_label(&r.name))
        .unwrap_or_else(|| req.selected_node.clone());
    let top_inc = ev
        .incidents
        .first()
        .map(|i| i.incident_number.clone())
        .unwrap_or_else(|| {
            if is_en {
                "none".to_string()
            } else {
                "없음".to_string()
            }
        });
    if is_en {
        return vec![
            json!({
                "agent": "Muninn",
                "role": "Ontology · Lineage",
                "icon": "/agent-icons/muninn.svg",
                "stance": format!(
                    "Verified {} ontology resources and {} links around primary scope '{}' ({} related links).",
                    ev.resources_total, ev.links_total, top_res, ev.matched_links.len()
                )
            }),
            json!({
                "agent": "Forseti",
                "role": "Policy · Governance",
                "icon": "/agent-icons/forseti.svg",
                "stance": format!(
                    "Cross-checked {} active rules and {} policy artifacts under strict read-only boundary; zero mutations executed.",
                    ev.rules_total, ev.policies_total
                )
            }),
            json!({
                "agent": "Var",
                "role": "Approvals · Risk Gate",
                "icon": "/agent-icons/var.svg",
                "stance": format!(
                    "Observed {} open incidents (first {}) and {} pending HIL approvals; any state change requires 7 safeguards and explicit human approval in /operations/hil-queue.",
                    ev.incidents_open_total, top_inc, ev.hil_pending_total
                )
            }),
            json!({
                "agent": "Bragi",
                "role": "Operations Narrative",
                "icon": "/agent-icons/bragi.svg",
                "stance": format!(
                    "Reporting from {} integrity-verified audit records without substituting unmeasured metrics with 0.",
                    ev.audits_total
                )
            }),
        ];
    }
    vec![
        json!({
            "agent": "Muninn",
            "role": "온톨로지 · 계통",
            "icon": "/agent-icons/muninn.svg",
            "stance": format!(
                "온톨로지 리소스 {}건·관계 {}건 기준 대표 대상({})과 연관 관계 {}건을 실측 확인했습니다.",
                ev.resources_total, ev.links_total, top_res, ev.matched_links.len()
            )
        }),
        json!({
            "agent": "Forseti",
            "role": "정책 · 거버넌스",
            "icon": "/agent-icons/forseti.svg",
            "stance": format!(
                "등록 규칙 {}개·정책 {}개 및 조회 전용 안전 경계를 대조했습니다. 어떤 리소스 변경도 직접 실행하지 않습니다.",
                ev.rules_total, ev.policies_total
            )
        }),
        json!({
            "agent": "Var",
            "role": "승인 · 위험 평가",
            "icon": "/agent-icons/var.svg",
            "stance": format!(
                "미해결 인시던트 {}건(우선 {}) 기준 고위험 변경은 7대 안전장치 확인 및 승인 요청(/operations/hil-queue) 후에만 진행합니다.",
                ev.incidents_open_total, top_inc
            )
        }),
        json!({
            "agent": "Bragi",
            "role": "운영 요약 · 보고",
            "icon": "/agent-icons/bragi.svg",
            "stance": format!(
                "운영 이력 {}건의 실측 자료를 포함해 보고하며 미수집 지표는 0으로 대체하지 않습니다.",
                ev.audits_total
            )
        }),
    ]
}

pub(super) fn build_offline_read_only_reply(
    req: &ParsedStreamRequest,
) -> (String, Vec<Value>, Option<Value>, Vec<String>, &'static str) {
    let lower = req.prompt.to_ascii_lowercase();
    let is_en =
        is_english_dominant_prompt(&req.prompt) || is_english_dominant_prompt(&req.raw_prompt);
    let (citations, proposal, followups, topic) = build_domain_evidence(req, false);

    let target_scope = human_target_scope(&req.selected_node);
    if is_en {
        let target_scope_en =
            if req.selected_node == "active-scope" || req.selected_node == "dashboard" {
                "active scope"
            } else {
                req.selected_node.as_str()
            };
        let ctx_en = if req
            .context
            .chars()
            .any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
        {
            "active operational scope"
        } else {
            req.context.as_str()
        };
        let prefix = "[Unmeasured · Read-Only Notice] Live operator service and local DB are currently disconnected; metrics remain explicitly unmeasured and are never substituted with zero or sample data.";
        let body = if lower.starts_with("/help") {
            format!(
                "{prefix} Available read-only slash commands: /risks (incidents & top risks), /approvals (pending approvals & 7 safeguards), /ontology (resource topology), /trace (audit ledger & execution trace). All state mutations go through /operations/hil-queue."
            )
        } else if lower.starts_with("/risks") || lower.starts_with("/incidents") {
            format!(
                "{prefix} [/risks] Active incidents and lag items for scope ({ctx_en}) will render from measured data once the service or DB reconnects."
            )
        } else if lower.starts_with("/ontology") {
            format!(
                "{prefix} [/ontology] Topology lineage and blast radius for '{target_scope_en}' can be inspected in /governance/ontology once live connectivity is restored."
            )
        } else {
            let q_preview: String = req.prompt.chars().take(72).collect();
            if q_preview.is_empty() {
                format!("{prefix} Read-only safety boundary is active for '{target_scope_en}'.")
            } else {
                format!(
                    "{prefix} Read-only safety boundary verified for \"{q_preview}\". Live measured data will populate automatically when the operator service or DB reconnects."
                )
            }
        };
        return (body, citations, proposal, followups, topic);
    }
    let prefix = "[미측정 · 조회 전용 안내] 현재 운영 서비스와 로컬 DB에 연결되지 않아 실시간 수치는 미측정으로 유지하며, 0이나 예제 데이터로 대체하지 않습니다.";

    let body = if lower.starts_with("/help") {
        format!(
            "{prefix} 사용 가능한 조회 전용 슬래시 명령: /risks(리스크 · 인시던트 요약), /approvals(승인 대기 · 7대 안전장치 점검), /ontology(리소스 연결 관계 조회), /trace(감사 기록 · 실행 추적). 모든 리소스 변경은 승인 대기열(/operations/hil-queue)에서만 실행됩니다."
        )
    } else if lower.starts_with("/risks") || lower.starts_with("/incidents") {
        format!(
            "{prefix} [/risks] 현재 조회 범위({})의 핵심 리스크와 수집 지연 항목은 서비스 또는 DB가 연결되면 실측 기준으로 자동 표시됩니다.",
            req.context
        )
    } else if lower.starts_with("/ontology") {
        format!(
            "{prefix} [/ontology] '{target_scope}'의 리소스 연결 관계와 영향 범위는 서비스 또는 DB 연결 후 온톨로지(/governance/ontology)와 변경 영향 분석(/governance/blast-radius)에서 실측 자료로 확인할 수 있습니다."
        )
    } else if lower.contains("focus-cost-export")
        || req.prompt.contains("미수집")
        || req.prompt.contains("비용")
    {
        format!(
            "{prefix} 비용 수집기가 꺼져 있거나 미수집 상태일 때 비용 합계는 0으로 합산하지 않고 미측정으로 분리합니다. 설정(/settings/integrations)에서 연동 권한을 확인해 주세요."
        )
    } else if lower.contains("/approvals")
        || lower.contains("hil")
        || req.prompt.contains("승인")
        || req.prompt.contains("안전장치")
        || req.prompt.contains("롤백")
    {
        format!(
            "{prefix} 조회 범위({})의 리소스 변경은 AI 채팅에서 직접 실행하지 않으며, 7대 안전장치(중단 조건·롤백 검증·영향 범위 제한·드라이런 통과·논리 타깃 잠금·멱등성 키·2단계 감사) 심사 후 승인 대기열(/operations/hil-queue)에서 직접 승인해야 실행됩니다.",
            req.context
        )
    } else if lower.contains("mcsb")
        || lower.contains("wara")
        || req.prompt.contains("규칙")
        || req.prompt.contains("위반")
    {
        format!(
            "{prefix} 운영 규칙(MCSB/WARA) 평가와 예외 만료 검증은 운영 이력(/evidence/audit)에서 무결성 해시와 함께 확인할 수 있습니다. 실시간 위반 건수는 서비스 또는 DB 연결 후 표시됩니다."
        )
    } else if lower.contains("/trace") || req.prompt.contains("감사") || req.prompt.contains("추적")
    {
        format!(
            "{prefix} 실행 추적과 2단계 감사 기록 무결성 검증은 감사 · 이력(/evidence/trace)에서 확인할 수 있습니다. 조회 범위({})의 읽기 전용 경계는 정상 유지 중입니다.",
            req.context
        )
    } else if req.mode == "discussion" {
        format!(
            "{prefix} 다중 관점 검토(계통·정책·승인·요약)로 '{target_scope}'의 조회 전용 안전 경계를 확인했습니다. 실제 리소스 변경은 승인 대기열을 통해서만 진행됩니다."
        )
    } else {
        let q_preview: String = req.prompt.chars().take(72).collect();
        if q_preview.is_empty() {
            format!(
                "{prefix} 현재 조회 범위({})와 대상('{target_scope}') 기준으로 조회 전용 안전 경계가 유지 중입니다.",
                req.context
            )
        } else {
            format!(
                "{prefix} 질문(\"{q_preview}\")에 대해 {} 범위의 조회 전용 안전 경계를 확인했습니다. 운영 서비스 또는 DB가 연결되면 실측 자료로 자동 전환됩니다.",
                req.context
            )
        }
    };

    (body, citations, proposal, followups, topic)
}

pub(super) fn build_domain_evidence(
    req: &ParsedStreamRequest,
    measured: bool,
) -> (Vec<Value>, Option<Value>, Vec<String>, &'static str) {
    let lower = req.prompt.to_ascii_lowercase();
    let is_en =
        is_english_dominant_prompt(&req.prompt) || is_english_dominant_prompt(&req.raw_prompt);
    let state_tag = if measured { "measured" } else { "not-measured" };

    let topic = if lower.starts_with("/help") {
        "help"
    } else if lower.starts_with("/risks") || lower.starts_with("/incidents") {
        "risks"
    } else if lower.contains("focus-cost-export") || req.prompt.contains("미수집") {
        "unavailable"
    } else if lower.contains("/approvals")
        || lower.contains("hil")
        || req.prompt.contains("승인")
        || req.prompt.contains("안전장치")
    {
        "hil"
    } else if lower.contains("mcsb") || lower.contains("wara") || req.prompt.contains("규칙") {
        "rules"
    } else if lower.contains("/trace") || req.prompt.contains("감사") {
        "trace"
    } else {
        "ontology"
    };

    let target_scope_en = if req.selected_node == "active-scope" || req.selected_node == "dashboard"
    {
        "active scope"
    } else {
        req.selected_node.as_str()
    };
    let citations = if is_en {
        vec![
            json!({
                "id": 1,
                "label": format!("Live Telemetry Boundary ({target_scope_en} · {state_tag})"),
                "ref_id": if measured { "obs-live-stream" } else { "obs-not-measured" },
                "panel_id": "live",
                "item_id": req.selected_node,
                "href": build_cross_domain_href("/operations/live", &req.selected_node)
            }),
            json!({
                "id": 2,
                "label": format!("Ontology Lineage Boundary ({target_scope_en} · {state_tag})"),
                "ref_id": if measured { "inv-lineage-live" } else { "inv-not-measured" },
                "panel_id": "ontology",
                "item_id": req.selected_node,
                "href": build_cross_domain_href("/governance/ontology", &req.selected_node)
            }),
            json!({
                "id": 3,
                "label": "Two-Phase Audit Ledger · Read-Only Safety Boundary",
                "ref_id": "audit-boundary-readonly",
                "panel_id": "audit",
                "item_id": "",
                "href": "/evidence/audit"
            }),
        ]
    } else {
        vec![
            json!({
                "id": 1,
                "label": format!("실시간 관측 경계 참조 ({} · {})", human_target_scope(&req.selected_node), state_tag),
                "ref_id": if measured { "obs-live-stream" } else { "obs-not-measured" },
                "panel_id": "live",
                "item_id": req.selected_node,
                "href": build_cross_domain_href("/operations/live", &req.selected_node)
            }),
            json!({
                "id": 2,
                "label": format!("온톨로지 계통 경계 ({} · {})", human_target_scope(&req.selected_node), state_tag),
                "ref_id": if measured { "inv-lineage-live" } else { "inv-not-measured" },
                "panel_id": "ontology",
                "item_id": req.selected_node,
                "href": build_cross_domain_href("/governance/ontology", &req.selected_node)
            }),
            json!({
                "id": 3,
                "label": "2단계 운영 이력 · 조회 전용 안전 경계",
                "ref_id": "audit-boundary-readonly",
                "panel_id": "audit",
                "item_id": "",
                "href": "/evidence/audit"
            }),
        ]
    };

    // Never fabricate a sample HIL proposal draft when ungrounded.
    let proposal: Option<Value> = None;

    let followups = if is_en {
        match topic {
            "unavailable" => vec![
                "Check collector connectivity recovery checklist".to_string(),
                "Inspect readiness status of other data sources".to_string(),
            ],
            "hil" => vec![
                "Verify 7-safeguard evidence requirements".to_string(),
                "Inspect approval queue and rollback boundaries".to_string(),
            ],
            "rules" => vec![
                "Inspect governance rule (MCSB/WARA) compliance posture".to_string(),
                "Open Saga audit ledger hash verification".to_string(),
            ],
            "help" => vec![
                "/risks Summarize active operational risks".to_string(),
                "/approvals Review pending approval priorities".to_string(),
            ],
            _ => vec![
                "/ontology Inspect observed resource relationships and lineage".to_string(),
                "/approvals Review 7 safeguards and approval boundaries".to_string(),
            ],
        }
    } else {
        match topic {
            "unavailable" => vec![
                "수집기 연결 복구 체크리스트 보기".to_string(),
                "다른 데이터 소스 준비 상태 점검".to_string(),
            ],
            "hil" => vec![
                "7대 안전장치 세부 증적 항목 확인".to_string(),
                "승인 요청 대기열 및 롤백 경계 점검".to_string(),
            ],
            "rules" => vec![
                "운영 규칙(MCSB/WARA) 정책 평가 현황 점검".to_string(),
                "Saga 운영 이력 해시 검증 열기".to_string(),
            ],
            "help" => vec![
                "/risks 현재 화면 리스크 요약".to_string(),
                "/approvals 승인 대기 우선순위".to_string(),
            ],
            _ => vec![
                "/ontology 선택 대상 관계 및 데이터 계통 조회".to_string(),
                "/approvals 7대 안전장치 및 승인 경계 확인".to_string(),
            ],
        }
    };

    (citations, proposal, followups, topic)
}

pub(super) fn build_lineage_preview(selected_node: &str) -> Value {
    json!({
        "selected": selected_node,
        "measurement_state": "not-measured",
        "hops": 0,
        "nodes": [],
        "edges": []
    })
}

pub(super) fn build_pantheon_discussion(req: &ParsedStreamRequest, measured: bool) -> Vec<Value> {
    let is_en =
        is_english_dominant_prompt(&req.prompt) || is_english_dominant_prompt(&req.raw_prompt);
    if is_en {
        let state_label = if measured {
            "measured data"
        } else {
            "unmeasured (not-measured) boundary"
        };
        let ctx_en = if req
            .context
            .chars()
            .any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
        {
            "active operational scope"
        } else {
            req.context.as_str()
        };
        return vec![
            json!({
                "agent": "Muninn",
                "role": "Ontology · Lineage",
                "icon": "/agent-icons/muninn.svg",
                "stance": format!(
                    "Ontology lineage for target ({}) in scope ({ctx_en}) is verified once live collector or DB connectivity is active ({state_label}).",
                    req.selected_node
                )
            }),
            json!({
                "agent": "Forseti",
                "role": "Policy · Governance",
                "icon": "/agent-icons/forseti.svg",
                "stance": "Read-only boundary enforced. No infrastructure mutation executes directly from chat; all 7 safeguards are required."
            }),
            json!({
                "agent": "Var",
                "role": "Approval · Risk",
                "icon": "/agent-icons/var.svg",
                "stance": "High-risk A3 changes require explicit operator approval through /operations/hil-queue before execution."
            }),
            json!({
                "agent": "Bragi",
                "role": "Operational Summary",
                "icon": "/agent-icons/bragi.svg",
                "stance": "Unmeasured metrics are explicitly marked rather than substituted with zero or sample values."
            }),
        ];
    }
    let state_label = if measured {
        "실측 자료"
    } else {
        "미측정(not-measured) 경계"
    };
    vec![
        json!({
            "agent": "Muninn",
            "role": "온톨로지 · 계통",
            "icon": "/agent-icons/muninn.svg",
            "stance": format!(
                "{} 기준 선택 대상({})의 온톨로지 계통은 상위 수집기 또는 실측 DB 연결 후 검증합니다 ({}).",
                req.context, req.selected_node, state_label
            )
        }),
        json!({
            "agent": "Forseti",
            "role": "정책 · 거버넌스",
            "icon": "/agent-icons/forseti.svg",
            "stance": "조회 전용 경계를 유지합니다. 어떤 리소스 변경도 직접 실행하지 않으며 7대 안전장치 검증이 필수입니다."
        }),
        json!({
            "agent": "Var",
            "role": "승인 · 위험 평가",
            "icon": "/agent-icons/var.svg",
            "stance": "A3 고위험 변경은 승인 요청(/operations/hil-queue)으로 초안 전달 후 명시적 운영자 승인을 거쳐야 합니다."
        }),
        json!({
            "agent": "Bragi",
            "role": "운영 요약 · 보고",
            "icon": "/agent-icons/bragi.svg",
            "stance": "미수집 지표는 0이나 예제 데이터로 대체하지 않고 분리 표기하며, 실측 출처가 확인될 때만 인용합니다."
        }),
    ]
}

pub(super) fn offline_source_readiness() -> Vec<Value> {
    vec![
        json!({
            "id": "ontology-inventory",
            "label": "온톨로지 · 리소스 인벤토리",
            "agent": "Muninn",
            "icon": "/agent-icons/muninn.svg",
            "state": "not-measured",
            "status": "not-measured",
            "healthy": false,
            "detail": "operator-service not connected (never substituted with 0)", "detail_ko": "operator-service 미연결 (0으로 대체하지 않음)"
        }),
        json!({
            "id": "audit-log",
            "label": "감사 로그 (2단계 · SHA-256)",
            "agent": "Saga",
            "icon": "/agent-icons/saga.svg",
            "state": "not-measured",
            "status": "not-measured",
            "healthy": false,
            "detail": "operator-service not connected", "detail_ko": "operator-service 미연결"
        }),
        json!({
            "id": "hil-queue",
            "label": "인시던트 · 승인 연계 현황",
            "agent": "Var",
            "icon": "/agent-icons/var.svg",
            "state": "not-measured",
            "status": "not-measured",
            "healthy": false,
            "detail": "Operator service not connected", "detail_ko": "운영 서비스 미연결"
        }),
        json!({
            "id": "operating-rules",
            "label": "운영 규칙 (MCSB / WARA)",
            "agent": "Forseti",
            "icon": "/agent-icons/forseti.svg",
            "state": "not-measured",
            "status": "not-measured",
            "healthy": false,
            "detail": "operator-service not connected", "detail_ko": "operator-service 미연결"
        }),
        json!({
            "id": "knowledge-docs",
            "label": "지식 관리 · 운영 문서",
            "agent": "Odin",
            "icon": "/agent-icons/odin.svg",
            "state": "not-measured",
            "status": "not-measured",
            "healthy": false,
            "detail": "operator-service not connected", "detail_ko": "operator-service 미연결"
        }),
        json!({
            "id": "focus-cost-export",
            "label": "focus-cost-export (비용 내보내기)",
            "agent": "Njord",
            "icon": "/azure-icons/storage-account.svg",
            "state": "unavailable",
            "status": "unavailable",
            "healthy": false,
            "detail": "No data (not collected; never substitute 0)", "detail_ko": "데이터 없음 (미수집 · 0 대체 금지)"
        }),
    ]
}
