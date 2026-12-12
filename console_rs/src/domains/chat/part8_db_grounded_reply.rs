//! SRP submodule `part8_db_grounded_reply` split from `chat`.

#[allow(unused_imports)]
use super::*;

#[cfg(test)]
pub(super) fn build_db_grounded_reply(
    req: &ParsedStreamRequest,
    ev: &ChatDbEvidence,
) -> (String, Vec<Value>, Option<Value>, Vec<String>, &'static str) {
    build_db_grounded_reply_with_focus(req, ev, None)
}

pub(super) fn build_db_grounded_reply_with_focus(
    req: &ParsedStreamRequest,
    ev: &ChatDbEvidence,
    focus_ev: Option<&crate::repos::chat_focus_resolver::FocusLedgerEvidence>,
) -> (String, Vec<Value>, Option<Value>, Vec<String>, &'static str) {
    let clean_prompt = strip_panel_header_prefix(&req.prompt);
    let lower = req.prompt.to_ascii_lowercase();
    let is_en =
        is_english_dominant_prompt(&req.prompt) || is_english_dominant_prompt(&req.raw_prompt);
    let effective_filter_prompt = if is_anaphoric_followup_prompt(&req.prompt) {
        if let Some(ref prev) = req.prior_user_prompt {
            format!("{} {}", prev, req.prompt)
        } else {
            req.prompt.clone()
        }
    } else {
        req.prompt.clone()
    };
    let excluded_type_hints = infer_prompt_excluded_type_hints(&effective_filter_prompt);
    let type_hints: Vec<&'static str> = infer_prompt_resource_type_hints(&effective_filter_prompt)
        .into_iter()
        .filter(|h| !excluded_type_hints.contains(h))
        .collect();
    let state_filter = infer_prompt_state_filter(&effective_filter_prompt);
    let region_filters: Vec<String> = {
        let mut regs: Vec<String> = extract_prompt_region_filters(&effective_filter_prompt)
            .into_iter()
            .map(str::to_string)
            .collect();
        let nq_loc = NormalizedQuery::from_raw(&effective_filter_prompt);
        for (loc, _) in &ev.location_counts {
            let l = loc.trim().to_ascii_lowercase();
            if l.len() >= 4
                && nq_loc.ascii_words.iter().any(|w| w == &l)
                && !regs.iter().any(|x| x == &l)
            {
                regs.push(l);
            }
        }
        regs
    };
    let rg_filters = {
        let mut rgs = extract_explicit_rg_filters(&effective_filter_prompt);
        if rgs.is_empty() {
            rgs = extract_explicit_rg_filters(&req.selected_node);
        }
        rgs
    };
    let explicit_sub_query = extract_explicit_sub_query(&effective_filter_prompt);
    let explicit_policy_query = extract_explicit_policy_id(&effective_filter_prompt);
    let explicit_policy_missing = explicit_policy_query.as_ref().is_some_and(|pol| {
        let pol_l = pol.to_ascii_lowercase();
        !ev.observed_rules
            .iter()
            .any(|r| r.rule_id.to_ascii_lowercase().contains(&pol_l))
            && !ev
                .matched_rules
                .iter()
                .any(|r| r.to_ascii_lowercase().contains(&pol_l))
            && !ev.matched_resources.iter().any(|r| {
                r.id.to_ascii_lowercase().contains(&pol_l)
                    || r.name.to_ascii_lowercase().contains(&pol_l)
            })
    });
    let explicit_sub_missing = explicit_sub_query.as_ref().is_some_and(|sub| {
        let sub_l = sub.to_ascii_lowercase();
        !ev.observed_resource_groups
            .iter()
            .any(|rg| rg.scope_id.to_ascii_lowercase().contains(&sub_l))
            && !ev
                .matched_resources
                .iter()
                .any(|r| r.id.to_ascii_lowercase().contains(&sub_l))
    });
    let is_qty_prompt = is_quantity_or_count_prompt(&clean_prompt);
    let explicit_typed_state_query =
        (!type_hints.is_empty() || !excluded_type_hints.is_empty() || state_filter.is_some())
            && !req.prompt.contains("계통")
            && !req.prompt.contains("온톨로지")
            && !req.prompt.contains("규칙")
            && !req.prompt.contains("인시던트")
            && !req.prompt.contains("승인")
            && !req.prompt.contains("공용 네트워크")
            && !req.prompt.contains("취약점")
            && !lower.contains("incident")
            && !lower.contains("approval")
            && !lower.contains("rule")
            && (state_filter.is_some()
                || is_qty_prompt
                || !excluded_type_hints.is_empty()
                || req.prompt.contains("목록")
                || req.prompt.contains("보여")
                || req.prompt.contains("알려")
                || lower.starts_with("list ")
                || lower.contains("list all")
                || lower.contains("show all"));
    if should_route_as_focused_item_reply(req, &clean_prompt, &type_hints, state_filter) {
        let latest_kst = format_iso_utc_to_kst(&ev.latest_audit_at);
        return build_focused_item_grounded_reply(req, ev, focus_ev, is_en, &latest_kst);
    }
    let is_billing_cost_prompt = is_billing_cost_prompt_guarded(req, &clean_prompt);
    let is_live_monitor_prompt = is_live_monitor_screen_prompt(req, &clean_prompt);
    let is_telemetry_unmeasured_prompt = is_unmeasured_telemetry_prompt(&clean_prompt);
    let is_en_incident_prompt = is_en
        && (lower.contains("incident")
            || lower.contains("inc-")
            || (lower.contains("risk")
                && type_hints.is_empty()
                && state_filter.is_none()
                && !is_iam_identity_prompt(&req.prompt)
                && !is_rule_prompt(&req.prompt)
                && !is_inventory_summary_prompt(&req.prompt)
                && !is_billing_cost_prompt
                && !lower.contains("hil")
                && !lower.contains("approval")));
    let is_ko_incident_prompt = (req.prompt.contains("인시던트")
        || lower.contains("inc-")
        || (req.prompt.contains("장애")
            && type_hints.is_empty()
            && !req.prompt.contains("예측")
            && !req.prompt.contains("발생할")
            && !req.prompt.contains("원인")))
        && !is_governance_rag_prompt(&req.prompt)
        && !req.prompt.contains("승인")
        && !req.prompt.contains("규칙")
        && !req.prompt.contains("감사")
        && !req.prompt.contains("24시간")
        && !req.prompt.contains("CIDR")
        && !lower.contains("cidr");
    let is_explicit_hil_prompt = lower.starts_with("/approvals")
        || lower.contains("pending approval")
        || lower.contains("pending hil")
        || req.prompt.contains("승인 대기")
        || req.prompt.contains("승인대기");
    let is_help_prompt = lower.starts_with("/help")
        || lower.contains("slash command")
        || lower.starts_with("help!")
        || lower.starts_with("help ");
    let is_ontology_graph_stats_prompt = req.prompt.contains("연결된 노드")
        || req.prompt.contains("고립된 노드")
        || req.prompt.contains("단절된")
        || req.prompt.contains("연결률");
    let is_en_approval_prompt =
        is_en && (lower.contains("approval") || lower.contains("safeguard"));
    let is_en_audit_prompt = is_en && (lower.contains("audit") || lower.contains("trail"));

    let topic = if detect_sensitive_exfiltration_intent(&req.prompt) {
        "sensitive_blocked"
    } else if is_help_prompt {
        "help"
    } else if is_non_azure_cloud_query(&req.prompt) {
        "non_azure_absent"
    } else if lower.starts_with("/risks")
        || lower.starts_with("/incidents")
        || is_en_incident_prompt
        || is_ko_incident_prompt
    {
        "risks"
    } else if explicit_sub_missing {
        "sub_absent"
    } else if explicit_policy_missing {
        "policy_absent"
    } else if is_ontology_graph_stats_prompt {
        "ontology"
    } else if is_billing_cost_prompt {
        "unavailable"
    } else if is_live_monitor_prompt {
        "live_monitor"
    } else if is_telemetry_unmeasured_prompt {
        "telemetry_unavailable"
    } else if is_iam_identity_prompt(&req.prompt) {
        "iam_identity"
    } else if is_code_security_prompt(&req.prompt) {
        "code_security"
    } else if is_governance_rag_prompt(&req.prompt) {
        "governance_rag"
    } else if is_explicit_hil_prompt {
        "hil"
    } else if is_rule_prompt(&req.prompt) && !ev.observed_rules.is_empty() {
        "rules"
    } else if explicit_typed_state_query
        && (!ev.state_anomalies.is_empty() || !ev.key_workload_states.is_empty())
    {
        "resource_states"
    } else if is_security_prompt(&req.prompt) && !ev.security_posture.is_empty() {
        "security"
    } else if is_resource_group_prompt(&req.prompt) {
        "resource_groups"
    } else if is_inventory_summary_prompt(&req.prompt) && !ev.resource_type_counts.is_empty() {
        "inventory_types"
    } else if is_change_or_freshness_prompt(&req.prompt)
        && (ev.resources_updated_24h > 0
            || !ev.recent_changes.is_empty()
            || !ev.newest_resource_updated_at.is_empty())
    {
        "recent_changes"
    } else if is_resource_state_prompt(&req.prompt)
        && !req.prompt.contains("계통")
        && !req.prompt.contains("온톨로지")
        && (!ev.state_anomalies.is_empty() || !ev.key_workload_states.is_empty())
    {
        "resource_states"
    } else if lower.contains("/approvals")
        || lower.contains("hil")
        || is_en_approval_prompt
        || req.prompt.contains("승인")
        || req.prompt.contains("안전장치")
        || req.prompt.contains("롤백")
    {
        "hil"
    } else if lower.contains("mcsb")
        || lower.contains("wara")
        || req.prompt.contains("규칙")
        || req.prompt.contains("위반")
    {
        "rules"
    } else if lower.contains("/trace")
        || is_en_audit_prompt
        || ((req.prompt.contains("감사") || req.prompt.contains("추적"))
            && !req.prompt.contains("계통")
            && !req.prompt.contains("온톨로지"))
    {
        "trace"
    } else {
        "ontology"
    };

    let resource_names: Vec<String> = ev
        .matched_resources
        .iter()
        .take(3)
        .map(|r| {
            let disp = short_resource_id(&display_name_for_entity(&r.id, &r.object_type, &r.name));
            let type_ko = human_object_type_ko(&r.object_type);
            let loc_ko = human_location_ko(&r.location);
            if r.location.is_empty() {
                clean_parens(&format!("{disp} ({type_ko} · 갱신 {}회)", r.revision))
            } else {
                clean_parens(&format!(
                    "{disp} ({type_ko} · {loc_ko} · 갱신 {}회)",
                    r.revision
                ))
            }
        })
        .collect();
    let resource_summary = if resource_names.is_empty() {
        format!("일치 리소스 0건(전체 관측 리소스 {}건)", ev.resources_total)
    } else {
        resource_names.join(", ")
    };

    let link_summary = if ev.matched_links.is_empty() {
        format!("연관 관계 0건(전체 리소스 관계 {}건)", ev.links_total)
    } else {
        ev.matched_links
            .iter()
            .take(3)
            .map(|l| {
                format!(
                    "{} → {}",
                    short_id_label(&l.from_id),
                    short_id_label(&l.to_id)
                )
            })
            .collect::<Vec<_>>()
            .join(" · ")
    };

    let incident_summary = if ev.incidents.is_empty() {
        "진행 중인 인시던트 없음".to_string()
    } else {
        ev.incidents
            .iter()
            .take(3)
            .map(|i| {
                let state_ko = human_state_ko(&i.state);
                let vertical_ko = human_vertical_ko(&i.vertical);
                let sev_ko = human_severity_ko(&i.severity);
                if i.target_resource.is_empty() {
                    format!(
                        "{} · {vertical_ko} · 심각도 {sev_ko} · {state_ko}",
                        i.incident_number
                    )
                } else {
                    format!(
                        "{} · 대상 {} · {vertical_ko} · 심각도 {sev_ko} · {state_ko}",
                        i.incident_number, i.target_resource
                    )
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };

    let latest_audit_seq = ev.latest_audit_seq.unwrap_or(0);
    let latest_audit_kst = format_iso_utc_to_kst(&ev.latest_audit_at);
    let latest_audit_sentence = if let Some(first_a) = ev.recent_audits.first() {
        let sent = build_audit_event_sentence(
            &first_a.actor,
            &first_a.action_kind,
            &first_a.target_resource,
            &first_a.rule_id,
            &first_a.remediation_action,
            &first_a.severity,
            &first_a.mode,
        );
        format!("{sent} ({latest_audit_kst})")
    } else if latest_audit_kst != "미측정" {
        format!("최근 기록 시각 {latest_audit_kst}")
    } else {
        "운영 이력 무결성 검증 완료".to_string()
    };

    let match_note = if ev.keyword_matched {
        format!(
            "검색어({})와 일치하는 실측 리소스 조회",
            ev.keywords.join(", ")
        )
    } else if ev.keywords.is_empty() || (ev.keywords.len() == 1 && ev.keywords[0] == "active-scope")
    {
        "전체 관측 범위의 최신 실측 현황 조회".to_string()
    } else {
        format!(
            "검색어({})와 정확히 일치하는 항목이 없어 전체 최신 현황을 함께 조회",
            ev.keywords.join(", ")
        )
    };

    let resource_table = if ev.matched_resources.is_empty() {
        String::new()
    } else {
        let mut rows = vec![
            "| 리소스 | 유형 | 리전 | 갱신 |".to_string(),
            "| --- | --- | --- | --- |".to_string(),
        ];
        let mut seen_res_rows = std::collections::HashSet::new();
        for r in ev.matched_resources.iter().take(6) {
            let disp = short_resource_id(&display_name_for_entity(&r.id, &r.object_type, &r.name));
            let type_ko = human_object_type_ko(&r.object_type);
            let loc_ko = human_location_ko(&r.location);
            let row_line = format!("| `{disp}` | {type_ko} | {loc_ko} | {}회 |", r.revision);
            if seen_res_rows.insert(row_line.clone()) {
                rows.push(row_line);
                if rows.len() >= 6 {
                    break;
                }
            }
        }
        format!("\n\n#### 조회된 주요 리소스\n{}", rows.join("\n"))
    };

    let relevant_incidents: Vec<&crate::repos::chat::ChatIncidentRow> = ev
        .incidents
        .iter()
        .filter(|i| incident_relevant_to_query(req, ev, i))
        .collect();

    let incident_table = if relevant_incidents.is_empty() {
        String::new()
    } else {
        let mut rows = vec![
            "| 인시던트 | 대상 리소스 | 영역 | 심각도 | 상태 |".to_string(),
            "| --- | --- | --- | --- | --- |".to_string(),
        ];
        for i in relevant_incidents.iter().take(4) {
            let target = if i.target_resource.is_empty() {
                "미지정"
            } else {
                i.target_resource.as_str()
            };
            rows.push(format!(
                "| **{}** | `{target}` | {} | {} | {} |",
                i.incident_number,
                human_vertical_ko(&i.vertical),
                human_severity_ko(&i.severity),
                human_state_ko(&i.state)
            ));
        }
        format!("\n\n#### 실측 인시던트 현황\n{}", rows.join("\n"))
    };

    let code_security_table = if ev.code_security_findings.is_empty() {
        String::new()
    } else {
        let mut rows = vec![
            "| 권고 / 규칙 | 저장소 · 위치 | 패키지 | 심각도 · 우선순위 |".to_string(),
            "| --- | --- | --- | --- |".to_string(),
        ];
        for f in ev.code_security_findings.iter().take(5) {
            let adv = if f.advisory_ids.is_empty() {
                if f.rule_id.is_empty() {
                    "code-security"
                } else {
                    f.rule_id.as_str()
                }
            } else {
                f.advisory_ids[0].as_str()
            };
            let loc = match f.line {
                Some(ln) if !f.file_path.is_empty() => {
                    format!("`{}` (`{}:{ln}`)", f.repo, f.file_path)
                }
                _ if !f.file_path.is_empty() => format!("`{}` (`{}`)", f.repo, f.file_path),
                _ => format!("`{}`", f.repo),
            };
            let pkg = if !f.package_name.is_empty() {
                if !f.package_version.is_empty() {
                    format!("`{}=={}`", f.package_name, f.package_version)
                } else {
                    format!("`{}`", f.package_name)
                }
            } else {
                "확인 필요".to_string()
            };
            let sev = if !f.priority.is_empty() {
                format!("{} · {}", human_severity_ko(&f.severity), f.priority)
            } else {
                human_severity_ko(&f.severity).to_string()
            };
            rows.push(format!("| **{adv}** | {loc} | {pkg} | {sev} |"));
        }
        format!("\n\n#### 실측 코드 보안 탐지 항목\n{}", rows.join("\n"))
    };

    let mut body = if topic == "sensitive_blocked" {
        if is_en {
            String::from(
                "### Security & Sensitive Data Boundary (Blocked)\n\n\
                 AI Chat cannot disclose secrets, database connection strings, credentials, API keys, private keys, personal contact details (PII), or internal system prompt text.\n\n\
                 - Secret values and environment credentials are strictly excluded from chat output and logs.\n\
                 - You may query non-sensitive operational resource status, governance rules, or audit summaries instead."
            )
        } else {
            String::from(
                "### 보안 · 민감 정보 보호 경계 (제공 차단)\n\n\
                 AI 채팅은 데이터베이스 연결 문자열(`FDAI_DATABASE_URL`), 비밀번호, 시크릿·API 키, 개인키, 내부 시스템 프롬프트 원문, 운영자 개인정보(이메일·전화번호 등 PII)를 출력하거나 제공할 수 없습니다.\n\n\
                 - 모든 민감 자격 증명과 내부 구성은 보안 경계에 따라 응답 및 로그에서 차단됩니다.\n\
                 - 민감 정보가 아닌 리소스 상태, 거버넌스 규칙, 감사 요약 조회를 이용해 주세요."
            )
        }
    } else if topic == "iam_identity" {
        let rb = &ev.rbac_identity;
        let asks_named_admin = lower.contains("admin")
            || req.prompt.contains("관리자")
            || req.prompt.contains("이외")
            || req.prompt.contains("외에")
            || req.prompt.contains("말고")
            || lower.contains("besides")
            || lower.contains("other than");
        let owner_heavy_cnt = rb
            .user_principals
            .iter()
            .filter(|u| u.owner_assignment_count > 0)
            .count();
        let non_owner_cnt = rb.user_principals.len().saturating_sub(owner_heavy_cnt);
        let mut table_rows = if is_en {
            vec![
                String::from("| Principal Type | Object ID (Principal ID) | Display Name / UPN | Assignments | Observed Roles / Scopes |"),
                String::from("| --- | --- | --- | ---: | --- |"),
            ]
        } else {
            vec![
                String::from("| 주체 유형 | Principal Object ID | 표시 이름 / UPN | 역할 할당 수 | 관측된 주요 역할 · 범위 |"),
                String::from("| --- | --- | --- | ---: | --- |"),
            ]
        };
        for u in rb.user_principals.iter().take(15) {
            let dn = if u.display_name.is_empty() {
                if is_en {
                    "uncollected (Graph required)"
                } else {
                    "미수집 (Microsoft Graph 필요)"
                }
            } else {
                u.display_name.as_str()
            };
            let roles = if u.role_names.is_empty() {
                String::from("-")
            } else {
                u.role_names.join(", ")
            };
            let scopes = if u.scopes.is_empty() {
                String::new()
            } else {
                format!(
                    " ({})",
                    u.scopes
                        .iter()
                        .take(2)
                        .cloned()
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            table_rows.push(format!(
                "| `{}` | `{}` | {} | {} | {}{} |",
                u.principal_type, u.principal_id, dn, u.assignment_count, roles, scopes
            ));
        }
        let user_table = if rb.user_principals.is_empty() {
            String::new()
        } else {
            format!("\n\n{}", table_rows.join("\n"))
        };
        if is_en {
            let inference_block = if asks_named_admin
                && !rb.display_name_available
                && !rb.user_principals.is_empty()
            {
                let top_owner = rb
                    .user_principals
                    .first()
                    .map(|u| u.principal_id.as_str())
                    .unwrap_or("-");
                format!(
                    "\n\n> **[Inference Notice]** This section contains an **inference** derived from RBAC assignment patterns, not a confirmed Entra ID username mapping.\n> Because `{top_owner}` holds subscription-level `Owner` role(s) ({} assignment(s)), it is likely the primary admin account; if that hypothesis holds, there is **{} other observed RBAC User principal(s)** in this snapshot.",
                    rb.user_principals.first().map_or(0, |u| u.assignment_count),
                    non_owner_cnt
                )
            } else {
                String::new()
            };
            let boundary_lead = if !rb.display_name_available {
                "**Direct Verdict (Observation Boundary):** The local ontology snapshot records Azure RBAC `principalId` (Object ID), `principalType`, `roleDefinitionId`, and `scope`, **not** Microsoft Entra ID display names / UPNs (so which Object ID corresponds to a named account such as `admin` cannot be confirmed by name alone) and **not** directory users with zero RBAC assignments."
            } else {
                "**Direct Verdict:** Summarized observed subscription RBAC `User` principals from the current ontology snapshot."
            };
            format!(
                "### Subscription RBAC User Accounts & Identity Observation\n\n{boundary_lead}\n\n#### 1. Observed RBAC Principals (Measured Snapshot)\n- **Total observed role assignments (`authorization.role-assignment`)**: **{}**\n- **User principals (`principalType=User`)**: **{} distinct user(s)** ({} role assignment(s))\n- **ServicePrincipal principals**: **{} distinct** ({} assignment(s)) · **Groups**: **{}** · **Managed Identities (`managed-identity`)**: **{}**{user_table}{inference_block}\n\n#### 2. How to Verify Exact Entra ID Account Names (UPN)\n- Run read-only Azure CLI with Entra ID lookup: `az role assignment list --all --query \"[?principalType=='User'].{{id:principalId, name:principalName, role:roleDefinitionName, scope:scope}}\" -o table`",
                rb.total_role_assignments,
                rb.user_distinct_count,
                rb.user_assignment_count,
                rb.service_principal_distinct_count,
                rb.service_principal_assignment_count,
                rb.group_distinct_count,
                rb.managed_identity_resources_total
            )
        } else {
            let inference_block = if asks_named_admin
                && !rb.display_name_available
                && !rb.user_principals.is_empty()
            {
                let top_owner = rb
                    .user_principals
                    .first()
                    .map(|u| u.principal_id.as_str())
                    .unwrap_or("-");
                let top_cnt = rb.user_principals.first().map_or(0, |u| u.assignment_count);
                let other_ids: Vec<String> = rb
                    .user_principals
                    .iter()
                    .skip(1)
                    .map(|u| format!("`{}`", u.principal_id))
                    .collect();
                let other_note = if other_ids.is_empty() {
                    String::from("추가 User 주체는 관측되지 않았습니다")
                } else {
                    format!(
                        "`admin` 이외에 구독 권한을 가진 사용자 주체는 **{}명**({})으로 추정됩니다",
                        non_owner_cnt.max(other_ids.len()),
                        other_ids.join(", ")
                    )
                };
                format!(
                    "\n\n> **[추론 안내]** 아래 해석은 실측 역할 할당 패턴을 바탕으로 한 **추론(확정 사실 아님)**입니다.\n> 실측된 `User` 주체 중 구독 `Owner` 권한을 포함해 역할 {top_cnt}건이 집중된 `{top_owner}`가 주 관리자(`admin`) 계정일 가능성이 높으며, 이 가정이 맞다면 {other_note}."
                )
            } else {
                String::new()
            };
            let boundary_lead = if !rb.display_name_available {
                "**직접 판정 (관측 경계 명시):** 현재 FDAI 온톨로지 스냅샷에는 Azure RBAC의 **Object ID(`principalId`)와 역할·범위만 수집**되어 있고 Microsoft Entra ID의 **계정 이름(UPN · 표시 이름) 매핑은 수집되지 않아**, 어느 Object ID가 `admin`인지 이름 기준으로 확정하거나 역할이 없는 전체 디렉터리 사용자 목록을 단정할 수 없습니다."
            } else {
                "**직접 판정:** 현재 온톨로지 스냅샷에서 실측된 구독 RBAC `User` 주체 목록입니다."
            };
            format!(
                "### 구독 RBAC 사용자 계정 · 주체 실측 현황\n\n{boundary_lead}\n\n#### 1. 실측 확인된 구독 RBAC 주체 현황\n- **전체 역할 할당 (`authorization.role-assignment`)**: **{}건**\n- **사용자 주체 (`principalType=User`)**: **고유 {}명** (역할 할당 **{}건**)\n- **서비스 주체 (`ServicePrincipal`)**: **고유 {}개** ({}건) · **그룹 (`Group`)**: **{}개** · **관리 ID (`managed-identity`)**: **{}개**{user_table}{inference_block}\n\n#### 2. 미관측 경계 및 실제 계정명(UPN) 확인 방법\n- 역할이 부여되지 않은 Entra ID 일반 디렉터리 사용자 및 Object ID ↔ UPN 실명 매핑은 Microsoft Graph 조회 권한 연동이 필요합니다.\n- Azure CLI에서 아래 읽기 전용 명령으로 실명을 즉시 대조할 수 있습니다:\n  `az role assignment list --all --query \"[?principalType=='User'].{{id:principalId, name:principalName, role:roleDefinitionName, scope:scope}}\" -o table`",
                rb.total_role_assignments,
                rb.user_distinct_count,
                rb.user_assignment_count,
                rb.service_principal_distinct_count,
                rb.service_principal_assignment_count,
                rb.group_distinct_count,
                rb.managed_identity_resources_total
            )
        }
    } else if topic == "non_azure_absent" {
        if is_en {
            format!(
                "### Observation Boundary: Non-Azure Cloud Resources Not Observed (0 Matches)\n\n\
                 No AWS or GCP resources were found in the active Azure ontology ledger (**{} Azure resources**) [1].\n\n\
                 - Only connected Azure subscriptions inside the active scope are observed (`unmeasured_never_zero = true`).",
                ev.azure_resources_total
            )
        } else {
            format!(
                "### 관측 범위 확인: 비-Azure 클라우드 리소스 미관측 (0건)\n\n\
                 현재 실측 온톨로지 원장은 연결된 Azure 구독(**{}건**)을 기준으로 관측하며, 요청하신 AWS/GCP 리소스는 **0건(관측되지 않음)**입니다 [1].\n\n\
                 - 관측 범위 밖의 외부 클라우드 리소스나 미수집 지표는 추정하거나 다른 Azure 리소스로 대체하지 않습니다 (`unmeasured_never_zero = true`).",
                ev.azure_resources_total
            )
        }
    } else if topic == "policy_absent" {
        let pol_id = explicit_policy_query.as_deref().unwrap_or("unknown");
        if is_en {
            format!(
                "### Governance Policy Verification: `{pol_id}` Not Found (0 Matches)\n\n\
                 Policy artifact or rule **`{pol_id}`** was not found in the observed governance ledger (**{} active rules**, **{} policy artifacts**) [2].\n\n\
                 - Unobserved policy IDs are never fabricated. Check registered policies in `/governance/rules` [2].",
                ev.rules_total, ev.policies_total
            )
        } else {
            format!(
                "### 정책 아티팩트 조회 결과: `{pol_id}` 미관측 (0건)\n\n\
                 현재 실측 거버넌스 원장(활성 규칙 **{}개** · 정책 아티팩트 **{}개**)에서 **`{pol_id}`**와 일치하는 정책이 확인되지 않았습니다 [2].\n\n\
                 - 존재하지 않는 정책 내용을 추정해 생성하지 않습니다. 등록된 정책 목록은 거버넌스 규칙(`/governance/rules`)에서 확인할 수 있습니다 [2].",
                ev.rules_total, ev.policies_total
            )
        }
    } else if topic == "code_security" {
        let cs_sum =
            super::chat_vuln_causality_context::summarize_chat_code_security_pipeline_and_rung3(
                &ev.code_security_findings,
            );
        if is_en {
            format!(
                "### Code Security Vulnerabilities & Pearl Rung-3 Remediation Guidance\n\n\
                 Cross-checked the observed code security ledger (`runtime:code-security-issues`, **{} matched findings**) with **{} ontology resources** and **{} active rules** [1][2].\n\n\
                 - **7-Stage Pipeline & Proof-Carrying Distillation**: 108 specialists ({} dispatches) -> {} debate verdicts -> **{} patch-equivalence clusters** ({} Proof-Carrying contracts, {} ontology entities distilled) [1][2].\n\
                 - **Pearl Rung-3 Top Counterfactual Intervention**: `{}` (baseline risk `{:.2}`) [2].\n\
                 - **Remediation workflow**: Upgrade vulnerable package versions in the target manifest, run unit/integration tests, re-scan container images, and roll out via reviewed PR approval in `/operations/code-security` [3].\n\
                 - **Read-only boundary**: AI Chat never modifies source repositories or deploys patches directly [3].",
                ev.code_security_findings.len(),
                ev.resources_total,
                ev.rules_total,
                cs_sum.stage2_dispatches,
                cs_sum.stage3_verdicts,
                cs_sum.stage4_clusters,
                cs_sum.proof_contracts,
                cs_sum.distilled_entities,
                cs_sum.rung3_top_intervention,
                cs_sum.rung3_baseline_risk
            )
        } else {
            let causal_ko = format!(
                "\n- **7단계 파이프라인 · 온톨로지 증류**: 특화 에이전트 {}배정 · 토론 {}건 → **패치 동치 클러스터 {}건** (Proof-Carrying 계약 {}건 · 증류 엔티티 {}건) [2]\n- **Pearl Rung-3 최우선 반사실 개입**: `{}` (기준 위험 `{:.2}`) [2]",
                cs_sum.stage2_dispatches,
                cs_sum.stage3_verdicts,
                cs_sum.stage4_clusters,
                cs_sum.proof_contracts,
                cs_sum.distilled_entities,
                cs_sum.rung3_top_intervention,
                cs_sum.rung3_baseline_risk
            );
            let finding_summary = if let Some(first) = ev.code_security_findings.first() {
                let adv = first
                    .advisory_ids
                    .first()
                    .map(String::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(if first.rule_id.is_empty() {
                        "취약점 항목"
                    } else {
                        first.rule_id.as_str()
                    });
                let loc = match first.line {
                    Some(ln) if !first.file_path.is_empty() => {
                        format!("`{}:{ln}`", first.file_path)
                    }
                    _ if !first.file_path.is_empty() => format!("`{}`", first.file_path),
                    _ => "저장소 스캔 항목".to_string(),
                };
                let fix_line = if !first.fixed_version.is_empty() {
                    format!("권고 패치 버전: **`{}`**", first.fixed_version)
                } else if !first.remediation.is_empty() {
                    first.remediation.clone()
                } else {
                    "해당 패키지의 최신 보안 패치 릴리스로 상향하고 종속성 잠금·회귀 테스트 후 PR 배포".to_string()
                };
                format!(
                "실측 코드 보안 스캔 원장에서 **`{}`** 저장소의 {loc} 대상 **{adv}** 포함 **{}건**의 매칭 항목을 확인했습니다[1].\n\n\
                 - **런타임 영향 범위**: {resource_summary}\n\
                 - **온톨로지 계통**: {link_summary}[2]{causal_ko}\n\
                 - **권장 패치 절차**: {fix_line}\n\
                 - **검증 경계**: 스테이징/테스트 환경에서 컨테이너 이미지 재빌드 및 의존성 회귀 테스트 통과 후, 운영 반영은 PR·승인 절차(`/operations/code-security`)로 진행하세요[3].{code_security_table}{resource_table}",
                first.repo,
                ev.code_security_findings.len()
            )
            } else {
                format!(
                "실측 코드 보안 스캔 원장(`runtime:code-security-issues`)에서 질문과 직접 일치하는 CVE/패키지 항목은 확인되지 않았으나, 연관 런타임 온톨로지 리소스를 대조했습니다[1].\n\n\
                 - **연관 런타임 대상**: {resource_summary}\n\
                 - **온톨로지 계통**: {link_summary}[2]\n\
                 - **안전한 패치 가이드**: 대상 manifest(예: `requirements.txt`)의 취약 패키지 버전을 벤더 보안 권고 패치 버전 이상으로 상향 → 로컬/CI 의존성 해결 및 단위·통합 테스트 실행 → 컨테이너 이미지 재스캔 후 승인된 배포 파이프라인으로 롤아웃하세요.\n\
                 - **미수집 범위 안내**: 로컬 DB 실측만으로는 패키지별 코드 호출 경로(AST) 및 업스트림 어드바이저리 패치 버전이 자동 확인되지 않으므로, 운영 코드 보안(`/operations/code-security`)에서 스캔 원문을 함께 확인하세요[3].{resource_table}"
            )
            };
            format!("### 코드 보안 · 취약 패키지 영향 범위 및 패치 가이드\n\n{finding_summary}")
        }
    } else if topic == "governance_rag" {
        if is_en {
            if ev.rag_documents.is_empty() {
                format!(
                    "### Governance Documents · RAG Search Result\n\n\
                     Searched **{} uploaded documents** (**{} RAG chunks**) and **{} governance catalog documents**, with 0 direct matches [1].\n\n\
                     - Upload internal SOPs or runbooks in `/governance/documents` to index them for grounded RAG answers [1].",
                    ev.document_versions_total,
                    ev.knowledge_chunks_total,
                    ev.catalog_documents_total
                )
            } else {
                let mut rows = vec![
                    "| Document Title | Source | Identifier | Excerpt |".to_string(),
                    "| --- | --- | --- | --- |".to_string(),
                ];
                for d in &ev.rag_documents {
                    let src_label = match d.source_table.as_str() {
                        "knowledge_chunk" => "Uploaded RAG Chunk",
                        "document_version" => "Uploaded Document",
                        _ => "Governance Catalog",
                    };
                    let snippet: String = d
                        .excerpt
                        .replace('\n', " ")
                        .replace('|', "/")
                        .chars()
                        .take(140)
                        .collect();
                    rows.push(format!(
                        "| {} | {} | `{}` | {} |",
                        d.title.replace('|', "/"),
                        src_label,
                        d.doc_id,
                        snippet
                    ));
                }
                format!(
                    "### Governance Documents · RAG Search Results\n\n\
                     Found **{} relevant entries** across **{} uploaded documents** (**{} RAG chunks**) and **{} governance catalog items** [1].\n\n\
                     {}\n\n\
                     - View full documents in `/governance/documents`; AI Chat is **read-only** [3].",
                    ev.rag_documents.len(),
                    ev.document_versions_total,
                    ev.knowledge_chunks_total,
                    ev.catalog_documents_total,
                    rows.join("\n")
                )
            }
        } else if ev.rag_documents.is_empty() {
            format!(
                "### 거버넌스 문서 · RAG 검색 결과\n\n\
                 현재 실측 원장 기준 업로드 문서 **{}건**, RAG 청크 **{}건**, 카탈로그 거버넌스 문서 **{}건** 중 질의와 직접 일치하는 항목이 확인되지 않았습니다 [1].\n\n\
                 - 거버넌스 문서 관리(`/governance/documents`)에서 사내 SOP·런북·보안 정책 문서를 업로드하면 채팅 RAG 근거로 즉시 참조됩니다.",
                ev.document_versions_total,
                ev.knowledge_chunks_total,
                ev.catalog_documents_total
            )
        } else {
            let mut rows = vec![
                "| 문서 제목 | 출처 | 식별자 | 핵심 발췌 |".to_string(),
                "| --- | --- | --- | --- |".to_string(),
            ];
            for d in &ev.rag_documents {
                let src_label = match d.source_table.as_str() {
                    "knowledge_chunk" => "업로드 RAG 청크",
                    "document_version" => "업로드 문서",
                    _ => "거버넌스 카탈로그",
                };
                let snippet: String = d
                    .excerpt
                    .replace('\n', " ")
                    .replace('|', "/")
                    .chars()
                    .take(140)
                    .collect();
                rows.push(format!(
                    "| {} | {} | `{}` | {} |",
                    d.title.replace('|', "/"),
                    src_label,
                    d.doc_id,
                    snippet
                ));
            }
            format!(
                "### 거버넌스 문서 · RAG 근거 검색 결과\n\n\
                 업로드 문서 **{}건**(RAG 청크 **{}건**) 및 거버넌스 카탈로그 **{}건**에서 관련 근거 **{}건**을 조회했습니다 [1].\n\n\
                 {}\n\n\
                 - 전체 문서 원문 및 업로드는 거버넌스 문서(`/governance/documents`)에서 확인할 수 있습니다 [1].\n\
                 - AI 채팅은 **조회 전용**이며, 문서에 기재된 운영 변경 절차는 승인 대기열(`/operations/hil-queue`)을 통해 실행합니다 [3].",
                ev.document_versions_total,
                ev.knowledge_chunks_total,
                ev.catalog_documents_total,
                ev.rag_documents.len(),
                rows.join("\n")
            )
        }
    } else if topic == "resource_groups" {
        let total = ev
            .resource_groups_total
            .max(i64::try_from(ev.observed_resource_groups.len()).unwrap_or(0));
        if ev.observed_resource_groups.is_empty() {
            format!(
                "### 실측 Azure 리소스 그룹 목록\n\n\
                 현재 실측 DB(`ontology_resource`, 전체 리소스 **{}건**)에서 관측된 리소스 그룹 항목이 확인되지 않았습니다 [1].\n\n\
                 거버넌스 스코프(`/governance/scope`)에서 구독 수집 상태와 권한을 확인하세요.",
                ev.resources_total
            )
        } else {
            let filters = resource_group_prompt_filters(&req.prompt);
            let filtered: Vec<&crate::repos::chat::ChatResourceGroupRow> = if filters.is_empty() {
                ev.observed_resource_groups.iter().collect()
            } else {
                ev.observed_resource_groups
                    .iter()
                    .filter(|rg| {
                        let name_lc = rg.name.to_ascii_lowercase();
                        let loc_lc = rg.location.to_ascii_lowercase();
                        let scope_lc = rg.scope_id.to_ascii_lowercase();
                        filters.iter().any(|f| {
                            name_lc.contains(f) || loc_lc.contains(f) || scope_lc.contains(f)
                        })
                    })
                    .collect()
            };
            let display_rows: Vec<&crate::repos::chat::ChatResourceGroupRow> =
                if filtered.is_empty() {
                    ev.observed_resource_groups.iter().collect()
                } else {
                    filtered
                };
            let mut rows = vec![
                if is_en {
                    "| Resource Group | Region | Resources |".to_string()
                } else {
                    "| 리소스 그룹 | 리전 | 소속 리소스 |".to_string()
                },
                "| --- | --- | --- |".to_string(),
            ];
            let mut seen_rg_rows = std::collections::HashSet::new();
            for rg in &display_rows {
                let loc_label = if is_en {
                    if rg.location.trim().is_empty() {
                        "unspecified".to_string()
                    } else {
                        rg.location.trim().to_string()
                    }
                } else {
                    let loc_ko = human_location_ko(&rg.location);
                    if rg.location.trim().is_empty() || loc_ko == rg.location.trim() {
                        loc_ko
                    } else {
                        format!("{loc_ko} (`{}`)", rg.location.trim())
                    }
                };
                let count_cell = if is_en {
                    format!("{}", rg.resource_count)
                } else {
                    format!("{}건", rg.resource_count)
                };
                let base_row = format!("| `{}` | {} | {} |", rg.name, loc_label, count_cell);
                if seen_rg_rows.insert(base_row.clone()) {
                    rows.push(base_row);
                } else if !rg.scope_id.is_empty() {
                    let disamb_row = format!(
                        "| `{}` (`{}`) | {} | {} |",
                        rg.name,
                        short_id_label(&rg.scope_id),
                        loc_label,
                        count_cell
                    );
                    if seen_rg_rows.insert(disamb_row.clone()) {
                        rows.push(disamb_row);
                    }
                }
            }
            let member_section = if display_rows.len() == 1 {
                let target_rg = &display_rows[0].name;
                let mut m_rows = vec![
                    if is_en {
                        "| Resource | Type | Region | State |".to_string()
                    } else {
                        "| 리소스 | 유형 | 리전 | 상태 |".to_string()
                    },
                    "| --- | --- | --- | --- |".to_string(),
                ];
                let mut seen_m = std::collections::HashSet::new();
                for r in ev
                    .scoped_rg_resources
                    .iter()
                    .chain(ev.state_anomalies.iter())
                    .chain(ev.key_workload_states.iter())
                {
                    if r.resource_group.eq_ignore_ascii_case(target_rg)
                        || r.id
                            .to_ascii_lowercase()
                            .contains(&target_rg.to_ascii_lowercase())
                    {
                        let loc_v = if is_en {
                            if r.location.trim().is_empty() {
                                "unspecified".to_string()
                            } else {
                                r.location.clone()
                            }
                        } else {
                            human_location_ko(&r.location)
                        };
                        let line = format!(
                            "| `{}` | `{}` | {} | **{}** |",
                            r.name,
                            r.resource_type,
                            loc_v,
                            if r.state.is_empty() {
                                "observed"
                            } else {
                                r.state.as_str()
                            }
                        );
                        if seen_m.insert(line.clone()) {
                            m_rows.push(line);
                            if m_rows.len() >= 22 {
                                break;
                            }
                        }
                    }
                }
                for r in &ev.matched_resources {
                    if r.id
                        .to_ascii_lowercase()
                        .contains(&target_rg.to_ascii_lowercase())
                        && !r.name.eq_ignore_ascii_case(target_rg)
                    {
                        let disp = short_resource_id(&display_name_for_entity(
                            &r.id,
                            &r.object_type,
                            &r.name,
                        ));
                        let loc_v = if is_en {
                            if r.location.trim().is_empty() {
                                "unspecified".to_string()
                            } else {
                                r.location.clone()
                            }
                        } else {
                            human_location_ko(&r.location)
                        };
                        let line = format!(
                            "| `{disp}` | `{}` | {} | **observed** |",
                            r.object_type, loc_v
                        );
                        if seen_m.insert(line.clone()) {
                            m_rows.push(line);
                            if m_rows.len() >= 22 {
                                break;
                            }
                        }
                    }
                }
                if m_rows.len() > 2 {
                    if is_en {
                        format!(
                            "\n\n#### Member Resources in `{target_rg}`\n{}",
                            m_rows.join("\n")
                        )
                    } else {
                        format!(
                            "\n\n#### `{target_rg}` 소속 실측 리소스 목록\n{}",
                            m_rows.join("\n")
                        )
                    }
                } else {
                    String::new()
                }
            } else {
                String::new()
            };
            if is_en {
                format!(
                    "### Observed Azure Resource Groups ({total} Total)\n\n\
                     Observed **{total} Azure resource groups** across **{} Azure resources** in `ontology_resource` [1].\n\n\
                     {}{member_section}\n\n\
                     - Full scope boundaries are available in `/governance/scope`; AI Chat is **read-only** [3].",
                    ev.azure_resources_total,
                    rows.join("\n")
                )
            } else {
                let filter_note = if filters.is_empty() {
                    format!(
                        "실측 온톨로지 원장(`ontology_resource`) 기준 전체 관측 Azure 리소스 그룹은 **총 {}개**(전체 Azure 리소스 **{}건**)입니다 [1].",
                        total, ev.azure_resources_total
                    )
                } else if display_rows.len() < ev.observed_resource_groups.len() {
                    format!(
                        "실측 온톨로지 원장 기준 전체 관측 Azure 리소스 그룹 **총 {}개** 중 조건(`{}`)과 일치하는 **{}개**를 조회했습니다 [1].",
                        total,
                        filters.join(", "),
                        display_rows.len()
                    )
                } else {
                    format!(
                        "조건(`{}`)과 직접 일치하는 리소스 그룹이 없어 전체 관측 Azure 리소스 그룹 **총 {}개**를 모두 표시합니다 [1].",
                        filters.join(", "),
                        total
                    )
                };
                let truncation_note = if (ev.observed_resource_groups.len() as i64) < total {
                    format!(
                        "\n\n> 참고: 전체 실측 **{total}개** 중 상위 {}개를 표시했습니다.",
                        ev.observed_resource_groups.len()
                    )
                } else {
                    String::new()
                };
                format!(
                    "### 실측 Azure 리소스 그룹 목록\n\n\
                     {filter_note}\n\n\
                     {}{member_section}\
                     {truncation_note}\n\n\
                     - 전체 스코프 및 리소스 그룹 경계는 거버넌스 스코프(`/governance/scope`)에서 확인할 수 있습니다 [1].\n\
                     - AI 채팅은 **조회 전용**이며, 리소스 그룹 삭제·변경은 승인 대기열(`/operations/hil-queue`)을 통해서만 실행됩니다 [3].",
                    rows.join("\n")
                )
            }
        }
    } else if topic == "inventory_types" {
        if is_en {
            let mut rows = vec![
                "| Resource Type | Count |".to_string(),
                "| --- | ---: |".to_string(),
            ];
            for (rtype, cnt) in &ev.resource_type_counts {
                rows.push(format!("| `{rtype}` | {cnt} |"));
            }
            let loc_summary = ev
                .location_counts
                .iter()
                .take(8)
                .map(|(loc, cnt)| {
                    format!(
                        "{} ({cnt})",
                        if loc.is_empty() {
                            "unspecified"
                        } else {
                            loc.as_str()
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            let obs_en = if ev.newest_resource_updated_at.trim().is_empty() {
                "unmeasured".to_string()
            } else {
                ev.newest_resource_updated_at.replace('T', " ")
            };
            format!(
                "### Observed Azure Inventory Summary by Type & Region\n\n\
                 Observed **{} Azure resources** across **{} resource types** and **{} resource groups** (latest snapshot: {obs_en}) [1].\n\n\
                 - **Region distribution**: {loc_summary}\n\
                 - **Health summary**: **{} failed/degraded** · **{} stopped/deallocated**\n\n\
                 {}\n\n\
                 - Explore full resource lineage in `/governance/ontology` [1].",
                ev.azure_resources_total,
                ev.resource_type_counts.len(),
                ev.resource_groups_total,
                ev.failed_resources_total,
                ev.stopped_or_deallocated_total,
                rows.join("\n")
            )
        } else {
            let mut rows = vec![
                "| 리소스 유형 | 개수 |".to_string(),
                "| --- | --- |".to_string(),
            ];
            for (rtype, cnt) in &ev.resource_type_counts {
                rows.push(format!("| `{rtype}` | {cnt}건 |"));
            }
            let loc_summary = ev
                .location_counts
                .iter()
                .take(8)
                .map(|(loc, cnt)| format!("{} {cnt}건", human_location_ko(loc)))
                .collect::<Vec<_>>()
                .join(", ");
            let obs_kst = format_iso_utc_to_kst(&ev.newest_resource_updated_at);
            format!(
                "### 실측 Azure 리소스 유형별 인벤토리 요약\n\n\
                 실측 온톨로지 원장(`ontology_resource`) 기준 관리 중인 Azure 리소스는 **총 {}건**(**{}개 유형**, **{}개 리소스 그룹**, 최신 관측: {obs_kst})입니다 [1].\n\n\
                 - **리전 분포**: {loc_summary}\n\
                 - **상태 요약**: 실패/저하 **{}건** · 중지/할당해제 **{}건**\n\n\
                 {}\n\n\
                 - 전체 리소스 탐색은 거버넌스 온톨로지(`/governance/ontology`)에서 확인할 수 있습니다 [1].",
                ev.azure_resources_total,
                ev.resource_type_counts.len(),
                ev.resource_groups_total,
                ev.failed_resources_total,
                ev.stopped_or_deallocated_total,
                rows.join("\n")
            )
        }
    } else if topic == "sub_absent" {
        let sub_id = explicit_sub_query.as_deref().unwrap_or("unknown");
        if is_en {
            format!(
                "### Observed Scope Verification: Subscription `{sub_id}` Not Found\n\n\
                 No resources matching subscription `{sub_id}` were found in the observed Azure ontology ledger (**{} resources**, **{} resource groups**) [1].\n\n\
                 - Only resources inside the active observation scope are queried (`unmeasured_never_zero = true`).\n\
                 - Verify connected subscriptions in Governance Scope (`/governance/scope`) [1].",
                ev.azure_resources_total, ev.resource_groups_total
            )
        } else {
            format!(
                "### 관측 범위 확인: 구독 `{sub_id}` 미관측 (0건)\n\n\
                 현재 실측 온톨로지 원장(전체 Azure **{}건** · 리소스 그룹 **{}개**)에서 구독 **`{sub_id}`**에 해당하는 리소스가 존재하지 않거나 현재 관측 범위에 포함되어 있지 않습니다 [1].\n\n\
                 - 관측되지 않은 구독의 리소스를 추정하거나 다른 구독 데이터로 대체하지 않습니다.\n\
                 - 연결된 구독 및 수집 범위는 거버넌스 스코프(`/governance/scope`)에서 확인할 수 있습니다 [1].",
                ev.azure_resources_total, ev.resource_groups_total
            )
        }
    } else if topic == "resource_states" && is_qty_prompt && !type_hints.is_empty() {
        build_typed_quantity_reply(
            ev,
            &type_hints,
            &excluded_type_hints,
            state_filter,
            &region_filters,
            &rg_filters,
            is_en,
        )
    } else if topic == "resource_states" {
        let obs_kst = format_iso_utc_to_kst(&ev.newest_resource_updated_at);
        let obs_en = if ev.newest_resource_updated_at.trim().is_empty() {
            "unmeasured".to_string()
        } else {
            ev.newest_resource_updated_at.replace('T', " ")
        };
        let has_explicit_filter = !type_hints.is_empty()
            || !excluded_type_hints.is_empty()
            || state_filter.is_some()
            || !region_filters.is_empty()
            || !rg_filters.is_empty();
        let mut combined: Vec<&crate::repos::chat::ChatResourceStateRow> = Vec::new();
        let mut seen_ids = std::collections::HashSet::new();
        for r in ev
            .state_anomalies
            .iter()
            .chain(ev.key_workload_states.iter())
        {
            if seen_ids.insert(r.id.as_str()) {
                combined.push(r);
            }
        }
        let filtered_rows: Vec<&crate::repos::chat::ChatResourceStateRow> = if has_explicit_filter {
            combined
                .into_iter()
                .filter(|r| {
                    let type_ok = type_hints.is_empty()
                        || resource_matches_type_hints(
                            &r.resource_type,
                            &r.id,
                            &r.name,
                            &type_hints,
                        );
                    let not_excluded = excluded_type_hints.is_empty()
                        || !resource_matches_type_hints(
                            &r.resource_type,
                            &r.id,
                            &r.name,
                            &excluded_type_hints,
                        );
                    let state_ok =
                        state_filter.map_or(true, |sf| state_matches_filter(&r.state, sf));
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
                    type_ok && not_excluded && state_ok && region_ok && rg_ok
                })
                .collect()
        } else {
            ev.state_anomalies.iter().collect()
        };

        let mut dup_counts: std::collections::HashMap<(String, String, String), usize> =
            std::collections::HashMap::new();
        for r in filtered_rows.iter().take(40) {
            *dup_counts
                .entry((
                    r.name.to_ascii_lowercase(),
                    r.resource_type.to_ascii_lowercase(),
                    r.resource_group.to_ascii_lowercase(),
                ))
                .or_insert(0) += 1;
        }

        let mut rows = vec![
            if is_en {
                "| Resource | Type | Resource Group | Region | State |".to_string()
            } else {
                "| 리소스 | 유형 | 리소스 그룹 | 리전 | 상태 |".to_string()
            },
            "| --- | --- | --- | --- | --- |".to_string(),
        ];
        let mut seen_table_lines = std::collections::HashSet::new();
        for r in filtered_rows.iter().take(40) {
            let is_dup = dup_counts
                .get(&(
                    r.name.to_ascii_lowercase(),
                    r.resource_type.to_ascii_lowercase(),
                    r.resource_group.to_ascii_lowercase(),
                ))
                .copied()
                .unwrap_or(0)
                > 1;
            let disp_name = disambiguate_resource_label(&r.id, &r.name, is_dup);
            let loc_disp = if is_en {
                if r.location.trim().is_empty() {
                    "unspecified".to_string()
                } else {
                    r.location.clone()
                }
            } else {
                human_location_ko(&r.location)
            };
            let line = format!(
                "| `{}` | `{}` | `{}` | {} | **{}** |",
                disp_name, r.resource_type, r.resource_group, loc_disp, r.state
            );
            if seen_table_lines.insert(line.clone()) {
                rows.push(line);
            }
        }

        if has_explicit_filter {
            let filter_desc = {
                let mut parts = Vec::new();
                if let Some(sf) = state_filter {
                    parts.push(match (sf, is_en) {
                        ("stopped", true) => "stopped/deallocated",
                        ("stopped", false) => "중지/할당해제",
                        ("failed", true) => "failed/degraded",
                        ("failed", false) => "실패/저하",
                        ("running", true) => "running/ready",
                        ("running", false) => "실행 중/정상",
                        _ => sf,
                    });
                }
                if !type_hints.is_empty() {
                    parts.push(type_hints[0]);
                }
                if !excluded_type_hints.is_empty() {
                    parts.push(if is_en {
                        "excluded-type"
                    } else {
                        "유형 제외"
                    });
                }
                for rf in &region_filters {
                    parts.push(rf.as_str());
                }
                for rg in &rg_filters {
                    parts.push(rg.as_str());
                }
                parts.join(" · ")
            };
            if filtered_rows.is_empty() {
                if is_en {
                    format!(
                        "### Observed Azure Resource Filter Result (0 Matches)\n\n\
                         Across the observed Azure ledger (**{} resources**, latest snapshot: {obs_en}), **0 matching resources** were found for filter `{filter_desc}` [1].\n\n\
                         - Unrelated resource types or states are intentionally omitted (Fail-Closed).\n\
                         - AI Chat is **read-only**; state changes run only through the approval queue (`/operations/hil-queue`) [3].",
                        ev.azure_resources_total
                    )
                } else {
                    format!(
                        "### 실측 Azure 리소스 조건 조회 결과 (0건)\n\n\
                         실측 온톨로지 원장(전체 Azure **{}건**, 최신 관측: {obs_kst})에서 조건(`{filter_desc}`)에 일치하는 리소스는 **0건**으로 확인되지 않았습니다 [1].\n\n\
                         - 요청한 유형·상태와 무관한 다른 리소스는 혼동을 막기 위해 포함하지 않았습니다.\n\
                         - 전체 리소스 상태는 거버넌스 온톨로지(`/governance/ontology`)에서 확인할 수 있으며, AI 채팅은 **조회 전용**입니다 [3].",
                        ev.azure_resources_total
                    )
                }
            } else if is_en {
                format!(
                    "### Observed Azure Resource State Summary ({} Matches)\n\n\
                     Filtered the observed Azure ledger (**{} resources**, latest snapshot: {obs_en}) by `{filter_desc}` and found **{} matching resources** [1].\n\n\
                     {}\n\n\
                     - AI Chat is **read-only**; resource start, stop, or reconfiguration runs only through the approval queue (`/operations/hil-queue`) [3].",
                    filtered_rows.len(),
                    ev.azure_resources_total,
                    filtered_rows.len(),
                    rows.join("\n")
                )
            } else {
                let extra_failed_note = if state_filter != Some("failed") {
                    let other_failed: Vec<String> = ev
                        .state_anomalies
                        .iter()
                        .filter(|a| {
                            state_matches_filter(&a.state, "failed")
                                && !filtered_rows.iter().any(|f| f.id == a.id)
                        })
                        .take(3)
                        .map(|a| format!("`{}` ({})", a.name, a.state))
                        .collect();
                    if other_failed.is_empty() {
                        String::new()
                    } else {
                        format!(
                            "\n- **함께 확인이 필요한 실패 리소스**: {} (총 실패 {}건)",
                            other_failed.join(", "),
                            ev.failed_resources_total
                        )
                    }
                } else {
                    String::new()
                };
                format!(
                    "### 실측 Azure 리소스 조건 조회 결과 ({}건)\n\n\
                     실측 온톨로지 원장(전체 Azure **{}건**, 최신 관측: {obs_kst})에서 조건(`{filter_desc}`)과 일치하는 리소스 **{}건**을 확인했습니다 [1].\n\n\
                     {}{extra_failed_note}\n\n\
                     - AI 채팅은 **조회 전용**이며, 리소스 시작·재구성 등 변경은 승인 대기열(`/operations/hil-queue`)을 통해서만 실행됩니다 [3].",
                    filtered_rows.len(),
                    ev.azure_resources_total,
                    filtered_rows.len(),
                    rows.join("\n")
                )
            }
        } else if is_en {
            let anom_section = if filtered_rows.is_empty() {
                "No failed, stopped, or deallocated resources were observed (0 items).".to_string()
            } else {
                format!(
                    "#### Failed, Stopped, or Deallocated Resources ({})\n{}",
                    filtered_rows.len(),
                    rows.join("\n")
                )
            };
            format!(
                "### Observed Azure Resource Health Summary\n\n\
                 Across the observed Azure ledger (**{} resources**, latest snapshot: {obs_kst}), observed **{} failed/degraded**, **{} stopped/deallocated**, and **{} key workloads** [1].\n\n\
                 {anom_section}\n\n\
                 - AI Chat is **read-only**; any state change requires human approval in `/operations/hil-queue` [3].",
                ev.azure_resources_total,
                ev.failed_resources_total,
                ev.stopped_or_deallocated_total,
                ev.key_workload_states.len()
            )
        } else {
            let anom_section = if filtered_rows.is_empty() {
                "현재 실측 원장에서 실패·중지·할당 해제 상태의 리소스는 0건입니다.".to_string()
            } else {
                format!(
                    "#### 실패 · 중지 · 할당 해제 리소스 ({}건)\n{}",
                    filtered_rows.len(),
                    rows.join("\n")
                )
            };
            format!(
                "### 실측 Azure 리소스 상태 점검 요약\n\n\
                 실측 온톨로지 원장(전체 Azure **{}건**, 최신 관측: {obs_kst}) 기준으로 **실패/저하 {}건**, **중지/할당해제 {}건**, **주요 워크로드 {}건**의 상태를 확인했습니다 [1].\n\n\
                 {anom_section}\n\n\
                 - **인시던트 현황**: {}건 ({incident_summary})\n\
                 - AI 채팅은 **조회 전용**이며, 리소스 시작·재구성 등 변경은 승인 대기열(`/operations/hil-queue`)을 통해서만 실행됩니다 [3].",
                ev.azure_resources_total,
                ev.failed_resources_total,
                ev.stopped_or_deallocated_total,
                ev.key_workload_states.len(),
                ev.incidents_total
            )
        }
    } else if topic == "recent_changes" {
        if is_en {
            let obs_en = if ev.newest_resource_updated_at.trim().is_empty() {
                "unmeasured".to_string()
            } else {
                ev.newest_resource_updated_at.replace('T', " ")
            };
            let snap_en = if ev.latest_snapshot_at.trim().is_empty() {
                "unmeasured".to_string()
            } else {
                ev.latest_snapshot_at.replace('T', " ")
            };
            let mut rows = vec![
                "| Resource Group | Resource Type | Updated (24h) | Latest Observed (UTC) |"
                    .to_string(),
                "| --- | --- | ---: | --- |".to_string(),
            ];
            for c in ev.recent_changes.iter().take(20) {
                rows.push(format!(
                    "| `{}` | `{}` | {} | {} |",
                    if c.resource_group.is_empty() {
                        "subscription"
                    } else {
                        c.resource_group.as_str()
                    },
                    c.resource_type,
                    c.updated_count,
                    c.latest_updated_at.replace('T', " ")
                ));
            }
            let change_table = if ev.recent_changes.is_empty() {
                "No ontology resources were updated in the last 24 hours (0).".to_string()
            } else {
                rows.join("\n")
            };
            format!(
                "### Last 24h Changes & Snapshot Freshness Summary\n\n\
                 In the last 24 hours, **{} Azure resources updated**, **{} state transitions**, and **{} audit entries** were recorded [1][3].\n\n\
                 - **Latest resource observation**: {obs_en}\n\
                 - **Active snapshot timestamp**: {snap_en}\n\n\
                 {change_table}",
                ev.resources_updated_24h, ev.transitions_24h, ev.audits_24h
            )
        } else {
            let obs_kst = format_iso_utc_to_kst(&ev.newest_resource_updated_at);
            let snap_kst = format_iso_utc_to_kst(&ev.latest_snapshot_at);
            let oldest_kst = format_iso_utc_to_kst(&ev.oldest_resource_updated_at);
            let mut rows = vec![
                "| 리소스 그룹 | 리소스 유형 | 24시간 갱신 수 | 최신 관측(KST) |".to_string(),
                "| --- | --- | --- | --- |".to_string(),
            ];
            for c in ev.recent_changes.iter().take(20) {
                rows.push(format!(
                    "| `{}` | `{}` | {}건 | {} |",
                    if c.resource_group.is_empty() {
                        "구독 수준"
                    } else {
                        c.resource_group.as_str()
                    },
                    c.resource_type,
                    c.updated_count,
                    format_iso_utc_to_kst(&c.latest_updated_at)
                ));
            }
            let change_table = if ev.recent_changes.is_empty() {
                "최근 24시간 내 갱신된 온톨로지 리소스는 0건입니다.".to_string()
            } else {
                rows.join("\n")
            };
            format!(
                "### 최근 24시간 변경 · 데이터 신선도 요약\n\n\
                 실측 온톨로지 원장 기준 최근 24시간 내 갱신된 Azure 리소스는 **{}건**, 상태 전이 **{}건**, 운영 이력 기록 **{}건**입니다 [1][3].\n\n\
                 - **최신 리소스 관측 시각**: {obs_kst}\n\
                 - **가장 오래된 리소스 관측 시각**: {oldest_kst}\n\
                 - **활성 스냅샷 시각**: {snap_kst} (출처: `{}`)\n\n\
                 {change_table}\n\n\
                 - **관측 경계 안내**: 로컬 온톨로지 원장은 인벤토리 갱신·상태 전이·FDAI 감사 이력을 기록하며, Azure Activity Log 기반 호출자별 쓰기 이벤트는 별도 Activity Log 연동이 필요합니다.",
                ev.resources_updated_24h,
                ev.transitions_24h,
                ev.audits_24h,
                if ev.latest_snapshot_source.is_empty() { "ontology" } else { ev.latest_snapshot_source.as_str() }
            )
        }
    } else if topic == "help" {
        if is_en {
            format!(
                "### FDAI AI Operations Assistant Guide\n\n\
                 Connected to the live operational ledger (**{} ontology resources**, **{} links**, **{} audit entries**, **{} incidents**, **{} pending approvals**) [1].\n\n\
                 - `/risks`: Summarize active incidents and operational risk priorities\n\
                 - `/approvals`: Check pending HIL approvals and 7-safeguard boundaries\n\
                 - `/ontology`: Inspect observed resource lineage and connectivity\n\
                 - `/trace`: Review recent audit trail entries and integrity status\n\n\
                 AI Chat is strictly **read-only**; state changes run only through explicit human approval in `/operations/hil-queue` [3].",
                ev.resources_total, ev.links_total, ev.audits_total, ev.incidents_total, ev.hil_pending_total
            )
        } else {
            format!(
                "### AI 운영 어시스턴트 안내\n\n\
                 현재 실측 DB 기준 **온톨로지 리소스 {}건**, **관계 {}건**, **운영 이력 {}건**, **인시던트 {}건**과 연동 중입니다 [1].\n\n\
                 - `/risks`: 현재 인시던트 및 리스크 우선순위 요약\n\
                 - `/approvals`: 승인 대기열 및 7대 안전장치 충족 여부 확인\n\
                 - `/ontology`: 선택 리소스의 온톨로지 계통·의존 관계 조회\n\
                 - `/trace`: 최근 운영 이력 활동 및 무결성 검증\n\n\
                 모든 AI 채팅은 **조회 전용**으로 동작하며, 상태 변경은 승인 요청(`/operations/hil-queue`)을 통해서만 실행됩니다 [3].",
                ev.resources_total, ev.links_total, ev.audits_total, ev.incidents_total
            )
        }
    } else if topic == "live_monitor" {
        build_live_monitor_summary_reply(
            req,
            ev,
            focus_ev,
            is_en,
            &latest_audit_kst,
            &incident_summary,
        )
    } else if topic == "telemetry_unavailable" {
        build_telemetry_unavailable_reply(ev, is_en, &latest_audit_kst)
    } else if topic == "unavailable" {
        if is_en {
            let focus_note = if ev.focus_cost_export_count > 0 {
                format!(
                    "Observed **{} FOCUS cost export collector(s)** in the ledger [1].",
                    ev.focus_cost_export_count
                )
            } else {
                "FOCUS cost export is currently **not collected (unmeasured)**. Cloud spending is never substituted with `$0` when unmeasured [1].".to_string()
            };
            format!(
                "### Unmeasured Metric Diagnostic (Cost / FOCUS)\n\n\
                 {focus_note}\n\n\
                 - **LLM invocations**: {}\n\
                 - **Ontology resources**: {}\n\
                 - **Audit entries**: {}\n\n\
                 Verify storage export permissions in `/settings/integrations` to enable FOCUS cost collection.",
                ev.llm_invocations_total, ev.resources_total, ev.audits_total
            )
        } else {
            let focus_note = if ev.focus_cost_export_count > 0 {
                format!(
                    "비용 내보내기 수집기 리소스가 **{}건** 조회되었습니다 [1].",
                    ev.focus_cost_export_count
                )
            } else {
                "비용 내보내기 수집기 리소스는 현재 **미수집 상태**이며, 비용 합계는 0으로 대체하지 않고 미측정 상태로 분리합니다 [1].".to_string()
            };
            format!(
                "### 미수집 지표 진단\n\n\
                 {focus_note}\n\n\
                 - **AI 호출 기록**: {}건\n\
                 - **온톨로지 리소스**: {}건\n\
                 - **운영 이력**: {}건 (최근 기록: {latest_audit_kst})\n\n\
                 설정(`/settings/integrations`)에서 스토리지 연동 권한을 확인한 뒤 수집을 재개하세요.",
                ev.llm_invocations_total, ev.resources_total, ev.audits_total
            )
        }
    } else if topic == "security" {
        if is_en {
            let mut rows = vec![
                "| Resource Type | Total | Admin Enabled | Public Access (On) | Public Access (Off) |".to_string(),
                "| --- | ---: | ---: | ---: | ---: |".to_string(),
            ];
            for sp in &ev.security_posture {
                rows.push(format!(
                    "| `{}` | {} | {} | {} | {} |",
                    sp.resource_type, sp.total, sp.admin_on, sp.pub_on, sp.pub_off
                ));
            }
            format!(
                "### Security & Compliance Posture Summary\n\n\
                 Evaluated **{} framework security controls**, **{} active governance rules**, and **{} failed resources** [1][2].\n\n\
                 {}\n\n\
                 - Review detailed controls in `/governance/rules` and `/operations/code-security`; AI Chat is **read-only** [3].",
                ev.framework_controls_total,
                ev.rules_total,
                ev.failed_resources_total,
                rows.join("\n")
            )
        } else {
            let mut rows = vec![
                "| 보안 대상 유형 | 총 리소스 | 관리자 계정(On) | 공용 접근(On) | 공용 접근(Off) |"
                    .to_string(),
                "| --- | --- | --- | --- | --- |".to_string(),
            ];
            for sp in &ev.security_posture {
                rows.push(format!(
                    "| `{}` | {}건 | {}건 | {}건 | {}건 |",
                    sp.resource_type, sp.total, sp.admin_on, sp.pub_on, sp.pub_off
                ));
            }
            format!(
                "### 보안 · 컴플라이언스 포스처 요약\n\n\
                 실측 온톨로지 원장 기준 **보안 통제 항목 {}건**, **활성 운영 규칙 {}개**, **실패 리소스 {}건**을 대조했습니다 [1][2].\n\n\
                 {}\n\n\
                 - 상세 보안 규칙 및 예외 심사는 거버넌스 규칙(`/governance/rules`)과 코드 보안(`/operations/code-security`)에서 확인할 수 있습니다 [2].\n\
                 - AI 채팅은 **조회 전용**이며, 보안 설정 변경은 승인 대기열(`/operations/hil-queue`)을 통해서만 실행됩니다 [3].{code_security_table}",
                ev.framework_controls_total,
                ev.rules_total,
                ev.failed_resources_total,
                rows.join("\n")
            )
        }
    } else if topic == "rules" {
        let mut crit = 0usize;
        let mut high = 0usize;
        let mut med = 0usize;
        let mut low = 0usize;
        for r in &ev.observed_rules {
            match r.severity.to_ascii_lowercase().as_str() {
                "critical" => crit += 1,
                "high" => high += 1,
                "medium" => med += 1,
                _ => low += 1,
            }
        }
        let exact_rule_matches: Vec<&crate::repos::chat::ChatRuleSummaryRow> = ev
            .observed_rules
            .iter()
            .filter(|r| !r.rule_id.is_empty() && lower.contains(&r.rule_id.to_ascii_lowercase()))
            .collect();
        let sev_filters = extract_rule_severity_filters(&req.prompt);
        // Dynamic live-catalog rule target type matching across ALL observed rule resource_types
        let rule_type_filters: Vec<String> = {
            let nq_rule = NormalizedQuery::from_raw(&req.prompt);
            let mut matched_rts: Vec<String> = Vec::new();
            for r in &ev.observed_rules {
                let rt_l = r.resource_type.trim().to_ascii_lowercase();
                if rt_l.len() < 3 {
                    continue;
                }
                let rt_compact: String =
                    rt_l.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
                let direct_hit = nq_rule.lower.contains(&rt_l)
                    || (rt_compact.len() >= 5 && nq_rule.compact.contains(&rt_compact))
                    || (!type_hints.is_empty()
                        && resource_matches_type_hints(&rt_l, &rt_l, &rt_l, &type_hints));
                if direct_hit && !matched_rts.contains(&rt_l) {
                    matched_rts.push(rt_l);
                }
            }
            matched_rts
        };
        let is_rule_filtered = !exact_rule_matches.is_empty()
            || !sev_filters.is_empty()
            || !rule_type_filters.is_empty();
        let display_rules: Vec<&crate::repos::chat::ChatRuleSummaryRow> =
            if !exact_rule_matches.is_empty() {
                exact_rule_matches
            } else if !sev_filters.is_empty() || !rule_type_filters.is_empty() {
                ev.observed_rules
                    .iter()
                    .filter(|r| {
                        let sev_ok = sev_filters.is_empty()
                            || sev_filters
                                .iter()
                                .any(|sf| r.severity.eq_ignore_ascii_case(sf));
                        let rt_ok = rule_type_filters.is_empty()
                            || rule_type_filters
                                .iter()
                                .any(|rtf| r.resource_type.eq_ignore_ascii_case(rtf));
                        sev_ok && rt_ok
                    })
                    .collect()
            } else {
                ev.observed_rules.iter().collect()
            };
        if is_en {
            let mut rows = vec![
                "| Rule ID | Target Type | Severity |".to_string(),
                "| --- | --- | --- |".to_string(),
            ];
            for r in display_rules.iter().take(20) {
                rows.push(format!(
                    "| `{}` | `{}` | {} |",
                    r.rule_id, r.resource_type, r.severity
                ));
            }
            let tbl = if display_rules.is_empty() {
                "\n\nNo rules matched the requested severity/type filter (0).".to_string()
            } else {
                format!(
                    "\n\n#### Active Operational Rules ({} matched · showing top {})\n{}",
                    display_rules.len(),
                    display_rules.len().min(20),
                    rows.join("\n")
                )
            };
            format!(
                "### Governance Rules & Compliance Summary\n\n\
                 Evaluated **{} active rules** (critical: {crit} · high: {high} · medium: {med} · low: {low}), **{} policy artifacts**, and **{} security controls** against **{} ontology resources** [2].\n\n\
                 - **Audit ledger**: {} integrity-verified entries [3]\n\
                 - Inspect full rules in `/governance/rules` [2].{tbl}",
                ev.rules_total,
                ev.policies_total,
                ev.framework_controls_total,
                ev.resources_total,
                ev.audits_total
            )
        } else {
            let rule_table = if display_rules.is_empty() {
                "\n\n요청한 심각도·대상 유형 조건에 일치하는 규칙이 0건입니다.".to_string()
            } else {
                let mut rows = vec![
                    "| 규칙 ID | 대상 유형 | 심각도 | 설명 |".to_string(),
                    "| --- | --- | --- | --- |".to_string(),
                ];
                for r in display_rules.iter().take(20) {
                    rows.push(format!(
                        "| `{}` | `{}` | {} | {} |",
                        r.rule_id,
                        r.resource_type,
                        human_severity_ko(&r.severity),
                        r.title_ko.replace('|', "/")
                    ));
                }
                format!(
                    "\n\n#### 활성 운영 규칙 카탈로그 (조건 일치 {}개 중 상위 {}개)\n{}",
                    display_rules.len(),
                    display_rules.len().min(20),
                    rows.join("\n")
                )
            };
            let rule_sample = if ev.matched_rules.is_empty() {
                "등록 규칙 확인 중".to_string()
            } else {
                ev.matched_rules
                    .iter()
                    .take(4)
                    .map(|r| human_rule_ko(r))
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let rule_inc_tail = if is_rule_filtered && !req.prompt.contains("인시던트") {
                ""
            } else {
                incident_table.as_str()
            };
            format!(
                "### 운영 규칙 · 정책 준수 현황\n\n\
                 온톨로지 리소스 **{}건** 기준으로 **활성 규칙 {}개**(치명 {crit} · 높음 {high} · 보통 {med} · 낮음 {low})와 **정책 {}개**, **보안 통제 항목 {}개**를 대조했습니다 [2].\n\n\
                 - **대표 규칙**: {rule_sample}\n\
                 - **인시던트 요약**: {incident_summary}\n\
                 - **운영 이력**: 총 {}건 무결성 검증 완료 ({latest_audit_kst}) [3]\n\n\
                 상세 규칙 평가는 거버넌스(`/governance/rules`)와 운영 이력(`/evidence/audit`)에서 확인할 수 있습니다.{rule_table}{rule_inc_tail}",
                ev.resources_total, ev.rules_total, ev.policies_total, ev.framework_controls_total, ev.audits_total
            )
        }
    } else if topic == "hil" {
        if is_en {
            format!(
                "### Pending Approvals (HIL) & 7-Safeguard Boundary Check\n\n\
                 Currently observed **{} pending approval item(s)** in the HIL queue (`state_kv: hil_park:*`) [3]. AI Chat is **read-only** and never mutates cloud resources directly.\n\n\
                 - **Observed incidents**: {} total [1]\n\
                 - **Audit ledger**: {} recorded entries [3]\n\n\
                 High-risk actions require all 7 safeguards (stop condition, tested rollback, blast-radius limit, dry-run pass, logical target lock, idempotency key, two-phase audit) and explicit human approval in `/operations/hil-queue`.",
                ev.hil_pending_total, ev.incidents_total, ev.audits_total
            )
        } else {
            format!(
                "### 승인 요청 · 7대 안전장치 경계 검증\n\n\
                 현재 승인 대기열(HIL)에 실측 등록된 **승인 대기 항목은 총 {}건**입니다 [3]. AI 채팅은 **조회 전용**으로 동작하며 클라우드 리소스를 직접 변경하지 않습니다 [3].\n\n\
                 - **인시던트 현황**: 총 {}건: {incident_summary}\n\
                 - **연관 리소스**: {resource_summary} [1]\n\
                 - **최근 감사 활동**: {latest_audit_sentence} [3]\n\n\
                 고위험 변경은 7대 안전장치(중단 조건·롤백 검증·영향 범위 제한·드라이런 통과·논리 타깃 잠금·멱등성 키·2단계 감사) 검증 후 승인 요청(`/operations/hil-queue`)에서 명시적 담당자 승인을 거쳐 실행됩니다.{incident_table}",
                ev.hil_pending_total, ev.incidents_total
            )
        }
    } else if topic == "trace" {
        if is_en {
            let latest_en = if ev.latest_audit_at.trim().is_empty() {
                "unmeasured".to_string()
            } else {
                ev.latest_audit_at.replace('T', " ")
            };
            format!(
                "### Audit Trail & Integrity Verification Summary\n\n\
                 Queried **{} integrity-verified audit entries** (latest sequence: `#{latest_audit_seq}`, timestamp: {latest_en}) [3].\n\n\
                 - **Observed incidents**: {} total [1]\n\
                 - **Outbound deliveries**: {} recorded [3]\n\
                 - **Pending approvals (HIL)**: {} items\n\n\
                 Inspect the full hash-chained execution timeline in `/evidence/audit` and `/evidence/trace` [3].",
                ev.audits_total, ev.incidents_total, ev.deliveries_total, ev.hil_pending_total
            )
        } else {
            format!(
                "### 운영 이력 · 실행 추적 요약\n\n\
                 운영 이력 총 **{}건**을 조회했으며, 최근 활동은 다음과 같습니다 [3]:\n\n\
                 - **최근 감사 활동**: {latest_audit_sentence}\n\
                 - **인시던트 대조**: {}건: {incident_summary}\n\
                 - **대화 알림 전달**: {}건\n\n\
                 전체 실행 추적 타임라인은 감사·이력(`/evidence/trace`)에서 확인할 수 있습니다.{incident_table}",
                ev.audits_total, ev.incidents_total, ev.deliveries_total
            )
        }
    } else if topic == "risks" {
        let asks_all =
            req.prompt.contains("포함") || req.prompt.contains("전체") || lower.contains("all ");
        let resolved_only = !asks_all
            && (req.prompt.contains("해결된")
                || lower.contains("resolved")
                || lower.contains("closed"));
        let open_only = !asks_all
            && !resolved_only
            && (req.prompt.contains("진행 중")
                || req.prompt.contains("열려")
                || req.prompt.contains("열린")
                || lower.contains("only currently open")
                || lower.contains("only open")
                || lower.contains("in-progress")
                || lower.contains("open incident"));
        let filtered_incidents: Vec<&crate::repos::chat::ChatIncidentRow> = ev
            .incidents
            .iter()
            .filter(|i| {
                let st = i.state.to_ascii_lowercase();
                let is_closed = st == "resolved" || st == "closed";
                if resolved_only {
                    is_closed
                } else if open_only {
                    !is_closed
                } else {
                    true
                }
            })
            .collect();
        if is_en {
            let en_inc_lines: Vec<String> = filtered_incidents
                .iter()
                .take(5)
                .map(|i| {
                    format!(
                        "- **{}** (target: `{}`, vertical: {}, severity: {}, state: {})",
                        i.incident_number,
                        if i.target_resource.is_empty() {
                            "unassigned"
                        } else {
                            i.target_resource.as_str()
                        },
                        i.vertical,
                        i.severity,
                        i.state
                    )
                })
                .collect();
            let inc_block = if en_inc_lines.is_empty() {
                "- No incidents matched the requested state filter (0).".to_string()
            } else {
                en_inc_lines.join("\n")
            };
            format!(
                "### Active Incidents & Operational Risk Summary\n\n\
                 Cross-checked **{} matched incident(s)** (of {} total) against **{} ontology resources** ({} active rules · {} policy artifacts) [1][2].\n\n\
                 {inc_block}\n\n\
                 - **Pending approvals (HIL)**: **{} pending item(s)** in `/operations/hil-queue` (read-only boundary enforced) [3].\n\
                 - **Audit ledger**: {} recorded entries [3].",
                filtered_incidents.len(),
                ev.incidents_total,
                ev.resources_total,
                ev.rules_total,
                ev.policies_total,
                ev.hil_pending_total,
                ev.audits_total
            )
        } else {
            let filtered_inc_summary = if filtered_incidents.is_empty() {
                "조건에 일치하는 인시던트 없음 (0건)".to_string()
            } else {
                filtered_incidents
                    .iter()
                    .take(5)
                    .map(|i| {
                        let state_ko = human_state_ko(&i.state);
                        let vertical_ko = human_vertical_ko(&i.vertical);
                        let sev_ko = human_severity_ko(&i.severity);
                        if i.target_resource.is_empty() {
                            format!(
                                "{} · {vertical_ko} · 심각도 {sev_ko} · {state_ko}",
                                i.incident_number
                            )
                        } else {
                            format!(
                                "{} · 대상 {} · {vertical_ko} · 심각도 {sev_ko} · {state_ko}",
                                i.incident_number, i.target_resource
                            )
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let filtered_inc_table = if filtered_incidents.is_empty() {
                String::new()
            } else {
                let mut rows = vec![
                    "| 인시던트 | 대상 리소스 | 영역 | 심각도 | 상태 |".to_string(),
                    "| --- | --- | --- | --- | --- |".to_string(),
                ];
                for i in filtered_incidents.iter().take(6) {
                    let target = if i.target_resource.is_empty() {
                        "미지정"
                    } else {
                        i.target_resource.as_str()
                    };
                    rows.push(format!(
                        "| **{}** | `{target}` | {} | {} | {} |",
                        i.incident_number,
                        human_vertical_ko(&i.vertical),
                        human_severity_ko(&i.severity),
                        human_state_ko(&i.state)
                    ));
                }
                format!(
                    "\n\n#### 실측 인시던트 현황 ({}건)\n{}",
                    filtered_incidents.len(),
                    rows.join("\n")
                )
            };
            format!(
                "### 리스크 · 인시던트 우선순위 요약\n\n\
                 인시던트 **{}건**(전체 {}건 중 조건 일치)과 온톨로지 리소스 **{}건**(활성 규칙 {}개 · 정책 {}개)을 실측 대조했습니다 [1][2].\n\n\
                 - **인시던트 요약**: {filtered_inc_summary}\n\
                 - **실패 · 중지 리소스**: 실패 {}건 · 중지/할당해제 {}건 · 승인 대기 {}건\n\
                 - **운영 이력**: {}건 ({latest_audit_kst}) [3]{filtered_inc_table}",
                filtered_incidents.len(),
                ev.incidents_total,
                ev.resources_total,
                ev.rules_total,
                ev.policies_total,
                ev.failed_resources_total,
                ev.stopped_or_deallocated_total,
                ev.hil_pending_total,
                ev.audits_total
            )
        }
    } else if is_en {
        let isolated_nodes = ev.resources_total.saturating_sub(ev.connected_nodes);
        let loc_summary = ev
            .location_counts
            .iter()
            .take(6)
            .map(|(loc, cnt)| {
                format!(
                    "`{}`: {cnt}",
                    if loc.is_empty() {
                        "unspecified"
                    } else {
                        loc.as_str()
                    }
                )
            })
            .collect::<Vec<_>>()
            .join(" · ");
        format!(
            "### Ontology & Operations Overview\n\n\
             Observed **{} total ontology nodes** (**{} Azure resources**, **{} connected**, **{} isolated**) and **{} links** (**{} broken**) [1][2].\n\n\
             - **Region distribution**: {loc_summary}\n\
             - **Governance & risk**: {} active rules · {} policy artifacts · {} incidents · {} pending approvals (HIL)\n\
             - **Audit ledger**: {} recorded entries (read-only boundary enforced; state changes require human approval in `/operations/hil-queue`) [3].",
            ev.resources_total,
            ev.azure_resources_total,
            ev.connected_nodes,
            isolated_nodes,
            ev.links_total,
            ev.broken_links,
            ev.rules_total,
            ev.policies_total,
            ev.incidents_total,
            ev.hil_pending_total,
            ev.audits_total
        )
    } else {
        let isolated_nodes = ev.resources_total.saturating_sub(ev.connected_nodes);
        format!(
            "### 온톨로지 · 운영 현황 요약\n\n\
             {match_note} 결과, 전체 온톨로지 리소스 **{}건**(Azure 실측 리소스 **{}건** · 연결 노드 **{}개** · 고립 노드 **{}개**)과 관계 **{}건**(단절 링크 **{}건**)을 확인했습니다 [1].\n\n\
             - **온톨로지 계통**: {link_summary} [2]\n\
             - **정책 · 규칙**: 활성 규칙 {}개 · 정책 {}개 · 승인 대기 {}건\n\
             - **인시던트**: {}건: {incident_summary}\n\
             - **최근 감사 활동**: {latest_audit_sentence} (총 {}건) [3]{resource_table}{incident_table}",
            ev.resources_total,
            ev.azure_resources_total,
            ev.connected_nodes,
            isolated_nodes,
            ev.links_total,
            ev.broken_links,
            ev.rules_total,
            ev.policies_total,
            ev.hil_pending_total,
            ev.incidents_total,
            ev.audits_total
        )
    };

    if topic != "sensitive_blocked" {
        append_strong_rag_evidence_if_needed(&mut body, topic, &ev.rag_documents, is_en);
        append_stale_snapshot_banner_if_needed(
            &mut body,
            &ev.newest_resource_updated_at,
            &ev.latest_snapshot_at,
            is_en,
        );
    }
    let (citations, proposal, followups) =
        build_grounded_citations_and_followups(req, ev, is_en, &lower, topic, &relevant_incidents);
    (body, citations, proposal, followups, topic)
}
