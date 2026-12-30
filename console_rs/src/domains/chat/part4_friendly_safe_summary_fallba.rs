// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part4_friendly_safe_summary_fallba` split from `chat`.

#[allow(unused_imports)]
use super::*;

pub(super) fn build_friendly_safe_summary_fallback(
    req: &ParsedStreamRequest,
    ev: &ChatDbEvidence,
    focus_ledger: Option<&crate::repos::chat_focus_resolver::FocusLedgerEvidence>,
    epistemic_mode: EpistemicMode,
    absence_receipt: Option<&AbsenceProofReceipt>,
    snapshot_kst: &str,
    violations: &[String],
) -> String {
    let english = is_ascii_english_prompt(&req.prompt);
    let prompt_lc = req.prompt.to_ascii_lowercase();
    let is_code_sec = is_code_security_prompt(&req.prompt)
        || focus_ledger.is_some_and(|fl| fl.classification.domain_kind == "code_finding");
    let is_hil = req.prompt.contains("승인")
        || req.prompt.contains("결재")
        || prompt_lc.contains("hil")
        || prompt_lc.contains("approval")
        || prompt_lc.contains("hil-")
        || focus_ledger.is_some_and(|fl| fl.classification.domain_kind == "hil_approval");
    let is_cost = req.prompt.contains("비용")
        || req.prompt.contains("과금")
        || req.prompt.contains("예산")
        || prompt_lc.contains("cost")
        || prompt_lc.contains("finops")
        || prompt_lc.contains("billing")
        || prompt_lc.contains("spend");
    let is_live_telemetry = prompt_lc.contains("latency")
        || prompt_lc.contains("p99")
        || prompt_lc.contains("p95")
        || prompt_lc.contains("throughput")
        || prompt_lc.contains("cpu")
        || prompt_lc.contains("memory")
        || req.prompt.contains("실시간")
        || req.prompt.contains("지연 시간")
        || req.prompt.contains("메모리 사용량");
    let is_incident = req.prompt.contains("인시던트")
        || req.prompt.contains("장애")
        || prompt_lc.contains("incident")
        || prompt_lc.contains("inc-")
        || focus_ledger.is_some_and(|fl| fl.classification.domain_kind == "incident");
    let is_rule = req.prompt.contains("규칙")
        || req.prompt.contains("정책")
        || prompt_lc.contains("rule")
        || prompt_lc.contains("opa")
        || prompt_lc.contains("rego")
        || focus_ledger.is_some_and(|fl| fl.classification.domain_kind == "policy_evaluation");

    let mut rows: Vec<(String, String)> = vec![(
        if english {
            String::from("Snapshot time (KST)")
        } else {
            String::from("스냅샷 시각 (KST)")
        },
        snapshot_kst.to_string(),
    )];
    if !ev.unmeasured.is_empty() {
        let names = |english: bool| {
            let pick = |(ko, en): &(&'static str, &'static str)| if english { *en } else { *ko };
            ev.unmeasured.iter().map(pick).collect::<Vec<_>>().join(", ")
        };
        rows.push(if english {
            (String::from("Could not be read"), format!("{} (not zero)", names(true)))
        } else {
            (String::from("읽지 못한 항목"), format!("{} (0건이 아니라 미측정)", names(false)))
        });
    }
    let followups: [String; 2];

    if is_code_sec && !ev.code_security_findings.is_empty() {
        rows.push((
            if english {
                String::from("Matched code security findings")
            } else {
                String::from("실측 코드 보안 매칭 항목")
            },
            if english {
                format!(
                    "{} findings (scan & SARIF ledger)",
                    ev.code_security_findings.len()
                )
            } else {
                format!(
                    "{}건 (실측 스캔 · SARIF 원장)",
                    ev.code_security_findings.len()
                )
            },
        ));
        for (idx, f) in ev.code_security_findings.iter().take(4).enumerate() {
            let adv_label = if !f.advisory_ids.is_empty() {
                f.advisory_ids.join(", ")
            } else if !f.rule_id.is_empty() {
                f.rule_id.clone()
            } else {
                String::from("code-security")
            };
            let id_label = if !f.issue_id.is_empty() {
                format!("`{}`", f.issue_id)
            } else {
                format!("#{}", idx + 1)
            };
            let loc = match f.line {
                Some(ln) if !f.file_path.is_empty() => format!("`{}:{ln}`", f.file_path),
                _ if !f.file_path.is_empty() => format!("`{}`", f.file_path),
                _ => {
                    if english {
                        String::from("unspecified path")
                    } else {
                        String::from("경로 미기재")
                    }
                }
            };
            let pkg = if !f.package_name.is_empty() {
                if !f.package_version.is_empty() {
                    format!("`{}=={}`", f.package_name, f.package_version)
                } else {
                    format!("`{}`", f.package_name)
                }
            } else if english {
                String::from("check required")
            } else {
                String::from("확인 필요")
            };
            let fix = if !f.fixed_version.is_empty() {
                if english {
                    format!(" · fixed `{}`", f.fixed_version)
                } else {
                    format!(" · 패치 권장 사항 `{}`", f.fixed_version)
                }
            } else {
                String::new()
            };
            let sev = if !f.priority.is_empty() {
                format!("{} ({})", f.severity, f.priority)
            } else if !f.severity.is_empty() {
                f.severity.clone()
            } else if english {
                String::from("unclassified")
            } else {
                String::from("미분류")
            };
            let rem_note = if !f.remediation.is_empty() {
                let short_rem: String = f.remediation.chars().take(280).collect();
                if english {
                    format!(" · action: {short_rem}")
                } else {
                    format!(" · 조치: {short_rem}")
                }
            } else {
                String::new()
            };
            rows.push((
                if english {
                    format!("Code security {id_label}")
                } else {
                    format!("코드 보안 {id_label}")
                },
                if english {
                    format!(
                        "**{adv_label}** · severity {sev} · repo `{}` · location {loc} · package {pkg}{fix}{rem_note}",
                        f.repo
                    )
                } else {
                    format!(
                        "**{adv_label}** · 심각도 {sev} · 저장소 `{}` · 위치 {loc} · 패키지 {pkg}{fix}{rem_note}",
                        f.repo
                    )
                },
            ));
        }
        let first_ref = ev
            .code_security_findings
            .first()
            .and_then(|f| {
                f.advisory_ids
                    .first()
                    .filter(|s| !s.is_empty())
                    .or(if !f.issue_id.is_empty() {
                        Some(&f.issue_id)
                    } else {
                        None
                    })
            })
            .cloned()
            .unwrap_or_else(|| {
                if english {
                    String::from("this finding")
                } else {
                    String::from("해당 취약점")
                }
            });
        followups = if english {
            [
                format!("Summarize the patch version and affected files for {first_ref}"),
                String::from(
                    "List the top 5 highest-priority code security findings in this repository",
                ),
            ]
        } else {
            [
                format!("{first_ref} 항목의 패치 버전과 영향 파일만 표로 정리해 줘"),
                String::from("현재 저장소에서 우선순위가 높은 코드 보안 항목 상위 5건만 요약해 줘"),
            ]
        };
    } else if is_hil {
        rows.push((
            if english {
                String::from("Execution boundary")
            } else {
                String::from("실행 권한 경계")
            },
            if english {
                String::from("Read-only in AI Chat · mutations require explicit approval & 7 safeguards in Approval Queue (/operations/hil-queue)")
            } else {
                String::from("AI 채팅은 조회 전용 · 변경 실행은 승인 대기함(/operations/hil-queue)에서 7대 안전장치 검증 후 승인 필요")
            },
        ));
        rows.push((
            if english {
                String::from("Related incidents & audit records")
            } else {
                String::from("연관 인시던트 · 운영 이력")
            },
            if english {
                format!(
                    "{} open of {} recorded incidents · {} audit entries",
                    ev.incidents_open_total, ev.incidents_total, ev.audits_total
                )
            } else {
                format!(
                    "미해결 인시던트 {}건 (기록 {}건) · 운영 이력 {}건",
                    ev.incidents_open_total, ev.incidents_total, ev.audits_total
                )
            },
        ));
        if let Some(fl) = focus_ledger {
            if !fl.classification.extracted_identifier.is_empty() {
                rows.push((
                    if english {
                        String::from("Focused approval item")
                    } else {
                        String::from("조회 대상 승인 항목")
                    },
                    format!("`{}`", fl.classification.extracted_identifier),
                ));
            }
        }
        followups = if english {
            [
                String::from("Summarize pending items in the Approval Queue and their risk levels"),
                String::from(
                    "Explain the 7 safeguards required before executing a change approval",
                ),
            ]
        } else {
            [
                String::from("승인 대기함에 현재 보류 중인 항목과 위험 등급을 요약해 줘"),
                String::from("변경 승인 전 확인해야 하는 7대 안전장치 점검 항목을 알려 줘"),
            ]
        };
    } else if is_cost {
        rows.push((
            if english {
                String::from("FinOps FOCUS cost exports")
            } else {
                String::from("비용 원장 (FOCUS Export)")
            },
            if ev.focus_cost_export_count > 0 {
                if english {
                    format!("{} measured FOCUS cost exports", ev.focus_cost_export_count)
                } else {
                    format!("{}건 실측 수집됨", ev.focus_cost_export_count)
                }
            } else if english {
                String::from(
                    "Unmeasured (0 FOCUS cost exports ingested · cost figures are not estimated)",
                )
            } else {
                String::from("미수집 (FOCUS 비용 내보내기 0건 · 미측정 금액은 추정하지 않음)")
            },
        ));
        rows.push((
            if english {
                String::from("Observed resource baseline")
            } else {
                String::from("관측 리소스 기준선")
            },
            if english {
                format!(
                    "{} resources across {} resource groups",
                    ev.resources_total, ev.resource_groups_total
                )
            } else {
                format!(
                    "전체 리소스 {}건 · 리소스 그룹 {}개",
                    ev.resources_total, ev.resource_groups_total
                )
            },
        ));
        followups = if english {
            [
                String::from("Show the largest resource groups by resource count for cost review"),
                String::from("Explain how to connect Azure FOCUS cost exports to FDAI"),
            ]
        } else {
            [
                String::from("리소스 수가 가장 많은 상위 리소스 그룹과 리소스 구성을 보여 줘"),
                String::from("Azure FOCUS 비용 내보내기(Cost Export) 연동 확인 방법을 알려 줘"),
            ]
        };
    } else if is_live_telemetry {
        rows.push((
            if english {
                String::from("Live runtime telemetry")
            } else {
                String::from("실시간 런타임 텔레메트리")
            },
            if english {
                String::from("Unmeasured (real-time CPU, memory, and HTTP latency metrics are not ingested in this ontology snapshot · never fabricated as 0)")
            } else {
                String::from("미측정 (실시간 CPU · 메모리 · HTTP 지연 지표는 현재 온톨로지 스냅샷에 수집되지 않음 · 0으로 추정하지 않음)")
            },
        ));
        rows.push((
            if english {
                String::from("Observed resource baseline")
            } else {
                String::from("관측 리소스 기준선")
            },
            if english {
                format!(
                    "{} Azure resources across {} resource groups ({} failed/degraded)",
                    ev.azure_resources_total, ev.resource_groups_total, ev.failed_resources_total
                )
            } else {
                format!(
                    "Azure 리소스 {}건 · 리소스 그룹 {}개 (실패 · 저하 {}건)",
                    ev.azure_resources_total, ev.resource_groups_total, ev.failed_resources_total
                )
            },
        ));
        followups = if english {
            [
                String::from("List currently failed or degraded Azure resources"),
                String::from("Show observation freshness and latest snapshot timestamp"),
            ]
        } else {
            [
                String::from("현재 실패 또는 저하 상태인 Azure 리소스 목록을 보여 줘"),
                String::from("최신 관측 스냅샷 시각과 신선도 현황을 알려 줘"),
            ]
        };
    } else if is_incident && !ev.incidents.is_empty() {
        rows.push((
            if english {
                String::from("Measured incidents")
            } else {
                String::from("실측 인시던트 현황")
            },
            if english {
                format!(
                    "{} open of {} recorded (showing {})",
                    ev.incidents_open_total,
                    ev.incidents_total.max(ev.incidents.len() as i64),
                    ev.incidents.len().min(4)
                )
            } else {
                format!(
                    "미해결 {}건 / 기록 {}건 (표시 {}건)",
                    ev.incidents_open_total,
                    ev.incidents_total.max(ev.incidents.len() as i64),
                    ev.incidents.len().min(4)
                )
            },
        ));
        for inc in ev.incidents.iter().take(4) {
            let target = if inc.target_resource.is_empty() {
                if english {
                    String::from("unspecified target")
                } else {
                    String::from("대상 미기재")
                }
            } else {
                let leaf = inc
                    .target_resource
                    .rsplit('/')
                    .next()
                    .unwrap_or(&inc.target_resource);
                format!("`{leaf}`")
            };
            rows.push((
                if english {
                    format!("Incident `{}`", inc.incident_number)
                } else {
                    format!("인시던트 `{}`", inc.incident_number)
                },
                if english {
                    format!(
                        "target {target} · severity {} · state {} · vertical {}",
                        inc.severity, inc.state, inc.vertical
                    )
                } else {
                    format!(
                        "대상 {target} · 심각도 {} · 상태 {} · 도메인 {}",
                        human_severity_ko(&inc.severity),
                        human_state_ko(&inc.state),
                        human_vertical_ko(&inc.vertical)
                    )
                },
            ));
        }
        let first_inc = ev
            .incidents
            .first()
            .map(|i| i.incident_number.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if english {
                    String::from("the latest incident")
                } else {
                    String::from("최신 인시던트")
                }
            });
        followups = if english {
            [
                format!("Summarize linked resources and recent audit history for {first_inc}"),
                String::from("Prioritize currently open high-severity incidents"),
            ]
        } else {
            [
                format!("{first_inc}의 연관 리소스와 최근 감사 이력을 요약해 줘"),
                String::from("현재 진행 중인 고심각도 인시던트 대응 우선순위를 정리해 줘"),
            ]
        };
    } else if is_rule && !ev.observed_rules.is_empty() {
        rows.push((
            if english {
                String::from("Active governance rules & policies")
            } else {
                String::from("활성 운영 규칙 · 정책")
            },
            if english {
                format!(
                    "{} rules · {} policies",
                    ev.rules_total.max(ev.observed_rules.len() as i64),
                    ev.policies_total
                )
            } else {
                format!(
                    "규칙 {}개 · 정책 {}개",
                    ev.rules_total.max(ev.observed_rules.len() as i64),
                    ev.policies_total
                )
            },
        ));
        if ev.rule_findings_total > 0 && !ev.rule_finding_counts.is_empty() {
            rows.push((
                if english {
                    String::from("Measured rule violations (ontology_finding)")
                } else {
                    String::from("실측 규칙 위반 현황 (ontology_finding)")
                },
                if english {
                    format!(
                        "{} findings across {} rules",
                        ev.rule_findings_total,
                        ev.rule_finding_counts.len()
                    )
                } else {
                    format!(
                        "총 {}건 ({}개 규칙)",
                        ev.rule_findings_total,
                        ev.rule_finding_counts.len()
                    )
                },
            ));
            for (rid, sev, cnt) in ev.rule_finding_counts.iter().take(4) {
                rows.push((
                    if english {
                        format!("Top violated rule `{rid}`")
                    } else {
                        format!("주요 위반 규칙 `{rid}`")
                    },
                    if english {
                        format!("{cnt} findings · severity {sev}")
                    } else {
                        format!("위반 {cnt}건 · 심각도 {}", human_severity_ko(sev))
                    },
                ));
            }
        }
        for rule in ev.observed_rules.iter().take(4) {
            let desc = if english || rule.title_ko.is_empty() {
                if english {
                    String::from("Operational governance rule")
                } else {
                    String::from("운영 정책 규칙")
                }
            } else {
                rule.title_ko.clone()
            };
            rows.push((
                if english {
                    format!("Rule `{}`", rule.rule_id)
                } else {
                    format!("규칙 `{}`", rule.rule_id)
                },
                if english {
                    format!(
                        "target `{}` · severity {} · {desc}",
                        rule.resource_type, rule.severity
                    )
                } else {
                    format!(
                        "대상 `{}` · 심각도 {} · {desc}",
                        rule.resource_type,
                        human_severity_ko(&rule.severity)
                    )
                },
            ));
        }
        let first_rule = ev
            .observed_rules
            .first()
            .map(|r| r.rule_id.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if english {
                    String::from("the top rule")
                } else {
                    String::from("주요 운영 규칙")
                }
            });
        followups = if english {
            [
                format!("Show resources evaluated by rule {first_rule}"),
                String::from("List rules with recent policy evaluation violations"),
            ]
        } else {
            [
                format!("{first_rule} 규칙이 적용되는 대상 리소스 현황을 보여 줘"),
                String::from("최근 정책 평가에서 위반이 발생한 규칙과 건수만 정리해 줘"),
            ]
        };
    } else {
        rows.push((
            if english {
                String::from("Observed Azure resources")
            } else {
                String::from("관측 Azure 리소스")
            },
            if english {
                format!(
                    "{} ({} types)",
                    azure_or_all_resources(ev),
                    ev.resource_type_counts.len()
                )
            } else {
                format!(
                    "{}건 ({}개 유형)",
                    azure_or_all_resources(ev),
                    ev.resource_type_counts.len()
                )
            },
        ));
        let failed_preview: Vec<String> = ev
            .state_anomalies
            .iter()
            .filter(|r| {
                let s = r.state.to_ascii_lowercase();
                s.contains("fail") || s.contains("degrad") || s.contains("error")
            })
            .take(6)
            .map(|r| {
                if r.resource_group.is_empty() {
                    format!("`{}`", r.name)
                } else {
                    format!("`{}` (`{}`)", r.name, r.resource_group)
                }
            })
            .collect();
        rows.push((
            if english {
                String::from("Failed / needs attention")
            } else {
                String::from("실패 · 점검 필요 리소스")
            },
            if failed_preview.is_empty() {
                if english {
                    format!("{}", ev.failed_resources_total)
                } else {
                    format!("{}건", ev.failed_resources_total)
                }
            } else if english {
                format!(
                    "{} ({})",
                    ev.failed_resources_total,
                    failed_preview.join(", ")
                )
            } else {
                format!(
                    "{}건 ({})",
                    ev.failed_resources_total,
                    failed_preview.join(", ")
                )
            },
        ));
        if !ev.scoped_rg_name.is_empty() {
            let rg_types: Vec<String> = ev
                .scoped_rg_type_counts
                .iter()
                .take(5)
                .map(|(t, c)| format!("`{t}` {c}"))
                .collect();
            let rg_child_total: i64 = ev.scoped_rg_type_counts.iter().map(|(_, c)| *c).sum();
            rows.push((
                if english {
                    String::from("Scoped resource group")
                } else {
                    String::from("조회 대상 리소스 그룹")
                },
                if rg_types.is_empty() {
                    format!("`{}` ({rg_child_total})", ev.scoped_rg_name)
                } else {
                    format!(
                        "`{}` ({rg_child_total} · {})",
                        ev.scoped_rg_name,
                        rg_types.join(", ")
                    )
                },
            ));
        }
        rows.push((
            if english {
                String::from("Directly matched resources")
            } else {
                String::from("직접 일치 리소스")
            },
            if english {
                format!("{}", ev.matched_resources.len())
            } else {
                format!("{}건", ev.matched_resources.len())
            },
        ));
        rows.push((
            if english {
                String::from("Observed resource groups")
            } else {
                String::from("관측 리소스 그룹")
            },
            if english {
                format!("{}", ev.resource_groups_total)
            } else {
                format!("{}개", ev.resource_groups_total)
            },
        ));
        rows.push((
            if english {
                String::from("Related incidents & audit history")
            } else {
                String::from("연관 인시던트 · 운영 이력")
            },
            if english {
                format!(
                    "{} open of {} recorded incidents · {} audit entries",
                    ev.incidents_open_total, ev.incidents_total, ev.audits_total
                )
            } else {
                format!(
                    "미해결 인시던트 {}건 (기록 {}건) · 운영 이력 {}건",
                    ev.incidents_open_total, ev.incidents_total, ev.audits_total
                )
            },
        ));
        followups = if english {
            [
                String::from("List currently failed or degraded resources only"),
                String::from(
                    "Summarize key resource changes and audit events in the last 24 hours",
                ),
            ]
        } else {
            [
                String::from("현재 실패 상태이거나 점검이 필요한 리소스 목록만 보여 줘"),
                String::from("최근 24시간 내 변경된 주요 리소스와 운영 이력을 요약해 줘"),
            ]
        };
    }

    let mut out = if english {
        format!(
            "### Confirmed operational data summary ({})\n\n",
            epistemic_mode_label_en(epistemic_mode)
        )
    } else {
        format!("### 확인된 실측 요약 ({})\n\n", epistemic_mode.label_ko())
    };
    if let Some(abs) = absence_receipt {
        let req_str = if abs.requested_concepts.is_empty() {
            if english {
                String::from("the requested target")
            } else {
                String::from("요청 대상")
            }
        } else {
            abs.requested_concepts
                .iter()
                .map(|c| format!("`{c}`"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        if english {
            out.push_str(&format!(
                "Across **{}** observed resources in the operational ledger as of **{}**, no matching records were found for {req_str}.\n\n",
                abs.scanned_total_resources, abs.snapshot_kst
            ));
        } else {
            out.push_str(&format!(
                "**{}** 기준 로컬 운영 원장의 전체 리소스 **{}건**을 조회한 결과, {req_str}에 해당하는 항목은 현재 관측되지 않았습니다.\n\n",
                abs.snapshot_kst, abs.scanned_total_resources
            ));
        }
    }
    if english {
        out.push_str("| Item | Confirmed value |\n| --- | --- |\n");
    } else {
        out.push_str("| 항목 | 실측 확인 값 |\n| --- | --- |\n");
    }
    for (k, v) in &rows {
        out.push_str(&format!("| {k} | {v} |\n"));
    }
    out.push('\n');

    let reason_note = if violations.is_empty() {
        if english {
            format!(
                "> Note: This shows only values read directly from the operating ledger as of **{snapshot_kst}**."
            )
        } else {
            format!(
                "> 안내: **{snapshot_kst}** 기준 운영 원장에서 직접 확인한 값만 표시했습니다."
            )
        }
    } else {
        let humanized: Vec<String> = violations
            .iter()
            .take(3)
            .map(|v| humanize_grounding_violation(v, english))
            .collect();
        if english {
            format!(
                "> Note: Accuracy verification detected {} in the draft response, so only confirmed ledger data as of **{snapshot_kst}** is shown.",
                humanized.join(", ")
            )
        } else {
            format!(
                "> 안내: 답변 정확도 확인 과정에서 {} 항목이 감지되어 **{snapshot_kst}** 기준 실제 확인된 데이터만 안전하게 정리해 드립니다.",
                humanized.join(", ")
            )
        }
    };
    out.push_str(&reason_note);
    if english {
        out.push_str("\n\n**Follow-up questions**\n");
    } else {
        out.push_str("\n\n**바로 다시 물어보기**\n");
    }
    for q in &followups {
        out.push_str(&format!("- {q}\n"));
    }
    out
}

pub(super) fn attach_humanized_fallback_note(
    base_fallback: &str,
    violations: &[String],
    snapshot_kst: &str,
) -> String {
    if violations.is_empty() {
        return base_fallback.to_string();
    }
    let english = base_fallback.contains("### Confirmed operational data summary")
        || base_fallback.contains("> Note:");
    let humanized: Vec<String> = violations
        .iter()
        .take(3)
        .map(|v| humanize_grounding_violation(v, english))
        .collect();
    let replacement = if english {
        format!(
            "> Note: Accuracy verification detected {} in the draft response, so only confirmed ledger data as of **{snapshot_kst}** is shown.",
            humanized.join(", ")
        )
    } else {
        format!(
            "> 안내: 답변 정확도 확인 과정에서 {} 항목이 감지되어 **{snapshot_kst}** 기준 실제 확인된 데이터만 안전하게 정리해 드립니다.",
            humanized.join(", ")
        )
    };
    let prefix = if english { "> Note:" } else { "> 안내:" };
    let mut replaced = false;
    let lines: Vec<String> = base_fallback
        .lines()
        .map(|line| {
            if !replaced && line.starts_with(prefix) {
                replaced = true;
                replacement.clone()
            } else {
                line.to_string()
            }
        })
        .collect();
    if replaced {
        lines.join("\n")
    } else {
        format!("{base_fallback}\n\n{replacement}")
    }
}

pub(super) fn record_safe_summary_fallback_metrics(violations: &[String]) {
    ANSWER_VERIFICATION_METRICS
        .safe_summary_fallback
        .fetch_add(1, Ordering::Relaxed);
    let hard_only: Vec<&String> = violations
        .iter()
        .filter(|v| !is_soft_disclosure_violation(v))
        .collect();
    if hard_only
        .iter()
        .any(|v| v.starts_with("hallucinated_identifier:"))
    {
        ANSWER_VERIFICATION_METRICS
            .hard_hallucination_blocked
            .fetch_add(1, Ordering::Relaxed);
    }
    if hard_only
        .iter()
        .any(|v| v.contains("mismatch") || v.contains("numeric") || v.contains("count"))
    {
        ANSWER_VERIFICATION_METRICS
            .numeric_mismatch_blocked
            .fetch_add(1, Ordering::Relaxed);
    }
}

pub(super) async fn run_console_secondary_grounding_guard(
    upstream: &crate::upstream::UpstreamClient,
    upstream_payload: Option<&Value>,
    auth: &SafeAuthHeaders,
    vin: &VClaimInput,
    fc_md: &str,
    upstream_res: &mut UpstreamStreamResult,
    live_tx: Option<&tokio::sync::mpsc::Sender<Event>>,
) {
    // Guard 1 (VCG-RT-11): Skip deterministic T0 fast-path responses (no double verification/counting)
    let is_fast_path = upstream_res
        .verification
        .as_ref()
        .and_then(|v| v.get("fast_path"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if is_fast_path {
        return;
    }

    // Guard 2 (VCG-RT-11): If upstream 1st-stage already terminated in fail_closed_verified_evidence,
    // record safe_summary_fallback once without launching a redundant 2nd Repair loop.
    let upstream_already_fail_closed = upstream_res
        .verification
        .as_ref()
        .and_then(|v| v.get("status"))
        .and_then(Value::as_str)
        == Some("fail_closed_verified_evidence");
    if upstream_already_fail_closed {
        let up_violations: Vec<String> = upstream_res
            .verification
            .as_ref()
            .and_then(|v| v.get("violations_caught"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        record_safe_summary_fallback_metrics(&up_violations);
        if !fc_md.trim().is_empty() {
            let safe_md = attach_humanized_fallback_note(fc_md, &up_violations, &vin.snapshot_kst);
            upstream_res.answer = Some(safe_md);
        }
        if let Some(obj) = upstream_res
            .verification
            .as_mut()
            .and_then(Value::as_object_mut)
        {
            obj.insert(String::from("answer_replaced"), json!(true));
        }
        return;
    }

    let Some(up_ans) = upstream_res.answer.clone() else {
        return;
    };
    let local_verdict = verify_answer_claims_full(vin, &up_ans);
    if local_verdict.passed {
        let upstream_retried_passed = upstream_res
            .verification
            .as_ref()
            .and_then(|v| v.get("status"))
            .and_then(Value::as_str)
            == Some("v_claim_retried_passed");
        if upstream_retried_passed {
            ANSWER_VERIFICATION_METRICS
                .repaired_on_retry
                .fetch_add(1, Ordering::Relaxed);
        } else {
            ANSWER_VERIFICATION_METRICS
                .passed
                .fetch_add(1, Ordering::Relaxed);
        }
        if upstream_res.verification.is_none() {
            upstream_res.verification = Some(json!({
                "status": "v_claim_passed",
                "epistemic_mode": vin.epistemic_mode,
                "retries_used": 0,
                "execution_authority": false
            }));
        }
        return;
    }

    // Step 1: Soft-only disclosure violations -> auto-annotate 1 line, NEVER discard the answer
    if let Some(annotated) = apply_soft_disclosure_annotation(vin, &up_ans, &local_verdict) {
        ANSWER_VERIFICATION_METRICS
            .soft_annotated
            .fetch_add(1, Ordering::Relaxed);
        if let Some(tx) = live_tx {
            if let Some(suffix) = annotated.strip_prefix(up_ans.trim_end()) {
                if !suffix.is_empty() {
                    let _ = tx
                        .send(make_sse_event("delta", &json!({ "text": suffix })))
                        .await;
                }
            }
        }
        upstream_res.answer = Some(annotated);
        upstream_res.verification = Some(json!({
            "status": "v_claim_soft_annotated",
            "epistemic_mode": vin.epistemic_mode,
            "retries_used": 0,
            "soft_annotated": true,
            "answer_replaced": false,
            "violations_caught": local_verdict.violations,
            "reason_code": "soft_disclosure_annotated",
            "execution_authority": false
        }));
        return;
    }

    // Step 2: Hard violations -> 1 automatic Repair retry against upstream before safe fallback
    let mut final_violations = local_verdict.violations.clone();
    let mut retries_used: u8 = 0;

    if upstream_res.reachable {
        if let Some(base_payload) = upstream_payload {
            let mut repair_payload = base_payload.clone();
            if let Some(obj) = repair_payload.as_object_mut() {
                let prev_ctx = obj
                    .get("evidence_context")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                // VCG-RT-03: Prepend repair instructions at the TOP of evidence_context so
                // downstream length truncation can never drop the repair requirement.
                let repair_notice = format!(
                    "[AUTOMATIC V-CLAIM REPAIR REQUIREMENT]\n{}\nViolations detected in previous draft: {}",
                    local_verdict.retry_guidance,
                    local_verdict.violations.join(", ")
                );
                obj.insert(
                    String::from("evidence_context"),
                    Value::String(format!("{repair_notice}\n\n{prev_ctx}")),
                );
                obj.insert(String::from("v_claim_repair_attempt"), json!(true));
                obj.insert(
                    String::from("v_claim_retry_guidance"),
                    Value::String(local_verdict.retry_guidance.clone()),
                );
            }
            if let Some(tx) = live_tx {
                let _ = tx.send(restart_event()).await;
            }
            let (repair_res, _) =
                relay_upstream_chat_stream_live(upstream, &repair_payload, auth, live_tx).await;
            upstream_res.elapsed_ms = upstream_res
                .elapsed_ms
                .saturating_add(repair_res.elapsed_ms);
            // VCG-RT-05: Always accumulate token usage from repair attempt and sync model/source
            upstream_res.usage = merge_upstream_usage(upstream_res.usage.take(), repair_res.usage);
            if repair_res.reachable {
                if let Some(repaired_ans) = repair_res.answer {
                    retries_used = 1;
                    let verdict2 = verify_answer_claims_full(vin, &repaired_ans);
                    let repaired_outcome = if verdict2.passed {
                        Some((repaired_ans, false))
                    } else {
                        apply_soft_disclosure_annotation(vin, &repaired_ans, &verdict2)
                            .map(|annotated2| (annotated2, true))
                    };
                    if let Some((final_repaired, soft_flag)) = repaired_outcome {
                        ANSWER_VERIFICATION_METRICS
                            .repaired_on_retry
                            .fetch_add(1, Ordering::Relaxed);
                        if soft_flag {
                            ANSWER_VERIFICATION_METRICS
                                .soft_annotated
                                .fetch_add(1, Ordering::Relaxed);
                        }
                        if repair_res.model.is_some() {
                            upstream_res.model = repair_res.model;
                        }
                        if repair_res.source.is_some() {
                            upstream_res.source = repair_res.source;
                        }
                        upstream_res.answer = Some(final_repaired);
                        upstream_res.verification = Some(json!({
                            "status": "v_claim_retried_passed",
                            "epistemic_mode": vin.epistemic_mode,
                            "retries_used": 1,
                            "soft_annotated": soft_flag,
                            "answer_replaced": true,
                            "violations_caught": local_verdict.violations,
                            "reason_code": "console_secondary_v_claim_repaired",
                            "execution_authority": false
                        }));
                        return;
                    }
                    final_violations = verdict2.violations;
                }
            }
        }
    }

    // Step 3: Safe summary fallback (only when Hard violations remain after Repair or retry unavailable)
    record_safe_summary_fallback_metrics(&final_violations);

    let english_fc =
        fc_md.contains("### Confirmed operational data summary") || fc_md.contains("> Note:");
    let humanized_violations: Vec<String> = final_violations
        .iter()
        .map(|v| humanize_grounding_violation(v, english_fc))
        .collect();
    let safe_md = attach_humanized_fallback_note(fc_md, &final_violations, &vin.snapshot_kst);
    upstream_res.answer = Some(safe_md);
    upstream_res.verification = Some(json!({
        "status": "fail_closed_verified_evidence",
        "epistemic_mode": vin.epistemic_mode,
        "retries_used": retries_used,
        "answer_replaced": true,
        "violations_caught": final_violations,
        "humanized_violations": humanized_violations,
        "reason_code": "console_secondary_v_claim_fail_closed",
        "execution_authority": false
    }));
}

/// The status of an answer that did not come in time, also when the operator service reports it.
pub(super) const MODEL_TOO_SLOW: u16 = 504;
/// The status of an answer that the model refused because it has too many requests.
pub(super) const MODEL_BUSY: u16 = 429;
/// The network does not lead to the model. A 503 can also come from a proxy in front of the service.
pub(super) const MODEL_UNREACHABLE: u16 = 523;

/// How long an answer may take, and one that judges a look into Azure or writes a plan.
const ANSWER_DEADLINE: Duration = Duration::from_secs(35);
// The operator service asks anew after 60 s without a word, and the new answer needs its time too.
const LONG_ANSWER_DEADLINE: Duration = Duration::from_secs(150);

/// Passes the answer on as it is written. The second value is the time until its first text left.
pub(super) async fn relay_upstream_chat_stream_live(
    upstream: &crate::upstream::UpstreamClient,
    payload: &Value,
    auth: &SafeAuthHeaders,
    live_tx: Option<&tokio::sync::mpsc::Sender<Event>>,
) -> (UpstreamStreamResult, Option<u64>) {
    let started = Instant::now();
    let deadline = if payload["long_answer"] == true { LONG_ANSWER_DEADLINE } else { ANSWER_DEADLINE };
    let elapsed_now = |s: &Instant| u64::try_from(s.elapsed().as_millis()).unwrap_or(0);
    let empty_res = |reachable: bool, status: u16, s: &Instant| UpstreamStreamResult {
        reachable,
        status,
        answer: None,
        model: None,
        source: None,
        usage: None,
        verification: None,
        prompt: None,
        elapsed_ms: elapsed_now(s),
    };
    let base_url = upstream.base_url();
    let full_url = format!("{}/chat/stream", base_url.trim_end_matches('/'));
    let Ok(uri) = full_url.parse::<Uri>() else {
        return (empty_res(false, 0, &started), None);
    };

    let http = shared_http_client();
    let body_bytes = Bytes::from(payload.to_string());
    let resolved_auth = match &auth.authorization {
        Some(a) => Some(a.clone()),
        None => upstream.resolve_effective_auth(None).await,
    };
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::ACCEPT, "text/event-stream, application/json")
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(auth_val) = &resolved_auth {
        builder = builder.header(header::AUTHORIZATION, auth_val.as_str());
    }
    if let Some(session_val) = &auth.local_session {
        builder = builder.header(LOCAL_SESSION_HEADER, session_val.as_str());
    }
    let server_envelope = fdai_domain_core::llm_guardrails::resolve_ingress_budget_envelope(
        fdai_domain_core::llm_guardrails::LlmWorkloadProfile::InteractiveChat,
        false,
        None,
    );
    builder = builder.header(
        fdai_domain_core::llm_guardrails::BUDGET_ENVELOPE_HEADER,
        server_envelope.to_header_value(),
    );

    let Ok(req) = builder.body(Full::new(body_bytes)) else {
        return (empty_res(false, 0, &started), None);
    };

    let mut ticker = tokio::time::interval(Duration::from_millis(850));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    ticker.tick().await;

    let req_fut = tokio::time::timeout(deadline, http.request(req));
    tokio::pin!(req_fut);
    let resp = loop {
        if let Some(tx) = live_tx {
            tokio::select! {
                _ = tx.closed() => return (empty_res(false, 0, &started), None),
                res = &mut req_fut => match res {
                    Ok(Ok(r)) => break r,
                    Err(_) => return (empty_res(true, MODEL_TOO_SLOW, &started), None),
                    _ => return (empty_res(false, 0, &started), None),
                },
                _ = ticker.tick() => {
                    let secs = started.elapsed().as_secs_f64();
                    let hb = format!("실측 자료 기반 Bragi 답변 작성 중… ({secs:.1}초)");
                    if tx.send(make_sse_event("status", &json!({ "label": hb }))).await.is_err() {
                        return (empty_res(false, 0, &started), None);
                    }
                }
            }
        } else {
            match req_fut.await {
                Ok(Ok(r)) => break r,
                _ => return (empty_res(false, 0, &started), None),
            }
        }
    };

    let status = resp.status().as_u16();
    let mut body = resp.into_body();
    let mut raw_buf: Vec<u8> = Vec::with_capacity(4096);
    let mut parsed_offset: usize = 0;
    let mut first_text_ms: Option<u64> = None;
    let mut delta_idx: usize = 0;
    let mut waiting_for_model = false;

    loop {
        let remaining = deadline.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return (empty_res(true, MODEL_TOO_SLOW, &started), first_text_ms);
        }
        let next_frame = if let Some(tx) = live_tx {
            let frame_fut = tokio::time::timeout(remaining, body.frame());
            tokio::pin!(frame_fut);
            loop {
                tokio::select! {
                    _ = tx.closed() => return (empty_res(true, status, &started), first_text_ms),
                    res = &mut frame_fut => break res,
                    _ = ticker.tick(), if first_text_ms.is_none() => {
                        let secs = started.elapsed().as_secs_f64();
                        let hb = if waiting_for_model {
                            format!("AI 모델에 요청이 많아 잠시 기다리는 중… ({secs:.1}초)")
                        } else {
                            format!("실측 자료 기반 Bragi 답변 작성 중… ({secs:.1}초)")
                        };
                        if tx.send(make_sse_event("status", &json!({ "label": hb }))).await.is_err() {
                            return (empty_res(true, status, &started), first_text_ms);
                        }
                    }
                }
            }
        } else {
            tokio::time::timeout(remaining, body.frame()).await
        };

        let Ok(opt_frame) = next_frame else {
            return (empty_res(true, MODEL_TOO_SLOW, &started), first_text_ms);
        };
        let Some(frame_res) = opt_frame else {
            break;
        };
        let Ok(frame) = frame_res else {
            return (empty_res(true, status, &started), first_text_ms);
        };
        if let Some(chunk) = frame.data_ref() {
            if raw_buf.len().saturating_add(chunk.len()) > MAX_UPSTREAM_SSE_BYTES {
                return (empty_res(true, status, &started), first_text_ms);
            }
            raw_buf.extend_from_slice(chunk);

            // Live passthrough if upstream emits incremental SSE `delta`/`token`/`chunk` frames
            // Parse only complete delimiter-terminated frames on byte slices to preserve multi-byte UTF-8.
            if status == 200 {
                if let Some(tx) = live_tx {
                    loop {
                        let slice = &raw_buf[parsed_offset..];
                        let lf = slice
                            .windows(2)
                            .position(|w| w == b"\n\n")
                            .map(|i| (i, 2usize));
                        let crlf = slice
                            .windows(4)
                            .position(|w| w == b"\r\n\r\n")
                            .map(|i| (i, 4usize));
                        let Some((sep, sep_len)) = (match (lf, crlf) {
                            (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
                            (a, b) => a.or(b),
                        }) else {
                            break;
                        };
                        let frame_bytes = &raw_buf[parsed_offset..parsed_offset + sep];
                        parsed_offset += sep + sep_len;
                        let Ok(frame_str) = std::str::from_utf8(frame_bytes) else {
                            continue;
                        };
                        let mut ev_name = String::new();
                        let mut data_lines: Vec<&str> = Vec::new();
                        for ln in frame_str.lines() {
                            let t = ln.trim_end_matches('\r');
                            if let Some(rest) = t.strip_prefix("event:") {
                                ev_name = rest.trim().to_string();
                            } else if let Some(rest) = t.strip_prefix("data:") {
                                data_lines.push(rest.trim_start());
                            }
                        }
                        waiting_for_model = ev_name == "waiting";
                        // The first draft failed the evidence check and a rewrite follows it.
                        if ev_name == "restart" && tx.send(restart_event()).await.is_err() {
                            return (empty_res(true, status, &started), first_text_ms);
                        }
                        if matches!(ev_name.as_str(), "delta" | "token" | "chunk")
                            && !data_lines.is_empty()
                        {
                            let joined = data_lines.join("\n");
                            if let Ok(parsed) = serde_json::from_str::<Value>(&joined) {
                                if let Some(txt) = parsed
                                    .get("text")
                                    .or_else(|| parsed.get("delta"))
                                    .or_else(|| parsed.get("content"))
                                    .and_then(Value::as_str)
                                {
                                    if !txt.is_empty() {
                                        let safe_txt = sanitize_live_stream_delta(txt);
                                        first_text_ms.get_or_insert_with(|| elapsed_now(&started));
                                        let ev = make_sse_event(
                                            "delta",
                                            &json!({ "index": delta_idx, "text": safe_txt }),
                                        );
                                        delta_idx += 1;
                                        if tx.send(ev).await.is_err() {
                                            return (
                                                empty_res(true, status, &started),
                                                first_text_ms,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if status != 200 {
        return (empty_res(true, status, &started), first_text_ms);
    }

    let text = String::from_utf8_lossy(&raw_buf);
    let mut result = parse_upstream_sse_payload(&text, status);
    result.elapsed_ms = elapsed_now(&started);
    (result, first_text_ms)
}

/// Tells the browser that the text shown so far will be replaced.
pub(super) fn restart_event() -> Event {
    make_sse_event("restart", &json!({}))
}

pub(super) fn parse_upstream_sse_payload(raw_text: &str, status: u16) -> UpstreamStreamResult {
    // Support either standard SSE frames (`event: done\ndata: {...}`) or direct JSON fallback
    if let Ok(direct) = serde_json::from_str::<Value>(raw_text.trim()) {
        return extract_done_fields(&direct, status, None);
    }

    let mut current_event = String::new();
    let mut data_lines: Vec<&str> = Vec::new();
    let mut last_done: Option<Value> = None;
    let mut failed_status: Option<u16> = None;
    let mut streamed_delta = String::new();

    for line in raw_text.lines().chain(std::iter::once("")) {
        let trimmed = line.trim_end_matches('\r');
        if trimmed.is_empty() {
            if current_event == "restart" {
                streamed_delta.clear();
            } else if !data_lines.is_empty() {
                let joined = data_lines.join("\n");
                if let Ok(parsed) = serde_json::from_str::<Value>(&joined) {
                    if matches!(current_event.as_str(), "delta" | "token" | "chunk") {
                        if let Some(chunk) = parsed
                            .get("text")
                            .or_else(|| parsed.get("delta"))
                            .or_else(|| parsed.get("content"))
                            .and_then(Value::as_str)
                        {
                            streamed_delta.push_str(chunk);
                        }
                    } else if current_event == "error" {
                        failed_status = Some(status_of_failed_call(&parsed));
                    } else if current_event == "done"
                        || parsed.get("answer").is_some()
                        || parsed.get("reply").is_some()
                    {
                        last_done = Some(parsed);
                    }
                }
            }
            current_event.clear();
            data_lines.clear();
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("event:") {
            current_event = rest.trim().to_string();
        } else if let Some(rest) = trimmed.strip_prefix("data:") {
            data_lines.push(rest.trim_start());
        }
    }

    let delta_fallback = {
        let trimmed = streamed_delta.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    };

    // Text without its end is no answer: a list or a "not" can be missing.
    match last_done {
        Some(done_val) => extract_done_fields(&done_val, status, delta_fallback),
        None => no_model_answer_result(failed_status.unwrap_or(status)),
    }
}

pub(super) fn extract_done_fields(
    done_val: &Value,
    status: u16,
    delta_fallback: Option<String>,
) -> UpstreamStreamResult {
    let answer = done_val
        .get("answer")
        .or_else(|| done_val.get("reply"))
        .or_else(|| done_val.get("content"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or(delta_fallback);
    let model = done_val
        .get("model")
        .and_then(Value::as_str)
        .map(String::from);
    if model.as_deref().is_some_and(is_runtime_placeholder_model) {
        return no_model_answer_result(status);
    }
    let source = done_val
        .get("source")
        .and_then(Value::as_str)
        .map(String::from);
    let mut usage = done_val.get("usage").filter(|v| v.is_object()).cloned();
    if let Some(calls) = done_val.get("model_calls").and_then(Value::as_array) {
        if !calls.is_empty() {
            match usage.as_mut().and_then(Value::as_object_mut) {
                Some(uo) => {
                    uo.insert(String::from("calls"), Value::Array(calls.clone()));
                }
                None => {
                    usage = Some(json!({ "calls": calls }));
                }
            }
        }
    }
    let verification = done_val.get("verification").cloned();
    let prompt = done_val.get("prompt").filter(|v| v.is_object()).cloned();

    UpstreamStreamResult {
        reachable: true,
        status,
        answer,
        model,
        source,
        usage,
        verification,
        prompt,
        elapsed_ms: 0,
    }
}

pub(super) struct ChatTurnBundle {
    pub(super) upstream_measured: bool,
    pub(super) db_measured: bool,
    pub(super) measurement_state: &'static str,
    pub(super) source_name: &'static str,
    pub(super) policy_guard: &'static str,
    pub(super) topic_tag: &'static str,
    pub(super) answer_text: String,
    pub(super) citations: Vec<Value>,
    pub(super) proposal_draft: Option<Value>,
    pub(super) followups: Vec<String>,
    pub(super) agent_discussion: Vec<Value>,
    pub(super) trajectory: Vec<Value>,
    pub(super) elapsed_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ConversationalKind {
    Greeting,
    ThanksOrAck,
    IdentityOrCapability,
    UserIdentity,
    PingOrTest,
    GeneralOpenEnded,
    Operational,
}

impl ConversationalKind {
    pub(super) fn skips_db_lookup(self) -> bool {
        matches!(
            self,
            Self::Greeting
                | Self::ThanksOrAck
                | Self::IdentityOrCapability
                | Self::UserIdentity
                | Self::PingOrTest
        )
    }
}

pub(super) fn is_ascii_english_prompt(prompt: &str) -> bool {
    let has_alpha = prompt.chars().any(|c| c.is_ascii_alphabetic());
    let has_hangul = prompt
        .chars()
        .any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c) || ('\u{3131}'..='\u{318E}').contains(&c));
    has_alpha && !has_hangul
}

pub(super) fn classify_conversational_kind(prompt: &str) -> ConversationalKind {
    let nfc = fdai_domain_core::korean_text::normalize_hangul_nfc(prompt);
    let trimmed = nfc.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') {
        return ConversationalKind::Operational;
    }
    if trimmed.contains("퇴근해도")
        || trimmed.contains("요금 0원")
        || trimmed.contains("클라우드 요금")
    {
        return ConversationalKind::Operational;
    }
    if trimmed.contains("축하해")
        || trimmed.contains("밥먹자")
        || trimmed.contains("피곤해")
        || trimmed.contains("농담")
        || trimmed.contains("커피 추천")
        || trimmed.contains("자리 비웠")
    {
        return ConversationalKind::GeneralOpenEnded;
    }
    // Unified single-source-of-truth guard: any prompt recognized by a domain evidence detector is always Operational
    if is_resource_group_prompt(trimmed)
        || is_inventory_summary_prompt(trimmed)
        || is_resource_state_prompt(trimmed)
        || is_change_or_freshness_prompt(trimmed)
        || is_governance_rag_prompt(trimmed)
        || is_rule_prompt(trimmed)
        || is_security_prompt(trimmed)
        || is_iam_identity_prompt(trimmed)
        || outside_tools::is_about_tools(&trimmed.to_lowercase())
    {
        return ConversationalKind::Operational;
    }
    let lower = trimmed.to_ascii_lowercase();

    // Operational / infrastructure / FDAI keywords always route to grounded operational analysis
    const OPS_KO: &[&str] = &[
        "리소스",
        "온톨로지",
        "계통",
        "인시던트",
        "장애",
        "알림",
        "오류",
        "에러",
        "리스크",
        "위험",
        "승인",
        "안전장치",
        "롤백",
        "감사",
        "원장",
        "운영 이력",
        "추적",
        "규칙",
        "정책",
        "위반",
        "비용",
        "예산",
        "미수집",
        "미측정",
        "클러스터",
        "노드",
        "파드",
        "서버",
        "디스크",
        "네트워크",
        "보안",
        "취약점",
        "배포",
        "현황",
        "상태",
        "요약",
        "분석",
        "점검",
        "조회",
        "연결",
        "목록",
        "분포",
        "관찰",
        "승격",
        "실제 적용",
        "권한",
        "도구",
        "스킬",
        "지원 기능",
        "파라미터",
        "지표",
        "메트릭",
        "예측",
        "관측",
        "수집",
        "토론",
        "대시보드",
        "구독",
        "예외",
        "만료",
        "워크플로",
        "에이전트",
        "모델",
        "토큰",
        "지연",
        "트래픽",
        "로그",
        "데이터베이스",
        "가상 머신",
        "가상머신",
        "중지",
        "멈춰",
        "멈춘",
        "할당 해제",
        "할당해제",
        "실패",
        "비정상",
        "저하",
        "변경",
        "변화",
        "24시간",
        "유형",
        "종류",
        "리전",
        "지역",
        "그룹",
        "스토리지",
        "키볼트",
        "서브넷",
        "피어링",
        "방화벽",
        "컨테이너",
        "함수",
        "헬스",
        "용량",
        "신선도",
        "오래된 데이터",
        "원인",
        "영향",
        "종속",
        "의존",
        "타임라인",
        "인벤토리",
        "전원",
        "프로비저닝",
        "문서",
        "업로드",
        "런북",
        "가이드",
        "지침",
        "매뉴얼",
        "핸드오버",
        "인수인계",
        "규정",
        "절차",
        "표준",
        "지식",
        "청크",
        "근거",
        "증거",
        "완화",
        "권한",
        "범위",
        "서비스",
        "워크로드",
        "호스트",
        "운영",
        "할당",
        "응답 시간",
        "목표",
        "호출",
        "경로",
        "문제",
        "라우팅",
        "네임스페이스",
        "동기화",
        "종료",
        "조사",
        "기억",
        "해결",
        "검토",
        "제안",
        "관리 id",
        "인증서",
        "백엔드",
        "스왑",
        "캐시",
        "역할",
        "계정",
        "표로",
        "중단",
    ];
    if OPS_KO.iter().any(|k| trimmed.contains(k)) {
        return ConversationalKind::Operational;
    }

    const OPS_EN: &[&str] = &[
        "aks",
        "vm",
        "vms",
        "sql",
        "iql",
        "db",
        "dbs",
        "postgres",
        "postgresql",
        "mysql",
        "cosmos",
        "redis",
        "azure",
        "k8s",
        "kubernetes",
        "pod",
        "node",
        "cpu",
        "memory",
        "disk",
        "cost",
        "rule",
        "policy",
        "audit",
        "incident",
        "hil",
        "slo",
        "sla",
        "rca",
        "status",
        "health",
        "summary",
        "grafana",
        "dashboard",
        "vault",
        "storage",
        "container",
        "subscription",
        "focus-cost-export",
        "mcsb",
        "wara",
        "rg-",
        "inc-",
        "corr-",
        "prod-",
        "dev-",
        "aks-",
        "vm-",
        "kv-",
        "pg-",
        "ontology",
        "lineage",
        "approval",
        "risk",
        "alert",
        "error",
        "metric",
        "trace",
        "deploy",
        "rollback",
        "security",
        "cluster",
        "resource",
        "database",
        "databases",
        "stopped",
        "paused",
        "deallocated",
        "failed",
        "degraded",
        "unhealthy",
        "unavailable",
        "changed",
        "changes",
        "24h",
        "hours",
        "inventory",
        "region",
        "location",
        "vnet",
        "subnet",
        "nsg",
        "peering",
        "firewall",
        "endpoint",
        "function",
        "freshness",
        "stale",
        "oldest",
        "capacity",
        "dependency",
        "dependencies",
        "blast radius",
        "rg",
        "rgs",
        "runbook",
        "document",
        "documents",
        "uploaded",
        "playbook",
        "guideline",
        "handover",
        "knowledge",
        "rag",
        "sop",
        "sops",
        "quota",
        "headroom",
        "telemetry",
        "insights",
        "analytics",
        "workspace",
        "retention",
        "ingestion",
        "connectivity",
        "dns",
        "service",
        "services",
        "workload",
        "hpa",
        "scale",
        "pool",
        "gateway",
        "listener",
        "statefulset",
        "pvc",
        "gitops",
        "safest",
        "next step",
        "reusable",
        "lesson",
        "evidence",
        "mitigation",
        "proposal",
        "private",
        "cognitive",
        "account",
        "failure",
        "failures",
    ];
    let has_ops_en = OPS_EN.iter().any(|k| {
        if k.ends_with('-') || k.contains('-') || k.len() >= 4 {
            lower.contains(k)
        } else {
            lower
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
                .any(|tok| tok == *k)
        }
    });
    if has_ops_en {
        return ConversationalKind::Operational;
    }

    let cleaned = lower
        .trim_matches(|c: char| {
            c.is_whitespace() || matches!(c, '!' | '?' | '.' | '~' | ',' | '…' | '^' | 'ㅋ' | 'ㅎ')
        })
        .trim();
    let char_count = cleaned.chars().count();

    const GREETING_EXACT_OR_PREFIX: &[&str] = &[
        "안녕",
        "안녕하세요",
        "안녕하십니까",
        "안녕하셔요",
        "안뇽",
        "하이",
        "헬로",
        "헬로우",
        "반가워",
        "반가워요",
        "반갑습니다",
        "좋은 아침",
        "좋은 오후",
        "좋은 저녁",
        "굿모닝",
        "잘 지내",
        "잘 지냈어",
        "잘 있었어",
        "거기 있어",
        "hi",
        "hello",
        "hey",
        "howdy",
        "good morning",
        "good afternoon",
        "good evening",
        "greetings",
        "how are you",
    ];
    let is_multi_clause = trimmed.contains(',')
        || trimmed.contains('?')
        || trimmed.contains("그런데")
        || trimmed.contains("그리고")
        || trimmed.contains("but ")
        || trimmed.contains("and ");
    if !is_multi_clause
        && char_count <= 24
        && GREETING_EXACT_OR_PREFIX
            .iter()
            .any(|g| cleaned == *g || cleaned.starts_with(&format!("{g} ")))
    {
        return ConversationalKind::Greeting;
    }
    if cleaned == "ㅎㅇ" || cleaned == "yo" || cleaned == "sup" || cleaned == "있어" {
        return ConversationalKind::Greeting;
    }

    const THANKS_OR_ACK: &[&str] = &[
        "고마워",
        "고마워요",
        "고맙습니다",
        "감사해",
        "감사해요",
        "감사합니다",
        "땡큐",
        "오케이",
        "알겠어",
        "알겠어요",
        "알겠습니다",
        "네",
        "응",
        "ㅇㅇ",
        "좋아",
        "좋아요",
        "좋습니다",
        "수고",
        "수고해",
        "수고했어",
        "수고하세요",
        "잘가",
        "바이",
        "잘자",
        "다음에 봐",
        "thanks",
        "thank you",
        "thx",
        "ty",
        "ok",
        "okay",
        "got it",
        "great",
        "cool",
        "nice",
        "bye",
        "goodbye",
        "see you",
    ];
    if !is_multi_clause
        && char_count <= 24
        && THANKS_OR_ACK
            .iter()
            .any(|t| cleaned == *t || cleaned.starts_with(&format!("{t} ")))
    {
        return ConversationalKind::ThanksOrAck;
    }

    const USER_IDENTITY_PATTERNS: &[&str] = &[
        "내가 누구",
        "나는 누구",
        "난 누구",
        "나 누구",
        "내 이름",
        "내가 누군",
        "나를 알아",
        "날 알아",
        "나 알아",
        "who am i",
        "what is my name",
        "do you know who i am",
        "do you know me",
    ];
    if USER_IDENTITY_PATTERNS.iter().any(|p| cleaned.contains(p)) {
        return ConversationalKind::UserIdentity;
    }

    const IDENTITY_PATTERNS: &[&str] = &[
        "너 누구",
        "넌 누구",
        "누구야",
        "누구니",
        "누구세요",
        "이름이 뭐",
        "자기소개",
        "소개해",
        "뭐 할 수 있",
        "무엇을 할 수 있",
        "뭘 할 수 있",
        "할 수 있는 일",
        "할 수 있는 것",
        "어떻게 쓰",
        "어떻게 사용",
        "사용법",
        "도움말",
        "who are you",
        "what are you",
        "your name",
        "what can you do",
        "help me",
        "how do i use",
    ];
    // What connected tools can do is no question about the assistant.
    if IDENTITY_PATTERNS.iter().any(|p| cleaned.contains(p)) {
        return ConversationalKind::IdentityOrCapability;
    }

    const PING_PATTERNS: &[&str] = &["테스트", "test", "ping", "핑", "잘 들려", "응답 테스트"];
    if char_count <= 24 && PING_PATTERNS.iter().any(|p| cleaned == *p) {
        return ConversationalKind::PingOrTest;
    }

    ConversationalKind::GeneralOpenEnded
}
include!("part4_friendly_safe_summary_fallba_tail.rs");

/// "Resources" to an operator are Azure resources, not every node of the ontology.
pub(super) fn azure_or_all_resources(ev: &ChatDbEvidence) -> i64 {
    if ev.azure_resources_total > 0 {
        ev.azure_resources_total
    } else {
        ev.resources_total
    }
}
