// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Included at the tail of query_chat_evidence_with_for to keep the parent below 2,000 lines.
{
    let telemetry_observability_summary = {
        fn sanitize_telemetry_prompt_token(raw: &str) -> String {
            raw.trim()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
                .take(48)
                .collect()
        }
        let mut parts = Vec::new();
        if let Some(tbl) = telemetry_logs_q {
            if let Some(raw) = tbl.rows.first().map(|r| cell_str(r, 0)) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                    let st = sanitize_telemetry_prompt_token(
                        v.get("status")
                            .and_then(|x| x.as_str())
                            .unwrap_or("unknown"),
                    );
                    let cov = sanitize_telemetry_prompt_token(
                        v.get("coverage")
                            .and_then(|x| x.as_str())
                            .unwrap_or("unknown"),
                    );
                    let rows = v.get("row_count").and_then(|x| x.as_u64()).unwrap_or(0);
                    let errs = v.get("error_count").and_then(|x| x.as_u64()).unwrap_or(0);
                    parts.push(format!("logs_observer(status={st}, coverage={cov}, rows_30m={rows}, errors_30m={errs})"));
                }
            }
        }
        if let Some(tbl) = telemetry_schema_q {
            let s_parts: Vec<String> = tbl
                .rows
                .iter()
                .filter_map(|r| {
                    let lvl = sanitize_telemetry_prompt_token(&cell_str(r, 0));
                    let cnt = cell_i64(r, 1).unwrap_or(0);
                    if lvl.is_empty() || cnt <= 0 {
                        None
                    } else {
                        Some(format!("{lvl}={cnt}"))
                    }
                })
                .collect();
            if !s_parts.is_empty() {
                parts.push(format!("cached_schema_tables({})", s_parts.join(", ")));
            }
        }
        if let Some(tbl) = telemetry_denials_q {
            let d_parts: Vec<String> = tbl
                .rows
                .iter()
                .filter_map(|r| {
                    let disp = sanitize_telemetry_prompt_token(&cell_str(r, 0));
                    let cnt = cell_i64(r, 1).unwrap_or(0);
                    if disp.is_empty() || cnt <= 0 {
                        None
                    } else {
                        Some(format!("{disp}={cnt}"))
                    }
                })
                .collect();
            if !d_parts.is_empty() {
                parts.push(format!(
                    "suppressed_operator_denials({})",
                    d_parts.join(", ")
                ));
            }
        }
        if let Some(tbl) = telemetry_receipts_q {
            let r_parts: Vec<String> = tbl
                .rows
                .iter()
                .filter_map(|r| {
                    let out = sanitize_telemetry_prompt_token(&cell_str(r, 0));
                    let lvl = sanitize_telemetry_prompt_token(&cell_str(r, 1));
                    let cnt = cell_i64(r, 2).unwrap_or(0);
                    if out.is_empty() || cnt <= 0 {
                        None
                    } else {
                        Some(format!("{out}[{lvl}]={cnt}"))
                    }
                })
                .collect();
            if !r_parts.is_empty() {
                parts.push(format!("query_receipts_24h({})", r_parts.join(", ")));
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(" | "))
        }
    };
    let audit_actor_summary_24h: Vec<(String, i64)> = audit_actor_q
        .map(|tbl| {
            tbl.rows
                .iter()
                .filter_map(|row| {
                    let act = cell_str(row, 0);
                    let cnt = cell_i64(row, 1).unwrap_or(0);
                    if act.trim().is_empty() || cnt <= 0 {
                        None
                    } else {
                        Some((act, cnt))
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let mut matched_links: Vec<ChatLinkRow> = links_q
        .ok()
        .map(|r| {
            r.rows
                .iter()
                .map(|row| ChatLinkRow {
                    link_type: cell_str(row, 0),
                    from_id: cell_str(row, 1),
                    to_id: cell_str(row, 2),
                })
                .collect()
        })
        .unwrap_or_default();
    if matched_links.is_empty() {
        matched_links = snapshot.cached_sample_links.clone();
    }

    let matched_rules: Vec<String> = {
        let p_lc = prompt.to_ascii_lowercase();
        let mut ranked: Vec<(i32, &ChatRuleSummaryRow)> = observed_rules
            .iter()
            .map(|r| {
                let mut sc = 0;
                if p_lc.contains(&r.rule_id.to_ascii_lowercase()) {
                    sc += 20;
                }
                if !r.resource_type.is_empty()
                    && p_lc.contains(&r.resource_type.to_ascii_lowercase())
                {
                    sc += 8;
                }
                for kw in &keywords {
                    if r.rule_id.to_ascii_lowercase().contains(kw)
                        || r.resource_type.to_ascii_lowercase().contains(kw)
                    {
                        sc += 5;
                    }
                }
                (sc, r)
            })
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.rule_id.cmp(&b.1.rule_id)));
        ranked
            .into_iter()
            .take(8)
            .map(|(_, r)| r.rule_id.clone())
            .collect()
    };
    let step2_ms = u64::try_from(t2.elapsed().as_millis()).unwrap_or(1).max(1);

    // Stage 3: Post-process concurrently fetched audit & code-security rows
    let t3 = Instant::now();
    let recent_audits: Vec<ChatAuditRow> = recent_audit_q
        .ok()
        .map(|r| {
            r.rows
                .iter()
                .map(|row| ChatAuditRow {
                    seq: cell_i64(row, 0).unwrap_or(0),
                    actor: cell_str(row, 1),
                    action_kind: cell_str(row, 2),
                    mode: cell_str(row, 3),
                    correlation_id: cell_str(row, 4),
                    entry_hash: cell_str(row, 5),
                    created_at: cell_str(row, 6),
                    target_resource: cell_str(row, 7),
                    rule_id: cell_str(row, 8),
                    remediation_action: cell_str(row, 9),
                    severity: cell_str(row, 10),
                })
                .collect()
        })
        .unwrap_or_default();

    let latest_audit_hash_prefix = recent_audits
        .first()
        .map(|a| hash_prefix(&a.entry_hash))
        .unwrap_or_else(|| String::from("unhashed"));

    let code_security_findings =
        extract_code_security_findings_stage(db, prompt, &keywords, code_sec_art_q, code_sec_q)
            .await;

    // Stage 3c: Governance Document RAG retrieval (hybrid keyword + 384D pgvector ranking, HOLE-R2/R3)
    let rag_terms = extract_bilingual_rag_terms(prompt);
    let rag_documents = select_ranked_rag_documents(rag_raw_rows, &rag_terms, rag_prompt);
    let step3_ms = audit_query_ms
        .saturating_add(u64::try_from(t3.elapsed().as_millis()).unwrap_or(0))
        .max(1);

    let conn_label = connectivity_pct(connected_nodes, resources_total)
        .map(|p| format!("{p:.1}%"))
        .unwrap_or_else(|| "미측정".to_string());
    let step_labels = [
        if rg_prompt {
            format!(
                "실측 스냅샷 조회: Azure 리소스 그룹 {}건 · 온톨로지 리소스 {}건(Azure {}건 · 연결률 {}) · 인시던트 {}건",
                resource_groups_total,
                resources_total,
                azure_resources_total,
                conn_label,
                incidents_total
            )
        } else if inv_prompt {
            format!(
                "실측 인벤토리 집계: Azure 리소스 {}건({}개 유형 · {}개 리소스 그룹 · 연결률 {})",
                azure_resources_total,
                resource_type_counts.len(),
                resource_groups_total,
                conn_label
            )
        } else if state_prompt {
            format!(
                "실측 리소스 상태 점검: 전체 Azure {}건 중 실패 {}건 · 중지/할당해제 {}건 · 주요 워크로드 {}건",
                azure_resources_total,
                failed_resources_total,
                stopped_or_deallocated_total,
                key_workload_states.len()
            )
        } else if change_prompt {
            format!(
                "실측 변경·신선도 조회: 최근 24시간 갱신 리소스 {}건 · 리소스 변경 {}건 · 감사 {}건",
                resources_updated_24h, transitions_24h, audits_24h
            )
        } else {
            format!(
                "실측 스냅샷 조회: 온톨로지 리소스 {}건(Azure {}건 · 연결률 {}) 중 {}건 · 인시던트 {}건",
                resources_total,
                azure_resources_total,
                conn_label,
                matched_resources.len(),
                incidents_total
            )
        },
        format!(
            "온톨로지 계통 · 정책 대조: 관계 {}건(연관 {}건) · 규칙 {}개 · 정책 {}개",
            links_total,
            matched_links.len(),
            rules_total,
            policies_total
        ),
        format!(
            "감사 이력 요약: 운영 이력 {}건",
            audits_total
        ),
    ];

    let iql_quote_literal = |raw: &str| -> String {
        let escaped = raw.replace('\\', "\\\\").replace('\'', "\\'");
        format!("'{escaped}'")
    };
    let match_res_iql = if rg_prompt {
        "ontology_resource\n| where object_type == 'Resource' and properties.type == 'resource-group'\n| summarize resource_count = count() by name, location, state, scope_id\n| sort resource_count desc, name asc\n| limit 200"
            .to_string()
    } else if inv_prompt {
        "ontology_resource\n| where object_type == 'Resource'\n| summarize count = count() by properties.type\n| sort count desc"
            .to_string()
    } else if state_prompt {
        "ontology_resource\n| where object_type == 'Resource'\n| project name, type = properties.type, rg, location, state = properties.properties.state\n| where state matches '(stop|dealloc|fail|degrad|unavail|pause)' or type in ('postgresql-server','compute.vm','kubernetes-cluster','kubernetes-node-pool','compute.container-app','object-storage')"
            .to_string()
    } else if change_prompt {
        "ontology_resource\n| where object_type == 'Resource' and updated_at >= ago(24h)\n| summarize updated_count = count(), latest = max(updated_at) by rg, properties.type\n| sort updated_count desc"
            .to_string()
    } else if keywords.is_empty() {
        "ontology_resource\n| where object_type == 'Resource'\n| sort updated_at desc\n| limit 6"
            .to_string()
    } else {
        let conds: Vec<String> = keywords
            .iter()
            .take(4)
            .map(|kw| {
                let lit = iql_quote_literal(kw);
                format!("(name ~ {lit} or object_type ~ {lit} or id ~ {lit})")
            })
            .collect();
        format!(
            "ontology_resource\n| where {}\n| sort updated_at desc\n| limit 6",
            conds.join(" or ")
        )
    };
    let links_iql = if !matched_resources.is_empty() {
        let ids: Vec<String> = matched_resources
            .iter()
            .take(5)
            .map(|r| iql_quote_literal(&r.id))
            .collect();
        let in_list = ids.join(", ");
        format!(
            "ontology_link\n| where from_id in ({in_list}) or to_id in ({in_list})\n| sort created_at desc\n| limit 8"
        )
    } else {
        "ontology_link\n| sort created_at desc\n| limit 6".to_string()
    };

    let rbac_identity = if iam_prompt {
        query_rbac_identity_evidence(db).await
    } else {
        ChatRbacIdentityEvidence::default()
    };

    // Build honest, intent-scoped `executed_queries` ("참조한 내용") so only ledgers actually
    // relevant to the user's question appear — never dump unrelated incidents, audit logs, or
    // random ontology links onto IAM, HIL, cost, rule, or simple resource queries.
    let mut executed_queries: Vec<ChatExecutedQuery> = Vec::new();
    let has_measured_rule_ledger =
        rule_prompt && (!observed_rules.is_empty() || rule_findings_total > 0);
    let effective_verified_absence = !has_measured_rule_ledger
        && (form_verified_absence
            || (matched_resources.is_empty()
                && semantic_form.is_some_and(|f| {
                    f.absent_catalog_types.iter().any(|t| {
                        !fdai_domain_core::chat_focus_grounding::is_non_resource_concept_label(t)
                    }) && f.matched_catalog_types.is_empty()
                        && !f.needs_inference
                        && !f.needs_forecast
                })));
    let is_dedicated_ledger_query = iam_prompt
        || clean_meta_prompt
        || hil_prompt
        || cost_prompt
        || rule_prompt
        || audit_prompt
        || incident_prompt
        || code_sec_prompt
        || rag_prompt
        || effective_verified_absence
        || non_azure_cloud_prompt
        || explicit_rg_requested_missing;
    let include_resource_stage =
        (!cost_prompt && !non_azure_cloud_prompt && !iam_prompt && !clean_meta_prompt && !has_measured_rule_ledger)
            && (rg_prompt
                || inv_prompt
                || state_prompt
                || change_prompt
                || topology_prompt
                || sec_prompt
                || effective_verified_absence
                || explicit_rg_requested_missing
                || !is_dedicated_ledger_query)
            || non_azure_cloud_prompt;

    if iam_prompt {
        executed_queries.push(ChatExecutedQuery {
            stage: "rbac_identity".to_string(),
            title: "구독 RBAC · 사용자 주체 원장 조회".to_string(),
            iql: None,
            sql: "SELECT principalType, principalId, roleDefinitionId, scope FROM ontology_resource WHERE properties->>'type' = 'authorization.role-assignment'".to_string(),
            row_count: usize::try_from(rbac_identity.total_role_assignments).unwrap_or(0),
            duration_ms: step3_ms,
            summary: format!(
                "역할 할당 {}건 중 User {}명({}건) · ServicePrincipal {}개({}건) · 관리 ID {}개 실측",
                rbac_identity.total_role_assignments,
                rbac_identity.user_distinct_count,
                rbac_identity.user_assignment_count,
                rbac_identity.service_principal_distinct_count,
                rbac_identity.service_principal_assignment_count,
                rbac_identity.managed_identity_resources_total
            ),
        });
    }
    if hil_prompt {
        executed_queries.push(ChatExecutedQuery {
            stage: "hil_queue".to_string(),
            title: "승인 대기열(HIL) 원장 조회".to_string(),
            iql: None,
            sql: crate::repos::overview::HIL_PARK_PENDING_COUNT_SQL.to_string(),
            row_count: usize::try_from(hil_pending_total).unwrap_or(0),
            duration_ms: step1_ms,
            summary: format!("승인 대기열(HIL) 실측 {hil_pending_total}건 조회"),
        });
    }
    if cost_prompt {
        executed_queries.push(ChatExecutedQuery {
            stage: "cost_telemetry".to_string(),
            title: "비용 · 실시간 지표 수집 상태 진단".to_string(),
            iql: None,
            sql: "SELECT count(*) FROM ontology_resource WHERE properties->>'type' = 'focus-cost-export'".to_string(),
            row_count: usize::try_from(focus_cost_export_count).unwrap_or(0),
            duration_ms: step1_ms,
            summary: if focus_cost_export_count > 0 {
                format!("FOCUS 비용 수집기 {focus_cost_export_count}건 실측")
            } else {
                String::from("FOCUS 비용 수집기 0건 (미측정 경계 확인 · 0원 추정 금지)")
            },
        });
    }
    if rule_prompt {
        executed_queries.push(ChatExecutedQuery {
            stage: "governance_rules".to_string(),
            title: "활성 거버넌스 규칙 · 정책 원장 조회".to_string(),
            iql: None,
            sql: "SELECT id, properties->>'resource_type', properties->>'severity' FROM ontology_resource WHERE object_type = 'Rule'".to_string(),
            row_count: observed_rules.len(),
            duration_ms: step2_ms,
            summary: format!(
                "활성 규칙 {rules_total}개 · 정책 {policies_total}개 · 실측 위반 {} · 보안·운영 표준 항목 {framework_controls_total}개 실측",
                if unmeasured.iter().any(|(_, en)| *en == "rule violations") {
                    String::from("미측정")
                } else {
                    format!("{rule_findings_total}건({}개 규칙)", rule_finding_counts.len())
                }
            ),
        });
    }
    if include_resource_stage {
        executed_queries.push(if effective_verified_absence || non_azure_cloud_prompt || explicit_rg_requested_missing {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 리소스 · 실측 부재 검증".to_string(),
                iql: Some(match_res_iql),
                sql: match_res_sql.clone(),
                row_count: 0,
                duration_ms: step1_ms,
                summary: format!(
                    "전체 {resources_total}건(Azure {azure_resources_total}건) 스냅샷 대조 결과 직접 일치 0건 (실측 부재 확인)"
                ),
            }
        } else if rg_prompt {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 리소스 그룹 전체 조회".to_string(),
                iql: Some(match_res_iql),
                sql: rg_inventory_sql.to_string(),
                row_count: observed_resource_groups.len(),
                duration_ms: step1_ms,
                summary: format!(
                    "실측 Azure 리소스 그룹 {resource_groups_total}건 조회 (전체 관측 리소스 {azure_resources_total}건 · 연결률 {conn_label})"
                ),
            }
        } else if inv_prompt {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 리소스 유형별 전체 집계".to_string(),
                iql: Some(match_res_iql),
                sql: type_loc_sql.to_string(),
                row_count: resource_type_counts.len(),
                duration_ms: step1_ms,
                summary: format!(
                    "전체 Azure 리소스 {azure_resources_total}건 · {}개 유형 · {}개 리전 집계 완료",
                    resource_type_counts.len(),
                    location_counts.len()
                ),
            }
        } else if state_prompt {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 리소스 운영·전원·실패 상태 전수 조회".to_string(),
                iql: Some(match_res_iql),
                sql: state_and_workloads_sql.to_string(),
                row_count: state_anomalies.len() + key_workload_states.len(),
                duration_ms: step1_ms,
                summary: format!(
                    "실패 {failed_resources_total}건 · 중지/할당해제 {stopped_or_deallocated_total}건 · 주요 워크로드 {}건 상태 확인",
                    key_workload_states.len()
                ),
            }
        } else if change_prompt {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 최근 24시간 변경 · 스냅샷 신선도 조회".to_string(),
                iql: Some(match_res_iql),
                sql: recent_changes_sql.to_string(),
                row_count: recent_changes.len(),
                duration_ms: step1_ms,
                summary: format!(
                    "최근 24시간 갱신 리소스 {resources_updated_24h}건 ({}개 그룹/유형 버킷) · 리소스 변경 {transitions_24h}건",
                    recent_changes.len()
                ),
            }
        } else {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 리소스 · 스냅샷 검색".to_string(),
                iql: Some(match_res_iql),
                sql: match_res_sql.clone(),
                row_count: matched_resources.len(),
                duration_ms: step1_ms,
                summary: format!(
                    "전체 {resources_total}건(Azure {azure_resources_total}건 · 연결률 {conn_label}) 중 {}건 매칭",
                    matched_resources.len()
                ),
            }
        });
    }
    if want_links
        && (topology_prompt || !is_dedicated_ledger_query || !matched_links.is_empty())
        && !matched_links.is_empty()
    {
        executed_queries.push(ChatExecutedQuery {
            stage: "ontology_links".to_string(),
            title: "온톨로지 관계 · 계통 탐색".to_string(),
            iql: Some(links_iql),
            sql: links_sql.clone(),
            row_count: matched_links.len(),
            duration_ms: step2_ms,
            summary: format!(
                "전체 관계 {links_total}건 중 연관 {}건 탐색",
                matched_links.len()
            ),
        });
    }
    if incident_prompt
        || (!is_dedicated_ledger_query
            && !rg_prompt
            && !inv_prompt
            && !state_prompt
            && !change_prompt
            && !sec_prompt)
    {
        executed_queries.push(ChatExecutedQuery {
            stage: "incidents".to_string(),
            title: "인시던트 운영 원장 조회".to_string(),
            iql: None,
            sql: inc_sql.to_string(),
            row_count: incidents.len(),
            duration_ms: step1_ms,
            summary: format!("인시던트 {}건 조회", incidents.len()),
        });
    }
    if audit_prompt
        || (change_prompt && !rule_prompt && !hil_prompt && !cost_prompt && !iam_prompt)
        || (!is_dedicated_ledger_query && !rg_prompt && !inv_prompt && !state_prompt && !sec_prompt)
    {
        executed_queries.push(ChatExecutedQuery {
            stage: "audit_log".to_string(),
            title: "운영 이력 조회".to_string(),
            iql: None,
            sql: recent_audit_sql.to_string(),
            row_count: recent_audits.len(),
            duration_ms: step3_ms,
            summary: format!(
                "운영 이력 총 {audits_total}건 · 최근 {}건 조회",
                recent_audits.len()
            ),
        });
    }
    if code_sec_prompt && !code_security_findings.is_empty() {
        executed_queries.push(ChatExecutedQuery {
            stage: "code_security".to_string(),
            title: "코드 보안 · CVE 스캔 원장 조회".to_string(),
            iql: None,
            sql: code_sec_sql.to_string(),
            row_count: code_security_findings.len(),
            duration_ms: step3_ms,
            summary: format!(
                "실측 코드 보안 스캔 결과 {}건 매칭",
                code_security_findings.len()
            ),
        });
    }
    if rag_prompt
        || (!is_dedicated_ledger_query
            && !state_prompt
            && !rg_prompt
            && !inv_prompt
            && !form_verified_absence
            && rag_documents.iter().any(|d| d.score >= 12))
    {
        executed_queries.push(ChatExecutedQuery {
            stage: "governance_rag".to_string(),
            title: "거버넌스 문서 · RAG 청크 검색".to_string(),
            iql: None,
            sql: rag_unified_sql.to_string(),
            row_count: rag_documents.len(),
            duration_ms: step3_ms,
            summary: format!(
                "업로드 문서 {document_versions_total}건 · RAG 청크 {knowledge_chunks_total}건 · 카탈로그 문서 {catalog_documents_total}건 중 {}건 매칭",
                rag_documents.len()
            ),
        });
    }

    let failed_resource_reads: Vec<&str> =
        unmeasured.iter().map(|(ko, _)| *ko).filter(|ko| ko.contains("리소스")).collect();
    if !failed_resource_reads.is_empty() {
        for query in executed_queries.iter_mut().filter(|q| q.stage == "ontology_resources") {
            query.summary.push_str(&format!(" · 미측정: {}", failed_resource_reads.join(", ")));
        }
    }

    Some(ChatDbEvidence {
        keywords,
        keyword_matched,
        step_labels,
        step_durations_ms: [step1_ms, step2_ms, step3_ms],
        resources_total,
        azure_resources_total,
        resource_groups_total,
        connected_nodes,
        azure_connected_nodes,
        isolated_by_type,
        broken_links,
        links_total,
        distinct_link_types,
        distinct_object_types,
        rules_total,
        policies_total,
        audits_total,
        incidents_total,
        incidents_open_total,
        census,
        hil_pending_total,
        deliveries_total,
        llm_invocations_total,
        focus_cost_export_count,
        matched_resources,
        observed_resource_groups,
        resource_type_counts,
        location_counts,
        state_anomalies,
        key_workload_states,
        failed_resources_total,
        stopped_or_deallocated_total,
        resources_updated_24h,
        audits_24h,
        transitions_24h,
        latest_snapshot_at,
        latest_snapshot_source,
        oldest_resource_updated_at,
        newest_resource_updated_at,
        recent_changes,
        recent_transitions,
        scoped_rg_name,
        scoped_rg_type_counts,
        scoped_rg_resources,
        knowledge_chunks_total,
        document_versions_total,
        catalog_documents_total,
        framework_controls_total,
        rag_documents,
        observed_rules,
        rule_findings_total,
        rule_finding_counts,
        security_posture,
        matched_links,
        matched_rules,
        incidents,
        recent_audits,
        audit_actor_summary_24h,
        code_security_findings,
        rbac_identity,
        latest_audit_seq,
        latest_audit_hash_prefix,
        latest_audit_at,
        telemetry_observability_summary,
        executed_queries,
        unmeasured,
    })
}
