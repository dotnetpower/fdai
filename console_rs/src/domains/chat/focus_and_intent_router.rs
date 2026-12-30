// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Dedicated SRP module for sidebar/drawer focus-scoped grounding, panel-slug
//! scope sanitization, multi-turn session focus continuity, resource-quantity
//! intent routing, billing-cost misroute prevention, and targeted read-only
//! mutation guidance.

#[allow(unused_imports)]
use super::*;

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, OnceLock};

const MAX_SESSION_FOCUS_CACHE: usize = 256;

fn session_focus_cache() -> &'static Mutex<VecDeque<(String, fdai_domain_core::chat_focus_grounding::ChatFocusContext)>> {
    static CACHE: OnceLock<Mutex<VecDeque<(String, fdai_domain_core::chat_focus_grounding::ChatFocusContext)>>> =
        OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(VecDeque::new()))
}

pub(super) fn remember_session_focus(
    session_id: &str,
    fc: &fdai_domain_core::chat_focus_grounding::ChatFocusContext,
) {
    let sid = session_id.trim();
    if sid.is_empty() || (fc.display_title.trim().is_empty() && fc.entity_id.trim().is_empty()) {
        return;
    }
    if let Ok(mut guard) = session_focus_cache().lock() {
        guard.retain(|(k, _)| k != sid);
        guard.push_back((sid.to_string(), fc.clone()));
        while guard.len() > MAX_SESSION_FOCUS_CACHE {
            guard.pop_front();
        }
    }
}

pub(super) fn recall_session_focus(
    session_id: &str,
) -> Option<fdai_domain_core::chat_focus_grounding::ChatFocusContext> {
    let sid = session_id.trim();
    if sid.is_empty() {
        return None;
    }
    session_focus_cache()
        .lock()
        .ok()
        .and_then(|g| g.iter().rev().find(|(k, _)| k == sid).map(|(_, v)| v.clone()))
}

pub(super) fn clear_session_focus(session_id: &str) {
    let sid = session_id.trim();
    if sid.is_empty() {
        return;
    }
    if let Ok(mut guard) = session_focus_cache().lock() {
        guard.retain(|(k, _)| k != sid);
    }
}

/// Korean postposition selector based on Hangul final consonant (batchim).
fn has_korean_batchim(text: &str) -> bool {
    let last_hangul = text
        .chars()
        .rev()
        .find(|c| ('\u{AC00}'..='\u{D7A3}').contains(c) || c.is_ascii_alphanumeric());
    match last_hangul {
        Some(c) if ('\u{AC00}'..='\u{D7A3}').contains(&c) => ((c as u32) - 0xAC00) % 28 != 0,
        Some('l' | 'L' | 'm' | 'M' | 'n' | 'N' | 'r' | 'R' | '0' | '1' | '3' | '6' | '7' | '8') => true,
        _ => false,
    }
}

#[must_use]
pub(super) fn ko_eul_reul(text: &str) -> &'static str {
    if has_korean_batchim(text) { "을" } else { "를" }
}

#[must_use]
pub(super) fn ko_eun_neun(text: &str) -> &'static str {
    if has_korean_batchim(text) { "은" } else { "는" }
}

/// Normalize a client-supplied `selected_node` value so console navigation panel
/// slugs (e.g. `capabilities`, `live`, `rules`, `settings-iam`) never pollute
/// resource search keywords or mutation target labels.
#[must_use]
pub(super) fn normalize_selected_node_scope(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || fdai_domain_core::chat_focus_grounding::is_console_panel_slug(trimmed)
    {
        String::from("active-scope")
    } else {
        trimmed.to_string()
    }
}

/// Detect natural-language quantity / count queries (e.g. "지금 서버 몇대야?",
/// "켜져 있는 서버 몇대야?", "AKS 클러스터 몇 개야?", "how many servers are running?").
#[must_use]
pub(super) fn is_quantity_or_count_prompt(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    trimmed.contains("몇 대")
        || trimmed.contains("몇대")
        || trimmed.contains("몇 개")
        || trimmed.contains("몇개")
        || trimmed.contains("총 몇")
        || trimmed.contains("대수")
        || trimmed.contains("수량")
        || trimmed.contains("개수")
        || trimmed.contains("갯수")
        || lower.contains("how many")
        || lower.contains("total count")
        || lower.contains("count of ")
        || lower.contains("number of ")
}

/// Detect whether the prompt references a generic compute server ("서버" / "server")
/// rather than a database/web/MCP/DNS server compound term.
#[must_use]
pub(super) fn prompt_mentions_compute_server(prompt: &str) -> bool {
    let nq = NormalizedQuery::from_raw(prompt);
    let compact = nq.compact.as_str();
    let lower = nq.lower.as_str();
    let non_vm_server_compounds = [
        "sql서버",
        "포스트그레스서버",
        "포스트그레서버",
        "데이터베이스서버",
        "디비서버",
        "db서버",
        "mysql서버",
        "mariadb서버",
        "mcp서버",
        "콘솔서버",
        "웹서버",
        "앱서버",
        "api서버",
        "dns서버",
        "메일서버",
        "sql server",
        "postgres server",
        "postgresql server",
        "flexible server",
        "database server",
        "mysql server",
        "mcp server",
        "console server",
        "web server",
        "app server",
        "dns server",
    ];
    if non_vm_server_compounds
        .iter()
        .any(|c| compact.contains(c) || lower.contains(c))
    {
        return false;
    }
    compact.contains("가상서버")
        || compact.contains("서버")
        || nq
            .ascii_words
            .iter()
            .any(|w| w == "server" || w == "servers")
}

/// Detect console-item, agent, skill/tool, capability, handover, or workflow prompts
/// so T0 self-knowledge concept cards and T0 resource-absence receipts never hijack them.
#[must_use]
pub(super) fn prompt_is_console_item_or_agent_ops_ask(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') {
        return false;
    }
    let has_catalog_sig = trimmed.contains("지원 기능")
        || trimmed.contains("도구의 입력")
        || trimmed.contains("입력 파라미터")
        || trimmed.contains("안전한 운영 활용")
        || trimmed.contains("판단 근거")
        || trimmed.contains("다음 안전 절차")
        || trimmed.contains("최근 활동 근거")
        || trimmed.contains("역할, 권한 경계")
        || (trimmed.contains("변경 영향") && trimmed.contains("승인 요건"))
        || trimmed.contains("적용 가능성")
        || trimmed.contains("항목의 현재 상태")
        || trimmed.contains("항목의 실측")
        || trimmed.contains("항목의 원인")
        || trimmed.contains("작업 흐름 '");
    if has_catalog_sig {
        return true;
    }
    let low = trimmed.to_ascii_lowercase();
    let mentions_named_agent = [
        "odin", "thor", "forseti", "huginn", "heimdall", "var", "vidar", "bragi", "saga", "mimir",
        "norns", "muninn", "njord", "freyr", "loki",
    ]
    .iter()
    .any(|a| low.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == *a));
    mentions_named_agent
        && (trimmed.contains("에이전트")
            || trimmed.contains("역할")
            || trimmed.contains("권한")
            || trimmed.contains("활동")
            || trimmed.contains("판단"))
}

/// Detect whether a short follow-up prompt refers back to the previous focused item
/// (e.g. "이거 왜 관찰 전용이야?", "실제 적용으로 전환하려면 어떻게 해?", "자세히 설명해줘").
#[must_use]
pub(super) fn is_focus_followup_prompt(prompt: &str) -> bool {
    let trimmed = prompt.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    trimmed.contains("이거")
        || trimmed.contains("이것")
        || trimmed.contains("그거")
        || trimmed.contains("이 항목")
        || trimmed.contains("이 기능")
        || trimmed.contains("관찰 전용")
        || trimmed.contains("왜 관찰")
        || trimmed.contains("왜 shadow")
        || low.contains("why shadow")
        || low.contains("observe-only")
        || (trimmed.contains("승격") && trimmed.chars().count() <= 40)
        || (trimmed.contains("실제 적용") && trimmed.chars().count() <= 40)
        || (trimmed.contains("자세히") && trimmed.chars().count() <= 30)
}

/// Synchronize session-level focus continuity before routing:
/// - Explicit `focus_context` is persisted for the session.
/// - Global resource/count/mutation/slash queries clear stale session focus.
/// - Anaphoric/focus follow-up questions recall the session's last focus context.
/// What a question does with the item that its conversation is about.
enum FocusStep {
    Remember(fdai_domain_core::chat_focus_grounding::ChatFocusContext),
    Forget,
    Recall,
    Leave,
}

fn focus_step(req: &ParsedStreamRequest) -> FocusStep {
    let clean = strip_panel_header_prefix(&req.prompt);
    let type_hints = infer_prompt_resource_type_hints(&clean);
    let state_filter = infer_prompt_state_filter(&clean);
    let is_global_override = req.mutation_blocked
        || clean.trim().starts_with('/')
        || (is_quantity_or_count_prompt(&clean) && (!type_hints.is_empty() || state_filter.is_some()))
        || (!type_hints.is_empty() && state_filter.is_some());

    if let Some(ref fc) = req.focus_context {
        if !fc.display_title.trim().is_empty() || !fc.entity_id.trim().is_empty() {
            return FocusStep::Remember(fc.clone());
        }
    }

    if is_global_override {
        return FocusStep::Forget;
    }
    if is_focus_followup_prompt(&clean) { FocusStep::Recall } else { FocusStep::Leave }
}

/// Keeps the item of a conversation for its next question. The database comes first, because another
/// console may have answered the question in between.
pub(super) async fn reconcile_session_focus(db: &crate::db::DbHandle, req: &mut ParsedStreamRequest) {
    let step = focus_step(req);
    let shared = match &step {
        FocusStep::Leave => None,
        _ => crate::repos::chat::SharedFocus::of(db, req.viewer.owner_id(), req.session_id.trim()),
    };
    match step {
        FocusStep::Remember(focus) => {
            remember_session_focus(&req.session_id, &focus);
            if let (Some(shared), Ok(focus)) = (&shared, serde_json::to_value(&focus)) {
                if let Err(reason) = shared.set(&focus).await {
                    eprintln!("[fdai-console] the item of a conversation was not shared: {reason}");
                }
            }
        }
        FocusStep::Forget => {
            clear_session_focus(&req.session_id);
            if let Some(shared) = &shared {
                if let Err(reason) = shared.clear().await {
                    eprintln!("[fdai-console] the item of a conversation was not removed: {reason}");
                }
            }
        }
        FocusStep::Recall => {
            let recalled = match &shared {
                Some(shared) => shared.get().await.and_then(|v| serde_json::from_value(v).ok()),
                None => recall_session_focus(&req.session_id),
            };
            if recalled.is_some() {
                req.focus_context = recalled;
            }
        }
        FocusStep::Leave => {}
    }
}

/// Strip auto-generated drawer context wrappers (`[관측 수치: ...]`) so topic
/// detectors inspect real user intent instead of incidental words in metadata.
#[must_use]
pub(super) fn strip_drawer_metadata_noise(clean_prompt: &str) -> String {
    let mut out = String::with_capacity(clean_prompt.len());
    let mut rest = clean_prompt;
    while let Some(start) = rest.find("[관측 수치:") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start..].find(']') {
            rest = &rest[start + end + 1..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// Guarded billing/FOCUS cost detector that prevents non-cost sidebar item asks
/// from misrouting to the FOCUS storage-permission template.
#[must_use]
pub(super) fn is_billing_cost_prompt_guarded(
    req: &ParsedStreamRequest,
    clean_prompt: &str,
) -> bool {
    if let Some(fc) = req.focus_context.as_ref() {
        let dom = fc.source_domain.trim().to_ascii_lowercase();
        let panel = fc.source_panel.trim().to_ascii_lowercase();
        let kind = fdai_domain_core::chat_focus_grounding::sanitize_entity_kind(&fc.entity_kind);
        let is_cost_surface =
            panel == "cost-governance" || panel == "llm-cost" || kind == "cost_governance";
        if !is_cost_surface
            && (!fc.display_title.trim().is_empty()
                || matches!(
                    dom.as_str(),
                    "agents" | "operations" | "evidence" | "labs" | "settings" | "governance"
                ))
        {
            return false;
        }
    }
    let intent_text = strip_drawer_metadata_noise(clean_prompt);
    let intent_lower = intent_text.to_ascii_lowercase();
    if prompt_is_console_item_or_agent_ops_ask(&intent_text) {
        return false;
    }
    intent_lower.contains("focus-cost-export")
        || intent_text.contains("미수집")
        || intent_text.contains("수집되지 않은")
        || intent_text.contains("미측정된")
        || intent_text.contains("청구")
        || intent_text.contains("예산")
        || intent_text.contains("달러")
        || intent_text.contains("과금")
        || intent_text.contains("요금")
        || intent_lower.contains("billing")
        || intent_lower.contains("budget")
        || intent_lower.contains("invoice")
        || intent_lower.contains("spend")
        || intent_lower.contains("finops")
        || ((intent_text.contains("비용") || intent_lower.contains("cost"))
            && !intent_text.contains("유휴")
            && !intent_text.contains("할당")
            && !intent_text.contains("중지")
            && !intent_lower.contains("idle")
            && !intent_lower.contains("stopped"))
}

/// Decide whether a turn should be answered directly as a focused console-item
/// explanation rather than falling through generic keyword templates.
#[must_use]
pub(super) fn should_route_as_focused_item_reply(
    req: &ParsedStreamRequest,
    clean_prompt: &str,
    type_hints: &[&'static str],
    state_filter: Option<&'static str>,
) -> bool {
    let trimmed = clean_prompt.trim();
    if trimmed.starts_with('/') {
        return false;
    }
    if is_quantity_or_count_prompt(trimmed) && !type_hints.is_empty() {
        return false;
    }
    if is_live_monitor_screen_prompt(req, trimmed) {
        return false;
    }
    let Some(fc) = req.focus_context.as_ref() else {
        return prompt_is_console_item_or_agent_ops_ask(trimmed);
    };
    if fc.display_title.trim().is_empty() && fc.entity_id.trim().is_empty() {
        return prompt_is_console_item_or_agent_ops_ask(trimmed);
    }
    if state_filter.is_some() && !type_hints.is_empty() && fc.entity_kind != "azure_resource" {
        return false;
    }
    let kind = fdai_domain_core::chat_focus_grounding::sanitize_entity_kind(&fc.entity_kind);
    if kind == "azure_resource" {
        return false;
    }
    true
}

fn domain_label_ko(domain: &str) -> &'static str {
    match domain.trim().to_ascii_lowercase().as_str() {
        "overview" => "전체 현황",
        "operations" => "운영",
        "agents" => "에이전트",
        "governance" => "거버넌스",
        "evidence" => "감사 · 이력",
        "labs" => "실험실",
        "settings" => "설정",
        "chat" => "채팅",
        _ => "운영 콘솔",
    }
}

fn panel_route_href(domain: &str, panel: &str) -> String {
    let d = domain.trim().to_ascii_lowercase();
    let p = panel.trim().to_ascii_lowercase();
    if d.is_empty() || p.is_empty() {
        String::from("/overview/dashboard")
    } else if d == "settings" && p.starts_with("settings-") {
        format!("/settings/{}", p.trim_start_matches("settings-"))
    } else {
        format!("/{d}/{p}")
    }
}

fn pantheon_agent_role_ko(prompt: &str) -> Option<(&'static str, &'static str)> {
    let low = prompt.to_ascii_lowercase();
    let table: &[(&str, &str, &str)] = &[
        ("odin", "Odin (오딘)", "서로 부딪히는 운영 목표의 우선순위 중재 (직접 실행 권한 없음)"),
        ("thor", "Thor (토르)", "승인된 변경을 격리 실행기로 수행하는 유일한 실행자 (승인자 Var와 분리)"),
        ("forseti", "Forseti (포르세티)", "정책·위험 판정과 보안 이벤트 분류 (실행하지 않음)"),
        ("huginn", "Huginn (후긴)", "외부 신호 수집·정규화·중복 제거"),
        ("heimdall", "Heimdall (헤임달)", "이상·달라진 설정 탐지와 변경 효과의 독립 확인 (읽기 전용)"),
        ("vidar", "Vidar (비다르)", "실패한 변경의 복구 준비와 요청"),
        ("var", "Var (바르)", "담당자 승인 수집·직무 분리·필요한 승인 수 확인 (실행자 Thor와 분리)"),
        ("bragi", "Bragi (브라기)", "운영자 대화·설명·진행 상황 안내 (조회 전용)"),
        ("saga", "Saga (사가)", "변조를 확인할 수 있는 감사 기록 보존"),
        ("mimir", "Mimir (미미르)", "규칙 후보 검토와 규칙·정책 카탈로그 관리"),
        ("muninn", "Muninn (무닌)", "상태 스냅샷과 종결 사례 기억"),
        ("norns", "Norns (노른)", "결과 학습과 규칙 변경 제안 (직접 적용하지 않음)"),
        ("njord", "Njord (뇨르드)", "비용 이상과 유휴 리소스 분석 (읽기 전용)"),
        ("freyr", "Freyr (프레이르)", "용량 예측과 자원 크기 제안 (읽기 전용)"),
        ("loki", "Loki (로키)", "복원력 점수와 승인된 카오스 실험 제안"),
    ];
    for &(key, name, role) in table {
        if low.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == key) {
            return Some((name, role));
        }
    }
    None
}

/// Build a screen-accurate, ledger-grounded response for "Ask in chat" clicks,
/// prefilled console item queries, and anaphoric follow-ups on focused items.
pub(super) fn build_focused_item_grounded_reply(
    req: &ParsedStreamRequest,
    ev: &ChatDbEvidence,
    focus_ev: Option<&crate::repos::chat_focus_resolver::FocusLedgerEvidence>,
    is_en: bool,
    latest_audit_kst: &str,
) -> (String, Vec<Value>, Option<Value>, Vec<String>, &'static str) {
    let fc = req.focus_context.as_ref();
    let inferred_quoted_title = req
        .prompt
        .split('\'')
        .nth(1)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let agent_hit = pantheon_agent_role_ko(&req.prompt);
    let title = fc
        .map(|f| f.display_title.trim())
        .filter(|s| !s.is_empty())
        .or(inferred_quoted_title)
        .or_else(|| agent_hit.map(|(n, _)| n))
        .unwrap_or("선택된 항목");

    let inferred_skill = fc.is_none() && (req.prompt.contains("도구의") || req.prompt.contains("입력 파라미터"));
    let inferred_cap = fc.is_none() && req.prompt.contains("지원 기능");
    let inferred_agent = fc.is_none() && agent_hit.is_some();

    let source_domain = fc
        .map(|f| f.source_domain.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(if inferred_cap || inferred_skill || inferred_agent { "agents" } else { "" });
    let source_panel = fc
        .map(|f| f.source_panel.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(if inferred_skill {
            "skills"
        } else if inferred_cap {
            "capabilities"
        } else if inferred_agent {
            "agents"
        } else {
            ""
        });
    let entity_id = fc.map(|f| f.entity_id.trim()).unwrap_or("");
    let raw_reason = fc.map(|f| f.raw_reason.trim()).unwrap_or("");
    let kind = fc
        .map(|f| fdai_domain_core::chat_focus_grounding::sanitize_entity_kind(&f.entity_kind))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if inferred_skill {
                String::from("skill")
            } else if inferred_cap {
                String::from("capability")
            } else if inferred_agent {
                String::from("agent")
            } else {
                String::new()
            }
        });

    let panel_href = panel_route_href(source_domain, source_panel);
    let dom_ko = domain_label_ko(source_domain);
    let asks_why_shadow = req.prompt.contains("관찰 전용")
        || req.prompt.contains("왜 관찰")
        || req.prompt.to_ascii_lowercase().contains("shadow")
        || req.prompt.contains("승격")
        || req.prompt.contains("실제 적용");

    let ledger_snippet = focus_ev
        .filter(|fe| fe.ledger_found && !fe.evidence_block.trim().is_empty())
        .map(|fe| {
            fe.evidence_block
                .lines()
                .filter(|l| {
                    let t = l.trim();
                    !t.is_empty() && !t.starts_with('[')
                })
                .take(5)
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();

    let matched_incident = ev.incidents.iter().find(|i| {
        let id_l = entity_id.to_ascii_lowercase();
        let t_l = title.to_ascii_lowercase();
        (!id_l.is_empty()
            && (i.incident_number.to_ascii_lowercase() == id_l
                || i.correlation_id.to_ascii_lowercase().contains(&id_l)))
            || t_l.contains(&i.incident_number.to_ascii_lowercase())
    });
    let matched_rule = ev.observed_rules.iter().find(|r| {
        let id_l = entity_id.to_ascii_lowercase();
        let t_l = title.to_ascii_lowercase();
        (!id_l.is_empty() && r.rule_id.to_ascii_lowercase().contains(&id_l))
            || (!r.title_ko.trim().is_empty() && t_l.contains(&r.title_ko.to_ascii_lowercase()))
            || (!r.title_ko.trim().is_empty() && r.title_ko.to_ascii_lowercase().contains(&t_l))
    });
    // The newest record stands in only when no record was chosen: another record is a wrong answer.
    let chosen_seq = fc.and_then(|f| f.audit_seq).or_else(|| {
        entity_id.strip_prefix("audit:").or_else(|| entity_id.strip_prefix("audit-"))?.parse().ok()
    });
    let matched_audit = ev.recent_audits.iter().find(|a| match chosen_seq {
        Some(seq) => a.seq == seq,
        None => entity_id.is_empty() || (!a.correlation_id.is_empty() && entity_id.ends_with(&a.correlation_id)),
    });
    let chosen_label = chosen_seq.map_or_else(|| entity_id.to_string(), |seq| format!("#{seq}"));
    // The focus lookup reads the whole log, so it can hold a record that is no longer recent.
    let chosen_in_ledger = !ledger_snippet.is_empty()
        && chosen_seq.is_none_or(|seq| ledger_snippet.contains(&format!("audit_seq=#{seq} ")));
    let is_agent_catalog_kind = matches!(kind.as_str(), "capability" | "skill" | "agent");
    let is_cost_kpi_card = !is_agent_catalog_kind
        && (kind == "cost_governance"
            || entity_id.to_ascii_lowercase().contains("cost")
            || (source_domain.eq_ignore_ascii_case("overview") && title.contains("비용")));

    let body = if is_en {
        let mut lines = vec![
            format!("### Focused Item Analysis: `{title}`"),
            String::new(),
            format!(
                "- **Screen context**: `{source_domain}` / `{source_panel}`{}",
                if entity_id.is_empty() { String::new() } else { format!(" · ID `{entity_id}`") }
            ),
        ];
        if !raw_reason.is_empty() {
            lines.push(format!("- **Observed item details**: {raw_reason}"));
        }
        if asks_why_shadow {
            lines.push(String::from(
                "- **Why observe-only (Shadow)**: Under FDAI Constitution Article 7, every new capability starts in Shadow mode so telemetry and rule outcomes are verified without mutating cloud resources. Promotion to Enforce requires gate evidence and explicit approval in `/governance/promotion-gates`.",
            ));
        }
        if let Some((aname, arole)) = agent_hit {
            lines.push(format!("- **Agent Pantheon role**: **{aname}** — {arole}"));
        }
        if let Some(inc) = matched_incident {
            lines.push(format!(
                "- **Matched incident record**: `{}` · target `{}` · vertical `{}` · severity `{}` · state `{}` [1].",
                inc.incident_number, inc.target_resource, inc.vertical, inc.severity, inc.state
            ));
        } else if let Some(rule) = matched_rule {
            lines.push(format!(
                "- **Matched governance rule**: `{}` ({}) · severity `{}` · target `{}` [1].",
                rule.rule_id, rule.title_ko, rule.severity, rule.resource_type
            ));
        } else if kind == "audit_event" {
            if let Some(a) = matched_audit {
                lines.push(format!(
                    "- **Observed audit entry (`#{}`)**: actor `{}` · action `{}` · target `{}` [1].",
                    a.seq, a.actor, a.action_kind, a.target_resource
                ));
            } else if chosen_in_ledger {
                lines.push(format!("- **Selected audit entry (`{chosen_label}`)**: see the ledger evidence below [1]."));
            } else if !chosen_label.is_empty() {
                lines.push(format!(
                    "- **Selected audit entry (`{chosen_label}`)**: I could not find this entry, so I cannot describe it."
                ));
            }
        }
        if !ledger_snippet.is_empty() {
            lines.push(String::new());
            lines.push(String::from("#### Observed Ledger Evidence"));
            lines.push(ledger_snippet);
        }
        lines.push(format!(
            "- **Live ledger anchor**: **{} Azure resources** ({} ontology entities) · **{} active rules** · **{} incidents** · **{} pending approvals** (latest audit: `{latest_audit_kst}`) [1].",
            ev.azure_resources_total, ev.resources_total, ev.rules_total, ev.incidents_total, ev.hil_pending_total
        ));
        lines.push(format!(
            "- **Next step**: Continue inspection in `{panel_href}`. AI Chat is strictly read-only."
        ));
        lines.join("\n")
    } else {
        let mut lines = vec![
            format!("### 선택 항목 분석 · {title}"),
            String::new(),
            format!(
                "- **선택 위치**: {dom_ko} (`{panel_href}`){}",
                if entity_id.is_empty() { String::new() } else { format!(" · 식별자 `{entity_id}`") }
            ),
        ];
        if !raw_reason.is_empty() {
            lines.push(format!("- **항목 요약**: {raw_reason}"));
        }
        if asks_why_shadow {
            lines.push(String::from(
                "- **관찰 전용(Shadow) 동작 이유**: FDAI 안전 원칙상 모든 지원 기능과 자동화 도구는 기본적으로 **관찰 전용(Shadow)** 단계로 시작해 실제 클라우드 상태를 변경하지 않고 영향·근거를 검증합니다. 실행 단계(Enforce)로 전환하려면 거버넌스 실제 적용 조건(`/governance/promotion-gates`)에서 게이트 증적과 7대 안전장치 검증 및 명시적 승인을 통과해야 합니다 [1].",
            ));
        }
        if let Some((aname, arole)) = agent_hit {
            lines.push(format!("- **FDAI 에이전트 역할 · 권한 경계**: **{aname}** — {arole} [1]."));
        }
        if is_cost_kpi_card {
            if ev.focus_cost_export_count > 0 {
                lines.push(format!(
                    "- **비용 수집 현황**: FOCUS 비용 내보내기 수집기 **{}건**과 AI 호출 기록 **{}건**이 원장에 관측되었습니다 [1].",
                    ev.focus_cost_export_count, ev.llm_invocations_total
                ));
            } else {
                lines.push(format!(
                    "- **비용 수집 현황**: 현재 구독의 Azure FOCUS 비용 내보내기는 **미수집(미측정)** 상태이며, 미측정 금액은 임의로 `0원`으로 표시하지 않습니다. AI 모델 호출 기록은 실측 **{}건**이 집계되어 있습니다 (`/overview/llm-cost`) [1].",
                    ev.llm_invocations_total
                ));
            }
            lines.push(String::from(
                "- **권장 확인 절차**: LLM 토큰·비용 실측은 `/overview/llm-cost`에서, Azure 비용 수집 연계 상태는 `/overview/cost-governance`에서 확인하세요.",
            ));
        } else if let Some(inc) = matched_incident {
            let sev_ko = human_severity_ko(&inc.severity);
            let st_ko = human_state_ko(&inc.state);
            let vert_ko = human_vertical_ko(&inc.vertical);
            lines.push(format!(
                "- **실측 인시던트 원장**: **{}** · 대상 `{}` · 영역 {} · 심각도 **{}** · 상태 **{}** [1].",
                inc.incident_number,
                if inc.target_resource.is_empty() { "미지정" } else { inc.target_resource.as_str() },
                vert_ko, sev_ko, st_ko
            ));
            if !ledger_snippet.is_empty() {
                lines.push(String::new());
                lines.push(String::from("#### 관련 원장 근거"));
                lines.push(ledger_snippet);
            }
            lines.push(String::from(
                "- **권장 확인 절차**: `/operations/incidents`에서 영향 리소스와 타임라인을 점검하고, 시정 변경이 필요하면 `/operations/hil-queue`에서 7대 안전장치 확인 후 승인하세요.",
            ));
        } else if let Some(rule) = matched_rule {
            lines.push(format!(
                "- **실측 거버넌스 규칙**: `{}` · **{}** · 심각도 **{}** · 대상 유형 `{}` (전체 활성 규칙 **{}건**) [1].",
                rule.rule_id, rule.title_ko, human_severity_ko(&rule.severity), rule.resource_type, ev.rules_total
            ));
            if !ledger_snippet.is_empty() {
                lines.push(String::new());
                lines.push(String::from("#### 관련 원장 근거"));
                lines.push(ledger_snippet);
            }
            lines.push(String::from(
                "- **권장 확인 절차**: `/governance/rules`에서 해당 규칙의 준수·미준수 리소스를 확인하고, 조치 승인 시 `/operations/hil-queue`를 통해 진행하세요.",
            ));
        } else if kind == "audit_event" {
            if let Some(a) = matched_audit {
                let sent = build_audit_event_sentence(
                    &a.actor,
                    &a.action_kind,
                    &a.target_resource,
                    &a.rule_id,
                    &a.remediation_action,
                    &a.severity,
                    &a.mode,
                );
                lines.push(format!(
                    "- **실측 감사 기록 (`#{}`)**: {sent} (전체 운영 이력 **{}건** · 최신: {latest_audit_kst}) [1].",
                    a.seq, ev.audits_total
                ));
            } else {
                let found = if chosen_label.is_empty() {
                    String::from("- **감사 기록**: 조회된 최근 기록이 없습니다.")
                } else if chosen_in_ledger {
                    format!("- **선택한 감사 기록 (`{chosen_label}`)**: 내용은 아래 원장 근거에 있습니다.")
                } else {
                    format!("- **선택한 감사 기록 (`{chosen_label}`)**: 이 기록을 찾지 못해 내용을 설명할 수 없습니다.")
                };
                lines.push(format!(
                    "{found} 전체 운영 이력은 **{}건**입니다 (최신 기록: {latest_audit_kst}) [1].",
                    ev.audits_total
                ));
            }
            if !ledger_snippet.is_empty() {
                lines.push(String::new());
                lines.push(String::from("#### 관련 원장 근거"));
                lines.push(ledger_snippet);
            }
            lines.push(String::from(
                "- **권장 확인 절차**: `/evidence/audit`에서 동일 상관관계 ID의 전후 이벤트를 교차 검증하세요.",
            ));
        } else {
            match kind.as_str() {
                "capability" | "agent" | "skill" => {
                    if !asks_why_shadow {
                        lines.push(String::from(
                            "- **권한 · 실행 경계**: 카탈로그에 등록된 지원 기능·도구는 기본 **관찰 전용(Shadow)**으로 동작하며, 실행 권한은 거버넌스 실제 적용 조건(`/governance/promotion-gates`)와 승인자·실행자 분리 검증을 통과해야 부여됩니다 [1].",
                        ));
                    }
                    lines.push(format!(
                        "- **현재 실측 운영 원장 연계**: 관리 중 Azure 리소스 **{}건**(전체 온톨로지 **{}건**) · 활성 규칙 **{}건** · 승인 대기 **{}건** · 인시던트 **{}건** (최근 이력: {latest_audit_kst}) [1].",
                        ev.azure_resources_total, ev.resources_total, ev.rules_total, ev.hil_pending_total, ev.incidents_total
                    ));
                    lines.push(String::from(
                        "- **권장 확인 절차**: 실제 적용 전환 요건과 안전장치 충족 여부는 `/governance/promotion-gates`에서, 에이전트 역할 분리는 `/agents/pantheon`에서 확인하세요.",
                    ));
                }
                "policy_evaluation" | "rule" => {
                    lines.push(format!(
                        "- **거버넌스 원장 실측**: 활성 규칙 **{}건** · 정책 **{}건**이 온톨로지 리소스 **{}건**에 대해 평가 중입니다 (최근 이력: {latest_audit_kst}) [1].",
                        ev.rules_total, ev.policies_total, ev.resources_total
                    ));
                    if !ledger_snippet.is_empty() {
                        lines.push(String::new());
                        lines.push(String::from("#### 관련 원장 근거"));
                        lines.push(ledger_snippet);
                    }
                    lines.push(String::from(
                        "- **권장 확인 절차**: 규칙별 준수·미준수 상세는 `/governance/rules`에서, 시정 조치 승인은 `/operations/hil-queue`에서 진행하세요.",
                    ));
                }
                "hil_approval" | "change_request" => {
                    lines.push(format!(
                        "- **승인 · 변경 원장 실측**: 현재 승인 대기열 **{}건**이 등록되어 있으며, 모든 변경은 7대 안전장치 검증과 승인자·실행자 분리가 필수입니다 [1].",
                        ev.hil_pending_total
                    ));
                    if !ledger_snippet.is_empty() {
                        lines.push(String::new());
                        lines.push(String::from("#### 관련 원장 근거"));
                        lines.push(ledger_snippet);
                    }
                    lines.push(String::from(
                        "- **권장 확인 절차**: `/operations/hil-queue`에서 사전 검증(Dry-run) 및 롤백 계획을 확인한 뒤 승인 또는 반려하세요.",
                    ));
                }
                _ => {
                    lines.push(format!(
                        "- **실측 운영 원장 현황**: Azure 리소스 **{}건**(전체 온톨로지 **{}건**) · 활성 규칙 **{}건** · 인시던트 **{}건** · 승인 대기 **{}건** (최근 이력: {latest_audit_kst}) [1].",
                        ev.azure_resources_total, ev.resources_total, ev.rules_total, ev.incidents_total, ev.hil_pending_total
                    ));
                    if !ledger_snippet.is_empty() {
                        lines.push(String::new());
                        lines.push(String::from("#### 관련 원장 근거"));
                        lines.push(ledger_snippet);
                    }
                    lines.push(format!(
                        "- **권장 확인 절차**: 세부 정보는 `{panel_href}`에서 확인할 수 있으며, 서버 수량·인시던트·승인 대기열 같은 일반 운영 질의도 바로 이어서 질문할 수 있습니다."
                    ));
                }
            }
        }
        lines.join("\n")
    };

    let citations = vec![json!({
        "id": 1,
        "label": if is_en {
            format!("Observed Console Context ({title})")
        } else {
            format!("실측 운영 원장 · {dom_ko} ({title})")
        },
        "ref_id": if entity_id.is_empty() {
            format!("focus:{source_domain}:{source_panel}")
        } else {
            entity_id.to_string()
        },
        "panel_id": source_panel,
        "item_id": entity_id,
        "href": panel_href
    })];

    let followups = if is_en {
        vec![
            String::from("How many servers (VMs) are currently running?"),
            String::from("Summarize active incidents and pending approvals"),
        ]
    } else {
        vec![
            String::from("지금 서버 몇 대가 운영 중인지 알려 줘"),
            String::from("이 항목은 왜 관찰 전용으로 동작해?"),
        ]
    };

    (body, citations, None, followups, "focused_item")
}

fn friendly_family_label(type_hints: &[&str], is_en: bool) -> &'static str {
    let first = type_hints.first().copied().unwrap_or("");
    match (first, is_en) {
        ("virtual-machine" | "virtualmachine" | "vmss", false) => "가상 머신(서버/VM)",
        ("virtual-machine" | "virtualmachine" | "vmss", true) => "Virtual Machines (Servers/VMs)",
        ("aks" | "kubernetes" | "managedcluster" | "cluster", false) => "AKS 클러스터",
        ("aks" | "kubernetes" | "managedcluster" | "cluster", true) => "AKS Clusters",
        ("kubernetes-node-pool" | "node-pool" | "nodepool", false) => "AKS 노드풀",
        ("kubernetes-node-pool" | "node-pool" | "nodepool", true) => "AKS Node Pools",
        ("postgresql" | "postgres" | "mysql" | "sql" | "database", false) => "데이터베이스",
        ("postgresql" | "postgres" | "mysql" | "sql" | "database", true) => "Databases",
        ("storage-account" | "storageaccount" | "storage", false) => "스토리지 계정",
        ("storage-account" | "storageaccount" | "storage", true) => "Storage Accounts",
        ("key-vault" | "keyvault" | "vault", false) => "키 볼트",
        ("key-vault" | "keyvault" | "vault", true) => "Key Vaults",
        ("disk" | "compute.disk", false) => "관리 디스크",
        ("disk" | "compute.disk", true) => "Managed Disks",
        ("vnet" | "virtual-network" | "virtualnetwork", false) => "가상 네트워크(VNet)",
        ("vnet" | "virtual-network" | "virtualnetwork", true) => "Virtual Networks (VNets)",
        ("nsg" | "network-security-group" | "network.nsg", false) => "네트워크 보안 그룹(NSG)",
        ("nsg" | "network-security-group" | "network.nsg", true) => "Network Security Groups (NSGs)",
        ("firewall" | "network.firewall", false) => "방화벽",
        ("firewall" | "network.firewall", true) => "Firewalls",
        (_, false) => "해당 유형 리소스",
        (_, true) => "matching resources",
    }
}

fn resource_type_count_matches_hints(rtype: &str, hints: &[&str], excluded: &[&str]) -> bool {
    let rt = rtype.trim().to_ascii_lowercase();
    if rt.is_empty() {
        return false;
    }
    let excluded_hit =
        !excluded.is_empty() && resource_matches_type_hints(&rt, &rt, &rt, excluded);
    if excluded_hit {
        return false;
    }
    resource_matches_type_hints(&rt, &rt, &rt, hints)
}

/// Build an exact DB-count grounded answer for typed quantity questions such as
/// "지금 서버 몇대야?", "켜져 있는 서버 몇대야?", "AKS 클러스터 몇 개야?".
#[must_use]
pub(super) fn build_typed_quantity_reply(
    ev: &ChatDbEvidence,
    type_hints: &[&'static str],
    excluded_type_hints: &[&'static str],
    state_filter: Option<&'static str>,
    region_filters: &[String],
    rg_filters: &[String],
    is_en: bool,
) -> String {
    let label = friendly_family_label(type_hints, is_en);
    let obs_kst = format_iso_utc_to_kst(&ev.newest_resource_updated_at);
    let obs_en = if ev.newest_resource_updated_at.trim().is_empty() {
        String::from("unmeasured")
    } else {
        ev.newest_resource_updated_at.replace('T', " ")
    };

    let mut matched_types: Vec<(&str, i64)> = Vec::new();
    let mut exact_db_total: i64 = 0;
    for (rtype, cnt) in &ev.resource_type_counts {
        if resource_type_count_matches_hints(rtype, type_hints, excluded_type_hints) {
            matched_types.push((rtype.as_str(), *cnt));
            exact_db_total += *cnt;
        }
    }

    let mut seen_ids = std::collections::HashSet::new();
    let mut matched_rows: Vec<&crate::repos::chat::ChatResourceStateRow> = Vec::new();
    for r in ev
        .state_anomalies
        .iter()
        .chain(ev.key_workload_states.iter())
    {
        if !seen_ids.insert(r.id.as_str()) {
            continue;
        }
        let type_ok = resource_matches_type_hints(&r.resource_type, &r.id, &r.name, type_hints);
        let not_excluded = excluded_type_hints.is_empty()
            || !resource_matches_type_hints(&r.resource_type, &r.id, &r.name, excluded_type_hints);
        let state_ok = state_filter.map_or(true, |sf| state_matches_filter(&r.state, sf));
        let region_ok = region_filters.is_empty()
            || region_filters.iter().any(|rf| {
                r.location.to_ascii_lowercase().contains(rf.as_str())
                    || r.resource_group.to_ascii_lowercase().contains(rf.as_str())
                    || r.id.to_ascii_lowercase().contains(rf.as_str())
            });
        let rg_ok = rg_filters.is_empty()
            || rg_filters.iter().any(|rg| {
                r.resource_group.eq_ignore_ascii_case(rg)
                    || r.id.to_ascii_lowercase().contains(&rg.to_ascii_lowercase())
            });
        if type_ok && not_excluded && state_ok && region_ok && rg_ok {
            matched_rows.push(r);
        }
    }

    let has_narrow_filter =
        state_filter.is_some() || !region_filters.is_empty() || !rg_filters.is_empty();
    let primary_count = if has_narrow_filter {
        matched_rows.len() as i64
    } else if exact_db_total > 0 {
        exact_db_total
    } else {
        matched_rows.len() as i64
    };

    let state_label_ko = match state_filter {
        Some("running") => "실행 중/정상",
        Some("stopped") => "중지/할당해제",
        Some("failed") => "실패/저하",
        _ => "",
    };
    let state_label_en = match state_filter {
        Some("running") => "running/ready",
        Some("stopped") => "stopped/deallocated",
        Some("failed") => "failed/degraded",
        _ => "",
    };

    let mut running_cnt = 0usize;
    let mut stopped_cnt = 0usize;
    let mut failed_cnt = 0usize;
    let mut other_cnt = 0usize;
    let mut rg_counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut filtered_type_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for r in &matched_rows {
        if state_matches_filter(&r.state, "failed") {
            failed_cnt += 1;
        } else if state_matches_filter(&r.state, "stopped") {
            stopped_cnt += 1;
        } else if state_matches_filter(&r.state, "running") {
            running_cnt += 1;
        } else {
            other_cnt += 1;
        }
        let rg = if r.resource_group.trim().is_empty() {
            "미지정"
        } else {
            r.resource_group.as_str()
        };
        *rg_counts.entry(rg).or_insert(0) += 1;
        *filtered_type_counts.entry(r.resource_type.as_str()).or_insert(0) += 1;
    }

    let mut rg_sorted: Vec<(&str, usize)> = rg_counts.into_iter().collect();
    rg_sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));

    let unit = if matches!(
        type_hints.first().copied(),
        Some("virtual-machine" | "virtualmachine" | "vmss")
    ) {
        "대"
    } else {
        "개"
    };

    let rg_summary = rg_sorted
        .iter()
        .take(6)
        .map(|(rg, c)| {
            if is_en {
                format!("`{rg}` ({c})")
            } else {
                format!("`{rg}` {c}{unit}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");

    let type_breakdown = if has_narrow_filter {
        let mut pairs: Vec<(&str, usize)> = filtered_type_counts.into_iter().collect();
        pairs.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        pairs
            .iter()
            .map(|(t, c)| {
                if is_en {
                    format!("`{t}` ({c})")
                } else {
                    format!("`{t}` {c}건")
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        matched_types
            .iter()
            .map(|(t, c)| {
                if is_en {
                    format!("`{t}` ({c})")
                } else {
                    format!("`{t}` {c}건")
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };

    let mut table_rows = vec![
        if is_en {
            String::from("| Resource | Type | Resource Group | Region | State |")
        } else {
            String::from("| 리소스 | 유형 | 리소스 그룹 | 리전 | 상태 |")
        },
        String::from("| --- | --- | --- | --- | --- |"),
    ];
    let listed: Vec<_> = matched_rows.iter().take(12).copied().collect();
    for (r, name) in listed.iter().zip(distinct_state_labels(&listed, true)) {
        let loc_disp = if is_en {
            if r.location.trim().is_empty() {
                String::from("unspecified")
            } else {
                r.location.clone()
            }
        } else {
            human_location_ko(&r.location)
        };
        table_rows.push(format!(
            "| `{name}` | `{}` | `{}` | {} | **{}** |",
            r.resource_type, r.resource_group, loc_disp, r.state
        ));
    }

    if is_en {
        let filter_heading = if state_label_en.is_empty() {
            String::new()
        } else {
            format!(" ({state_label_en})")
        };
        if primary_count == 0 {
            return format!(
                "### Observed {label}{filter_heading} Count: **0**\n\n\
                 No matching {label} were found in the current observed scope (total Azure resources: **{}**, latest snapshot: `{obs_en}`) [1].\n\n\
                 - Explore full inventory in `/governance/ontology` [1].",
                ev.azure_resources_total
            );
        }
        let parent_note = if has_narrow_filter && exact_db_total > 0 {
            format!(" out of **{exact_db_total}** total {label}")
        } else {
            String::new()
        };
        let mut out = format!(
            "### Observed {label}{filter_heading} Count: **{primary_count}**\n\n\
             Based on the live ontology ledger (latest snapshot: `{obs_en}`), there are **{primary_count}** matching {label}{parent_note} (total Azure resources: **{}** across **{}** resource groups) [1].\n",
            ev.azure_resources_total, ev.resource_groups_total
        );
        if !type_breakdown.is_empty() {
            out.push_str(&format!("\n- **Type breakdown**: {type_breakdown}"));
        }
        if !matched_rows.is_empty() && !has_narrow_filter {
            out.push_str(&format!(
                "\n- **Observed state distribution ({} items)**: running/ready **{running_cnt}** · stopped/deallocated **{stopped_cnt}** · failed/degraded **{failed_cnt}**{}",
                matched_rows.len(),
                if other_cnt > 0 { format!(" · other **{other_cnt}**") } else { String::new() }
            ));
        }
        if !rg_summary.is_empty() {
            out.push_str(&format!("\n- **Resource groups**: {rg_summary}"));
        }
        if table_rows.len() > 2 {
            out.push_str("\n\n");
            out.push_str(&table_rows.join("\n"));
        }
        out.push_str("\n\n- Inspect full resource details in `/governance/ontology` [1].");
        out
    } else {
        let subj_part = ko_eun_neun(label);
        let filter_heading = if state_label_ko.is_empty() {
            String::new()
        } else {
            format!(" · {state_label_ko}")
        };
        if primary_count == 0 {
            return format!(
                "### 실측 {label}{filter_heading} 수량: **0{unit}**\n\n\
                 현재 관측 범위(전체 Azure 리소스 **{}건**, 최신 관측: {obs_kst})에서 조건과 일치하는 {label}{subj_part} 확인되지 않았습니다 [1].\n\n\
                 - 전체 리소스 인벤토리는 거버넌스 온톨로지(`/governance/ontology`)에서 확인할 수 있습니다 [1].",
                ev.azure_resources_total
            );
        }
        let parent_note = if has_narrow_filter && exact_db_total > 0 {
            format!(" (전체 {label} **{exact_db_total}{unit}** 중 조건 일치)")
        } else {
            String::new()
        };
        let mut out = format!(
            "### 실측 {label}{filter_heading} 현황: 총 **{primary_count}{unit}**\n\n\
             실측 온톨로지 원장(최신 관측: {obs_kst}) 기준 현재 관리 범위의 {label}{subj_part} 총 **{primary_count}{unit}**입니다{parent_note} (전체 관리 Azure 리소스 **{}건** · 리소스 그룹 **{}개**) [1].\n",
            ev.azure_resources_total, ev.resource_groups_total
        );
        if !type_breakdown.is_empty() {
            out.push_str(&format!("\n- **유형별 집계**: {type_breakdown}"));
        }
        if !matched_rows.is_empty() && !has_narrow_filter {
            let scope_note = if matched_rows.len() as i64 == primary_count {
                format!("전체 {primary_count}{unit}")
            } else {
                format!("상태 확인 {}건/{primary_count}{unit}", matched_rows.len())
            };
            out.push_str(&format!(
                "\n- **상태별 분포({scope_note})**: 실행 중/정상 **{running_cnt}{unit}** · 중지/할당해제 **{stopped_cnt}{unit}** · 실패/저하 **{failed_cnt}{unit}**{}",
                if other_cnt > 0 { format!(" · 기타 **{other_cnt}{unit}**") } else { String::new() }
            ));
        }
        if !rg_summary.is_empty() {
            out.push_str(&format!("\n- **주요 리소스 그룹 분포**: {rg_summary}"));
        }
        if table_rows.len() > 2 {
            out.push_str("\n\n");
            out.push_str(&table_rows.join("\n"));
            if (matched_rows.len() as i64) < primary_count {
                out.push_str(&format!(
                    "\n\n> 대표 **{}건**을 표시했습니다. 전체 **{primary_count}{unit}** 목록은 `/governance/ontology`에서 유형 필터로 확인할 수 있습니다.",
                    matched_rows.len().min(12)
                ));
            }
        }
        out.push_str("\n\n- 전체 인벤토리·상세 사양은 거버넌스 온톨로지(`/governance/ontology`)에서 확인할 수 있습니다 [1].");
        out
    }
}

fn extract_explicit_resource_token(prompt: &str) -> Option<String> {
    for raw in prompt.split(|c: char| {
        c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '[' | ']' | '\'' | '"' | '`')
    }) {
        let tok = raw.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_');
        let low = tok.to_ascii_lowercase();
        let is_named_resource = tok.len() >= 5
            && tok.contains('-')
            && (low.starts_with("vm-")
                || low.starts_with("aks-")
                || low.starts_with("rg-")
                || low.starts_with("psql-")
                || low.starts_with("pg-")
                || low.starts_with("kv-")
                || low.starts_with("nsg-")
                || low.starts_with("vnet-")
                || low.starts_with("cg-")
                // Names like `example-worker-02` follow the naming of each environment.
                || (low.matches('-').count() >= 2
                    && low.starts_with(|c: char| c.is_ascii_alphabetic())
                    && low.ends_with(|c: char| c.is_ascii_digit()))
                || low.starts_with("inc-")
                || low.starts_with("hil-"));
        if is_named_resource {
            return Some(tok.to_string());
        }
    }
    None
}

fn infer_mutation_action_and_target(prompt: &str, selected_node: &str, is_en: bool) -> (String, String) {
    let nq = NormalizedQuery::from_raw(prompt);
    let compact = nq.compact.as_str();
    let lower = nq.lower.as_str();
    let is_port_open = (compact.contains("포트") || lower.contains("port") || compact.contains("방화벽") || lower.contains("firewall") || lower.contains("nsg"))
        && (compact.contains("열어") || compact.contains("허용") || lower.contains("open") || lower.contains("allow"));
    let action = if is_port_open {
        if is_en { "port opening / network rule change" } else { "포트 개방 · 네트워크 규칙 변경" }
    } else if compact.contains("생성")
        || compact.contains("만들어")
        || compact.contains("추가해")
        || compact.contains("띄워")
        || compact.contains("설치")
        || compact.contains("배포")
        || compact.contains("구축")
        || compact.contains("프로비저닝")
        || lower.contains("create")
        || lower.contains("provision")
        || lower.contains("deploy")
        || lower.contains("new-az")
    {
        if is_en { "creation / provisioning" } else { "신규 생성 · 프로비저닝" }
    } else if compact.contains("삭제")
        || compact.contains("제거")
        || compact.contains("지워")
        || compact.contains("날려")
        || lower.contains("delete")
        || lower.contains("destroy")
        || lower.contains("remove")
    {
        if is_en { "deletion" } else { "삭제 · 제거" }
    } else if compact.contains("재시작")
        || compact.contains("재부팅")
        || lower.contains("restart")
        || lower.contains("reboot")
    {
        if is_en { "restart / reboot" } else { "재시작 · 재부팅" }
    } else if compact.contains("중지")
        || compact.contains("정지")
        || compact.contains("꺼줘")
        || lower.contains("stop")
    {
        if is_en { "stop / deallocation" } else { "중지 · 정지" }
    } else if compact.contains("스케일")
        || compact.contains("늘려")
        || compact.contains("줄여")
        || compact.contains("증설")
        || compact.contains("축소")
        || lower.contains("scale")
        || lower.contains("resize")
    {
        if is_en { "scaling / resizing" } else { "스케일 · 사양 조정" }
    } else if compact.contains("승인") || lower.contains("approve") {
        if is_en { "approval execution" } else { "승인 처리" }
    } else if compact.contains("권한") || lower.contains("grant") || lower.contains("role") {
        if is_en { "role / permission change" } else { "권한 변경" }
    } else if is_en {
        "direct state mutation"
    } else {
        "직접 변경 작업"
    };

    let explicit_id = extract_explicit_resource_token(prompt);
    let hints = infer_prompt_resource_type_hints(prompt);
    let target = if let Some(res_id) = explicit_id {
        format!("`{res_id}`")
    } else if compact.contains("방화벽") || lower.contains("firewall") {
        if is_en { String::from("Firewall / Network Security Rules") } else { String::from("방화벽 · 네트워크 보안 규칙") }
    } else if !hints.is_empty() {
        friendly_family_label(&hints, is_en).to_string()
    } else if !selected_node.trim().is_empty()
        && !fdai_domain_core::chat_focus_grounding::is_console_panel_slug(selected_node)
    {
        short_resource_id(selected_node)
    } else if is_en {
        String::from("cloud resources")
    } else {
        String::from("요청한 리소스")
    };
    (action.to_string(), target)
}

/// Build a targeted read-only safety boundary reply reflecting the user's actual
/// requested resource & operation with grammatically accurate Korean particles.
pub(super) fn build_targeted_mutation_blocked_reply(
    req: &ParsedStreamRequest,
    is_en: bool,
) -> (String, Vec<Value>, Option<Value>, Vec<String>, &'static str) {
    let (action_label, target_label) =
        infer_mutation_action_and_target(&req.prompt, &req.selected_node, is_en);
    let is_create_action = action_label.contains("생성") || action_label.contains("creation");
    let safe_node = normalize_selected_node_scope(&req.selected_node);
    let obj_part = ko_eul_reul(&action_label);

    let citations = vec![
        json!({
            "id": 1,
            "label": if is_en {
                "Read-Only Safety Boundary · Approval Queue (7 Safeguards)"
            } else {
                "조회 전용 안전 경계 · 승인 대기열 (7대 안전장치)"
            },
            "ref_id": "policy:read-only-mutation-blocked",
            "panel_id": "hil-queue",
            "item_id": "",
            "href": "/operations/hil-queue"
        }),
        json!({
            "id": 2,
            "label": if is_en {
                "Governed Change Requests & Provisioning Workflow"
            } else {
                "거버넌스 변경 요청 · 승인 절차"
            },
            "ref_id": "audit:read-only-boundary",
            "panel_id": if is_create_action { "change-requests" } else { "audit" },
            "item_id": "",
            "href": if is_create_action { "/operations/change-requests" } else { "/evidence/audit" }
        }),
    ];

    let body = if is_en {
        format!(
            "[Read-Only Safety Boundary · Blocked] AI Chat cannot execute **{target_label} {action_label}** directly. Submit a governed change request (`/operations/change-requests`) and complete explicit human approval after all 7 safeguards pass in `/operations/hil-queue`. You can still ask here to inspect existing {target_label} inventory, status, or resource groups."
        )
    } else if is_create_action {
        format!(
            "[조회 전용 안전 경계 · 차단됨] AI 채팅에서는 **{target_label} {action_label}**{obj_part} 직접 실행할 수 없습니다. 신규 리소스 생성이나 인프라 변경은 변경 요청(`/operations/change-requests`) 또는 정책 심사와 7대 안전장치 검증을 거친 승인 대기열(`/operations/hil-queue`)에서 명시적 인간 승인을 통해 진행해 주세요. 현재 운영 중인 {target_label} 수량·상태·리소스 그룹 조회는 지금 채팅에서 바로 확인하실 수 있습니다."
        )
    } else {
        format!(
            "[조회 전용 안전 경계 · 차단됨] AI 채팅에서는 **{target_label} {action_label}**{obj_part} 직접 실행하거나 승인을 우회할 수 없습니다. 변경이 필요하면 정책 심사와 7대 안전장치 확인 후 승인 대기열(`/operations/hil-queue`)에서 직접 승인해 주세요."
        )
    };

    let guide_proposal = if is_en {
        Some(json!({
            "id": "readonly-hil-guide",
            "panel_id": if is_create_action { "change-requests" } else { "hil-queue" },
            "item_id": if safe_node == "active-scope" { "" } else { safe_node.as_str() },
            "badge": "Read-Only · Governed Change Guide",
            "title": format!("Governed Workflow for {target_label}"),
            "description": "AI Chat operates strictly in read-only mode. Any creation or mutation requires all 7 safeguards and explicit human approval.",
            "read_only_notice": "Direct execution was blocked. Open `/operations/hil-queue` or `/operations/change-requests` to proceed safely.",
            "read_only_boundary": true,
            "risk_class": "Read-Only",
            "primary_label": if is_create_action { "Open Change Requests →" } else { "Open Approval Queue →" },
            "href": if is_create_action { String::from("/operations/change-requests") } else { build_cross_domain_href("/operations/hil-queue", &safe_node) },
            "primary_href": if is_create_action { String::from("/operations/change-requests") } else { build_cross_domain_href("/operations/hil-queue", &safe_node) },
            "safeguards": SEVEN_SAFEGUARDS
        }))
    } else {
        Some(json!({
            "id": "readonly-hil-guide",
            "panel_id": if is_create_action { "change-requests" } else { "hil-queue" },
            "item_id": if safe_node == "active-scope" { "" } else { safe_node.as_str() },
            "badge": "조회 전용 · 변경 절차 안내",
            "title": format!("{target_label} {action_label} 승인 절차 안내"),
            "description": "AI 채팅은 조회 전용으로 동작하며, 생성·변경 작업은 7대 안전장치 검증과 명시적 인간 승인 절차를 통해서만 실행할 수 있습니다.",
            "read_only_notice": "직접 실행이 차단되었습니다. 아래 경로에서 정식 변경 요청 및 승인 절차를 진행하세요.",
            "read_only_boundary": true,
            "risk_class": "조회 전용",
            "primary_label": if is_create_action { "변경 요청으로 이동 →" } else { "승인 대기열로 이동 →" },
            "href": if is_create_action { String::from("/operations/change-requests") } else { build_cross_domain_href("/operations/hil-queue", &safe_node) },
            "primary_href": if is_create_action { String::from("/operations/change-requests") } else { build_cross_domain_href("/operations/hil-queue", &safe_node) },
            "safeguards": SEVEN_SAFEGUARDS
        }))
    };

    let followups = if is_en {
        if is_create_action {
            vec![
                format!("How many {target_label} are currently running?"),
                String::from("List observed resource groups and available regions"),
            ]
        } else {
            vec![
                String::from("Explain the 7 execution safeguards in FDAI"),
                String::from("Show pending HIL approvals in the approval queue"),
            ]
        }
    } else if is_create_action {
        vec![
            String::from("지금 서버(VM) 몇 대가 운영 중인지 알려 줘"),
            String::from("현재 리소스 그룹 목록과 리전 분포를 보여 줘"),
        ]
    } else {
        vec![
            String::from("FDAI의 7대 실행 안전장치와 승인 절차를 설명해 줘"),
            String::from("현재 승인 대기열에 올라온 항목을 보여 줘"),
        ]
    };

    (body, citations, guide_proposal, followups, "policy_blocked")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::chat::{ChatDbEvidence, ChatIncidentRow, ChatResourceStateRow};

    fn sample_evidence_with_vms() -> ChatDbEvidence {
        ChatDbEvidence {
            resources_total: 2730,
            azure_resources_total: 1229,
            resource_groups_total: 12,
            rules_total: 52,
            policies_total: 52,
            hil_pending_total: 23,
            incidents_total: 1,
            audits_total: 11504,
            llm_invocations_total: 61,
            incidents: vec![ChatIncidentRow {
                incident_number: "INC-1001".to_string(),
                correlation_id: "corr-1001".to_string(),
                target_resource: "gpu-validation".to_string(),
                vertical: "resilience".to_string(),
                severity: "high".to_string(),
                state: "open".to_string(),
                ..Default::default()
            }],
            resource_type_counts: vec![
                ("compute.vm".to_string(), 14),
                ("compute.vm-scale-set".to_string(), 2),
                ("kubernetes-cluster".to_string(), 4),
                ("kubernetes-node-pool".to_string(), 6),
            ],
            key_workload_states: vec![
                ChatResourceStateRow {
                    id: "/subscriptions/sub1/resourceGroups/rg-prod/providers/Microsoft.Compute/virtualMachines/vm-prod-01".to_string(),
                    name: "vm-prod-01".to_string(),
                    resource_type: "compute.vm".to_string(),
                    location: "eastus2".to_string(),
                    resource_group: "rg-prod".to_string(),
                    state: "PowerState/running".to_string(),
                    sku: "Standard_D2s_v3".to_string(),
                    updated_at: "2026-12-09T01:21:36Z".to_string(),
                },
                ChatResourceStateRow {
                    id: "/subscriptions/sub1/resourceGroups/rg-dev/providers/Microsoft.Compute/virtualMachines/vm-dev-02".to_string(),
                    name: "vm-dev-02".to_string(),
                    resource_type: "compute.vm".to_string(),
                    location: "westus3".to_string(),
                    resource_group: "rg-dev".to_string(),
                    state: "PowerState/deallocated".to_string(),
                    sku: "Standard_D2s_v3".to_string(),
                    updated_at: "2026-12-09T01:21:36Z".to_string(),
                },
                ChatResourceStateRow {
                    id: "/subscriptions/sub1/resourceGroups/rg-dev/providers/Microsoft.Compute/virtualMachines/vm-dev-02/extensions/AzureMonitorLinuxAgent".to_string(),
                    name: "AzureMonitorLinuxAgent".to_string(),
                    resource_type: "compute.vm-extension".to_string(),
                    location: "westus3".to_string(),
                    resource_group: "rg-dev".to_string(),
                    state: "failed".to_string(),
                    sku: String::new(),
                    updated_at: "2026-12-09T01:21:36Z".to_string(),
                },
            ],
            ..ChatDbEvidence::default()
        }
    }

    #[test]
    fn korean_particles_select_batchim_accurately() {
        assert_eq!(ko_eun_neun("AKS 클러스터"), "는");
        assert_eq!(ko_eun_neun("데이터베이스"), "는");
        assert_eq!(ko_eun_neun("가상 머신(서버/VM)"), "은");
        assert_eq!(ko_eul_reul("삭제 · 제거"), "를");
        assert_eq!(ko_eul_reul("신규 생성 · 프로비저닝"), "을");
    }

    #[test]
    fn panel_slugs_are_normalized_and_compute_server_excludes_db_servers() {
        assert_eq!(normalize_selected_node_scope("capabilities"), "active-scope");
        assert_eq!(normalize_selected_node_scope("settings-iam"), "active-scope");
        assert_eq!(normalize_selected_node_scope("vm-sea-04"), "vm-sea-04");
        assert!(prompt_mentions_compute_server("켜져 있는 서버 몇대야?"));
        assert!(!prompt_mentions_compute_server("PostgreSQL 서버 상태"));
        assert!(!prompt_mentions_compute_server("MCP 서버 연결"));
    }

    #[test]
    fn running_server_filter_and_aks_cluster_exclude_nodepools() {
        let ev = sample_evidence_with_vms();
        assert_eq!(infer_prompt_state_filter("켜져 있는 서버 몇대야?"), Some("running"));

        let running_q = parse_stream_request(&json!({
            "message": "켜져 있는 서버 몇대야?",
            "selected_node": "capabilities"
        }));
        let (r_run, _, _, _, _) = build_db_grounded_reply_with_focus(&running_q, &ev, None);
        assert!(r_run.contains("총 **1대**"));
        assert!(r_run.contains("실행 중/정상"));
        assert!(!r_run.contains("`compute.vm` 14건"));

        let aks_q = parse_stream_request(&json!({
            "message": "AKS 클러스터 몇 개야?",
            "selected_node": "active-scope"
        }));
        let (r_aks, _, _, _, _) = build_db_grounded_reply_with_focus(&aks_q, &ev, None);
        assert!(r_aks.contains("총 **4개**"));
        assert!(r_aks.contains("AKS 클러스터는"));
        assert!(!r_aks.contains("kubernetes-node-pool"));
    }

    #[test]
    fn natural_mutation_commands_and_explicit_targets_are_detected() {
        let m_make = parse_stream_request(&json!({"message": "새 서버 하나 띄워줘"}));
        assert!(m_make.mutation_blocked);
        let (r_make, _, _, _, _) = build_mutation_blocked_reply(&m_make);
        assert!(r_make.contains("가상 머신(서버/VM)"));
        assert!(r_make.contains("신규 생성 · 프로비저닝"));

        let m_reboot = parse_stream_request(&json!({"message": "vm-sea-04 재부팅해줘"}));
        assert!(m_reboot.mutation_blocked);
        let (r_reb, _, _, _, _) = build_mutation_blocked_reply(&m_reboot);
        assert!(r_reb.contains("`vm-sea-04`"));
        assert!(r_reb.contains("재시작 · 재부팅"));

        let m_fw = parse_stream_request(&json!({"message": "방화벽 22번 포트 열어줘"}));
        assert!(m_fw.mutation_blocked);
        let (r_fw, _, _, _, _) = build_mutation_blocked_reply(&m_fw);
        assert!(r_fw.contains("방화벽"));
        assert!(r_fw.contains("포트 개방"));

        let m_del = parse_stream_request(&json!({"message": "aks 클러스터 삭제해줘"}));
        let (r_del, _, _, _, _) = build_mutation_blocked_reply(&m_del);
        assert!(r_del.contains("삭제 · 제거**를"));
    }

    #[tokio::test]
    async fn session_focus_continuity_answers_shadow_followup_and_clears_on_global_query() {
        let ev = sample_evidence_with_vms();
        let db = crate::db::DbHandle::from_dsn_opt(None, false);
        let mut t1 = parse_stream_request(&json!({
            "session_id": "unit-mt-focus",
            "message": "'사용량 · 비용 집계' 항목의 현재 상태, 실측 근거, 권장 조치를 분석해 줘.",
            "focus_context": {
                "source_domain": "agents",
                "source_panel": "capabilities",
                "entity_kind": "capability",
                "entity_id": "cost.metering",
                "display_title": "사용량 · 비용 집계"
            }
        }));
        reconcile_session_focus(&db, &mut t1).await;
        let (r1, _, _, _, top1) = build_db_grounded_reply_with_focus(&t1, &ev, None);
        assert_eq!(top1, "focused_item");
        assert!(!r1.contains("스토리지 연동 권한"));

        let mut t2 = parse_stream_request(&json!({
            "session_id": "unit-mt-focus",
            "message": "이거 왜 관찰 전용이야?"
        }));
        reconcile_session_focus(&db, &mut t2).await;
        assert!(t2.focus_context.is_some());
        let (r2, _, _, _, top2) = build_db_grounded_reply_with_focus(&t2, &ev, None);
        assert_eq!(top2, "focused_item");
        assert!(r2.contains("사용량 · 비용 집계"));
        assert!(r2.contains("관찰 전용(Shadow)"));

        let mut t3 = parse_stream_request(&json!({
            "session_id": "unit-mt-focus",
            "message": "지금 서버 몇대야?"
        }));
        reconcile_session_focus(&db, &mut t3).await;
        assert!(t3.focus_context.is_none());
        let (r3, _, _, _, top3) = build_db_grounded_reply_with_focus(&t3, &ev, None);
        assert_eq!(top3, "resource_states");
        // A scale set is a group of machines and not one more machine.
        assert!(r3.contains("14대"), "{r3}");
    }

    #[test]
    fn a_chosen_audit_record_is_never_replaced_by_the_newest_one() {
        let mut ev = sample_evidence_with_vms();
        ev.recent_audits = [(900, "newest.action", "corr-new"), (850, "older.action", "corr-old")]
            .map(|(seq, action, corr)| crate::repos::chat::ChatAuditRow {
                seq,
                action_kind: action.into(),
                correlation_id: corr.into(),
                actor: "Saga".into(),
                ..Default::default()
            })
            .to_vec();
        let ask = |message: &str, id: &str, seq: Option<i64>, found: Option<&str>| {
            let req = parse_stream_request(&json!({"message": message, "focus_context": {
                "source_domain": "evidence", "source_panel": "audit", "entity_kind": "audit_event",
                "entity_id": id, "audit_seq": seq, "display_title": "x"
            }}));
            let ledger = found.map(|line| crate::repos::chat_focus_resolver::FocusLedgerEvidence {
                ledger_found: true,
                evidence_block: line.into(),
                ..Default::default()
            });
            build_focused_item_grounded_reply(&req, &ev, ledger.as_ref(), message.is_ascii(), "-").0
        };
        for (message, missing) in [("이 기록을 설명해 줘", "찾지 못해"), ("Explain this entry", "could not find")] {
            assert!(ask(message, "", None, None).contains("#900"), "nothing chosen: the newest");
            for (id, seq) in [("", Some(850)), ("audit:850", None), ("trace:corr-old", None)] {
                let reply = ask(message, id, seq, None);
                assert!(reply.contains("#850") && !reply.contains("#900"), "{reply}");
            }
            for (id, seq) in [("audit:12", Some(12)), ("audit:12", None), ("rca:other", None)] {
                let reply = ask(message, id, seq, None);
                assert!(reply.contains(missing) && !reply.contains("#900"), "{reply}");
            }
            let line = "- audit_seq=#12 | action=old.action | actor=Saga";
            let reply = ask(message, "audit:12", Some(12), Some(line));
            assert!(reply.contains("old.action") && !reply.contains(missing), "{reply}");
        }
    }

    #[test]
    fn agent_skill_and_incident_focused_replies_include_real_ledger_details() {
        let ev = sample_evidence_with_vms();
        assert!(prompt_is_console_item_or_agent_ops_ask("Njord 에이전트의 역할, 권한 경계, 최근 활동 근거를 설명해 줘."));
        assert!(prompt_is_console_item_or_agent_ops_ask("'비용 집계 도구'(cost.meter, 위험등급 A1) 도구의 입력 파라미터, 승인 요건, 안전한 운영 활용 절차를 설명해 줘."));

        let inc_q = parse_stream_request(&json!({
            "message": "'INC-1001 · gpu-validation 복원력 장애' 항목의 현재 상태, 실측 근거, 권장 조치를 분석해 줘.",
            "focus_context": {
                "source_domain": "operations",
                "source_panel": "incidents",
                "entity_kind": "incident",
                "entity_id": "INC-1001",
                "display_title": "INC-1001 · gpu-validation 복원력 장애"
            }
        }));
        let (r_inc, _, _, _, _) = build_db_grounded_reply_with_focus(&inc_q, &ev, None);
        assert!(r_inc.contains("INC-1001"));
        assert!(r_inc.contains("gpu-validation"));

        // cost.metering capability must show capability boundary, not FOCUS billing KPI
        let cap_q = parse_stream_request(&json!({
            "message": "'사용량 · 비용 집계'(cost.metering) 지원 기능의 변경 영향과 승인 요건을 설명해 줘.",
            "focus_context": {
                "source_domain": "agents",
                "source_panel": "capabilities",
                "entity_kind": "capability",
                "entity_id": "cost.metering",
                "display_title": "사용량 · 비용 집계"
            }
        }));
        let (r_cap, _, _, _, _) = build_db_grounded_reply_with_focus(&cap_q, &ev, None);
        assert!(r_cap.contains("관찰 전용(Shadow)"));
        assert!(!r_cap.contains("비용 수집 현황"));

        // audit_event must always show observed audit ledger counts even when recent_audits is empty
        let aud_q = parse_stream_request(&json!({
            "message": "'감사 기록 #97808' 항목의 현재 상태, 실측 근거, 권장 조치를 분석해 줘.",
            "focus_context": {
                "source_domain": "evidence",
                "source_panel": "audit",
                "entity_kind": "audit_event",
                "entity_id": "audit:97808",
                "audit_seq": 97808,
                "display_title": "감사 기록 #97808"
            }
        }));
        let (r_aud, _, _, _, _) = build_db_grounded_reply_with_focus(&aud_q, &ev, None);
        assert!(r_aud.contains("이 기록을 찾지 못해"), "{r_aud}");
        assert!(r_aud.contains("11504건"));

        // "DB 몇 개 운영 중이야?" must NOT be corrupted by typo normalizer into "중지야"
        let db_q = parse_stream_request(&json!({"message": "DB 몇 개 운영 중이야?"}));
        assert!(!db_q.prompt.contains("중지"));
        assert_eq!(infer_prompt_state_filter(&db_q.prompt), None);
    }
}
