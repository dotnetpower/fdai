// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Submodule `security_csaf_catalog_p2` split from `repos::governance` for SRP compliance.

#[allow(unused_imports)]
use super::*;

pub async fn fetch_security_unknown_vulns(db: &DbHandle) -> Value {
    let cs = load_code_security_governance_async().await;

    let conf_sql = "SELECT COALESCE((sk.value->'issues')::text, '[]') \
        FROM state_kv sk \
        WHERE sk.key LIKE 'runtime:code-security-issues:%' \
          AND sk.key NOT LIKE '%:artifacts%' \
        LIMIT 32";
    let worker_sql = "SELECT key, COALESCE(value::text, '{}'), COALESCE(updated_at::text, '') \
        FROM state_kv \
        WHERE key = 'runtime:code-security-worker:v1' \
           OR key LIKE 'runtime:code-security-pack:%' \
           OR key LIKE 'runtime:code-security-review:%' \
           OR key LIKE 'runtime:code-security-repository:%' \
        LIMIT 64";

    let (conf_res, worker_res, interviews) = tokio::join!(
        db.query_single_readonly(conf_sql),
        db.query_single_readonly(worker_sql),
        load_assessment_interviews(db),
    );

    let mut conf_counts: BTreeMap<String, i64> = BTreeMap::new();
    for k in [
        "hypothesis",
        "reported",
        "corroborated",
        "verified",
        "proven",
    ] {
        conf_counts.insert(k.to_string(), 0);
    }
    let db_available = conf_res.is_ok();
    let scanner_recorded = conf_res.as_ref().is_ok_and(|q| !q.rows.is_empty());
    if let Ok(cq) = conf_res {
        for row in &cq.rows {
            if let Ok(Value::Array(issues)) = serde_json::from_str::<Value>(&cell_str(row, 0)) {
                for iss in issues {
                    let conf = iss
                        .get("confidence")
                        .and_then(Value::as_str)
                        .map(|s| s.trim().to_ascii_lowercase())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| String::from("reported"));
                    *conf_counts.entry(conf).or_insert(0) += 1;
                }
            }
        }
    }

    let mut worker_status = json!({
        "recorded": false,
        "status": "unrecorded",
        "message_ko": "AI 사전 보안 점검 및 격리 재현 검증 워커 실행 이력이 아직 기록되지 않았습니다. 현재 확인된 이슈는 규칙 기반 정적/패키지 스캐너 결과입니다."
    });
    let mut pack_count = 0usize;
    let mut review_count = 0usize;
    let mut repo_count = 0usize;
    if let Ok(wq) = worker_res {
        for row in &wq.rows {
            let k = cell_str(row, 0);
            if k == "runtime:code-security-worker:v1" {
                let parsed: Value =
                    serde_json::from_str(&cell_str(row, 1)).unwrap_or_else(|_| json!({}));
                worker_status = json!({
                    "recorded": true,
                    "status": parsed.get("status").and_then(Value::as_str).unwrap_or("recorded"),
                    "updated_at": cell_str(row, 2),
                    "detail": parsed
                });
            } else if k.starts_with("runtime:code-security-pack:") {
                pack_count += 1;
            } else if k.starts_with("runtime:code-security-review:") {
                review_count += 1;
            } else if k.starts_with("runtime:code-security-repository:") {
                repo_count += 1;
            }
        }
    }

    let hypothesis_cnt = *conf_counts.get("hypothesis").unwrap_or(&0);
    let reported_cnt = *conf_counts.get("reported").unwrap_or(&0);
    let corroborated_cnt = *conf_counts.get("corroborated").unwrap_or(&0);
    let verified_cnt = *conf_counts.get("verified").unwrap_or(&0);
    let proven_cnt = *conf_counts.get("proven").unwrap_or(&0);

    let active_components = cs
        .analysis_components
        .iter()
        .filter(|c| c.status == "active")
        .count();
    let total_components = cs.analysis_components.len();
    let engine_wilson_lb95 =
        wilson_assurance_lb95(active_components as u64, total_components as u64);
    let active_ratio = security_coverage_ratio(active_components as u64, total_components as u64);
    let worker_recorded = worker_status
        .get("recorded")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    // A gate is met by results, so it cannot be ready before the first run.
    let gate_ready = worker_recorded
        && promotion_gate_margin_passed(active_ratio, 0.50, 0.10)
        && cs.lens_quorum >= 2;
    let mut unknown_open_interviews = 0usize;
    let lenses_json: Vec<Value> = cs
        .lenses
        .iter()
        .map(|l| {
            let iv_key = format!("unknown-vuln:{}", l.id.to_ascii_uppercase());
            let interview = interviews.get(&iv_key).cloned();
            let needs_iv = !worker_recorded && interview.is_none();
            if needs_iv {
                unknown_open_interviews += 1;
            }
            let iv_req = if needs_iv || interview.is_some() {
                json!({
                    "request_id": iv_key,
                    "domain_kind": "unknown-vuln",
                    "assessment_key": "unknown-vuln",
                    "control_id": l.id,
                    "severity": "high",
                    "status": if interview.is_some() { "answered" } else { "open" },
                    "reason_unobservable_ko": "격리 재현 검증 워커 실행 이력이 아직 없어 보안 약점 경로 도달 여부를 자동 확정할 수 없습니다.",
                    "question_ko": format!("{} ({}) 사전 점검 대상 경로의 외부 노출·완화 또는 정적/동적 검증 필요 여부를 확인해 주세요.", l.title_ko, l.weakness_class),
                    "choices": standard_unknown_vuln_interview_choices(),
                    "cadence_days": 30,
                    "execution_authority": false
                })
            } else {
                Value::Null
            };
            json!({
                "id": l.id,
                "item_id": format!("lens:{}", l.id),
                "title_ko": l.title_ko,
                "weakness_class": l.weakness_class,
                "cwes": l.cwes,
                "languages": l.languages,
                "language_count": l.languages.len(),
                "sink_hint_count": l.sink_hint_count,
                "focus": l.focus,
                "quorum": l.quorum,
                "mode": l.mode,
                "mode_ko": "관찰 전용 (자동 변경 금지)",
                "promotion_gate_ready": gate_ready,
                // Stored signals do not name their lens, so only "none at all" is known per lens.
                "live_hypothesis_count": if worker_recorded && hypothesis_cnt == 0 {
                    json!(0)
                } else {
                    Value::Null
                },
                "interview": interview,
                "interview_request": iv_req
            })
        })
        .collect();

    let components_json: Vec<Value> = cs
        .analysis_components
        .iter()
        .map(|c| {
            let status_ko = if c.status == "active" {
                "활성 엔진"
            } else {
                "연구·비교 전용"
            };
            let purpose_ko = crate::repos::framework_i18n::humanize_analysis_component_purpose_ko(
                &c.id, &c.purpose,
            );
            json!({
                "id": c.id,
                "version": c.version,
                "purpose": c.purpose,
                "purpose_ko": purpose_ko,
                "status": c.status,
                "status_ko": status_ko,
                "license": c.license,
                "integration": c.integration
            })
        })
        .collect();

    let policies_json: Vec<Value> = cs
        .policy_docs
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "title_ko": p.title_ko,
                "file": p.file,
                "version": p.version,
                "item_count": p.item_count,
                "summary_ko": p.summary_ko
            })
        })
        .collect();

    let db_status = if db_available {
        "measured"
    } else {
        "not-measured"
    };
    let opt_db_i64 = |v: i64| -> Value {
        if db_available {
            json!(v)
        } else {
            Value::Null
        }
    };
    // Zero is a result only after the worker or a scanner ran.
    let worker_i64 = |v: i64| {
        if worker_recorded || v > 0 {
            opt_db_i64(v)
        } else {
            Value::Null
        }
    };
    let scanner_i64 = |v: i64| {
        if scanner_recorded || v > 0 {
            opt_db_i64(v)
        } else {
            Value::Null
        }
    };

    json!({
        "measurement_status": "measured",
        "db_measurement_status": db_status,
        "runtime_metrics_available": db_available,
        "loaded_at_unix": cs.loaded_at_unix,
        "source": if db_available { "code-security-catalog+postgres" } else { "code-security-catalog" },
        "constitutional_invariant": {
            "non_mixing_enforced": true,
            "summary_ko": "사전 점검 신호(검토 필요)는 확인된 취약점(CVE·verified·proven)과 절대 합산하지 않으며, 자동 변경 없이 관찰·정적 검증·격리 재현 검증만 수행합니다."
        },
        "interview_queue_summary": {
            "open_high_impact_count": unknown_open_interviews,
            "worker_recorded": worker_recorded,
            "execution_authority": false
        },
        "confidence_ladder": {
            "confirmed_or_scanner_total": scanner_i64(reported_cnt + corroborated_cnt + verified_cnt + proven_cnt),
            "unknown_hypothesis_separate_total": worker_i64(hypothesis_cnt),
            "stages": [
                {
                    "stage": "hypothesis",
                    "label_ko": "① 사전 점검 신호 (AI 분석)",
                    "count": worker_i64(hypothesis_cnt),
                    "separate_from_confirmed": true,
                    "gate_ko": "복수 AI 모델 교차 검토(2종 합의) · 자동 변경 금지"
                },
                {
                    "stage": "reported",
                    "label_ko": "② 스캐너 보고 (SAST/SCA)",
                    "count": scanner_i64(reported_cnt),
                    "separate_from_confirmed": false,
                    "gate_ko": "Trivy · OSV-Scanner · Gitleaks 규칙 기반 보고"
                },
                {
                    "stage": "corroborated",
                    "label_ko": "③ 교차 확인 (다중 근거)",
                    "count": worker_i64(corroborated_cnt),
                    "separate_from_confirmed": false,
                    "gate_ko": "복수 분석기/규칙 교차 일치"
                },
                {
                    "stage": "verified",
                    "label_ko": "④ 규칙 기반 검증 (코드 그래프)",
                    "count": worker_i64(verified_cnt),
                    "separate_from_confirmed": false,
                    "gate_ko": "함수 간 데이터흐름(Taint) · AST/컴파일러 검증"
                },
                {
                    "stage": "proven",
                    "label_ko": "⑤ 동적 재현 검증 (격리 환경)",
                    "count": worker_i64(proven_cnt),
                    "separate_from_confirmed": false,
                    "gate_ko": "격리 샌드박스에서 실제 재현 여부 확인"
                }
            ]
        },
        "summary": {
            "lens_count": cs.lenses.len(),
            "supported_language_count": cs.lens_languages.len(),
            "supported_languages": cs.lens_languages,
            "multi_model_quorum": cs.lens_quorum,
            "lens_limits": cs.lens_limits,
            "active_analysis_engines": active_components,
            "total_analysis_engines": total_components,
            "analysis_rule_files_count": cs.analysis_rule_files.len(),
            "proof_harness_count": cs.proof_harnesses.len(),
            "policy_doc_count": cs.policy_docs.len(),
            "engine_wilson_lb95": (engine_wilson_lb95 * 1000.0).round() / 1000.0,
            "promotion_gate_ready": gate_ready,
            "live_pack_projections": if db_available { json!(pack_count) } else { Value::Null },
            "live_review_projections": if db_available { json!(review_count) } else { Value::Null },
            "live_repository_projections": if db_available { json!(repo_count) } else { Value::Null }
        },
        "worker_status": worker_status,
        "lenses": lenses_json,
        "analysis_components": components_json,
        "analysis_rule_files": cs.analysis_rule_files,
        "proof_harnesses": cs.proof_harnesses,
        "policy_docs": policies_json,
        "operations_vulnerability_risk_url": "/operations/vulnerability-risk"
    })
}
