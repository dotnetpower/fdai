// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Shared MSRC / CVE advisory evaluation, ontology-grounded scope classification,
//! and runtime scanner CVE unification for Governance frameworks and Security CVE views.

#[allow(unused_imports)]
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct MsrcAdvisoryEvalState {
    pub satisfaction: &'static str,
    pub assessment_state: &'static str,
    pub automation_tier: &'static str,
    pub enablement_mode: &'static str,
    pub needs_interview: bool,
    pub in_scope: bool,
}

#[derive(Clone, Debug)]
pub(super) struct MsrcAdvisoryAssessmentBundle {
    pub state: MsrcAdvisoryEvalState,
    pub obs_tier: String,
    pub observation_evidence: Value,
    pub interview: Option<Value>,
    pub interview_request: Value,
}

pub(super) fn classify_msrc_advisory_state(
    runtime_hit: bool,
    severity: &str,
    exploit_status: &str,
    publicly_disclosed: bool,
    obs_tier: &str,
    has_canonical_resource_scope: bool,
    interview: Option<&Value>,
) -> MsrcAdvisoryEvalState {
    // Principle #8 (Effect-verified): independent runtime scanner detection remains an active
    // violation until the scanner no longer observes the vulnerable artifact.
    if runtime_hit {
        return MsrcAdvisoryEvalState {
            satisfaction: "violated",
            assessment_state: "auto_violated",
            automation_tier: "automated",
            enablement_mode: "enforce",
            needs_interview: false,
            in_scope: true,
        };
    }

    let auto_tier_for_obs = if obs_tier == "partially_observed" {
        "semi_automated"
    } else {
        "manual_evidence"
    };

    if let Some(iv) = interview {
        let satisfaction = interview_satisfaction("msrc", iv);
        let in_scope = satisfaction != "not_applicable";
        return MsrcAdvisoryEvalState {
            satisfaction,
            assessment_state: "operator_interviewed",
            automation_tier: auto_tier_for_obs,
            enablement_mode: "shadow",
            needs_interview: false,
            in_scope,
        };
    }

    // Only claim out-of-scope when the advisory maps to concrete cloud resource types
    // and the live ontology confirms zero matching resources in the subscription.
    if obs_tier == "not_in_scope" && has_canonical_resource_scope {
        return MsrcAdvisoryEvalState {
            satisfaction: "not_applicable",
            assessment_state: "not_in_scope",
            automation_tier: "manual_evidence",
            enablement_mode: "shadow",
            needs_interview: false,
            in_scope: false,
        };
    }

    let high_risk = is_high_or_critical_severity(severity)
        || exploit_status.eq_ignore_ascii_case("exploited")
        || publicly_disclosed;
    if high_risk {
        MsrcAdvisoryEvalState {
            satisfaction: "unverified",
            assessment_state: "interview_required",
            automation_tier: auto_tier_for_obs,
            enablement_mode: "shadow",
            needs_interview: true,
            in_scope: true,
        }
    } else {
        MsrcAdvisoryEvalState {
            satisfaction: "unknown",
            assessment_state: "awaiting_evidence",
            automation_tier: auto_tier_for_obs,
            enablement_mode: "shadow",
            needs_interview: false,
            in_scope: true,
        }
    }
}

/// Deterministically infer canonical Azure cloud resource types for explicit Azure PaaS/IaaS
/// managed service names when upstream live KEV feeds omit `canonical_resource_types`.
/// Intentionally leaves generic guest-OS / runtime libraries (e.g. `.NET Framework`, `OpenSSL`,
/// `Windows Server`) unmapped so they fail closed as `unobservable_manual` unless explicit
/// canonical cloud types are present.
pub(super) fn infer_canonical_azure_resource_types(
    primary_product: &str,
    affected_products: &[String],
) -> Vec<String> {
    infer_canonical_azure_resource_types_expanded(primary_product, affected_products)
}

pub(super) struct MsrcFrameworkPageOutput {
    pub controls: Vec<Value>,
    pub extra_runtime_count: usize,
    pub runtime_violated_in_page: usize,
    pub auto_observed_count: usize,
    pub not_in_scope_count: usize,
    pub answered_interviews: usize,
    pub open_high_interviews: usize,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_msrc_framework_controls_page(
    msrc_catalog: &MsrcCsafCatalogCache,
    ops_sec: &Value,
    onto_index: &GovernanceOntologyIndex,
    interviews: &Map<String, Value>,
    runtime_cves: &mut HashSet<String>,
    search: Option<&str>,
    lim: usize,
    off: usize,
) -> MsrcFrameworkPageOutput {
    let runtime_cve_rows = collect_runtime_cve_rows_from_ops_security(
        ops_sec,
        msrc_catalog,
        search,
        None,
        runtime_cves,
    );
    let msrc_cve_ids: HashSet<&str> = msrc_catalog
        .cves
        .iter()
        .map(|c| c.cve_id.as_str())
        .collect();
    let extra_runtime_entries =
        build_extra_runtime_cve_entries(&runtime_cve_rows, &msrc_cve_ids, Some("urgent"), None);
    let extra_cnt = extra_runtime_entries.len();

    let combined_items: Vec<Value> = if off < extra_cnt {
        let mut out: Vec<Value> = extra_runtime_entries
            .into_iter()
            .skip(off)
            .take(lim)
            .collect();
        if out.len() < lim {
            let need = lim - out.len();
            let msrc_head = query_msrc_cves_from_cache(
                msrc_catalog,
                runtime_cves,
                search,
                None,
                Some("urgent"),
                None,
                false,
                need,
                0,
            );
            out.extend(msrc_head.items);
        }
        out
    } else {
        let shifted = query_msrc_cves_from_cache(
            msrc_catalog,
            runtime_cves,
            search,
            None,
            Some("urgent"),
            None,
            false,
            lim,
            off - extra_cnt,
        );
        shifted.items
    };

    let mut controls = Vec::with_capacity(combined_items.len());
    let mut runtime_violated_in_page = 0usize;
    let mut auto_observed_count = 0usize;
    let mut not_in_scope_count = 0usize;
    let mut answered_interviews = 0usize;
    let mut open_high_interviews = 0usize;

    for item in combined_items {
        let cve_id = item
            .get("cve_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let title_ko = item
            .get("title_ko")
            .or_else(|| item.get("title"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let title_en = item
            .get("title_en")
            .or_else(|| item.get("title"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let sev = item
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("medium")
            .to_string();
        let exploit = item
            .get("exploit_status")
            .and_then(Value::as_str)
            .unwrap_or("unproven")
            .to_string();
        let priority = item
            .get("priority_tier")
            .and_then(Value::as_str)
            .unwrap_or("P2")
            .to_string();
        let sla_ko = item
            .get("due_ko")
            .and_then(Value::as_str)
            .unwrap_or("표준 조치")
            .to_string();
        let runtime_hit = item
            .get("runtime_detected")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let area_ko = if runtime_hit {
            "런타임 실측 탐지 CVE".to_string()
        } else if exploit == "exploited" {
            "실제 악용 확인 (KEV)".to_string()
        } else if item
            .get("publicly_disclosed")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            "미패치 공개 CVE (긴급)".to_string()
        } else {
            item.get("primary_product_name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("MSRC CSAF 보안 공지")
                .to_string()
        };
        let assessed = build_msrc_advisory_assessment(&item, onto_index, interviews, 12);
        if runtime_hit {
            runtime_violated_in_page += 1;
        }
        if assessed.obs_tier == "auto_observed" {
            auto_observed_count += 1;
        } else if assessed.state.assessment_state == "not_in_scope" {
            not_in_scope_count += 1;
        }
        if assessed.interview.is_some() {
            answered_interviews += 1;
        }
        if assessed.state.needs_interview {
            open_high_interviews += 1;
        }
        let rationale = item
            .get("remediation_summary")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let source_url = item
            .get("source_url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let rec_actions = item
            .get("recommended_actions")
            .cloned()
            .unwrap_or_else(|| json!([]));
        let choices = if assessed.state.needs_interview || assessed.interview.is_some() {
            standard_cve_interview_choices()
        } else {
            json!([])
        };
        controls.push(json!({
            "control_id": cve_id,
            "id": cve_id,
            "framework": "msrc",
            "title": title_en,
            "title_ko": format!("[{priority} · {sla_ko}] {title_ko}"),
            "area": if runtime_hit { "runtime_detected" } else { exploit.as_str() },
            "area_ko": area_ko,
            "severity": sev,
            "rationale": utf8_truncate(&rationale, 500),
            "rationale_ko": utf8_truncate(&rationale, 500),
            "source_url": source_url,
            "owner_slot": "security-owner",
            "satisfaction": assessed.state.satisfaction,
            "assessment_state": assessed.state.assessment_state,
            "automation_tier": assessed.state.automation_tier,
            "in_scope": assessed.state.in_scope,
            "cadence_days": 30,
            "choices": choices,
            "interview": assessed.interview,
            "interview_request": assessed.interview_request,
            "observation_evidence": assessed.observation_evidence,
            "auto_prefill": {
                "evaluated": runtime_hit,
                "violated": i64::from(runtime_hit),
                "compliant": 0
            },
            "enablement": { "mode": assessed.state.enablement_mode },
            "crosswalk": item.get("affected_products").cloned().unwrap_or_else(|| json!([])),
            "rule_ids": rec_actions,
            "cve_detail": item
        }));
    }

    MsrcFrameworkPageOutput {
        controls,
        extra_runtime_count: extra_cnt,
        runtime_violated_in_page,
        auto_observed_count,
        not_in_scope_count,
        answered_interviews,
        open_high_interviews,
    }
}

pub(super) fn build_msrc_advisory_assessment(
    item: &Value,
    onto_index: &GovernanceOntologyIndex,
    interviews: &Map<String, Value>,
    max_obs_items: usize,
) -> MsrcAdvisoryAssessmentBundle {
    let cve_id = item
        .get("cve_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let sev = item
        .get("severity")
        .and_then(Value::as_str)
        .unwrap_or("medium");
    let exploit_st = item
        .get("exploit_status")
        .and_then(Value::as_str)
        .unwrap_or("unproven");
    let pub_disc = item
        .get("publicly_disclosed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let rt_hit = item
        .get("runtime_detected")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let prod = item
        .get("primary_product_name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();

    let mut canonical_types: Vec<String> = item
        .get("canonical_resource_types")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let affected_product_names: Vec<String> = item
        .get("affected_products")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.starts_with("MSRC-PROD-"))
                .take(6)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    let is_runtime_code_sec =
        item.get("source").and_then(Value::as_str) == Some("runtime-code-security");
    if canonical_types.is_empty() && !is_runtime_code_sec {
        canonical_types = infer_canonical_azure_resource_types(&prod, &affected_product_names);
    }
    let has_canonical_resource_scope = !canonical_types.is_empty();
    let mut hints: Vec<String> = canonical_types;
    let violated_refs: Vec<String> = if is_runtime_code_sec && rt_hit && !prod.is_empty() {
        vec![prod.clone()]
    } else {
        if !prod.is_empty() {
            hints.push(prod.clone());
        }
        hints.extend(affected_product_names);
        Vec::new()
    };

    let title_str = item
        .get("title_en")
        .and_then(Value::as_str)
        .or_else(|| item.get("title").and_then(Value::as_str))
        .unwrap_or("");
    let src_feed_str = item.get("source_feed").and_then(Value::as_str);
    let is_nvidia_gpu_adv = is_nvidia_gpu_driver_advisory(&prod, title_str, src_feed_str);
    let has_canonical_resource_scope = has_canonical_resource_scope || is_nvidia_gpu_adv;
    let advisory_os_req = classify_advisory_os_requirement(&prod, title_str, &hints);

    let mut obs_ev = build_observation_evidence_json(
        onto_index,
        &hints,
        rt_hit,
        &violated_refs,
        &[],
        &[],
        i64::from(rt_hit),
        0,
        0,
        "fdai.pantheon.forseti",
        0,
        max_obs_items,
        if rt_hit {
            None
        } else {
            Some("Azure 컨트롤 플레인만으로 게스트 OS·컨테이너 내부 패치 버전을 확정할 수 없습니다.")
        },
    );

    if !rt_hit && is_nvidia_gpu_adv {
        apply_nvidia_gpu_workload_vm_scope(
            &mut obs_ev,
            onto_index,
            classify_nvidia_advisory_os(&prod, title_str),
            max_obs_items,
        );
    } else if !rt_hit && advisory_os_req != AdvisoryOsRequirement::Any {
        apply_os_workload_vm_scope(
            &mut obs_ev,
            onto_index,
            &hints,
            &advisory_os_req,
            max_obs_items,
        );
    }

    // Fail-closed scope guard: if no canonical cloud resource types were mapped and 0 resources
    // matched free-text product strings (e.g. ".NET Framework"), do not falsely declare not_in_scope.
    let raw_obs_tier = obs_ev
        .get("observability_tier")
        .and_then(Value::as_str)
        .unwrap_or("unobservable_manual")
        .to_string();
    let effective_obs_tier = if raw_obs_tier == "not_in_scope" && !has_canonical_resource_scope {
        if let Some(obj) = obs_ev.as_object_mut() {
            obj.insert(
                "observability_tier".to_string(),
                Value::String("unobservable_manual".to_string()),
            );
        }
        "unobservable_manual".to_string()
    } else {
        raw_obs_tier
    };

    let cve_upper = cve_id.to_ascii_uppercase();
    let iv_key = format!("msrc:{cve_upper}");
    let interview = interviews
        .get(&iv_key)
        .or_else(|| interviews.get(&format!("cve:{cve_upper}")))
        .cloned();

    let state = classify_msrc_advisory_state(
        rt_hit,
        sev,
        exploit_st,
        pub_disc,
        &effective_obs_tier,
        has_canonical_resource_scope,
        interview.as_ref(),
    );

    let interview_request = if state.needs_interview || interview.is_some() {
        json!({
            "request_id": iv_key,
            "domain_kind": "vulnerability",
            "assessment_key": "msrc",
            "control_id": cve_id,
            "severity": sev,
            "status": if interview.is_some() { "answered" } else { "open" },
            "reason_unobservable_ko": if effective_obs_tier == "partially_observed" {
                "구독 내 후보 리소스가 식별되었으나 게스트 OS/내부 패키지 패치 여부가 자동 관측 불가해 운영자 확인을 요청합니다."
            } else {
                "글로벌 KEV/긴급 보안 공지나 현재 구독의 런타임 스캐너 실측 탐지가 없어 적용·패치 여부 확인을 요청합니다."
            },
            "question_ko": format!(
                "{} ({})에 대한 실제 워크로드 영향·패치 또는 완화 조치 적용 여부를 확인해 주세요.",
                cve_id,
                if prod.is_empty() { "관련 제품" } else { prod.as_str() }
            ),
            "choices": standard_cve_interview_choices(),
            "cadence_days": 30,
            "execution_authority": false
        })
    } else {
        Value::Null
    };

    MsrcAdvisoryAssessmentBundle {
        state,
        obs_tier: effective_obs_tier,
        observation_evidence: obs_ev,
        interview,
        interview_request,
    }
}

pub(super) fn collect_runtime_cve_rows_from_ops_security(
    ops_sec: &Value,
    msrc_catalog: &MsrcCsafCatalogCache,
    search: Option<&str>,
    severity: Option<&str>,
    runtime_cves: &mut HashSet<String>,
) -> Vec<Value> {
    let msrc_title_by_cve: HashMap<&str, &MsrcCveEntry> = msrc_catalog
        .cves
        .iter()
        .map(|c| (c.cve_id.as_str(), c))
        .collect();

    let mut runtime_cve_rows: Vec<Value> = Vec::new();
    let mut seen_rt_cves: HashSet<String> = HashSet::new();
    let issues: &[Value] = ops_sec
        .get("code_security_issues")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let q_low = clean_opt(search).map(str::to_ascii_lowercase);
    let sev_filter = clean_opt(severity).map(str::to_ascii_lowercase);

    for iss in issues {
        let issue_id = iss
            .get("issue_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let rule_id = iss
            .get("rule_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let weakness_class = iss
            .get("weakness_class")
            .and_then(Value::as_str)
            .unwrap_or(&rule_id)
            .to_string();
        let sarif_title = iss
            .get("sarif_title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let sev = iss
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("undetermined")
            .to_ascii_lowercase();
        let conf = iss
            .get("confidence")
            .and_then(Value::as_str)
            .unwrap_or("reported")
            .to_ascii_lowercase();
        let repo = iss
            .get("repo")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let file_path = iss
            .get("file_path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let pkg = iss
            .get("package")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let lang = iss
            .get("language")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let pri = iss
            .get("priority")
            .and_then(Value::as_str)
            .unwrap_or("P2")
            .to_string();
        let kev = iss
            .get("known_exploited")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let cvss_val = iss.get("cvss_score").and_then(Value::as_f64).unwrap_or(0.0);
        let rationale = iss
            .get("severity_rationale")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let producer = iss
            .get("producers")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(Value::as_str)
            .unwrap_or("unattributed")
            .to_string();
        let cve_list: Vec<String> = iss
            .get("advisory_ids")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_ascii_uppercase)
                    .filter(|s| s.starts_with("CVE-"))
                    .collect()
            })
            .unwrap_or_default();

        for cve_id in cve_list {
            runtime_cves.insert(cve_id.clone());
            if !seen_rt_cves.insert(cve_id.clone()) {
                continue;
            }
            let title_ko = if let Some(msrc_hit) = msrc_title_by_cve.get(cve_id.as_str()) {
                humanize_msrc_title_ko(&msrc_hit.title, &msrc_hit.primary_product_name)
            } else {
                humanize_runtime_cve_title_ko(
                    &cve_id,
                    &sarif_title,
                    &weakness_class,
                    &pkg,
                    &lang,
                    &file_path,
                    cvss_val,
                    &producer,
                )
            };
            if let Some(ref q) = q_low {
                let blob = format!(
                    "{cve_id} {title_ko} {sarif_title} {repo} {pkg} {file_path} {rule_id} {weakness_class} {lang}"
                )
                .to_ascii_lowercase();
                if !blob.contains(q.as_str()) {
                    continue;
                }
            }
            if let Some(ref sl) = sev_filter {
                if sl != "all" && sev != *sl {
                    continue;
                }
            }
            runtime_cve_rows.push(json!({
                "cve_id": cve_id,
                "issue_id": issue_id,
                "rule_id": rule_id,
                "weakness_class": weakness_class,
                "title": title_ko,
                "title_ko": title_ko,
                "title_en": sarif_title,
                "severity": sev,
                "confidence": conf,
                "repo": repo,
                "file_path": file_path,
                "package": pkg,
                "language": lang,
                "producer": producer,
                "severity_rationale": rationale,
                "priority": pri,
                "known_exploited": kev,
                "cvss_score": if cvss_val > 0.0 { json!(cvss_val) } else { Value::Null },
                "source": "runtime-code-security",
                "operations_link": format!("/operations/code-security?item={}", encode_query_component(&issue_id))
            }));
        }
    }

    // Surface cloud-observed runtime CVEs (e.g. Defender for Cloud ARG securityresources)
    // even when local code-security scans have not run in a deployed environment.
    let mut remaining_cloud_cves: Vec<String> = runtime_cves
        .iter()
        .filter(|cid| !seen_rt_cves.contains(*cid))
        .cloned()
        .collect();
    remaining_cloud_cves.sort();
    for cve_id in remaining_cloud_cves {
        if !seen_rt_cves.insert(cve_id.clone()) {
            continue;
        }
        let defender = finding_facts::describe_defender_cve(
            &cve_id,
            ops_sec
                .get("defender_cve_findings")
                .and_then(|m| m.get(&cve_id)),
        );
        let (title_ko, title_en, sev, kev, cvss_val, pri) =
            if let Some(msrc_hit) = msrc_title_by_cve.get(cve_id.as_str()) {
                (
                    humanize_msrc_title_ko(&msrc_hit.title, &msrc_hit.primary_product_name),
                    msrc_hit.title.clone(),
                    msrc_hit.severity.to_ascii_lowercase(),
                    msrc_hit.exploit_status == "exploited",
                    msrc_hit.cvss_base_score,
                    msrc_hit.priority_tier.clone(),
                )
            } else {
                (
                    defender.title_ko.clone(),
                    defender.title_en.clone(),
                    defender.severity.clone(),
                    false,
                    0.0,
                    "P1".to_string(),
                )
            };
        if let Some(ref q) = q_low {
            let blob = format!(
                "{cve_id} {title_ko} {title_en} defender for cloud azure securityresources"
            )
            .to_ascii_lowercase();
            if !blob.contains(q.as_str()) {
                continue;
            }
        }
        if let Some(ref sl) = sev_filter {
            if sl != "all" && sev != *sl {
                continue;
            }
        }
        runtime_cve_rows.push(json!({
            "cve_id": cve_id,
            "issue_id": format!("defender:{cve_id}"),
            "rule_id": "defender-for-cloud-cve",
            "weakness_class": "cloud-defender-cve",
            "title": title_ko,
            "title_ko": title_ko,
            "title_en": title_en,
            "severity": sev,
            "confidence": "measured",
            "repo": "",
            "target": defender.target,
            "file_path": "",
            "package": "",
            "language": "",
            "producer": "Azure Defender for Cloud",
            "severity_rationale": "Observed via Azure Resource Graph Defender for Cloud securityresources",
            "priority": pri,
            "known_exploited": kev,
            "cvss_score": if cvss_val > 0.0 { json!(cvss_val) } else { Value::Null },
            "source": "defender-for-cloud",
            "operations_link": "/operations/vulnerability-risk"
        }));
    }

    runtime_cve_rows.sort_by_key(|v| {
        (
            severity_sort_rank(v.get("severity").and_then(Value::as_str).unwrap_or("low")),
            v.get("cve_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        )
    });
    runtime_cve_rows
}

/// How the CVEs found in this environment spread over severity and exploitation. The counts of the
/// published catalog say nothing about that.
/// Every CVE found here, as the CVE list shows it.
pub(super) fn detected_cve_entries(
    ops_sec: &Value,
    catalog: &MsrcCsafCatalogCache,
    known_runtime_cves: &HashSet<String>,
) -> Vec<Value> {
    let mut runtime_cves = known_runtime_cves.clone();
    let rows =
        collect_runtime_cve_rows_from_ops_security(ops_sec, catalog, None, None, &mut runtime_cves);
    let catalog_ids: HashSet<&str> = catalog.cves.iter().map(|c| c.cve_id.as_str()).collect();
    let mut found = build_extra_runtime_cve_entries(&rows, &catalog_ids, None, None);
    found.extend(
        query_msrc_cves_from_cache(
            catalog,
            &runtime_cves,
            None,
            None,
            None,
            None,
            true,
            usize::MAX,
            0,
        )
        .items,
    );
    found
}

pub(super) fn runtime_detected_facets(
    ops_sec: &Value,
    catalog: &MsrcCsafCatalogCache,
    known_runtime_cves: &HashSet<String>,
) -> Value {
    let found = detected_cve_entries(ops_sec, catalog, known_runtime_cves);
    let with = |key: &str, value: &str| {
        found.iter().filter(|c| c.get(key).and_then(Value::as_str) == Some(value)).count()
    };
    let disclosed = found
        .iter()
        .filter(|c| c.get("publicly_disclosed").and_then(Value::as_bool) == Some(true))
        .count();
    let (critical, high) = (with("severity", "critical"), with("severity", "high"));
    json!({
        "total": found.len(),
        "critical": critical,
        "high": high,
        "other": found.len() - critical - high,
        "exploited": with("exploit_status", "exploited"),
        "publicly_disclosed": disclosed
    })
}

pub(super) fn build_extra_runtime_cve_entries(
    runtime_cve_rows: &[Value],
    msrc_cve_ids: &HashSet<&str>,
    exploit: Option<&str>,
    priority: Option<&str>,
) -> Vec<Value> {
    let exp_filter = clean_opt(exploit).map(str::to_ascii_lowercase);
    let pri_filter = clean_opt(priority).map(str::to_ascii_uppercase);
    let mut extra_runtime_entries: Vec<Value> = Vec::new();

    for rc in runtime_cve_rows {
        let cid = rc.get("cve_id").and_then(Value::as_str).unwrap_or("");
        if cid.is_empty() || msrc_cve_ids.contains(cid) {
            continue;
        }
        let kev = rc
            .get("known_exploited")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let exploit_st = if kev { "exploited" } else { "unproven" };
        if let Some(ref e) = exp_filter {
            // All runtime-detected CVEs qualify as "urgent" advisories.
            if e != "all" && e != "urgent" && e != exploit_st {
                continue;
            }
        }
        let sev = rc
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("medium");
        let cvss = rc.get("cvss_score").and_then(Value::as_f64).unwrap_or(0.0);
        // The same rule as for the published list, so a CVE has one deadline wherever it is shown.
        let ptier = cve_priority_tier(sev, exploit_st, false, cvss);
        if pri_filter.as_deref().is_some_and(|p| p != "ALL" && ptier != p) {
            continue;
        }
        let sev_ko = match sev {
            "critical" => "긴급",
            "high" => "높음",
            "medium" => "보통",
            "low" => "낮음",
            _ => "미분류",
        };
        let repo = rc.get("repo").and_then(Value::as_str).unwrap_or("");
        let pkg = rc.get("package").and_then(Value::as_str).unwrap_or("");
        let fpath = rc.get("file_path").and_then(Value::as_str).unwrap_or("");
        let prod_label = if !repo.is_empty() && !pkg.is_empty() {
            format!("{repo} · {pkg}")
        } else if !pkg.is_empty() {
            pkg.to_string()
        } else if !repo.is_empty() && !fpath.is_empty() {
            format!("{repo} · {fpath}")
        } else if !fpath.is_empty() {
            fpath.to_string()
        } else if repo.is_empty() {
            let target = rc.get("target").and_then(Value::as_str).unwrap_or("");
            target.to_string()
        } else {
            repo.to_string()
        };
        let title_ko = rc
            .get("title_ko")
            .or_else(|| rc.get("title"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("오픈소스 종속성 보안 취약점");
        let title_en = rc
            .get("title_en")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(title_ko);
        let rationale = rc
            .get("severity_rationale")
            .and_then(Value::as_str)
            .unwrap_or("");
        let producer = rc
            .get("producer")
            .and_then(Value::as_str)
            .unwrap_or("Trivy");
        let from_defender = rc.get("source").and_then(Value::as_str) == Some("defender-for-cloud");
        let rem_text = if from_defender {
            format!(
                "Defender for Cloud가 {prod_label}에서 이 취약점을 탐지했습니다. Azure Portal의 Defender for Cloud 권장 사항에서 영향받는 구성 요소와 고정 버전을 확인한 뒤 업데이트하세요."
            )
        } else if !pkg.is_empty() {
            format!(
                "운영 코드 보안 스캔({producer})이 {repo} 저장소({fpath})의 {pkg} 패키지에서 실측 탐지했습니다.{} 최신 보안 패치 버전으로 업그레이드하고 회귀 검증하세요.",
                if rationale.is_empty() {
                    String::new()
                } else {
                    format!(" ({rationale})")
                }
            )
        } else {
            format!(
                "운영 코드 보안 스캔({producer})이 {repo} 저장소({fpath})에서 실측 탐지했습니다. 취약 종속성/코드를 보안 패치 버전으로 업데이트하세요."
            )
        };
        extra_runtime_entries.push(json!({
            "cve_id": cid,
            "tracking_id": rc.get("issue_id").and_then(Value::as_str).unwrap_or(""),
            "title": title_en,
            "title_ko": title_ko,
            "title_en": title_en,
            "severity": sev,
            "severity_ko": sev_ko,
            "cvss_base_score": finding_facts::known_cvss(cvss),
            "cvss_temporal_score": finding_facts::known_cvss(cvss),
            "cvss_vector": "",
            "exploit_status": exploit_st,
            "exploit_status_ko": if kev { "실제 악용 확인 (KEV)" } else { "런타임 스캐너 탐지" },
            "publicly_disclosed": false,
            "priority_tier": ptier,
            "due_days": remediation_deadline::days(ptier),
            "due_ko": remediation_deadline::label_ko(ptier),
            "severity_source": if from_defender { "defender" } else { "cvss" },
            "kev_watermark_alert": kev,
            "runtime_detected": true,
            "release_date": "",
            "source_url": "",
            "signature_verified": false,
            "primary_product_name": prod_label,
            "affected_products": if pkg.is_empty() { json!([]) } else { json!([pkg]) },
            "canonical_resource_types": [],
            "remediation_summary": rem_text,
            "recommended_actions": [],
            "operations_link": rc.get("operations_link").and_then(Value::as_str).unwrap_or("/operations/code-security"),
            "source": rc.get("source").and_then(Value::as_str).unwrap_or("runtime-code-security")
        }));
    }

    extra_runtime_entries
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum AdvisoryOsRequirement {
    Any,
    WindowsOs,
    WindowsWorkload {
        workload_label_ko: &'static str,
        keywords: &'static [&'static str],
    },
    LinuxOs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VmObservedOs {
    Windows,
    Linux,
    Unknown,
}

fn classify_advisory_os_requirement(
    primary_product: &str,
    title: &str,
    hints: &[String],
) -> AdvisoryOsRequirement {
    let mut parts = Vec::with_capacity(2 + hints.len());
    if !primary_product.trim().is_empty() {
        parts.push(primary_product.trim().to_ascii_lowercase());
    }
    if !title.trim().is_empty() {
        parts.push(title.trim().to_ascii_lowercase());
    }
    for h in hints {
        let low = h.trim().to_ascii_lowercase();
        if !low.is_empty() && low != "compute.vm" && !low.starts_with("msrc-prod-") {
            parts.push(low);
        }
    }
    let hay = parts.join(" ");
    if hay.is_empty() {
        return AdvisoryOsRequirement::Any;
    }

    // Keep explicitly cross-platform runtimes/services fail-closed.
    let cross_platform = hay.contains("sql server")
        || hay.contains(".net")
        || hay.contains("dotnet")
        || hay.contains("visual studio code")
        || hay.contains("microsoft edge")
        || hay.contains("powershell")
        || hay.contains("openssl")
        || hay.contains("azure cli")
        || hay.contains("kubernetes");
    if cross_platform
        && !hay.contains("sharepoint")
        && !hay.contains("exchange server")
        && !hay.contains("microsoft exchange")
        && !hay.contains("windows server")
        && !hay.contains("windows kernel")
    {
        return AdvisoryOsRequirement::Any;
    }

    if hay.contains("sharepoint") {
        return AdvisoryOsRequirement::WindowsWorkload {
            workload_label_ko: "Microsoft SharePoint",
            keywords: &["sharepoint", "spfarm", "spweb"],
        };
    }
    if hay.contains("exchange server") || hay.contains("microsoft exchange") {
        return AdvisoryOsRequirement::WindowsWorkload {
            workload_label_ko: "Microsoft Exchange Server",
            keywords: &["exchange", "exch"],
        };
    }
    if hay.contains("internet information services")
        || hay.contains("microsoft iis")
        || hay.contains("(iis)")
    {
        return AdvisoryOsRequirement::WindowsWorkload {
            workload_label_ko: "Microsoft IIS",
            keywords: &["iis", "inetpub"],
        };
    }
    if hay.contains("microsoft office")
        || hay.contains("microsoft excel")
        || hay.contains("microsoft word")
        || hay.contains("microsoft outlook")
        || hay.contains("microsoft powerpoint")
        || hay.contains("microsoft visio")
        || hay.contains("microsoft access")
        || hay.contains("microsoft publisher")
    {
        return AdvisoryOsRequirement::WindowsWorkload {
            workload_label_ko: "Microsoft Office",
            keywords: &["office", "excel", "outlook"],
        };
    }
    if hay.contains("windows server")
        || hay.contains("windows 10")
        || hay.contains("windows 11")
        || hay.contains("windows kernel")
        || hay.contains("microsoft windows")
        || hay.contains("win32k")
        || hay.contains("windows defender")
        || hay.contains("windows hyper-v")
        || hay.contains("windows dns")
        || hay.contains("windows dhcp")
        || hay.contains("windows remote desktop")
        || hay.contains("active directory domain services")
        || hay.starts_with("windows ")
        || hay.contains(" windows ")
    {
        return AdvisoryOsRequirement::WindowsOs;
    }
    if is_non_azure_endpoint_or_appliance_advisory(&hay) {
        return AdvisoryOsRequirement::Any;
    }

    if hay.contains("linux kernel")
        || contains_word_token(&hay, "ubuntu")
        || contains_word_token(&hay, "debian")
        || hay.contains("red hat")
        || contains_word_token(&hay, "rhel")
        || contains_word_token(&hay, "suse")
        || contains_word_token(&hay, "centos")
        || contains_word_token(&hay, "rocky linux")
        || contains_word_token(&hay, "almalinux")
        || contains_word_token(&hay, "oracle linux")
        || contains_word_token(&hay, "alpine linux")
        || hay.contains("cbl-mariner")
        || hay.contains("azure linux")
        || contains_word_token(&hay, "mariner")
    {
        return AdvisoryOsRequirement::LinuxOs;
    }

    AdvisoryOsRequirement::Any
}

fn arm_vm_inner_props(props: &Value) -> &Value {
    props
        .get("properties")
        .filter(|v| v.is_object())
        .unwrap_or(props)
}

fn detect_vm_observed_os(live_props: Option<&Value>) -> VmObservedOs {
    let Some(outer) = live_props else {
        return VmObservedOs::Unknown;
    };
    let inner = arm_vm_inner_props(outer);
    for props in [inner, outer] {
        if let Some(os_type) = props
            .pointer("/storageProfile/osDisk/osType")
            .and_then(Value::as_str)
        {
            let low = os_type.trim().to_ascii_lowercase();
            if low.contains("windows") {
                return VmObservedOs::Windows;
            }
            if low.contains("linux") {
                return VmObservedOs::Linux;
            }
        }
        if props.pointer("/osProfile/windowsConfiguration").is_some() {
            return VmObservedOs::Windows;
        }
        if props.pointer("/osProfile/linuxConfiguration").is_some() {
            return VmObservedOs::Linux;
        }
        let img_blob = format!(
            "{} {} {}",
            props
                .pointer("/storageProfile/imageReference/publisher")
                .and_then(Value::as_str)
                .unwrap_or(""),
            props
                .pointer("/storageProfile/imageReference/offer")
                .and_then(Value::as_str)
                .unwrap_or(""),
            props
                .pointer("/storageProfile/imageReference/sku")
                .and_then(Value::as_str)
                .unwrap_or(""),
        )
        .to_ascii_lowercase();
        if img_blob.contains("windows") || img_blob.contains("microsoftwindows") {
            return VmObservedOs::Windows;
        }
        if img_blob.contains("canonical")
            || img_blob.contains("ubuntu")
            || img_blob.contains("redhat")
            || img_blob.contains("debian")
            || img_blob.contains("suse")
            || img_blob.contains("linux")
            || img_blob.contains("rocky")
            || img_blob.contains("almalinux")
            || img_blob.contains("mariner")
        {
            return VmObservedOs::Linux;
        }
    }
    VmObservedOs::Unknown
}

fn vm_matches_workload_keywords(
    res: &ObservedOntologyResource,
    live_props: Option<&Value>,
    keywords: &[&str],
) -> bool {
    let mut hay = format!(
        "{} {}",
        res.name.to_ascii_lowercase(),
        res.resource_group.to_ascii_lowercase()
    );
    if let Some(outer) = live_props {
        let inner = arm_vm_inner_props(outer);
        for props in [inner, outer] {
            for ptr in [
                "/storageProfile/imageReference/offer",
                "/storageProfile/imageReference/sku",
                "/storageProfile/imageReference/publisher",
                "/osProfile/computerName",
            ] {
                if let Some(s) = props.pointer(ptr).and_then(Value::as_str) {
                    hay.push(' ');
                    hay.push_str(&s.to_ascii_lowercase());
                }
            }
            if let Some(tags) = props.get("tags").and_then(Value::as_object) {
                for (k, v) in tags {
                    hay.push(' ');
                    hay.push_str(&k.to_ascii_lowercase());
                    if let Some(vs) = v.as_str() {
                        hay.push(' ');
                        hay.push_str(&vs.to_ascii_lowercase());
                    }
                }
            }
        }
    }
    keywords.iter().any(|kw| hay.contains(kw))
}

fn apply_os_workload_vm_scope(
    obs_ev: &mut Value,
    onto_index: &GovernanceOntologyIndex,
    hints: &[String],
    os_req: &AdvisoryOsRequirement,
    max_obs_items: usize,
) {
    let mut norm_hints: Vec<String> = Vec::new();
    let mut hint_canon_mask = 0u64;
    for raw in hints {
        let hint = raw.trim().to_ascii_lowercase();
        if hint.is_empty()
            || hint == "azure.resource"
            || hint == "all"
            || hint == "resource"
            || hint.contains("current-resourcetype")
        {
            continue;
        }
        hint_canon_mask |= compute_hint_canon_mask(&hint);
        norm_hints.push(hint);
    }
    if norm_hints.is_empty() {
        return;
    }

    let mut excluded_linux_vms = 0usize;
    let mut excluded_windows_vms = 0usize;
    let mut total_matched = 0usize;
    let mut workload_priority_matches: Vec<Value> = Vec::new();
    let mut standard_matches: Vec<Value> = Vec::new();

    let matching = onto_index.of_types(|low, mask| {
        (mask & hint_canon_mask) != 0
            || norm_hints.iter().any(|h| resource_type_matches_token(low, h))
    });
    for (i, res) in matching {
        if is_compute_vm_resource_type(&res.resource_type_low) {
            let live_props = onto_index.live_props.get(&i);
            let vm_os = detect_vm_observed_os(live_props);
            match (os_req, vm_os) {
                (
                    AdvisoryOsRequirement::WindowsOs | AdvisoryOsRequirement::WindowsWorkload { .. },
                    VmObservedOs::Linux,
                ) => {
                    excluded_linux_vms += 1;
                    continue;
                }
                (AdvisoryOsRequirement::LinuxOs, VmObservedOs::Windows) => {
                    excluded_windows_vms += 1;
                    continue;
                }
                _ => {}
            }

            total_matched += 1;
            let (is_workload_hit, reason_ko) = match (os_req, vm_os) {
                (
                    AdvisoryOsRequirement::WindowsWorkload {
                        workload_label_ko,
                        keywords,
                    },
                    VmObservedOs::Windows,
                ) => {
                    if vm_matches_workload_keywords(res, live_props, keywords) {
                        (
                            true,
                            format!(
                                "Windows VM · {workload_label_ko} 관련 메타데이터 매칭 (패치 버전 확인 필요)"
                            ),
                        )
                    } else {
                        (
                            false,
                            format!(
                                "Windows VM 호스트 후보 ({workload_label_ko} 설치 여부·패치 버전 확인 필요)"
                            ),
                        )
                    }
                }
                (AdvisoryOsRequirement::WindowsOs, VmObservedOs::Windows) => (
                    false,
                    "Windows VM OS 실측 매칭 후보 (게스트 패치 버전 확인 필요)".to_string(),
                ),
                (AdvisoryOsRequirement::LinuxOs, VmObservedOs::Linux) => (
                    false,
                    "Linux VM OS 실측 매칭 후보 (커널·패키지 패치 버전 확인 필요)".to_string(),
                ),
                (_, VmObservedOs::Unknown) => (
                    false,
                    "VM OS 미측정 후보 (게스트 OS·워크로드 설치 여부 확인 필요)".to_string(),
                ),
                _ => (
                    false,
                    "구독 인벤토리 매칭 후보 (상세 속성 확인 대기)".to_string(),
                ),
            };

            let row = json!({
                "resource_id": res.id,
                "name": res.name,
                "resource_type": res.resource_type,
                "resource_group": res.resource_group,
                "subscription_id": res.subscription_id,
                "verdict": "candidate",
                "reason_ko": reason_ko,
                "ontology_link": format!("/governance/ontology?item={}", encode_query_component(&res.id))
            });
            if is_workload_hit {
                if workload_priority_matches.len() < max_obs_items {
                    workload_priority_matches.push(row);
                }
            } else if standard_matches.len() < max_obs_items {
                standard_matches.push(row);
            }
        } else {
            total_matched += 1;
            if standard_matches.len() < max_obs_items {
                standard_matches.push(json!({
                    "resource_id": res.id,
                    "name": res.name,
                    "resource_type": res.resource_type,
                    "resource_group": res.resource_group,
                    "subscription_id": res.subscription_id,
                    "verdict": "candidate",
                    "reason_ko": "구독 인벤토리 매칭 후보 (상세 속성 확인 대기)",
                    "ontology_link": format!("/governance/ontology?item={}", encode_query_component(&res.id))
                }));
            }
        }
    }

    let excluded_total = excluded_linux_vms + excluded_windows_vms;
    let mut matched = workload_priority_matches;
    if matched.len() < max_obs_items {
        matched.extend(standard_matches.into_iter().take(max_obs_items - matched.len()));
    }

    let scope_reason_ko: Option<String> = if total_matched == 0 && excluded_total > 0 {
        match os_req {
            AdvisoryOsRequirement::WindowsWorkload {
                workload_label_ko, ..
            } => Some(format!(
                "구독 내 가상 머신 {excluded_linux_vms}대가 모두 Linux OS로 확인되었고 Windows/{workload_label_ko} 호스트가 없어 해당 없음으로 분류했습니다."
            )),
            AdvisoryOsRequirement::WindowsOs => Some(format!(
                "구독 내 가상 머신 {excluded_linux_vms}대가 모두 Linux OS로 확인되어 Windows OS 대상 취약점에 해당하지 않습니다."
            )),
            AdvisoryOsRequirement::LinuxOs => Some(format!(
                "구독 내 가상 머신 {excluded_windows_vms}대가 모두 Windows OS로 확인되어 Linux OS 대상 취약점에 해당하지 않습니다."
            )),
            AdvisoryOsRequirement::Any => None,
        }
    } else if excluded_total > 0 {
        if excluded_linux_vms > 0 {
            Some(format!(
                "실측 OS 확인으로 비대상 Linux VM {excluded_linux_vms}대를 제외하고 영향 가능 후보 {total_matched}건을 선별했습니다."
            ))
        } else {
            Some(format!(
                "실측 OS 확인으로 비대상 Windows VM {excluded_windows_vms}대를 제외하고 영향 가능 후보 {total_matched}건을 선별했습니다."
            ))
        }
    } else {
        None
    };

    if let Some(obj) = obs_ev.as_object_mut() {
        let new_tier = if total_matched > 0 {
            "partially_observed"
        } else if onto_index.db_measured && !onto_index.resources.is_empty() {
            "not_in_scope"
        } else {
            "unobservable_manual"
        };
        obj.insert("observability_tier".to_string(), Value::String(new_tier.to_string()));
        obj.insert("matched_resources".to_string(), Value::Array(matched.clone()));
        obj.insert("truncated".to_string(), Value::Bool(total_matched > max_obs_items));
        if excluded_total > 0 {
            obj.insert("excluded_by_os_count".to_string(), json!(excluded_total));
        }
        if let Some(reason) = scope_reason_ko {
            obj.insert("scope_reason_ko".to_string(), Value::String(reason));
        }
        if let Some(sum) = obj.get_mut("summary").and_then(Value::as_object_mut) {
            sum.insert("matched_total".to_string(), json!(total_matched));
            sum.insert("unverified_candidate_count".to_string(), json!(matched.len()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_ontology(resources: Vec<ObservedOntologyResource>) -> GovernanceOntologyIndex {
        let mut by_id = HashMap::with_capacity(resources.len());
        for (i, r) in resources.iter().enumerate() {
            by_id.insert(r.id.clone(), i);
        }
        GovernanceOntologyIndex {
            resources,
            by_id,
            type_index: Default::default(),
            live_props: HashMap::new(),
            latest_updated_secs: 1_796_000_000,
            db_measured: true,
        }
    }

    fn sample_vm_resource() -> ObservedOntologyResource {
        ObservedOntologyResource {
            id: "/subscriptions/sub-1/resourceGroups/rg-prod/providers/Microsoft.Compute/virtualMachines/vm-01".to_string(),
            name: "vm-01".to_string(),
            resource_type: "Microsoft.Compute/virtualMachines".to_string(),
            resource_type_low: "microsoft.compute/virtualmachines".to_string(),
            resource_group: "rg-prod".to_string(),
            subscription_id: "sub-1".to_string(),
        }
    }

    #[test]
    fn msrc_assessment_never_marks_unconfirmed_kev_as_failed() {
        let state = classify_msrc_advisory_state(
            false,
            "critical",
            "exploited",
            true,
            "unobservable_manual",
            false,
            None,
        );
        assert_ne!(state.satisfaction, "failed");
        assert_ne!(state.satisfaction, "violated");
        assert_eq!(state.satisfaction, "unverified");
        assert_eq!(state.assessment_state, "interview_required");
        assert_eq!(state.enablement_mode, "shadow");
        assert!(state.needs_interview);
        assert!(state.in_scope);
    }

    #[test]
    fn msrc_assessment_marks_runtime_detected_as_auto_violated_even_with_stale_interview() {
        let stale_iv = json!({
            "selected_choices": ["patched_verified"],
            "note": "patched last week"
        });
        let state = classify_msrc_advisory_state(
            true,
            "high",
            "unproven",
            false,
            "auto_observed",
            false,
            Some(&stale_iv),
        );
        assert_eq!(state.satisfaction, "violated");
        assert_eq!(state.assessment_state, "auto_violated");
        assert_eq!(state.automation_tier, "automated");
        assert_eq!(state.enablement_mode, "enforce");
        assert!(!state.needs_interview);
        assert!(state.in_scope);
    }

    #[test]
    fn msrc_assessment_respects_operator_interview_choices() {
        let patched = json!({ "selected_choices": ["patched_verified"] });
        let s_patched = classify_msrc_advisory_state(
            false,
            "critical",
            "exploited",
            false,
            "partially_observed",
            true,
            Some(&patched),
        );
        assert_eq!(s_patched.satisfaction, "satisfied");
        assert_eq!(s_patched.assessment_state, "operator_interviewed");
        assert!(s_patched.in_scope);

        let not_aff = json!({ "selected_choices": ["not_affected_component"] });
        let s_not_aff = classify_msrc_advisory_state(
            false,
            "high",
            "exploited",
            false,
            "partially_observed",
            true,
            Some(&not_aff),
        );
        assert_eq!(s_not_aff.satisfaction, "not_applicable");
        assert_eq!(s_not_aff.assessment_state, "operator_interviewed");
        assert!(!s_not_aff.in_scope);

        let mitigated = json!({ "selected_choices": ["mitigation_applied"] });
        let s_mit = classify_msrc_advisory_state(
            false,
            "high",
            "exploited",
            false,
            "unobservable_manual",
            false,
            Some(&mitigated),
        );
        assert_eq!(s_mit.satisfaction, "mitigated");
        assert_eq!(s_mit.assessment_state, "operator_interviewed");

        let scheduled = json!({ "selected_choices": ["remediation_scheduled"] });
        let s_sched = classify_msrc_advisory_state(
            false,
            "critical",
            "exploited",
            false,
            "partially_observed",
            true,
            Some(&scheduled),
        );
        assert_eq!(s_sched.satisfaction, "unverified");
        assert_eq!(s_sched.assessment_state, "operator_interviewed");
        assert!(s_sched.in_scope);
    }

    #[test]
    fn an_answer_reads_as_the_least_favourable_choice_it_contains() {
        let answer = |choices: &[&str]| json!({ "selected_choices": choices });
        for (key, choices, expected) in [
            ("wara", &["implemented_verified"][..], "satisfied"),
            ("wara", &["partial_with_mitigation"], "mitigated"),
            ("mcsb", &["planned_remediation"], "violated"),
            ("caf", &["not_applicable_scope"], "not_applicable"),
            ("waf", &["implemented_verified", "planned_remediation"], "violated"),
            ("msrc", &["patched_verified", "remediation_scheduled"], "unverified"),
            // A note without a choice states no result, and a maturity answer has no rule to judge it.
            ("msrc", &[], "unknown"),
            ("wara", &[], "unknown"),
            ("golive", &["GOLIVE-01-1"], "unknown"),
        ] {
            assert_eq!(interview_satisfaction(key, &answer(choices)), expected, "{key} {choices:?}");
        }
    }

    #[test]
    fn msrc_assessment_only_marks_not_in_scope_when_canonical_resource_types_present() {
        let onto = sample_ontology(vec![sample_vm_resource()]);
        let empty_iv = Map::new();

        // Free-text guest product with empty canonical_resource_types MUST fail-closed (not not_in_scope)
        let dotnet_item = json!({
            "cve_id": "CVE-2026-142748",
            "severity": "critical",
            "exploit_status": "exploited",
            "publicly_disclosed": false,
            "runtime_detected": false,
            "primary_product_name": ".NET Framework",
            "affected_products": [],
            "canonical_resource_types": []
        });
        let b_dotnet = build_msrc_advisory_assessment(&dotnet_item, &onto, &empty_iv, 12);
        assert_eq!(b_dotnet.obs_tier, "unobservable_manual");
        assert_eq!(b_dotnet.state.assessment_state, "interview_required");
        assert_eq!(b_dotnet.state.satisfaction, "unverified");
        assert!(b_dotnet.state.in_scope);

        // Concrete cloud resource type absent from ontology -> legitimately not_in_scope
        let aks_item = json!({
            "cve_id": "CVE-2026-99001",
            "severity": "critical",
            "exploit_status": "exploited",
            "publicly_disclosed": false,
            "runtime_detected": false,
            "primary_product_name": "Azure Kubernetes Service",
            "affected_products": [],
            "canonical_resource_types": ["kubernetes-cluster"]
        });
        let b_aks = build_msrc_advisory_assessment(&aks_item, &onto, &empty_iv, 12);
        assert_eq!(b_aks.obs_tier, "not_in_scope");
        assert_eq!(b_aks.state.assessment_state, "not_in_scope");
        assert_eq!(b_aks.state.satisfaction, "not_applicable");
        assert_eq!(b_aks.state.automation_tier, "manual_evidence");
        assert!(!b_aks.state.in_scope);

        // Concrete VM resource type present in ontology -> partially_observed + interview_required
        let vm_item = json!({
            "cve_id": "CVE-2026-33824",
            "severity": "high",
            "exploit_status": "exploited",
            "publicly_disclosed": false,
            "runtime_detected": false,
            "primary_product_name": "Windows Server 2019",
            "affected_products": ["MSRC-PROD-2D77562E530E"],
            "canonical_resource_types": ["compute.vm"]
        });
        let b_vm = build_msrc_advisory_assessment(&vm_item, &onto, &empty_iv, 12);
        assert_eq!(b_vm.obs_tier, "partially_observed");
        assert_eq!(b_vm.state.assessment_state, "interview_required");
        assert_eq!(b_vm.state.automation_tier, "semi_automated");
        assert_eq!(b_vm.state.satisfaction, "unverified");
    }

    #[test]
    fn msrc_assessment_unifies_extra_runtime_cves_for_urgent_filter() {
        let rows = vec![
            json!({
                "cve_id": "CVE-2026-77701",
                "issue_id": "iss-1",
                "title_ko": "openssl 취약점",
                "title_en": "OpenSSL vuln",
                "severity": "high",
                "repo": "demo-repo",
                "package": "openssl",
                "file_path": "Cargo.lock",
                "producer": "Trivy",
                "known_exploited": false,
                "cvss_score": 8.1
            }),
            json!({
                "cve_id": "CVE-2026-33824",
                "issue_id": "iss-2",
                "title_ko": "이미 MSRC에 존재",
                "severity": "critical"
            }),
        ];
        let mut msrc_ids = HashSet::new();
        msrc_ids.insert("CVE-2026-33824");
        let extra = build_extra_runtime_cve_entries(&rows, &msrc_ids, Some("urgent"), None);
        assert_eq!(extra.len(), 1);
        assert_eq!(extra[0]["cve_id"], "CVE-2026-77701");
        assert_eq!(extra[0]["runtime_detected"], true);
    }

    #[test]
    fn collect_runtime_cve_rows_includes_cloud_defender_cves_when_code_scan_empty() {
        let ops_sec = json!({ "measurement_status": "measured", "code_security_issues": [] });
        let empty_catalog = MsrcCsafCatalogCache {
            source_revision: "test".to_string(),
            advisories_digest: "test".to_string(),
            crosswalk_digest: "test".to_string(),
            loaded_at_unix: 0,
            total_advisories: 0,
            exploited_count: 0,
            publicly_disclosed_count: 0,
            critical_count: 0,
            high_count: 0,
            medium_count: 0,
            low_count: 0,
            product_mapping_count: 0,
            cves: Vec::new(),
        };
        let mut runtime_cves = HashSet::new();
        runtime_cves.insert("CVE-2026-125634".to_string());
        let rows = collect_runtime_cve_rows_from_ops_security(
            &ops_sec,
            &empty_catalog,
            None,
            None,
            &mut runtime_cves,
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["cve_id"], "CVE-2026-125634");
        assert_eq!(rows[0]["source"], "defender-for-cloud");
        let empty_msrc = HashSet::new();
        let extra = build_extra_runtime_cve_entries(&rows, &empty_msrc, None, None);
        assert_eq!(extra.len(), 1);
        assert_eq!(extra[0]["cve_id"], "CVE-2026-125634");
        assert_eq!(extra[0]["runtime_detected"], true);

        let facets = runtime_detected_facets(&ops_sec, &empty_catalog, &runtime_cves);
        let sum = ["critical", "high", "other"].iter().filter_map(|k| facets[k].as_u64()).sum::<u64>();
        assert_eq!((facets["total"].as_u64(), sum), (Some(1), 1), "every found CVE has one bar");
    }

    #[test]
    fn msrc_assessment_infers_explicit_azure_paas_not_in_scope_while_keeping_guest_runtime_fail_closed()
    {
        let onto = sample_ontology(vec![sample_vm_resource()]);
        let empty_iv = Map::new();

        // Explicit Azure PaaS service absent from subscription -> accurately marked not_in_scope
        let apim_item = json!({
            "cve_id": "CVE-2026-139934",
            "severity": "critical",
            "exploit_status": "exploited",
            "publicly_disclosed": false,
            "runtime_detected": false,
            "primary_product_name": "Azure API Management",
            "affected_products": [],
            "canonical_resource_types": []
        });
        let b_apim = build_msrc_advisory_assessment(&apim_item, &onto, &empty_iv, 12);
        assert_eq!(b_apim.obs_tier, "not_in_scope");
        assert_eq!(b_apim.state.assessment_state, "not_in_scope");
        assert_eq!(b_apim.state.satisfaction, "not_applicable");
        assert!(!b_apim.state.in_scope);

        // Generic runtime library (.NET Framework) -> never falsely marked not_in_scope
        assert!(infer_canonical_azure_resource_types(".NET Framework", &[]).is_empty());
        assert_eq!(
            infer_canonical_azure_resource_types("Azure Service Bus", &[]),
            vec!["service-bus-namespace".to_string()]
        );
    }

    #[test]
    fn msrc_assessment_never_matches_resource_group_substring_as_aks_or_leaks_repo_name() {
        let rg_with_aks = ObservedOntologyResource {
            id: "/subscriptions/sub-1/resourceGroups/rg-fdaiaks-example".to_string(),
            name: "rg-fdaiaks-example".to_string(),
            resource_type: "resource-group".to_string(),
            resource_type_low: "resource-group".to_string(),
            resource_group: "rg-fdaiaks-example".to_string(),
            subscription_id: "sub-1".to_string(),
        };
        let pg_in_aks_rg = ObservedOntologyResource {
            id: "/subscriptions/sub-1/resourceGroups/rg-fdaiaks-example/providers/Microsoft.DBforPostgreSQL/flexibleServers/psql-fdaiaks-example-000000".to_string(),
            name: "psql-fdaiaks-example-000000".to_string(),
            resource_type: "postgresql-server".to_string(),
            resource_type_low: "postgresql-server".to_string(),
            resource_group: "rg-fdaiaks-example".to_string(),
            subscription_id: "sub-1".to_string(),
        };
        assert!(
            !resource_matches_type_hint(&rg_with_aks, "aks"),
            "resource-group named rg-fdaiaks-* must not match AKS hint"
        );
        assert!(
            !resource_matches_type_hint(&pg_in_aks_rg, "kubernetes-cluster"),
            "postgresql-server inside rg-fdaiaks-* must not match kubernetes-cluster hint"
        );

        let aks_pool = ObservedOntologyResource {
            id: "/subscriptions/sub-1/resourceGroups/rg-fdaiaks-example/providers/Microsoft.ContainerService/managedClusters/aks-01/agentPools/nodepool1".to_string(),
            name: "nodepool1".to_string(),
            resource_type: "kubernetes-node-pool".to_string(),
            resource_type_low: "kubernetes-node-pool".to_string(),
            resource_group: "rg-fdaiaks-example".to_string(),
            subscription_id: "sub-1".to_string(),
        };
        let onto = sample_ontology(vec![rg_with_aks, pg_in_aks_rg, aks_pool]);
        let empty_iv = Map::new();
        let rt_code_sec_item = json!({
            "cve_id": "CVE-2026-112393",
            "severity": "critical",
            "exploit_status": "unproven",
            "publicly_disclosed": false,
            "runtime_detected": true,
            "source": "runtime-code-security",
            "primary_product_name": "aks-store-demo · pillow==12.2.0",
            "affected_products": ["pillow==12.2.0"],
            "canonical_resource_types": []
        });
        let assessed = build_msrc_advisory_assessment(&rt_code_sec_item, &onto, &empty_iv, 12);
        assert_eq!(assessed.state.assessment_state, "auto_violated");
        let matched = assessed.observation_evidence["matched_resources"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(matched.len(), 1, "must record only the detected repo/pkg target");
        assert_eq!(matched[0]["name"], "aks-store-demo · pillow==12.2.0");
        assert_eq!(matched[0]["verdict"], "violated");
    }

    #[test]
    fn msrc_assessment_marks_sharepoint_cve_not_in_scope_on_linux_only_vms_and_excludes_vm_aux() {
        let linux_vm_1 = ObservedOntologyResource {
            id: "/subscriptions/sub-1/resourceGroups/rg-prod/providers/Microsoft.Compute/virtualMachines/vm-linux-01".to_string(),
            name: "vm-linux-01".to_string(),
            resource_type: "compute.vm".to_string(),
            resource_type_low: "compute.vm".to_string(),
            resource_group: "rg-prod".to_string(),
            subscription_id: "sub-1".to_string(),
        };
        let linux_vm_2 = ObservedOntologyResource {
            id: "/subscriptions/sub-1/resourceGroups/rg-prod/providers/Microsoft.Compute/virtualMachines/vm-linux-02".to_string(),
            name: "vm-linux-02".to_string(),
            resource_type: "compute.vm".to_string(),
            resource_type_low: "compute.vm".to_string(),
            resource_group: "rg-prod".to_string(),
            subscription_id: "sub-1".to_string(),
        };
        let aux_run_cmd = ObservedOntologyResource {
            id: "/subscriptions/sub-1/resourceGroups/rg-prod/providers/Microsoft.Compute/virtualMachines/vm-linux-01/runCommands/rc-1".to_string(),
            name: "rc-1".to_string(),
            resource_type: "compute.vm-run-command".to_string(),
            resource_type_low: "compute.vm-run-command".to_string(),
            resource_group: "rg-prod".to_string(),
            subscription_id: "sub-1".to_string(),
        };
        let aux_ext = ObservedOntologyResource {
            id: "/subscriptions/sub-1/resourceGroups/rg-prod/providers/Microsoft.Compute/virtualMachines/vm-linux-01/extensions/ama".to_string(),
            name: "ama".to_string(),
            resource_type: "compute.vm-extension".to_string(),
            resource_type_low: "compute.vm-extension".to_string(),
            resource_group: "rg-prod".to_string(),
            subscription_id: "sub-1".to_string(),
        };
        let aux_sched = ObservedOntologyResource {
            id: "/subscriptions/sub-1/resourceGroups/rg-prod/providers/Microsoft.DevTestLab/schedules/shutdown-computevm-vm-linux-01".to_string(),
            name: "shutdown-computevm-vm-linux-01".to_string(),
            resource_type: "compute.vm-shutdown-schedule".to_string(),
            resource_type_low: "compute.vm-shutdown-schedule".to_string(),
            resource_group: "rg-prod".to_string(),
            subscription_id: "sub-1".to_string(),
        };

        let mut onto = sample_ontology(vec![linux_vm_1, linux_vm_2, aux_run_cmd, aux_ext, aux_sched]);
        let linux_props_flat = json!({
            "storageProfile": {
                "osDisk": { "osType": "Linux" },
                "imageReference": { "publisher": "Canonical", "offer": "ubuntu-24_04-lts", "sku": "server" }
            }
        });
        let linux_props_nested = json!({
            "tags": { "workload": "native-sdk" },
            "properties": {
                "osProfile": { "linuxConfiguration": { "disablePasswordAuthentication": true } },
                "storageProfile": {
                    "osDisk": { "osType": "Linux" },
                    "imageReference": { "publisher": "Canonical", "offer": "ubuntu-24_04-lts", "sku": "server" }
                }
            }
        });
        onto.live_props.insert(0, linux_props_flat);
        onto.live_props.insert(1, linux_props_nested);
        let empty_iv = Map::new();

        let sp_cve = json!({
            "cve_id": "CVE-2026-58644",
            "title": "Microsoft SharePoint Remote Code Execution Vulnerability",
            "severity": "critical",
            "exploit_status": "unproven",
            "publicly_disclosed": true,
            "runtime_detected": false,
            "primary_product_name": "Microsoft SharePoint Enterprise Server 2016",
            "affected_products": [],
            "canonical_resource_types": ["compute.vm"]
        });
        let assessed = build_msrc_advisory_assessment(&sp_cve, &onto, &empty_iv, 12);
        assert_eq!(assessed.obs_tier, "not_in_scope");
        assert_eq!(assessed.state.assessment_state, "not_in_scope");
        assert_eq!(assessed.state.satisfaction, "not_applicable");
        assert!(!assessed.state.in_scope);
        assert!(!assessed.state.needs_interview);
        assert_eq!(assessed.observation_evidence["summary"]["matched_total"], 0);
        assert_eq!(assessed.observation_evidence["excluded_by_os_count"], 2);
        let scope_reason = assessed.observation_evidence["scope_reason_ko"]
            .as_str()
            .unwrap_or("");
        assert!(scope_reason.contains("Linux OS") && scope_reason.contains("SharePoint"));

        // Linux CVE must match only the 2 compute.vm resources, never the 3 vm-* auxiliary resources.
        let linux_cve = json!({
            "cve_id": "CVE-2026-90002",
            "title": "Ubuntu Linux Kernel Elevation of Privilege",
            "severity": "high",
            "exploit_status": "unproven",
            "publicly_disclosed": false,
            "runtime_detected": false,
            "primary_product_name": "Ubuntu 24.04 LTS",
            "affected_products": [],
            "canonical_resource_types": ["compute.vm"]
        });
        let linux_assessed = build_msrc_advisory_assessment(&linux_cve, &onto, &empty_iv, 12);
        assert_eq!(linux_assessed.obs_tier, "partially_observed");
        assert_eq!(linux_assessed.observation_evidence["summary"]["matched_total"], 2);
    }

    #[test]
    fn msrc_assessment_matches_windows_vms_and_prioritizes_workload_metadata() {
        let linux_vm = ObservedOntologyResource {
            id: "/subscriptions/sub-1/resourceGroups/rg-prod/providers/Microsoft.Compute/virtualMachines/vm-linux".to_string(),
            name: "vm-linux".to_string(),
            resource_type: "compute.vm".to_string(),
            resource_type_low: "compute.vm".to_string(),
            resource_group: "rg-prod".to_string(),
            subscription_id: "sub-1".to_string(),
        };
        let win_plain_vm = ObservedOntologyResource {
            id: "/subscriptions/sub-1/resourceGroups/rg-prod/providers/Microsoft.Compute/virtualMachines/vm-win-app".to_string(),
            name: "vm-win-app".to_string(),
            resource_type: "compute.vm".to_string(),
            resource_type_low: "compute.vm".to_string(),
            resource_group: "rg-prod".to_string(),
            subscription_id: "sub-1".to_string(),
        };
        let win_sp_vm = ObservedOntologyResource {
            id: "/subscriptions/sub-1/resourceGroups/rg-collab/providers/Microsoft.Compute/virtualMachines/vm-sharepoint-01".to_string(),
            name: "vm-sharepoint-01".to_string(),
            resource_type: "compute.vm".to_string(),
            resource_type_low: "compute.vm".to_string(),
            resource_group: "rg-collab".to_string(),
            subscription_id: "sub-1".to_string(),
        };
        let mut onto = sample_ontology(vec![linux_vm, win_plain_vm, win_sp_vm]);
        onto.live_props.insert(
            0,
            json!({ "storageProfile": { "osDisk": { "osType": "Linux" } } }),
        );
        onto.live_props.insert(
            1,
            json!({ "storageProfile": { "osDisk": { "osType": "Windows" } } }),
        );
        onto.live_props.insert(
            2,
            json!({ "storageProfile": { "osDisk": { "osType": "Windows" } }, "tags": { "app": "sharepoint" } }),
        );
        let empty_iv = Map::new();
        let sp_cve = json!({
            "cve_id": "CVE-2026-58644",
            "title": "Microsoft SharePoint Remote Code Execution Vulnerability",
            "severity": "critical",
            "exploit_status": "unproven",
            "publicly_disclosed": true,
            "runtime_detected": false,
            "primary_product_name": "Microsoft SharePoint Enterprise Server 2016",
            "affected_products": [],
            "canonical_resource_types": ["compute.vm"]
        });
        let assessed = build_msrc_advisory_assessment(&sp_cve, &onto, &empty_iv, 12);
        assert_eq!(assessed.obs_tier, "partially_observed");
        assert_eq!(assessed.observation_evidence["summary"]["matched_total"], 2);
        assert_eq!(assessed.observation_evidence["excluded_by_os_count"], 1);
        let matched = assessed.observation_evidence["matched_resources"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(matched.len(), 2);
        assert_eq!(matched[0]["name"], "vm-sharepoint-01");
        assert!(matched[0]["reason_ko"].as_str().unwrap_or("").contains("메타데이터 매칭"));
        assert_eq!(matched[1]["name"], "vm-win-app");
        assert!(matched[1]["reason_ko"].as_str().unwrap_or("").contains("호스트 후보"));
    }

    #[test]
    fn msrc_remediation_normalizes_bare_kb_digits_and_prefers_descriptive_text() {
        let (summary, kbs) = normalize_msrc_remediation(
            &["5002880"],
            "Microsoft SharePoint Enterprise Server 2016",
        );
        assert_eq!(kbs, vec!["KB5002880".to_string()]);
        assert!(summary.contains("KB5002880"));
        assert!(summary.contains("SharePoint"));
        assert_ne!(summary.trim(), "5002880");

        let (summary2, kbs2) = normalize_msrc_remediation(
            &["5002880", "Install Microsoft security update KB5002880 and restart IIS."],
            "Microsoft SharePoint",
        );
        assert_eq!(kbs2, vec!["KB5002880".to_string()]);
        assert_eq!(summary2, "Install Microsoft security update KB5002880 and restart IIS.");
    }
}
