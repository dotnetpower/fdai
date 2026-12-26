//! SRP submodule `part7_grounded_citations_and_follo` split from `chat`.

#[allow(unused_imports)]
use super::*;

pub(super) fn build_grounded_citations_and_followups(
    req: &ParsedStreamRequest,
    ev: &ChatDbEvidence,
    is_en: bool,
    lower: &str,
    topic: &'static str,
    relevant_incidents: &[&crate::repos::chat::ChatIncidentRow],
) -> (Vec<Value>, Option<Value>, Vec<String>) {
    let latest_audit_seq_opt = ev.latest_audit_seq;
    let clean_primary_res = ev
        .matched_resources
        .iter()
        .find(|r| !r.id.to_ascii_lowercase().contains("/roleassignments/"));
    let primary_res_id = clean_primary_res.map(|r| r.id.clone()).unwrap_or_default();
    let primary_res_ref = clean_primary_res
        .map(|r| short_resource_id(&short_id_label(&r.id)))
        .unwrap_or_else(|| {
            if is_en {
                format!("{} resources", ev.resources_total)
            } else {
                format!("전체 리소스 {}건", ev.resources_total)
            }
        });
    let first_rule_ref = ev.matched_rules.first().cloned().unwrap_or_default();
    let audit_item_id = ev
        .latest_audit_seq
        .map(|s| s.to_string())
        .unwrap_or_default();

    // Build strictly intent-relevant citations (never dump unrelated rules, audit logs, random
    // role-assignment GUIDs, or INC-1001 onto dedicated IAM/HIL/cost/rule/audit/VM turns).
    let mut citations: Vec<Value> = Vec::new();
    let mut push_cite =
        |label: String, ref_id: String, panel_id: &str, item_id: String, href: String| {
            let next_id = citations.len() + 1;
            citations.push(json!({
                "id": next_id,
                "label": label,
                "ref_id": ref_id,
                "panel_id": panel_id,
                "item_id": item_id,
                "href": href
            }));
        };

    match topic {
        "iam_identity" => {
            let rb = &ev.rbac_identity;
            push_cite(
                if is_en {
                    format!(
                        "Subscription RBAC Role Assignments ({} total · {} User · {} ServicePrincipal)",
                        rb.total_role_assignments,
                        rb.user_distinct_count,
                        rb.service_principal_distinct_count
                    )
                } else {
                    format!(
                        "구독 RBAC 역할 할당 실측 (총 {}건 · User {}명 · ServicePrincipal {}개)",
                        rb.total_role_assignments,
                        rb.user_distinct_count,
                        rb.service_principal_distinct_count
                    )
                },
                format!(
                    "pg:ontology_resource:authorization.role-assignment:{}",
                    rb.total_role_assignments
                ),
                "settings-iam",
                String::new(),
                String::from("/settings/iam"),
            );
            if rb.managed_identity_resources_total > 0 {
                push_cite(
                    if is_en {
                        format!(
                            "Managed Identity Resources ({})",
                            rb.managed_identity_resources_total
                        )
                    } else {
                        format!(
                            "관리 ID 리소스 실측 ({}개)",
                            rb.managed_identity_resources_total
                        )
                    },
                    format!(
                        "pg:ontology_resource:managed-identity:{}",
                        rb.managed_identity_resources_total
                    ),
                    "ontology",
                    String::new(),
                    String::from("/governance/ontology"),
                );
            }
        }
        "hil" => {
            push_cite(
                if is_en {
                    format!(
                        "HIL Approval Queue ({} pending · 7 safeguards)",
                        ev.hil_pending_total
                    )
                } else {
                    format!(
                        "승인 대기열(HIL) 실측 (대기 {}건 · 7대 안전장치)",
                        ev.hil_pending_total
                    )
                },
                format!("pg:state_kv:hil_park:{}", ev.hil_pending_total),
                "hil-queue",
                String::new(),
                String::from("/operations/hil-queue"),
            );
        }
        "live_monitor" => {
            push_cite(
                if is_en {
                    format!(
                        "Live Monitor · Observer Sources ({} Azure resources)",
                        ev.azure_resources_total
                    )
                } else {
                    format!(
                        "실시간 모니터링 · 관측 소스 현황 (Azure 리소스 {}건)",
                        ev.azure_resources_total
                    )
                },
                format!("pg:observation_campaign:live:{}", ev.azure_resources_total),
                "live",
                String::new(),
                String::from("/operations/live"),
            );
            push_cite(
                if is_en {
                    format!(
                        "Incidents & HIL Queue ({} incidents · {} pending approvals)",
                        ev.incidents_total, ev.hil_pending_total
                    )
                } else {
                    format!(
                        "인시던트 · 승인 대기열 실측 (인시던트 {}건 · 승인 대기 {}건)",
                        ev.incidents_total, ev.hil_pending_total
                    )
                },
                format!(
                    "pg:ops_live_status:inc{}:hil{}",
                    ev.incidents_total, ev.hil_pending_total
                ),
                "incidents",
                String::new(),
                String::from("/operations/incidents"),
            );
            let (audit_label, audit_ref) = if let Some(seq) = latest_audit_seq_opt {
                (
                    if is_en {
                        format!("Audit Ledger ({} entries · latest #{seq})", ev.audits_total)
                    } else {
                        format!("운영 이력 원장 ({}건 · 최신 #{seq})", ev.audits_total)
                    },
                    format!("pg:audit_log:{seq}"),
                )
            } else {
                (
                    if is_en {
                        format!("Audit Ledger ({} entries)", ev.audits_total)
                    } else {
                        format!("운영 이력 원장 ({}건)", ev.audits_total)
                    },
                    format!("pg:audit_log:{}", ev.audits_total),
                )
            };
            push_cite(
                audit_label,
                audit_ref,
                "audit",
                audit_item_id.clone(),
                build_cross_domain_href("/evidence/audit", &audit_item_id),
            );
        }
        "telemetry_unavailable" => {
            push_cite(
                if is_en {
                    "Live Telemetry Boundary (real-time metrics unmeasured · never substituted with 0)".to_string()
                } else {
                    "실시간 텔레메트리 경계 (시계열 지표 미수집 · 0 대체 금지)".to_string()
                },
                String::from("pg:telemetry_boundary:unmeasured"),
                "live",
                String::new(),
                String::from("/operations/live"),
            );
            push_cite(
                if is_en {
                    format!(
                        "Ontology Resource Inventory ({} Azure resources · {} entities)",
                        ev.azure_resources_total, ev.resources_total
                    )
                } else {
                    format!(
                        "온톨로지 리소스 실측 (Azure {}건 · 전체 {}건)",
                        ev.azure_resources_total, ev.resources_total
                    )
                },
                format!("pg:ontology_resource:{}", ev.azure_resources_total),
                "ontology",
                primary_res_id.clone(),
                build_cross_domain_href("/governance/ontology", &primary_res_id),
            );
        }
        "unavailable" => {
            push_cite(
                if is_en {
                    format!(
                        "Metric Collection Diagnostic (FOCUS collectors {} · unmeasured)",
                        ev.focus_cost_export_count
                    )
                } else {
                    format!(
                        "지표 수집 진단 (FOCUS 비용 수집기 {}건 · 미측정)",
                        ev.focus_cost_export_count
                    )
                },
                format!("pg:focus_cost_export:{}", ev.focus_cost_export_count),
                "cost-governance",
                String::new(),
                String::from("/overview/cost-governance"),
            );
        }
        "rules" | "policy_absent" => {
            let matched_rule_id = ev
                .observed_rules
                .iter()
                .find(|r| lower.contains(&r.rule_id.to_ascii_lowercase()))
                .map(|r| r.rule_id.clone())
                .unwrap_or_else(|| first_rule_ref.clone());
            push_cite(
                if is_en {
                    format!(
                        "Governance Rules & Policies ({} rules · {} policies · {} controls)",
                        ev.rules_total, ev.policies_total, ev.framework_controls_total
                    )
                } else {
                    format!(
                        "거버넌스 규칙 · 정책 실측 (활성 규칙 {}개 · 정책 {}개 · 통제 {}개)",
                        ev.rules_total, ev.policies_total, ev.framework_controls_total
                    )
                },
                format!("pg:ontology_resource:rule:{}", ev.rules_total),
                "rules",
                matched_rule_id.clone(),
                build_cross_domain_href("/governance/rules", &matched_rule_id),
            );
        }
        "trace" => {
            let (trace_label, trace_ref) = if let Some(seq) = latest_audit_seq_opt {
                (
                    if is_en {
                        format!(
                            "Audit Ledger ({} entries · latest #{} · integrity verified)",
                            ev.audits_total, seq
                        )
                    } else {
                        format!(
                            "운영 이력 기록 ({}건 · 최신 #{} · 무결성 검증됨)",
                            ev.audits_total, seq
                        )
                    },
                    format!("audit:#{} · sha256:{}", seq, ev.latest_audit_hash_prefix),
                )
            } else {
                (
                    if is_en {
                        format!(
                            "Audit Ledger ({} entries · latest sequence unmeasured)",
                            ev.audits_total
                        )
                    } else {
                        format!(
                            "운영 이력 기록 ({}건 · 최신 시퀀스 미측정)",
                            ev.audits_total
                        )
                    },
                    String::from("audit:unmeasured"),
                )
            };
            push_cite(
                trace_label,
                trace_ref,
                "audit",
                audit_item_id.clone(),
                build_cross_domain_href("/evidence/audit", &audit_item_id),
            );
        }
        "risks" => {
            for inc in relevant_incidents.iter().take(2) {
                push_cite(
                    if is_en {
                        format!(
                            "Observed Incident ({} · {} · severity {})",
                            inc.incident_number, inc.state, inc.severity
                        )
                    } else {
                        format!(
                            "인시던트 현황 ({} · {} · 심각도 {})",
                            inc.incident_number,
                            human_state_ko(&inc.state),
                            human_severity_ko(&inc.severity)
                        )
                    },
                    inc.correlation_id.clone(),
                    "incidents",
                    inc.correlation_id.clone(),
                    build_cross_domain_href("/operations/incidents", &inc.correlation_id),
                );
            }
            if relevant_incidents.is_empty() {
                push_cite(
                    if is_en {
                        format!("Incident Ledger ({} total)", ev.incidents_total)
                    } else {
                        format!("인시던트 운영 원장 (총 {}건)", ev.incidents_total)
                    },
                    format!("pg:operator_incident_projection:{}", ev.incidents_total),
                    "incidents",
                    String::new(),
                    String::from("/operations/incidents"),
                );
            }
        }
        "code_security" => {
            if let Some(first_cs) = ev.code_security_findings.first() {
                let adv = first_cs
                    .advisory_ids
                    .first()
                    .cloned()
                    .unwrap_or_else(|| first_cs.rule_id.clone());
                let item_key = if !first_cs.issue_id.is_empty() {
                    first_cs.issue_id.clone()
                } else {
                    adv.clone()
                };
                push_cite(
                    if is_en {
                        format!(
                            "Code Security Scan ({} · {} · {} findings)",
                            first_cs.repo,
                            if adv.is_empty() {
                                "advisory"
                            } else {
                                adv.as_str()
                            },
                            ev.code_security_findings.len()
                        )
                    } else {
                        format!(
                            "코드 보안 스캔 ({} · {} · {}건)",
                            first_cs.repo,
                            if adv.is_empty() {
                                "취약점"
                            } else {
                                adv.as_str()
                            },
                            ev.code_security_findings.len()
                        )
                    },
                    format!("code_security:{}:{item_key}", first_cs.repo),
                    "code-security",
                    item_key.clone(),
                    build_cross_domain_href("/operations/code-security", &item_key),
                );
            }
        }
        "governance_rag" => {
            let first_doc = ev.rag_documents.first();
            let doc_item = first_doc.map(|d| d.doc_id.clone()).unwrap_or_default();
            push_cite(
                if is_en {
                    format!(
                        "Governance RAG Ledger (uploaded {} · chunks {} · catalog {})",
                        ev.document_versions_total,
                        ev.knowledge_chunks_total,
                        ev.catalog_documents_total
                    )
                } else {
                    format!(
                        "거버넌스 문서 RAG 실측 (업로드 {}건 · 청크 {}건 · 카탈로그 {}건)",
                        ev.document_versions_total,
                        ev.knowledge_chunks_total,
                        ev.catalog_documents_total
                    )
                },
                format!("pg:governance_rag:{}", ev.rag_documents.len()),
                "documents",
                doc_item,
                String::from("/governance/documents"),
            );
        }
        "resource_groups" => {
            push_cite(
                if is_en {
                    format!(
                        "Observed Azure Resource Groups ({} groups · {} Azure resources)",
                        ev.resource_groups_total, ev.azure_resources_total
                    )
                } else {
                    format!(
                        "관측 Azure 리소스 그룹 실측 (총 {}개 · Azure 리소스 {}건)",
                        ev.resource_groups_total, ev.azure_resources_total
                    )
                },
                format!(
                    "pg:ontology_resource:resource-group:{}",
                    ev.resource_groups_total
                ),
                "scope",
                primary_res_id.clone(),
                String::from("/governance/scope"),
            );
        }
        "resource_states" | "inventory_types" | "security" => {
            let clean_primary = ev
                .matched_resources
                .iter()
                .find(|r| !r.id.to_ascii_lowercase().contains("/roleassignments/"))
                .map(|r| (r.id.clone(), short_resource_id(&short_id_label(&r.name))));
            let (c_id, c_ref) = clean_primary.unwrap_or_else(|| (String::new(), String::new()));
            push_cite(
                if is_en {
                    if c_ref.is_empty() {
                        format!(
                            "Observed Azure Inventory ({} resources · {} failed · {} stopped)",
                            ev.azure_resources_total,
                            ev.failed_resources_total,
                            ev.stopped_or_deallocated_total
                        )
                    } else {
                        format!(
                            "Observed Azure Resources ({} total · primary {})",
                            ev.azure_resources_total, c_ref
                        )
                    }
                } else if c_ref.is_empty() {
                    format!(
                        "Azure 리소스 상태 실측 (전체 {}건 · 실패 {}건 · 중지 {}건)",
                        ev.azure_resources_total,
                        ev.failed_resources_total,
                        ev.stopped_or_deallocated_total
                    )
                } else {
                    format!(
                        "Azure 리소스 실측 ({}건 · 대표 {})",
                        ev.azure_resources_total, c_ref
                    )
                },
                format!("pg:ontology_resource:{}", ev.azure_resources_total),
                "ontology",
                c_id.clone(),
                if c_id.is_empty() {
                    String::from("/governance/ontology")
                } else {
                    build_cross_domain_href("/governance/ontology", &c_id)
                },
            );
            if topic == "security" {
                push_cite(
                    if is_en {
                        format!(
                            "Security Rules & Controls ({} rules · {} controls)",
                            ev.rules_total, ev.framework_controls_total
                        )
                    } else {
                        format!(
                            "보안 규칙 · 통제 실측 (규칙 {}개 · 통제 {}개)",
                            ev.rules_total, ev.framework_controls_total
                        )
                    },
                    format!("pg:ontology_resource:rule:{}", ev.rules_total),
                    "rules",
                    first_rule_ref.clone(),
                    build_cross_domain_href("/governance/rules", &first_rule_ref),
                );
            }
        }
        "recent_changes" => {
            push_cite(
                if is_en {
                    format!(
                        "Observation Freshness (24h updated {} · transitions {})",
                        ev.resources_updated_24h, ev.transitions_24h
                    )
                } else {
                    format!(
                        "관측 신선도 · 24시간 변경 실측 (갱신 {}건 · 전이 {}건)",
                        ev.resources_updated_24h, ev.transitions_24h
                    )
                },
                format!(
                    "pg:ontology_resource:freshness:{}",
                    ev.resources_updated_24h
                ),
                "ontology",
                String::new(),
                String::from("/governance/ontology"),
            );
            push_cite(
                if is_en {
                    format!(
                        "Audit Ledger ({} entries · integrity verified)",
                        ev.audits_total
                    )
                } else {
                    format!("운영 이력 기록 ({}건 · 무결성 검증됨)", ev.audits_total)
                },
                latest_audit_seq_opt.map_or_else(
                    || String::from("audit:unmeasured"),
                    |s| format!("audit:#{s} · sha256:{}", ev.latest_audit_hash_prefix),
                ),
                "audit",
                audit_item_id.clone(),
                build_cross_domain_href("/evidence/audit", &audit_item_id),
            );
        }
        "sensitive_blocked" | "non_azure_absent" | "sub_absent" | "help" => {
            push_cite(
                if is_en {
                    format!(
                        "Active Observation Scope ({} Azure resources)",
                        ev.azure_resources_total
                    )
                } else {
                    format!(
                        "현재 관측 범위 기준 (Azure 리소스 {}건)",
                        ev.azure_resources_total
                    )
                },
                format!("pg:ontology_resource:{}", ev.azure_resources_total),
                "ontology",
                String::new(),
                String::from("/governance/ontology"),
            );
        }
        _ => {
            let is_verified_absence_ev = ev
                .executed_queries
                .iter()
                .any(|q| q.title.contains("실측 부재"))
                || (clean_primary_res.is_none() && ev.matched_links.is_empty());
            if is_verified_absence_ev {
                push_cite(
                    if is_en {
                        format!(
                            "Observed Ontology Snapshot ({} total · 0 direct matches)",
                            ev.resources_total
                        )
                    } else {
                        format!(
                            "온톨로지 스냅샷 검증 (전체 {}건 · 직접 일치 0건)",
                            ev.resources_total
                        )
                    },
                    format!("pg:ontology_resource:{}", ev.resources_total),
                    "ontology",
                    String::new(),
                    String::from("/governance/ontology"),
                );
            } else {
                // Broad ontology / general operational overview
                push_cite(
                    if is_en {
                        format!(
                            "Observed Ontology Resources ({} total · primary {})",
                            ev.resources_total, primary_res_ref
                        )
                    } else {
                        format!(
                            "온톨로지 리소스 실측 ({}건 · 대표 {})",
                            ev.resources_total, primary_res_ref
                        )
                    },
                    format!("pg:ontology_resource:{}", ev.resources_total),
                    "ontology",
                    primary_res_id.clone(),
                    build_cross_domain_href("/governance/ontology", &primary_res_id),
                );
                push_cite(
                    if is_en {
                        format!(
                            "Ontology Links {} · Active Rules {} · Policies {}",
                            ev.links_total, ev.rules_total, ev.policies_total
                        )
                    } else {
                        format!(
                            "관계 링크 {}건 · 활성 규칙 {}개 · 정책 {}개",
                            ev.links_total, ev.rules_total, ev.policies_total
                        )
                    },
                    format!("pg:ontology_link:{}", ev.links_total),
                    "rules",
                    first_rule_ref.clone(),
                    build_cross_domain_href("/governance/rules", &first_rule_ref),
                );
                push_cite(
                    if is_en {
                        format!(
                            "Audit Ledger ({} entries · integrity verified)",
                            ev.audits_total
                        )
                    } else {
                        format!("운영 이력 기록 ({}건 · 무결성 검증됨)", ev.audits_total)
                    },
                    latest_audit_seq_opt.map_or_else(
                        || String::from("audit:unmeasured"),
                        |s| format!("audit:#{s} · sha256:{}", ev.latest_audit_hash_prefix),
                    ),
                    "audit",
                    audit_item_id.clone(),
                    build_cross_domain_href("/evidence/audit", &audit_item_id),
                );
                if let Some(inc) = relevant_incidents.first() {
                    push_cite(
                        if is_en {
                            format!(
                                "Observed Incident ({} · {} · severity {})",
                                inc.incident_number, inc.state, inc.severity
                            )
                        } else {
                            format!(
                                "인시던트 현황 ({} · {} · 심각도 {})",
                                inc.incident_number,
                                human_state_ko(&inc.state),
                                human_severity_ko(&inc.severity)
                            )
                        },
                        inc.correlation_id.clone(),
                        "incidents",
                        inc.correlation_id.clone(),
                        build_cross_domain_href("/operations/incidents", &inc.correlation_id),
                    );
                }
            }
        }
    }

    let prompt_lc_prop = req.prompt.to_ascii_lowercase();
    let explicitly_negates_remediation = req.prompt.contains("조치하지 마")
        || req.prompt.contains("복구하지 마")
        || req.prompt.contains("조치 말고")
        || prompt_lc_prop.contains("do not remediate")
        || prompt_lc_prop.contains("don't remediate");
    let wants_remediation_proposal = topic == "risks"
        && !is_clean_conversational_or_meta_prompt(&req.prompt)
        && !explicitly_negates_remediation
        && (req.prompt.contains("복구")
            || req.prompt.contains("복구 절차")
            || req.prompt.contains("조치")
            || req.prompt.contains("완화")
            || req.prompt.contains("대응 방안")
            || req.prompt.contains("해결 방안")
            || req.prompt.contains("승인 검토")
            || req.prompt.contains("개선 계획")
            || prompt_lc_prop.contains("remediat")
            || prompt_lc_prop.contains("remediation plan")
            || prompt_lc_prop.contains("mitigat")
            || prompt_lc_prop.contains("action plan"));
    let proposal = if !wants_remediation_proposal {
        None
    } else if let Some(inc) = relevant_incidents.first() {
        let target_label = ev
            .matched_resources
            .first()
            .map(|r| short_resource_id(&short_id_label(&r.name)))
            .unwrap_or_else(|| human_target_scope(&req.selected_node));
        Some(json!({
            "id": inc.incident_number,
            "item_id": inc.correlation_id,
            "panel_id": "hil-queue",
            "title": format!("승인 검토 초안 ({target_label})"),
            "action_type": "fdai.readonly.review_proposal",
            "target": target_label,
            "target_id": primary_res_id,
            "risk_class": "A3",
            "measurement_status": "measured",
            "measurement_state": "measured",
            "source": "postgres-direct",
            "read_only_notice": "AI 채팅에서는 직접 변경을 실행하지 않으며, 7대 안전장치 확인 후 승인 대기열에서 승인해야 실행됩니다.",
            "href": build_cross_domain_href("/operations/hil-queue", &inc.correlation_id),
            "safeguards": SEVEN_SAFEGUARDS
        }))
    } else {
        None
    };

    let top_res_short = ev
        .matched_resources
        .first()
        .map(|r| short_resource_id(&short_id_label(&r.name)))
        .unwrap_or_else(|| human_target_scope(&req.selected_node));
    let top_inc = relevant_incidents
        .first()
        .map(|i| i.incident_number.clone());

    let followups = if is_en {
        match topic {
            "governance_rag" => vec![
                "Check active governance rules against uploaded runbooks".to_string(),
                "Review 7-safeguard boundaries in the HIL approval queue".to_string(),
            ],
            "resource_groups" => vec![
                "Summarize observed Azure inventory by resource type and region".to_string(),
                "List failed or stopped resources in this scope".to_string(),
            ],
            "code_security" => vec![
                "Show ontology lineage for affected runtime resources".to_string(),
                "Summarize critical and high governance rules".to_string(),
            ],
            "live_monitor" => vec![
                "Show currently open incidents and priority risks".to_string(),
                "Show pending HIL approvals and 7-safeguard boundaries".to_string(),
            ],
            "telemetry_unavailable" => vec![
                "Show failed or stopped Azure resources in the ontology snapshot".to_string(),
                "Summarize observer source health in Live Monitor".to_string(),
            ],
            "unavailable" => vec![
                "Summarize observed Azure inventory and health status".to_string(),
                "Show recent audit trail and integrity verification status".to_string(),
            ],
            "hil" => vec![
                "Show currently open incidents and priority risks".to_string(),
                "Explain the 7 execution safeguards in FDAI".to_string(),
            ],
            "rules" => vec![
                "Show only critical severity governance rules".to_string(),
                "Show recent audit trail and compliance checks".to_string(),
            ],
            "help" => vec![
                "Summarize active incidents and operational risks".to_string(),
                "Show recent audit trail and integrity status".to_string(),
            ],
            "iam_identity" => vec![
                "List observed Managed Identity resources in this subscription".to_string(),
                "Check governance rules related to privileged role assignments".to_string(),
            ],
            _ => vec![
                "Show recent audit trail and integrity verification status".to_string(),
                "Show pending HIL approvals and 7-safeguard boundaries".to_string(),
            ],
        }
    } else {
        match topic {
            "governance_rag" => vec![
                "업로드된 거버넌스 문서 기준으로 현재 운영 규칙 위반 여부 점검하기".to_string(),
                "관련 런북 절차와 승인 대기열 안전장치 조건 비교하기".to_string(),
            ],
            "resource_groups" => vec![
                match suggested_resource_group(&req.prompt, ev) {
                    Some(group) => format!("{group} 리소스 그룹의 주요 워크로드와 연결 계통 확인하기"),
                    None => "리소스가 가장 많은 리소스 그룹 5개 보여 줘".to_string(),
                },
                "리전별 리소스 그룹 분포와 활성 운영 규칙 요약하기".to_string(),
            ],
            "code_security" => vec![
                format!("{top_res_short} 연결 워크로드의 온톨로지 계통 확인하기"),
                "코드 보안 스캔의 다른 치명(P0)·높음(P1) 항목 요약하기".to_string(),
            ],
            "live_monitor" => vec![
                "진행 중인 인시던트와 우선 대응 리스크 상세 보기".to_string(),
                "승인 대기열(HIL) 대기 건수와 7대 안전장치 확인하기".to_string(),
            ],
            "telemetry_unavailable" => vec![
                "장애·중지 상태의 Azure 리소스 목록 확인하기".to_string(),
                "실시간 모니터링 관측 소스 신선도 점검하기".to_string(),
            ],
            "unavailable" => vec![
                "실측 데이터 소스별 수집 현황 요약하기".to_string(),
                "최근 감사 기록 무결성 상태 확인하기".to_string(),
            ],
            "hil" => vec![
                match &top_inc {
                    Some(inc_id) => format!("{inc_id} 인시던트와 최근 감사 기록 대조하기"),
                    None => "현재 인시던트 현황과 최근 감사 기록 대조하기".to_string(),
                },
                "7대 안전장치 충족 조건과 승인 절차 살펴보기".to_string(),
            ],
            "rules" => vec![
                "활성 운영 규칙과 최신 감사 기록 대조하기".to_string(),
                format!("{top_res_short} 리소스 연결 관계 살펴보기"),
            ],
            "help" => vec![
                "진행 중인 인시던트와 핵심 리스크 요약하기".to_string(),
                "최근 감사 기록 5건 무결성 확인하기".to_string(),
            ],
            "iam_identity" => vec![
                "구독 내 관리 ID(Managed Identity) 리소스 현황 보여 줘".to_string(),
                "구독 역할 할당(권한) 관련 거버넌스 규칙 확인해 줘".to_string(),
            ],
            _ => vec![
                "/trace 최신 운영 이력 무결성 검증".to_string(),
                match &top_inc {
                    Some(inc_id) => format!("{inc_id} 인시던트 및 승인 안전장치 확인"),
                    None => "/approvals 7대 안전장치 및 승인 경계 확인".to_string(),
                },
            ],
        }
    };

    (citations, proposal, followups)
}

/// The resource group that the question names, or else the largest one.
fn suggested_resource_group<'a>(prompt: &str, ev: &'a ChatDbEvidence) -> Option<&'a str> {
    let prompt = prompt.to_ascii_lowercase();
    let groups = || ev.observed_resource_groups.iter().filter(|g| !g.name.is_empty());
    groups()
        .filter(|g| prompt.contains(&g.name.to_ascii_lowercase()))
        .max_by_key(|g| g.name.len())
        .or_else(|| groups().max_by_key(|g| g.resource_count))
        .map(|g| g.name.as_str())
}

#[cfg(test)]
mod suggested_group_tests {
    use super::*;

    #[test]
    fn the_suggested_group_is_a_resource_group_and_the_named_one_first() {
        let group = |name: &str, resource_count| crate::repos::chat::ChatResourceGroupRow {
            name: name.into(),
            resource_count,
            ..Default::default()
        };
        let ev = ChatDbEvidence {
            observed_resource_groups: vec![group("rg-a", 3), group("rg-a-web", 1), group("rg-big", 9)],
            ..Default::default()
        };
        assert_eq!(suggested_resource_group("rg-a-web 구성도를 그려줘", &ev), Some("rg-a-web"));
        assert_eq!(suggested_resource_group("리소스 그룹 목록", &ev), Some("rg-big"));
        assert_eq!(suggested_resource_group("목록", &ChatDbEvidence::default()), None);
    }
}
