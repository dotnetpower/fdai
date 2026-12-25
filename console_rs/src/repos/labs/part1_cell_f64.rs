//! SRP submodule `part1_cell_f64` split from `labs`.

#[allow(unused_imports)]
use super::*;

pub(super) fn cell_f64(row: &[Option<String>], idx: usize) -> Option<f64> {
    row.get(idx)
        .and_then(|v| v.as_deref())
        .and_then(|s| s.parse::<f64>().ok())
}

pub(super) fn format_int_commas(n: i64) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut groups: Vec<&str> = Vec::with_capacity(digits.len() / 3 + 1);
    let mut end = digits.len();
    while end > 3 {
        let start = end - 3;
        groups.push(&digits[start..end]);
        end = start;
    }
    groups.push(&digits[..end]);
    groups.reverse();
    if neg {
        format!("-{}", groups.join(","))
    } else {
        groups.join(",")
    }
}

pub(super) fn short_subject_name(subject_ref: &str) -> String {
    let trimmed = subject_ref.trim();
    if trimmed.is_empty() {
        return String::from("unknown");
    }
    trimmed
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(trimmed)
        .to_string()
}

pub(super) fn short_digest(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() <= 20 {
        return trimmed.to_string();
    }
    let head: String = trimmed.chars().take(13).collect();
    let tail: String = trimmed
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{head}...{tail}")
}

pub(super) fn format_pct(numerator: i64, denominator: i64) -> Option<f64> {
    if denominator <= 0 {
        return None;
    }
    let ratio = (numerator as f64 / denominator as f64) * 100.0;
    Some((ratio * 10.0).round() / 10.0)
}

pub(super) fn humanize_state_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "available" | "ready" | "running" | "healthy" => "정상 가용",
        "degraded" => "성능 저하",
        "stopped" | "unavailable" | "failed" => "중지/장애",
        "unknown" | "" => "확인 불가",
        _ => "관측 상태",
    }
}

pub(super) fn humanize_state_type_ko(raw: &str) -> &'static str {
    match raw.trim() {
        "resource.availability_state" => "가용성 상태",
        "resource.health_state" => "헬스 상태",
        "resource.provisioning_state" => "프로비저닝 상태",
        _ => "운영 상태 전환",
    }
}

pub(super) fn humanize_mechanism_ko(raw: &str) -> String {
    match raw.trim() {
        "kubernetes_dependency_evaluation_provider" => String::from("쿠버네티스 의존성 평가"),
        "kubernetes_pod_security_restricted_mismatch_candidate" => {
            String::from("쿠버네티스 Pod 보안 제한 불일치 점검")
        }
        "kubernetes_admission_event_classification" => {
            String::from("쿠버네티스 어드미션 이벤트 분류")
        }
        "kubernetes_missing_webhook_exact_namespace_scope" => {
            String::from("웹훅 네임스페이스 범위 누락 점검")
        }
        "kubernetes_custom_owner_evidence" => String::from("쿠버네티스 커스텀 소유자 근거 검증"),
        "reasoning_model_completion_compatibility" => String::from("추론 모델 호환성 검증"),
        "kubernetes_webhook_failure_source_candidate" => String::from("웹훅 장애 원인 후보 분석"),
        "kubernetes_direct_admission_condition_evidence" => String::from("직접 어드미션 조건 근거"),
        "kubernetes_bounded_evidence_budgeting" => String::from("제한 근거 예산 제어"),
        other => other.replace('_', " "),
    }
}

pub(super) fn humanize_capability_ko(raw: &str) -> String {
    match raw.trim() {
        "t1.embedding" => String::from("임베딩 사전 분류"),
        "t2.reasoner.primary" => String::from("고급 추론 분석"),
        "t2.reasoner.fallback" => String::from("보조 추론 분석"),
        "t1.classifier" => String::from("규칙·분류기"),
        other => other.replace(['.', '_'], " "),
    }
}

pub(super) fn humanize_remediation_ko(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return String::from("수동 검토 (자동 조치 없음)");
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "remediate.tag-add" => String::from("필수 태그 자동 추가"),
        "remediate.tag-update" => String::from("리소스 태그 보정"),
        "remediate.scale-out" => String::from("노드 풀 확장"),
        "remediate.restart" => String::from("워크로드 재시작"),
        "remediate.revoke-access" => String::from("임시 접근 권한 회수"),
        "remediate.restrict-network" => String::from("네트워크 접근 제한"),
        other => {
            if let Some(rest) = other.strip_prefix("remediate.") {
                format!("{} 조치", rest.replace(['.', '_', '-'], " "))
            } else {
                other.replace(['.', '_', '-'], " ")
            }
        }
    }
}

pub(super) fn humanize_finding_status_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "active" | "open" => "활성 탐지",
        "resolved" | "closed" => "해소됨",
        "investigating" => "조사 중",
        "suppressed" => "예외 보류",
        _ => "관측 중",
    }
}

pub(super) fn humanize_scope_ko(raw: &str) -> &'static str {
    match raw.trim() {
        "control_plane" => "FDAI 내부 작업",
        "operator" => "운영자 콘솔",
        "lab-sandbox" => "실험실 격리 샌드박스",
        _ => "실행 범위",
    }
}

pub(super) fn humanize_resource_type_ko(raw: &str) -> String {
    let key = raw.trim().to_ascii_lowercase();
    match key.as_str() {
        "compute.vm-scale-set" | "vm-scale-set" => String::from("가상 머신 확장 집합 (VMSS)"),
        "compute.container-app" | "container-app" => String::from("컨테이너 앱"),
        "compute.container-app-job" | "container-app-job" => String::from("컨테이너 앱 작업"),
        "compute.virtual-machine" | "virtual-machine" | "vm" => String::from("가상 머신 (VM)"),
        "kubernetes-cluster" | "compute.kubernetes-cluster" | "aks" => {
            String::from("쿠버네티스 클러스터 (AKS)")
        }
        "managed-identity" | "identity.managed-identity" => String::from("관리 ID"),
        "subscription" => String::from("Azure 구독"),
        "cache" | "cache.redis" | "redis" => String::from("캐시 (Redis)"),
        "postgresql" | "database.postgresql" => String::from("PostgreSQL 데이터베이스"),
        "key-vault" | "security.key-vault" => String::from("키 볼트 (Key Vault)"),
        "storage" | "storage.account" => String::from("스토리지 계정"),
        "network" | "network.virtual-network" => String::from("가상 네트워크"),
        "resource" | "" => String::from("클라우드 리소스"),
        other => other.replace(['.', '-', '_'], " "),
    }
}

pub(super) fn humanize_severity_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "critical" => "긴급",
        "high" => "높음",
        "medium" => "보통",
        "low" => "낮음",
        _ => "정보",
    }
}

pub(super) fn humanize_signal_ko(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "container_restart" => String::from("컨테이너 재시작 감지"),
        "pod_oomkill" | "oomkill" => String::from("컨테이너 메모리 초과 종료"),
        "high_cpu" | "cpu_spike" => String::from("CPU 사용률 급증"),
        "latency_spike" => String::from("응답 지연 급증"),
        other => other.replace(['_', '-', '.'], " "),
    }
}

pub(super) fn humanize_rule_ko(rule_id: &str, rtype: &str) -> String {
    let rtype_ko = humanize_resource_type_ko(rtype);
    let lower = rule_id.trim().to_ascii_lowercase();
    if lower.contains("zone-redundan") {
        format!("{rtype_ko} 영역 중복 구성 점검")
    } else if lower.contains("network-policy") {
        format!("{rtype_ko} 네트워크 정책 적용 점검")
    } else if lower.contains("private-cluster") {
        format!("{rtype_ko} 프라이빗 클러스터 격리 점검")
    } else if lower.contains("no-privileged-subscription-scope") {
        format!("{rtype_ko} 구독 범위 권한 상승 차단 점검")
    } else if lower.contains("no-guest-privileged") {
        format!("{rtype_ko} 게스트 계정 고권한 차단 점검")
    } else if lower.contains("public") {
        format!("{rtype_ko} 공용 네트워크 노출 차단 점검")
    } else {
        let tail = rule_id
            .rsplit('.')
            .next()
            .unwrap_or(rule_id)
            .replace(['-', '_'], " ");
        format!("{rtype_ko} 정책 규칙 ({tail})")
    }
}

/// Panel 1 (`labs`): Summary across all 7 sandbox experiment workbenches.
pub async fn fetch_labs_summary(db: &DbHandle) -> Value {
    let (batches, trans_total, trans, coverage, ontology, llm, conv_eval, kv_counts, extra_counts) =
        tokio::join!(
            db.query_single_readonly(
                "SELECT count(*), \
                 COALESCE(to_char(MAX(recorded_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
                 FROM operational_state_transition_batch",
            ),
            db.query_single_readonly("SELECT count(*) FROM operational_state_transition"),
            db.query_single_readonly(
                "SELECT transition_id, subject_ref, state_type, COALESCE(from_state, ''), to_state, \
                 to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                 lane, authority, completeness_basis_points \
                 FROM operational_state_transition ORDER BY recorded_at DESC LIMIT 30",
            ),
            db.query_single_readonly(
                "SELECT count(*), count(*) FILTER (WHERE complete), count(*) FILTER (WHERE NOT complete) \
                 FROM operational_state_transition_coverage",
            ),
            db.query_single_readonly(
                "SELECT count(*), \
                 count(*) FILTER (WHERE object_type = 'Resource'), \
                 count(*) FILTER (WHERE object_type = 'BenchmarkValidation'), \
                 count(*) FILTER (WHERE object_type = 'BenchmarkValidation' AND (properties->>'passed')::boolean), \
                 count(*) FILTER (WHERE object_type = 'Rule'), \
                 COALESCE(MAX(revision), 1) \
                 FROM ontology_resource",
            ),
            db.query_single_readonly(
                "SELECT count(*), \
                 count(*) FILTER (WHERE tier = 'T1'), \
                 count(*) FILTER (WHERE tier = 'T2'), \
                 COALESCE(SUM(prompt_tokens + completion_tokens), 0), \
                 count(*) FILTER (WHERE occurred_at >= now() - interval '7 days') \
                 FROM llm_invocation",
            ),
            db.query_single_readonly("SELECT count(*) FROM conversation_assurance_assessment"),
            db.query_single_readonly(
                "SELECT \
                 count(*) FILTER (WHERE key LIKE 'baseline-evaluation:outcomes:%'), \
                 count(*) FILTER (WHERE key LIKE 'baseline-evaluation:outcomes:%' AND value->>'outcome' = 'violated'), \
                 count(*) FILTER (WHERE key LIKE 'decision-evidence-admission:v1:%'), \
                 count(*) FILTER (WHERE key LIKE 'operator-semantic-result:%'), \
                 count(*) FILTER (WHERE key LIKE 'measurement:control-loop:v1:%'), \
                 count(*) FILTER (WHERE key LIKE 'runtime:analyzer-finding-current:%'), \
                 count(*) \
                 FROM state_kv",
            ),
            db.query_single_readonly(
                "SELECT \
                 (SELECT count(*) FROM ontology_link), \
                 (SELECT count(*) FROM inventory_observation_correction_receipt), \
                 (SELECT count(*) FROM audit_log), \
                 (SELECT count(*) FROM ontology_finding), \
                 (SELECT count(*) FROM mcp_catalog_state), \
                 (SELECT COALESCE(MAX(revision), 0) FROM mcp_catalog_state)",
            ),
        );

    let (Ok(b), Ok(tt), Ok(t), Ok(cov), Ok(ont), Ok(l), Ok(c), Ok(kv), Ok(ex)) = (
        batches,
        trans_total,
        trans,
        coverage,
        ontology,
        llm,
        conv_eval,
        kv_counts,
        extra_counts,
    ) else {
        return db.not_measured("labs", "/api/v1/labs/summary", "postgres_unreachable");
    };

    let batch_count = b.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let latest_batch_at = b.rows.first().map(|r| cell_str(r, 1)).unwrap_or_default();
    let transition_count = tt
        .rows
        .first()
        .and_then(|r| cell_i64(r, 0))
        .unwrap_or_else(|| i64::try_from(t.rows.len()).unwrap_or(0));
    let coverage_total = cov.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let coverage_complete = cov.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let coverage_incomplete = cov.rows.first().and_then(|r| cell_i64(r, 2)).unwrap_or(0);

    let ont_total = ont.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let ont_resources = ont.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let bench_total = ont.rows.first().and_then(|r| cell_i64(r, 2)).unwrap_or(0);
    let bench_passed = ont.rows.first().and_then(|r| cell_i64(r, 3)).unwrap_or(0);
    let rule_count = ont.rows.first().and_then(|r| cell_i64(r, 4)).unwrap_or(0);
    let ont_revision = ont.rows.first().and_then(|r| cell_i64(r, 5)).unwrap_or(1);

    let llm_total = l.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let llm_t1 = l.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let llm_t2 = l.rows.first().and_then(|r| cell_i64(r, 2)).unwrap_or(0);
    let llm_tokens = l.rows.first().and_then(|r| cell_i64(r, 3)).unwrap_or(0);
    let llm_7d = l.rows.first().and_then(|r| cell_i64(r, 4)).unwrap_or(0);

    let conv_eval_count = c.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let baseline_outcomes = kv.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let baseline_violated = kv.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let decision_admissions = kv.rows.first().and_then(|r| cell_i64(r, 2)).unwrap_or(0);
    let semantic_results = kv.rows.first().and_then(|r| cell_i64(r, 3)).unwrap_or(0);
    let control_loop_measurements = kv.rows.first().and_then(|r| cell_i64(r, 4)).unwrap_or(0);
    let active_findings = kv.rows.first().and_then(|r| cell_i64(r, 5)).unwrap_or(0);
    let state_kv_total = kv.rows.first().and_then(|r| cell_i64(r, 6)).unwrap_or(0);

    let ontology_links = ex.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let correction_receipts = ex.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let audit_total = ex.rows.first().and_then(|r| cell_i64(r, 2)).unwrap_or(0);
    let ontology_findings = ex.rows.first().and_then(|r| cell_i64(r, 3)).unwrap_or(0);
    let mcp_catalog_count = ex.rows.first().and_then(|r| cell_i64(r, 4)).unwrap_or(0);
    let mcp_catalog_rev = ex.rows.first().and_then(|r| cell_i64(r, 5)).unwrap_or(0);

    let batch_fmt = format_int_commas(batch_count);
    let trans_fmt = format_int_commas(transition_count);
    let cov_fmt = format_int_commas(coverage_total);
    let ont_total_fmt = format_int_commas(ont_total);
    let ont_res_fmt = format_int_commas(ont_resources);
    let bench_total_fmt = format_int_commas(bench_total);
    let bench_passed_fmt = format_int_commas(bench_passed);
    let rule_fmt = format_int_commas(rule_count);
    let llm_total_fmt = format_int_commas(llm_total);
    let llm_7d_fmt = format_int_commas(llm_7d);
    let llm_t1_fmt = format_int_commas(llm_t1);
    let llm_t2_fmt = format_int_commas(llm_t2);
    let conv_eval_fmt = format_int_commas(conv_eval_count);
    let sem_fmt = format_int_commas(semantic_results);
    let base_out_fmt = format_int_commas(baseline_outcomes);
    let base_viol_fmt = format_int_commas(baseline_violated);
    let dec_adm_fmt = format_int_commas(decision_admissions);
    let cl_meas_fmt = format_int_commas(control_loop_measurements);
    let act_find_fmt = format_int_commas(active_findings);
    let ont_links_fmt = format_int_commas(ontology_links);
    let corr_fmt = format_int_commas(correction_receipts);
    let audit_fmt = format_int_commas(audit_total);
    let ont_find_fmt = format_int_commas(ontology_findings);

    let recent_transitions: Vec<Value> = t
        .rows
        .iter()
        .map(|r| {
            let subject_ref = cell_str(r, 1);
            let comp_bps = cell_i64(r, 8).unwrap_or(0);
            json!({
                "transition_id": cell_str(r, 0),
                "subject_ref": subject_ref,
                "subject_name": short_subject_name(&subject_ref),
                "state_type": cell_str(r, 2),
                "from_state": cell_str(r, 3),
                "to_state": cell_str(r, 4),
                "recorded_at": cell_str(r, 5),
                "lane": cell_str(r, 6),
                "authority": cell_str(r, 7),
                "completeness_pct": (comp_bps as f64) / 100.0
            })
        })
        .collect();

    let twin_summary = if baseline_outcomes > 0 {
        format!("기준선 평가 {base_out_fmt}건 · 위반 {base_viol_fmt}건 · 규칙 {rule_fmt}종")
    } else {
        format!(
            "규칙 {rule_fmt}종 · 활성 점검 신호 {act_find_fmt}건 · 자동 점검 측정 {cl_meas_fmt}건"
        )
    };
    let twin_metric_val = if baseline_outcomes > 0 {
        format!("{base_out_fmt}건 (위반 {base_viol_fmt})")
    } else {
        format!("활성 신호 {act_find_fmt}건 · 측정 {cl_meas_fmt}건")
    };
    let conv_badge = if semantic_results > 0 {
        format!("대화 평가 {sem_fmt}턴")
    } else if llm_7d > 0 {
        format!("최근 7일 {llm_7d_fmt}회")
    } else {
        format!("누적 {llm_total_fmt}회")
    };
    let conv_metric_label = if semantic_results > 0 || conv_eval_count > 0 {
        "대화 평가 · 모델 호출"
    } else if llm_7d > 0 {
        "최근 7일 · 누적 호출"
    } else {
        "누적 모델 호출"
    };
    let conv_metric_value = if conv_eval_count > 0 {
        format!("호출 {llm_total_fmt}회 · 평가 {conv_eval_fmt}건")
    } else if semantic_results > 0 {
        format!("호출 {llm_total_fmt}회 · 응답 평가 {sem_fmt}건")
    } else if llm_7d > 0 {
        format!("7일 {llm_7d_fmt}회 · 누적 {llm_total_fmt}회")
    } else {
        format!("누적 {llm_total_fmt}회 (정식 평가 미수집)")
    };
    let conv_summary = if conv_eval_count > 0 || semantic_results > 0 {
        format!("대화 응답 평가 {sem_fmt}건 · 누적 모델 호출 {llm_total_fmt}회 · 평가 기록 {conv_eval_fmt}건")
    } else if llm_7d > 0 {
        format!("최근 7일 호출 {llm_7d_fmt}회 (누적 {llm_total_fmt}회: 임베딩 {llm_t1_fmt} · AI 응답 {llm_t2_fmt}) · 정식 평가 미수집")
    } else {
        format!("누적 모델 호출 {llm_total_fmt}회 (임베딩 {llm_t1_fmt} · AI 응답 {llm_t2_fmt}) · 정식 평가 미수집")
    };
    let ctx_badge = if decision_admissions > 0 {
        format!("채택 {dec_adm_fmt}건")
    } else {
        format!("측정 {cl_meas_fmt}건")
    };
    let ctx_summary = if decision_admissions > 0 {
        format!("근거 채택 기록 {dec_adm_fmt}건 · 임베딩 {llm_t1_fmt}회 · AI 응답 {llm_t2_fmt}회")
    } else {
        format!("자동 점검 측정 {cl_meas_fmt}건 · 보정 기록 {corr_fmt}건 · 관계 {ont_links_fmt}건")
    };
    let gateway_catalog_label = if mcp_catalog_rev > 0 {
        format!("카탈로그 v{mcp_catalog_rev}")
    } else if mcp_catalog_count > 0 {
        String::from("카탈로그 활성")
    } else {
        String::from("기본 카탈로그")
    };

    let mut recent_runs: Vec<Value> = Vec::new();
    for tr in recent_transitions.iter().take(4) {
        let tid = tr["transition_id"].as_str().unwrap_or("");
        let subj = tr["subject_name"].as_str().unwrap_or("resource");
        let from_s = tr["from_state"].as_str().unwrap_or("");
        let to_s = tr["to_state"].as_str().unwrap_or("");
        let st_type = tr["state_type"].as_str().unwrap_or("");
        let tone = match to_s {
            "available" | "ready" | "running" => "live",
            "degraded" | "stopped" => "sre",
            _ => "neutral",
        };
        let label = match to_s {
            "available" | "ready" | "running" => "정상 전환",
            "degraded" | "stopped" => "주의 전환",
            _ => "관측 기록",
        };
        let from_ko = humanize_state_ko(from_s);
        let to_ko = humanize_state_ko(to_s);
        let st_ko = humanize_state_type_ko(st_type);
        let short_tid = short_digest(tid);
        recent_runs.push(json!({
            "run_id": short_tid,
            "raw_id": tid,
            "display_title": format!("{subj} · {st_ko}"),
            "module_id": "aks-commerce",
            "module_label": "AKS 데모 환경",
            "sandbox_scope": "lab-sandbox",
            "summary": format!("{subj}의 {st_ko}가 '{from_ko}'에서 '{to_ko}' 상태로 관측되었습니다."),
            "side_effects": 0,
            "status_tone": tone,
            "status_label": label,
            "tech_details": [
                ["원본 전환 ID", tid],
                ["상태 유형 키", st_type],
                ["원본 상태 변경", format!("{from_s} → {to_s}")],
                ["실행 환경", "읽기 전용 격리"]
            ]
        }));
    }
    if rule_count > 0
        || baseline_outcomes > 0
        || active_findings > 0
        || control_loop_measurements > 0
    {
        recent_runs.push(json!({
            "run_id": format!("twin-rev-{ont_revision}"),
            "raw_id": format!("ontology-rev-{ont_revision}"),
            "display_title": format!("기준 스냅샷 #{ont_revision} 보안·정책 상태 점검"),
            "module_id": "assurance-twin",
            "module_label": "변경 영향 시뮬레이션",
            "sandbox_scope": "lab-sandbox",
            "summary": twin_summary,
            "side_effects": 0,
            "status_tone": if baseline_violated > 0 || active_findings > 0 { "sre" } else { "live" },
            "status_label": if baseline_violated > 0 || active_findings > 0 { "검토 필요" } else { "통과" },
            "tech_details": [
                ["실행 식별자", format!("twin-rev-{ont_revision}")],
                ["기준 스냅샷", format!("#{ont_revision}")],
                ["규칙 수", format!("{rule_fmt}종")],
                ["실행 환경", "읽기 전용 격리"]
            ]
        }));
    }
    if batch_count > 0 || coverage_total > 0 || bench_total > 0 {
        recent_runs.push(json!({
            "run_id": format!("fc-batch-{batch_count}"),
            "raw_id": format!("forecast-batch-{batch_count}"),
            "display_title": "예측 관측 범위 · 벤치마크 보정 집계",
            "module_id": "forecast-learning",
            "module_label": "예측 모델 학습",
            "sandbox_scope": "lab-sandbox",
            "summary": format!("상태 변경 집계 {batch_fmt}건 · 관측 항목 {cov_fmt}건 · 벤치마크 {bench_passed_fmt}/{bench_total_fmt}"),
            "side_effects": 0,
            "status_tone": "live",
            "status_label": "실측 연결",
            "tech_details": [
                ["실행 식별자", format!("fc-batch-{batch_count}")],
                ["상태 변경 집계", format!("{batch_fmt}건")],
                ["관측 항목 총계", format!("{cov_fmt}건")],
                ["실행 환경", "읽기 전용 격리"]
            ]
        }));
    }
    if llm_total > 0 || semantic_results > 0 || conv_eval_count > 0 {
        recent_runs.push(json!({
            "run_id": format!("conv-llm-{llm_total}"),
            "raw_id": format!("conversation-llm-{llm_total}"),
            "display_title": "대화 품질 · 모델 호출 점검",
            "module_id": "conversation-assurance",
            "module_label": "대화 품질 점검",
            "sandbox_scope": "lab-sandbox",
            "summary": conv_summary,
            "side_effects": 0,
            "status_tone": "live",
            "status_label": "실측 연결",
            "tech_details": [
                ["실행 식별자", format!("conv-llm-{llm_total}")],
                ["누적 모델 호출", format!("{llm_total_fmt}회")],
                ["최근 7일 호출", format!("{llm_7d_fmt}회")],
                ["정식 평가 기록", if conv_eval_count > 0 { format!("{conv_eval_fmt}건") } else { String::from("미수집") }],
                ["실행 환경", "읽기 전용 격리"]
            ]
        }));
    }
    if decision_admissions > 0
        || control_loop_measurements > 0
        || correction_receipts > 0
        || llm_total > 0
    {
        recent_runs.push(json!({
            "run_id": format!("ctx-meas-{control_loop_measurements}"),
            "raw_id": format!("context-measurement-{control_loop_measurements}"),
            "display_title": "참조 정보 선택 · 채택 효율 비교",
            "module_id": "context-selection-comparisons",
            "module_label": "참조 정보 비교",
            "sandbox_scope": "lab-sandbox",
            "summary": ctx_summary,
            "side_effects": 0,
            "status_tone": "live",
            "status_label": "실측 연결",
            "tech_details": [
                ["실행 식별자", format!("ctx-meas-{control_loop_measurements}")],
                ["자동 점검 측정", format!("{cl_meas_fmt}건")],
                ["보정 기록", format!("{corr_fmt}건")],
                ["실행 환경", "읽기 전용 격리"]
            ]
        }));
    }
    if mcp_catalog_count > 0 || audit_total > 0 {
        recent_runs.push(json!({
            "run_id": format!("gw-rev-{mcp_catalog_rev}"),
            "raw_id": format!("agent-gateway-rev-{mcp_catalog_rev}"),
            "display_title": "MCP · A2A 연동 카탈로그 및 운영 이력 점검",
            "module_id": "agent-gateway",
            "module_label": "MCP · A2A 에이전트 연동",
            "sandbox_scope": "lab-sandbox",
            "summary": format!("{gateway_catalog_label} · 위변조 방지 운영 이력 {audit_fmt}건 연결 확인"),
            "side_effects": 0,
            "status_tone": "live",
            "status_label": "실측 연결",
            "tech_details": [
                ["실행 식별자", format!("gw-rev-{mcp_catalog_rev}")],
                ["카탈로그 상태", gateway_catalog_label.clone()],
                ["운영 이력", format!("{audit_fmt}건")],
                ["실행 환경", "읽기 전용 격리"]
            ]
        }));
    }
    if ontology_findings > 0 || active_findings > 0 {
        recent_runs.push(json!({
            "run_id": format!("threat-obs-{ontology_findings}"),
            "raw_id": format!("threat-map-findings-{ontology_findings}"),
            "display_title": "리전별 보안 탐지 · 활성 노출 신호 점검",
            "module_id": "threat-map",
            "module_label": "실시간 위협 탐지 지도",
            "sandbox_scope": "lab-sandbox",
            "summary": format!("누적 보안 탐지 {ont_find_fmt}건 · 활성 점검 신호 {act_find_fmt}건 관측 중"),
            "side_effects": 0,
            "status_tone": if active_findings > 0 { "sre" } else { "live" },
            "status_label": if active_findings > 0 { "신호 관측" } else { "실측 연결" },
            "tech_details": [
                ["실행 식별자", format!("threat-obs-{ontology_findings}")],
                ["누적 보안 탐지", format!("{ont_find_fmt}건")],
                ["활성 점검 신호", format!("{act_find_fmt}건")],
                ["실행 환경", "읽기 전용 격리"]
            ]
        }));
    }

    let aks_has_data = transition_count > 0 || batch_count > 0 || ont_resources > 0;
    let twin_has_data = rule_count > 0
        || baseline_outcomes > 0
        || active_findings > 0
        || control_loop_measurements > 0;
    let fc_has_data = coverage_total > 0 || bench_total > 0 || batch_count > 0;
    let conv_has_data = llm_total > 0 || semantic_results > 0 || conv_eval_count > 0;
    let ctx_has_data = decision_admissions > 0
        || control_loop_measurements > 0
        || correction_receipts > 0
        || llm_total > 0;

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "latest_batch_at": latest_batch_at,
        "transition_batch_count": batch_count,
        "transition_count": transition_count,
        "transition_coverage_count": coverage_total,
        "transition_coverage_complete": coverage_complete,
        "transition_coverage_incomplete": coverage_incomplete,
        "ontology_resource_count": ont_total,
        "cloud_resource_count": ont_resources,
        "ontology_link_count": ontology_links,
        "correction_receipt_count": correction_receipts,
        "audit_log_count": audit_total,
        "mcp_catalog_revision": mcp_catalog_rev,
        "state_kv_count": state_kv_total,
        "benchmark_validation_count": bench_total,
        "benchmark_validation_passed": bench_passed,
        "rule_count": rule_count,
        "ontology_revision": ont_revision,
        "llm_invocation_count": llm_total,
        "llm_invocation_7d_count": llm_7d,
        "llm_t1_count": llm_t1,
        "llm_t2_count": llm_t2,
        "llm_total_tokens": llm_tokens,
        "conversation_assurance_count": conv_eval_count,
        "semantic_turn_result_count": semantic_results,
        "baseline_evaluation_count": baseline_outcomes,
        "baseline_violated_count": baseline_violated,
        "decision_evidence_count": decision_admissions,
        "control_loop_measurement_count": control_loop_measurements,
        "active_finding_count": active_findings,
        "module_metrics": {
            "aks-commerce": if aks_has_data {
                json!({
                    "badge": format!("전환 {trans_fmt}건"),
                    "badge_tone": "tone-live",
                    "metric_label": "관측 리소스 · 집계",
                    "metric_value": format!("리소스 {ont_res_fmt} · 집계 {batch_fmt}"),
                    "description": format!("관측 리소스 {ont_res_fmt}개와 상태 변경 집계 {batch_fmt}건을 읽기 전용 격리 환경에서 확인합니다.")
                })
            } else {
                json!({
                    "badge": "미측정",
                    "badge_tone": "tone-neutral",
                    "metric_label": "관측 리소스 · 집계",
                    "metric_value": "수집된 데이터 없음",
                    "description": "수집된 AKS 데모 리소스 및 상태 변경 기록이 없습니다."
                })
            },
            "assurance-twin": if twin_has_data {
                json!({
                    "badge": format!("규칙 {rule_fmt}종"),
                    "badge_tone": if baseline_violated > 0 || active_findings > 0 { "tone-sre" } else { "tone-live" },
                    "metric_label": if baseline_outcomes > 0 { "기준선 평가" } else { "보안·정책 탐지" },
                    "metric_value": twin_metric_val,
                    "description": format!("기준 스냅샷 #{ont_revision} (리소스 {ont_res_fmt}개 · 전체 항목 {ont_total_fmt}건)과 정책 규칙 {rule_fmt}종으로 변경 영향을 사전 점검합니다.")
                })
            } else {
                json!({
                    "badge": "미측정",
                    "badge_tone": "tone-neutral",
                    "metric_label": "보안·정책 탐지",
                    "metric_value": "수집된 기록 없음",
                    "description": "수집된 정책 규칙 및 사전 검증 리뷰 기록이 없습니다."
                })
            },
            "forecast-learning": if fc_has_data {
                json!({
                    "badge": format!("관측 {cov_fmt}건"),
                    "badge_tone": "tone-live",
                    "metric_label": "벤치마크 검증",
                    "metric_value": if bench_total > 0 { format!("{bench_passed_fmt} / {bench_total_fmt} 통과") } else { String::from("벤치마크 미수집") },
                    "description": format!("관측 항목 {cov_fmt}건과 벤치마크 검증 {bench_total_fmt}건의 예측 정확도와 시간대 분포를 분석합니다.")
                })
            } else {
                json!({
                    "badge": "미측정",
                    "badge_tone": "tone-neutral",
                    "metric_label": "벤치마크 검증",
                    "metric_value": "수집된 기록 없음",
                    "description": "수집된 예측 관측 항목 및 벤치마크 검증 기록이 없습니다."
                })
            },
            "conversation-assurance": if conv_has_data {
                json!({
                    "badge": conv_badge,
                    "badge_tone": "tone-live",
                    "metric_label": conv_metric_label,
                    "metric_value": conv_metric_value,
                    "description": conv_summary
                })
            } else {
                json!({
                    "badge": "미측정",
                    "badge_tone": "tone-neutral",
                    "metric_label": "모델 호출 현황",
                    "metric_value": "수집된 기록 없음",
                    "description": "수집된 대화 품질 평가 및 모델 호출 기록이 없습니다."
                })
            },
            "context-selection-comparisons": if ctx_has_data {
                let ctx_metric_val = format!("임베딩 {llm_t1_fmt} · AI 응답 {llm_t2_fmt} · 관계 {ont_links_fmt}");
                let ctx_desc = format!("규칙·AI 단계별 자동 점검 측정 {cl_meas_fmt}건, 보정 기록 {corr_fmt}건 기준으로 참조 효율을 비교합니다.");
                json!({
                    "badge": ctx_badge,
                    "badge_tone": "tone-live",
                    "metric_label": "규칙·AI 참조 비교",
                    "metric_value": ctx_metric_val,
                    "description": ctx_desc
                })
            } else {
                json!({
                    "badge": "미측정",
                    "badge_tone": "tone-neutral",
                    "metric_label": "규칙·AI 참조 비교",
                    "metric_value": "수집된 기록 없음",
                    "description": "수집된 참조 정보 비교 및 채택 기록이 없습니다."
                })
            },
            "agent-gateway": if mcp_catalog_count > 0 || audit_total > 0 {
                json!({
                    "badge": format!("운영 이력 {audit_fmt}건"),
                    "badge_tone": "tone-live",
                    "metric_label": "연동 카탈로그 · 이력",
                    "metric_value": format!("{gateway_catalog_label} · 이력 {audit_fmt}건"),
                    "description": format!("MCP·A2A 외부 연동({gateway_catalog_label})과 위변조 방지 운영 이력 {audit_fmt}건을 격리 환경에서 검증합니다.")
                })
            } else {
                json!({
                    "badge": "미측정",
                    "badge_tone": "tone-neutral",
                    "metric_label": "연동 카탈로그 · 이력",
                    "metric_value": "수집된 기록 없음",
                    "description": "수집된 MCP·A2A 카탈로그 및 운영 이력 기록이 없습니다."
                })
            },
            "threat-map": if ontology_findings > 0 || active_findings > 0 {
                let threat_badge_cnt = format_int_commas(ontology_findings.max(active_findings));
                json!({
                    "badge": format!("탐지 {threat_badge_cnt}건"),
                    "badge_tone": if active_findings > 0 { "tone-sec" } else { "tone-live" },
                    "metric_label": "보안 탐지 · 활성 신호",
                    "metric_value": format!("누적 탐지 {ont_find_fmt} · 활성 {act_find_fmt}"),
                    "description": format!("누적 보안 탐지 {ont_find_fmt}건과 활성 점검 신호 {act_find_fmt}건을 2D·3D 위협 지도로 관측합니다.")
                })
            } else {
                json!({
                    "badge": "미측정",
                    "badge_tone": "tone-neutral",
                    "metric_label": "보안 탐지 · 활성 신호",
                    "metric_value": "수집된 기록 없음",
                    "description": "수집된 보안 탐지 및 활성 노출 기록이 없습니다."
                })
            }
        },
        "recent_transitions": recent_transitions,
        "recent_runs": recent_runs
    })
}

/// Panel 2 (`aks-commerce`): Live topology, transition signals, and evidence gaps from PostgreSQL.
pub async fn fetch_aks_commerce(db: &DbHandle, service_id: &str) -> Value {
    let (res_types, trans_stats, transitions, coverage_gaps, batch_cnt, demo_repo) = tokio::join!(
        db.query_single_readonly(
            "SELECT COALESCE(properties->>'type', 'unknown') AS rtype, count(*) \
             FROM ontology_resource WHERE object_type = 'Resource' \
             GROUP BY 1 ORDER BY 2 DESC LIMIT 100",
        ),
        db.query_single_readonly(
            "SELECT count(*), \
             count(*) FILTER (WHERE to_state IN ('available', 'ready', 'running')), \
             COALESCE(round(avg(completeness_basis_points)::numeric, 1), 0) \
             FROM operational_state_transition",
        ),
        db.query_single_readonly(
            "SELECT transition_id, subject_ref, state_type, from_state, to_state, \
             completeness_basis_points, \
             to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM operational_state_transition ORDER BY recorded_at DESC LIMIT 20",
        ),
        db.query_single_readonly(
            "SELECT COALESCE(limitation, 'complete'), count(*) \
             FROM operational_state_transition_coverage GROUP BY 1 ORDER BY 2 DESC LIMIT 32",
        ),
        db.query_single_readonly("SELECT count(*) FROM operational_state_transition_batch"),
        db.query_single_readonly(
            "SELECT key, COALESCE(value->>'location', value->'package'->>'revision', ''), \
             COALESCE(value->>'revision', value->'package'->>'revision', '') \
             FROM state_kv \
             WHERE key LIKE 'runtime:code-security-%aks-store-demo%' \
             ORDER BY updated_at DESC LIMIT 5",
        ),
    );

    let (Ok(rt), Ok(ts), Ok(tr), Ok(cg), Ok(bc), Ok(dr)) = (
        res_types,
        trans_stats,
        transitions,
        coverage_gaps,
        batch_cnt,
        demo_repo,
    ) else {
        return db.not_measured("labs", "/api/v1/labs/aks-commerce", "postgres_unreachable");
    };

    let mut edge_count = 0_i64;
    let mut compute_count = 0_i64;
    let mut durable_count = 0_i64;
    let mut network_cache_count = 0_i64;
    let mut total_resources = 0_i64;

    for r in &rt.rows {
        let kind = cell_str(r, 0);
        let cnt = cell_i64(r, 1).unwrap_or(0);
        total_resources += cnt;
        if kind.contains("load-balancer")
            || kind.contains("public-ip")
            || kind.contains("gateway")
            || kind.contains("ingress")
        {
            edge_count += cnt;
        } else if kind.contains("compute")
            || kind.contains("kubernetes")
            || kind.contains("aks")
            || kind.contains("container")
        {
            compute_count += cnt;
        } else if kind.contains("postgres")
            || kind.contains("sql")
            || kind.contains("disk")
            || kind.contains("storage")
        {
            durable_count += cnt;
        } else if kind.contains("redis")
            || kind.contains("cache")
            || kind.contains("vnet")
            || kind.contains("subnet")
            || kind.contains("dns")
            || kind.contains("private-endpoint")
        {
            network_cache_count += cnt;
        }
    }

    let total_batches = bc.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let total_transitions = ts
        .rows
        .first()
        .and_then(|r| cell_i64(r, 0))
        .unwrap_or_else(|| i64::try_from(tr.rows.len()).unwrap_or(0));
    let healthy_transitions_i64 = ts.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let availability_ratio = format_pct(healthy_transitions_i64, total_transitions);
    let avg_comp = if total_transitions == 0 {
        None
    } else {
        ts.rows
            .first()
            .and_then(|r| cell_f64(r, 2))
            .map(|bps| ((bps / 100.0) * 10.0).round() / 10.0)
    };

    let mut coverage_total = 0_i64;
    let mut snapshot_only = 0_i64;
    let mut initial_only = 0_i64;
    for r in &cg.rows {
        let lim = cell_str(r, 0);
        let cnt = cell_i64(r, 1).unwrap_or(0);
        coverage_total += cnt;
        if lim == "snapshot_interval_only" {
            snapshot_only = cnt;
        } else if lim == "initial_state_only" {
            initial_only = cnt;
        }
    }

    let demo_rev = dr
        .rows
        .iter()
        .find_map(|r| {
            let rev = cell_str(r, 2);
            if rev.len() >= 7 {
                return Some(rev.chars().take(10).collect::<String>());
            }
            let key = cell_str(r, 0);
            let seg = key.split(':').nth(3).unwrap_or("");
            if seg.len() >= 7 {
                Some(seg.chars().take(10).collect::<String>())
            } else {
                None
            }
        })
        .unwrap_or_else(|| String::from("not-recorded"));

    let recent_transitions: Vec<Value> = tr
        .rows
        .iter()
        .take(8)
        .map(|r| {
            let raw_tid = cell_str(r, 0);
            let subj = cell_str(r, 1);
            let st_type = cell_str(r, 2);
            let from_s = cell_str(r, 3);
            let to_s = cell_str(r, 4);
            json!({
                "transition_id": short_digest(&raw_tid),
                "raw_transition_id": raw_tid,
                "subject": short_subject_name(&subj),
                "state_type": st_type.clone(),
                "display_state_type": humanize_state_type_ko(&st_type),
                "from_state": from_s.clone(),
                "display_from": humanize_state_ko(&from_s),
                "to_state": to_s.clone(),
                "display_to": humanize_state_ko(&to_s),
                "completeness_pct": (cell_i64(r, 5).unwrap_or(0) as f64) / 100.0,
                "recorded_at": cell_str(r, 6)
            })
        })
        .collect();

    let latest_pg_state = tr
        .rows
        .iter()
        .find(|r| cell_str(r, 1).contains("postgresql"))
        .map(|r| {
            format!(
                "{} → {}",
                humanize_state_ko(&cell_str(r, 3)),
                humanize_state_ko(&cell_str(r, 4))
            )
        })
        .unwrap_or_else(|| {
            if durable_count > 0 {
                String::from("전환 기록 없음")
            } else {
                String::from("미측정")
            }
        });
    let latest_lb_state = tr
        .rows
        .iter()
        .find(|r| cell_str(r, 1).contains("loadbalancers"))
        .map(|r| {
            format!(
                "{} → {}",
                humanize_state_ko(&cell_str(r, 3)),
                humanize_state_ko(&cell_str(r, 4))
            )
        })
        .unwrap_or_else(|| {
            if edge_count > 0 {
                String::from("전환 기록 없음")
            } else {
                String::from("미측정")
            }
        });

    let has_aks_data = total_resources > 0 || total_batches > 0 || total_transitions > 0;
    let scenario_label = if !has_aks_data {
        String::from("수집된 AKS 데모 온톨로지 및 전환 데이터 없음 (미측정)")
    } else if service_id == "catalog-browse" {
        format!(
            "실측 시나리오: 카탈로그 조회 · 온톨로지 리소스 {total_resources}개 · 관측 배치 {total_batches}건"
        )
    } else {
        format!(
            "실측 시나리오: 주문 처리 · 온톨로지 리소스 {total_resources}개 · 관측 배치 {total_batches}건"
        )
    };

    let (slo1_tone, slo1_badge) = match availability_ratio {
        Some(pct) if pct >= 90.0 => ("tone-live", "충족"),
        Some(_) => ("tone-sre", "주의"),
        None => ("tone-neutral", "미측정"),
    };
    let (slo2_tone, slo2_badge) = match avg_comp {
        Some(pct) if pct >= 90.0 => ("tone-live", "충족"),
        Some(_) => ("tone-sre", "주의"),
        None => ("tone-neutral", "미측정"),
    };

    let cov_fmt = format_int_commas(coverage_total);
    let batches_fmt = format_int_commas(total_batches);
    let trans_fmt = format_int_commas(total_transitions);
    let res_fmt = format_int_commas(total_resources);
    let signals = if has_aks_data {
        vec![
            json!({
                "name": "transition_batches",
                "display_name": "상태 변경 관측 집계",
                "current": format!("{batches_fmt}건"),
                "baseline": format!("관측 항목 {cov_fmt}건"),
                "source": "postgres:operational_state_transition_batch",
                "display_source": "로컬 상태 기록"
            }),
            json!({
                "name": "state_transitions_recent",
                "display_name": "최근 상태 변경 횟수",
                "current": format!("{trans_fmt}건"),
                "baseline": format!("정상 회복 {healthy_transitions_i64}건"),
                "source": "postgres:operational_state_transition",
                "display_source": "로컬 상태 기록"
            }),
            json!({
                "name": "ontology_resources",
                "display_name": "관측 클라우드 리소스",
                "current": format!("{res_fmt}개"),
                "baseline": "실측 스냅샷 기준",
                "source": "postgres:ontology_resource",
                "display_source": "리소스 관계 그래프"
            }),
            json!({
                "name": "inventory_replica_lag",
                "display_name": "재고 복제 지연",
                "current": "데이터 없음 (미수집)",
                "baseline": "데이터 없음 (미수집)",
                "source": "collector_gap",
                "display_source": "수집기 미응답"
            }),
        ]
    } else {
        Vec::new()
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "service_id": service_id,
        "scenario_summary": scenario_label,
        "demo_repo_revision": demo_rev,
        "resource_total": total_resources,
        "transition_batch_count": total_batches,
        "transition_count": total_transitions,
        "coverage_total": coverage_total,
        "overall_status_tone": if has_aks_data { "tone-live" } else { "tone-neutral" },
        "overall_status_label": if has_aks_data { "실측 관측" } else { "미측정" },
        "effect_badge_tone": if total_transitions > 0 { "tone-live" } else { "tone-neutral" },
        "effect_badge_label": if total_transitions > 0 { "실측 기준선" } else { "미측정" },
        "action_name": "없음 (읽기 전용 관측)",
        "effect_text": if total_transitions > 0 {
            format!("상태 변경 기록 {trans_fmt}건 · 수집 회차 {batches_fmt}회 관측 중")
        } else {
            String::from("아직 수집된 상태 변경 기록이 없습니다")
        },
        "topology_nodes": {
            "gateway": {
                "title": "에지 · 로드밸런서 계층",
                "metric": if edge_count > 0 { format!("에지 리소스 {edge_count}개 · {latest_lb_state}") } else { String::from("미측정 (에지 리소스 없음)") },
                "status": if edge_count > 0 { "관측됨" } else { "미측정" },
                "tone": if edge_count > 0 { "tone-live" } else { "tone-neutral" },
                "facts": [
                    ["관측 에지 리소스", if edge_count > 0 { format!("{edge_count}건") } else { String::from("미측정") }],
                    ["최근 LB 상태 변경", latest_lb_state],
                    ["실행 환경", "읽기 전용 격리 (운영 변경 없음)"]
                ]
            },
            "orders": {
                "title": if service_id == "catalog-browse" { "카탈로그 · 컴퓨트 계층" } else { "컴퓨트 · AKS 워크로드" },
                "metric": if compute_count > 0 { format!("컴퓨트 {compute_count}개 · 기준 스냅샷 관측") } else { String::from("미측정 (컴퓨트 리소스 없음)") },
                "status": if compute_count > 0 { "관측됨" } else { "미측정" },
                "tone": if compute_count > 0 { "tone-live" } else { "tone-neutral" },
                "facts": [
                    ["컴퓨트/컨테이너 리소스", if compute_count > 0 { format!("{compute_count}건") } else { String::from("미측정") }],
                    ["기준 저장소 리비전", demo_rev.clone()],
                    ["서비스 시나리오", if service_id == "catalog-browse" { String::from("카탈로그 조회") } else { String::from("주문 처리") }]
                ]
            },
            "postgres": {
                "title": "데이터베이스 · 스토리지 계층",
                "metric": if durable_count > 0 { format!("저장소 {durable_count}개 · {latest_pg_state}") } else { String::from("미측정 (저장소 리소스 없음)") },
                "status": if durable_count > 0 { "관측됨" } else { "미측정" },
                "tone": if durable_count > 0 { "tone-live" } else { "tone-neutral" },
                "facts": [
                    ["DB/스토리지 리소스", if durable_count > 0 { format!("{durable_count}건") } else { String::from("미측정") }],
                    ["최근 DB 상태 변경", latest_pg_state],
                    ["상태 변경 집계", if total_batches > 0 { format!("{batches_fmt}건") } else { String::from("미측정") }]
                ]
            },
            "redis": {
                "title": "네트워크 · 캐시 계층",
                "metric": if network_cache_count > 0 || coverage_total > 0 { format!("네트워크/캐시 {network_cache_count}개 · 관측 항목 {cov_fmt}건") } else { String::from("미측정 (네트워크/캐시 없음)") },
                "status": if network_cache_count > 0 || coverage_total > 0 { "관측됨" } else { "미측정" },
                "tone": if network_cache_count > 0 || coverage_total > 0 { "tone-live" } else { "tone-neutral" },
                "facts": [
                    ["네트워크/DNS/PE 리소스", if network_cache_count > 0 { format!("{network_cache_count}건") } else { String::from("미측정") }],
                    ["상태 변경 관측 범위", if coverage_total > 0 { format!("{cov_fmt}건") } else { String::from("미측정") }],
                    ["실행 환경", "읽기 전용 격리"]
                ]
            }
        },
        "slo": {
            "availability_pct": availability_ratio,
            "completeness_pct": avg_comp,
            "slo1_status_tone": slo1_tone,
            "slo1_status_label": slo1_badge,
            "slo2_status_tone": slo2_tone,
            "slo2_status_label": slo2_badge,
            "slo1_label": match availability_ratio {
                Some(pct) => format!("실측 전환 회복률 {pct:.1}% · 정상 전환 {healthy_transitions_i64}/{total_transitions}건"),
                None => String::from("데이터 없음 (미수집)")
            },
            "slo2_label": match avg_comp {
                Some(pct) => format!("전환 근거 완전성 {pct:.1}% · 배치 {total_batches}건"),
                None => String::from("데이터 없음 (미수집)")
            },
            "unmeasured_gap": if coverage_total > 0 {
                format!(
                    "재고 복제 지연 미수집 · 커버리지 제약: 스냅샷 구간 한정 {snapshot_only}건, 초기 상태 한정 {initial_only}건"
                )
            } else {
                String::from("수집된 재고 복제 지연 및 커버리지 근거가 없습니다 (미수집)")
            }
        },
        "signals": signals,
        "recent_transitions": recent_transitions
    })
}

/// Panel 3 (`assurance-twin`): Posture, rule-level baseline diffs, and code-security reviews from PostgreSQL.
pub async fn fetch_assurance_twin(db: &DbHandle, review_key: Option<&str>) -> Value {
    let (
        ont_summary,
        outcome_totals,
        rule_groups,
        sec_reviews,
        completion_meta,
        code_sec_issues,
        active_findings,
        ont_rules,
        audit_outcomes,
        sim_targets_res,
    ) = tokio::join!(
        db.query_single_readonly(
            "SELECT count(*), \
             count(*) FILTER (WHERE object_type = 'Rule'), \
             count(*) FILTER (WHERE object_type = 'PolicyArtifact'), \
             COALESCE(MAX(revision), 1), \
             count(*) FILTER (WHERE object_type = 'Resource') \
             FROM ontology_resource",
        ),
        db.query_single_readonly(
            "SELECT COALESCE(value->>'outcome', 'unknown'), count(*) \
             FROM state_kv WHERE key LIKE 'baseline-evaluation:outcomes:%' \
             GROUP BY 1 ORDER BY 2 DESC LIMIT 32",
        ),
        db.query_single_readonly(
            "SELECT COALESCE(value->>'rule_ref', 'unknown') AS rule_ref, \
             count(*) FILTER (WHERE value->>'outcome' = 'compliant') AS comp_cnt, \
             count(*) FILTER (WHERE value->>'outcome' = 'violated') AS viol_cnt, \
             count(*) FILTER (WHERE value->>'outcome' = 'abstained') AS abst_cnt, \
             COALESCE(MAX(value->>'evaluated_at'), '') AS latest_at \
             FROM state_kv WHERE key LIKE 'baseline-evaluation:outcomes:%' \
             GROUP BY 1 ORDER BY viol_cnt DESC, abst_cnt DESC, comp_cnt DESC LIMIT 8",
        ),
        db.query_single_readonly(
            "SELECT key, \
             COALESCE(value->'package'->>'revision', ''), \
             COALESCE(value->'package'->'source'->>'provider', 'github'), \
             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM state_kv WHERE key LIKE 'runtime:code-security-review:%' \
             ORDER BY updated_at DESC LIMIT 4",
        ),
        db.query_single_readonly(
            "SELECT COALESCE(value->>'audit_ref', ''), \
             COALESCE(value->>'audit_digest', ''), \
             COALESCE(value->>'completed_at', '') \
             FROM state_kv WHERE key LIKE 'baseline-evaluation:coverage:%' \
             ORDER BY updated_at DESC LIMIT 1",
        ),
        db.query_single_readonly(
            "SELECT key, \
             jsonb_array_length(COALESCE(value->'issues', '[]'::jsonb)) AS issue_cnt, \
             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM state_kv \
             WHERE key LIKE 'runtime:code-security-issues:%' AND key NOT LIKE '%:artifacts-%' \
             ORDER BY updated_at DESC LIMIT 4",
        ),
        db.query_single_readonly(
            "SELECT key, \
             COALESCE(value->>'signal', 'unknown'), \
             COALESCE(value->>'severity', 'medium'), \
             COALESCE(value->>'status', 'active'), \
             COALESCE(value->>'assessed_by', 'Heimdall'), \
             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:%' \
             ORDER BY updated_at DESC LIMIT 6",
        ),
        db.query_single_readonly(
            "SELECT id, \
             COALESCE(properties->>'severity', 'medium'), \
             COALESCE(properties->>'resource_type', 'resource'), \
             COALESCE(properties->>'remediates', 'none'), \
             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM ontology_resource WHERE object_type = 'Rule' \
             ORDER BY CASE COALESCE(properties->>'severity', 'low') \
               WHEN 'critical' THEN 1 WHEN 'high' THEN 2 WHEN 'medium' THEN 3 ELSE 4 END, id \
             LIMIT 6",
        ),
        db.query_single_readonly(
            "SELECT \
             count(*) FILTER (WHERE action_kind = 'control_loop.compliant'), \
             count(*) FILTER (WHERE action_kind = 'control_loop.abstain'), \
             count(*) FILTER (WHERE action_kind = 'risk_gate.unified'), \
             COALESCE(MAX(entry_hash), ''), \
             (SELECT count(*) FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:%'), \
             COALESCE(to_char(MAX(created_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
             FROM audit_log",
        ),
        db.query_single_readonly(
            "SELECT r.id, \
             COALESCE(r.properties->>'resource_type', r.object_type), \
             COALESCE(r.properties->>'name', r.id), \
             (SELECT count(*) FROM ontology_link l WHERE l.from_id = r.id OR l.to_id = r.id) AS link_cnt \
             FROM ontology_resource r \
             WHERE r.object_type = 'Resource' \
             ORDER BY link_cnt DESC, r.revision DESC, r.id ASC \
             LIMIT 24",
        ),
    );

    let (Ok(ont), Ok(ot), Ok(rg), Ok(sr), Ok(cm), Ok(csi), Ok(af), Ok(orules), Ok(ao)) = (
        ont_summary,
        outcome_totals,
        rule_groups,
        sec_reviews,
        completion_meta,
        code_sec_issues,
        active_findings,
        ont_rules,
        audit_outcomes,
    ) else {
        return db.not_measured(
            "labs",
            "/api/v1/labs/assurance-twin",
            "postgres_unreachable",
        );
    };

    let ont_total = ont.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let rule_count = ont.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let policy_count = ont.rows.first().and_then(|r| cell_i64(r, 2)).unwrap_or(0);
    let max_rev = ont.rows.first().and_then(|r| cell_i64(r, 3)).unwrap_or(1);
    let cloud_resources = ont.rows.first().and_then(|r| cell_i64(r, 4)).unwrap_or(0);

    let mut compliant_total = 0_i64;
    let mut violated_total = 0_i64;
    let mut abstained_total = 0_i64;
    for r in &ot.rows {
        let o = cell_str(r, 0);
        let c = cell_i64(r, 1).unwrap_or(0);
        match o.as_str() {
            "compliant" => compliant_total = c,
            "violated" => violated_total = c,
            "abstained" => abstained_total = c,
            _ => {}
        }
    }
    let audit_compliant = ao.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let audit_abstained = ao.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let audit_hash = ao.rows.first().map(|r| cell_str(r, 3)).unwrap_or_default();
    let active_finding_cnt = ao
        .rows
        .first()
        .and_then(|r| cell_i64(r, 4))
        .unwrap_or_else(|| i64::try_from(af.rows.len()).unwrap_or(0));
    let audit_latest_at = ao.rows.first().map(|r| cell_str(r, 5)).unwrap_or_default();
    if compliant_total == 0 && violated_total == 0 && abstained_total == 0 {
        compliant_total = audit_compliant;
        violated_total = active_finding_cnt;
        abstained_total = audit_abstained;
    }

    let has_audit_window =
        !audit_hash.is_empty() || compliant_total > 0 || violated_total > 0 || abstained_total > 0;
    let audit_ref = cm
        .rows
        .first()
        .map(|r| cell_str(r, 0))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if has_audit_window {
                String::from("audit:postgres-7d-window")
            } else {
                String::from("-")
            }
        });
    let audit_digest = cm
        .rows
        .first()
        .map(|r| cell_str(r, 1))
        .filter(|s| !s.is_empty())
        .or_else(|| (!audit_hash.is_empty()).then_some(audit_hash))
        .unwrap_or_else(|| String::from("미측정"));
    let completed_at = cm
        .rows
        .first()
        .map(|r| cell_str(r, 2))
        .filter(|s| !s.is_empty())
        .or_else(|| {
            af.rows
                .first()
                .map(|r| cell_str(r, 5))
                .filter(|s| !s.is_empty())
        })
        .or_else(|| (!audit_latest_at.is_empty()).then_some(audit_latest_at))
        .unwrap_or_default();

    let mut reviews: Vec<Value> = Vec::new();

    for (idx, r) in sr.rows.iter().enumerate() {
        let raw_key = cell_str(r, 0);
        let rev_sha = cell_str(r, 1);
        let provider = cell_str(r, 2);
        let updated = cell_str(r, 3);
        let repo_slug = raw_key
            .split(':')
            .nth(2)
            .unwrap_or("aks-store-demo")
            .to_string();
        let short_sha: String = rev_sha.chars().take(8).collect();
        let rk = format!("{repo_slug}@{short_sha}");
        reviews.push(json!({
            "id": format!("sec-{idx}"),
            "review_key": rk,
            "title": format!("{repo_slug}@{short_sha} · 코드 보안 리뷰 ({provider})"),
            "verdict": "needs_review",
            "verdict_label": "검토 필요",
            "verdict_tone": "tone-sre",
            "mode": "shadow",
            "finding_count": violated_total,
            "freshness": "최신",
            "before": [
                format!("- 기준 스냅샷: #{max_rev} (전체 항목 {}건)", format_int_commas(ont_total)),
                format!("- 평가 정책 규칙: {}종 · 정책 수집 자료 {}건", format_int_commas(rule_count), format_int_commas(policy_count)),
                format!("- 기준선 준수 결과: {}건", format_int_commas(compliant_total))
            ],
            "after": [
                format!("+ 코드 보안 리뷰 대상: {repo_slug} ({short_sha})"),
                format!("+ 기준선 위반: {}건 · 판단 보류: {}건", format_int_commas(violated_total), format_int_commas(abstained_total)),
                "+ 운영 차단 여부: 없음 (읽기 전용 격리 · 운영 변경 없음)"
            ],
            "resources": [
                {
                    "ico": "/azure-icons/kubernetes-services.svg",
                    "name": format!("{repo_slug} · 커밋 {short_sha}"),
                    "sub": format!("제공자: {provider} · 기록 시각: {updated}"),
                    "sev": "검토 필요",
                    "cls": "tone-sre"
                }
            ],
            "activity_id": format!("sec-rev-{short_sha}"),
            "correlation_id": audit_ref.clone(),
            "evidence_digest": short_digest(&audit_digest),
            "source_revision": format!("ontology-rev-{max_rev}"),
            "withheld": format!("근거 부족으로 판단 보류 {abstained_total}건")
        }));
    }

    // Preserved code-security issue bundles (e.g. aks-store-demo after 7-day compaction)
    if reviews.is_empty() {
        for (idx, r) in csi.rows.iter().enumerate() {
            let raw_key = cell_str(r, 0);
            let issue_cnt = cell_i64(r, 1).unwrap_or(0);
            let updated = cell_str(r, 2);
            let repo_slug = raw_key
                .split(':')
                .nth(2)
                .unwrap_or("aks-store-demo")
                .to_string();
            let sha_full = raw_key.split(':').nth(3).unwrap_or("latest");
            let short_sha: String = sha_full.chars().take(8).collect();
            let rk = format!("{repo_slug}@{short_sha}");
            reviews.push(json!({
                "id": format!("csi-{idx}"),
                "review_key": rk,
                "display_ref": format!("{repo_slug} 보안 점검 ({issue_cnt}건)"),
                "raw_resource_type": "code-security-bundle",
                "title": format!("{repo_slug} · 코드 보안 이슈 번들 ({issue_cnt}건)"),
                "verdict": if issue_cnt > 0 { "needs_review" } else { "clear" },
                "verdict_label": if issue_cnt > 0 { "검토 필요" } else { "이상 없음" },
                "verdict_tone": if issue_cnt > 0 { "tone-sre" } else { "tone-live" },
                "mode": "shadow",
                "finding_count": issue_cnt,
                "freshness": "최신",
                "before": [
                    format!("- 기준 스냅샷: #{max_rev} (전체 항목 {}건)", format_int_commas(ont_total)),
                    format!("- 등록 정책 규칙: {}종 · 정책 수집 자료 {}건", format_int_commas(rule_count), format_int_commas(policy_count)),
                    format!("- 기준선 준수 기록: {}건", format_int_commas(compliant_total))
                ],
                "after": [
                    format!("+ 코드 보안 이슈: {issue_cnt}건 ({repo_slug})"),
                    format!("+ 활성 점검 신호: {}건 · 판단 보류: {}건", format_int_commas(active_finding_cnt), format_int_commas(abstained_total)),
                    "+ 운영 차단 여부: 없음 (읽기 전용 격리 · 운영 변경 없음)"
                ],
                "resources": [
                    {
                        "ico": "/azure-icons/kubernetes-services.svg",
                        "name": format!("{repo_slug} · 커밋 {short_sha}"),
                        "sub": format!("실측 보안 이슈 {issue_cnt}건 · 기록 시각: {updated}"),
                        "sev": if issue_cnt > 0 { "높음" } else { "정상" },
                        "cls": if issue_cnt > 0 { "tone-sec" } else { "tone-live" }
                    }
                ],
                "activity_id": format!("sec-issues-{short_sha}"),
                "correlation_id": audit_ref.clone(),
                "evidence_digest": short_digest(&audit_digest),
                "source_revision": format!("ontology-rev-{max_rev}"),
                "withheld": format!("근거 부족으로 판단 보류 {abstained_total}건")
            }));
        }
    }

    // Active analyzer findings preserved in state_kv
    for (idx, r) in af.rows.iter().enumerate() {
        let raw_key = cell_str(r, 0);
        let signal = cell_str(r, 1);
        let sev = cell_str(r, 2);
        let status = cell_str(r, 3);
        let assessed_by = cell_str(r, 4);
        let updated = cell_str(r, 5);
        let fid: String = raw_key
            .rsplit(':')
            .next()
            .unwrap_or("finding")
            .chars()
            .take(10)
            .collect();
        let rk = format!("finding/{signal}#{fid}");
        let is_high = sev.eq_ignore_ascii_case("high") || sev.eq_ignore_ascii_case("critical");
        let sig_ko = humanize_signal_ko(&signal);
        let sev_ko = humanize_severity_ko(&sev);
        let status_ko = humanize_finding_status_ko(&status);
        reviews.push(json!({
            "id": format!("af-{idx}"),
            "review_key": rk,
            "display_ref": format!("{sig_ko} #{}", idx + 1),
            "raw_resource_type": signal,
            "title": format!("{sig_ko} · 심각도 {sev_ko} · {assessed_by}"),
            "verdict": "needs_review",
            "verdict_label": "검토 필요",
            "verdict_tone": if is_high { "tone-sec" } else { "tone-sre" },
            "mode": "shadow",
            "finding_count": 1,
            "freshness": "최신",
            "before": [
                format!("- 기준선 신호: {sig_ko} (정상 기준선)"),
                format!("- 온톨로지 기준선: 리비전 {max_rev} (규칙 {rule_count}종)"),
                format!("- 평가 주체: {assessed_by}")
            ],
            "after": [
                format!("+ 활성 탐지: {sig_ko} [{sev_ko}] · 상태: {status_ko}"),
                format!("+ 기록 시각: {updated}"),
                "+ 운영 차단 여부: 없음 (격리 사전 검증 전용)"
            ],
            "resources": [
                {
                    "ico": "/azure-icons/container-apps.svg",
                    "name": format!("{sig_ko} · {status_ko}"),
                    "sub": format!("탐지 주체: {assessed_by} · 기록 시각: {updated}"),
                    "sev": sev_ko,
                    "cls": if is_high { "tone-sec" } else { "tone-sre" }
                }
            ],
            "activity_id": format!("finding-{fid}"),
            "correlation_id": audit_ref.clone(),
            "evidence_digest": short_digest(&audit_digest),
            "source_revision": format!("ontology-rev-{max_rev}"),
            "withheld": "없음"
        }));
    }

    for (idx, r) in rg.rows.iter().enumerate() {
        let rule_ref = cell_str(r, 0);
        let comp_cnt = cell_i64(r, 1).unwrap_or(0);
        let viol_cnt = cell_i64(r, 2).unwrap_or(0);
        let abst_cnt = cell_i64(r, 3).unwrap_or(0);
        let latest_at = cell_str(r, 4);
        let short_rule = rule_ref.strip_prefix("rule:").unwrap_or(&rule_ref);
        let rule_ko = humanize_rule_ko(short_rule, "");

        let (verdict, verdict_label, verdict_tone, sev, sev_cls) = if viol_cnt > 0 {
            (
                "needs_review",
                "검토 필요",
                "tone-sre",
                "위반 탐지",
                "tone-sec",
            )
        } else if abst_cnt > 0 && comp_cnt == 0 {
            (
                "unmeasured",
                "판단 보류",
                "tone-neutral",
                "보류",
                "tone-neutral",
            )
        } else {
            ("clear", "이상 없음", "tone-live", "준수", "tone-live")
        };

        let icon = if short_rule.contains("network") || short_rule.contains("nsg") {
            "/azure-icons/virtual-network.svg"
        } else if short_rule.contains("compute") || short_rule.contains("vm") {
            "/azure-icons/kubernetes-services.svg"
        } else if short_rule.contains("secret") || short_rule.contains("key") {
            "/azure-icons/key-vault.svg"
        } else {
            "/azure-icons/monitor.svg"
        };

        reviews.push(json!({
            "id": format!("rule-{idx}"),
            "review_key": short_rule,
            "display_ref": rule_ko.clone(),
            "raw_resource_type": short_rule,
            "title": format!("{rule_ko} · 위반 {viol_cnt} / 준수 {comp_cnt} / 보류 {abst_cnt}"),
            "verdict": verdict,
            "verdict_label": verdict_label,
            "verdict_tone": verdict_tone,
            "mode": "shadow",
            "finding_count": viol_cnt,
            "freshness": if abst_cnt > 0 && comp_cnt == 0 && viol_cnt == 0 { "근거 부족" } else { "최신" },
            "before": [
                format!("- 대상 규칙: {rule_ko}"),
                format!("- 온톨로지 기준선: 리비전 {max_rev} (총 규칙 {rule_count}종)"),
                format!("- 기준선 준수 리소스: {comp_cnt}건")
            ],
            "after": [
                format!("+ 정책 위반 탐지: {viol_cnt}건"),
                format!("+ 근거 부족으로 판단 보류: {abst_cnt}건"),
                format!("+ 평가 시각: {latest_at}")
            ],
            "resources": [
                {
                    "ico": icon,
                    "name": rule_ko,
                    "sub": format!("실측 평가 합계 {}건 (위반 {viol_cnt} · 준수 {comp_cnt} · 보류 {abst_cnt})", comp_cnt + viol_cnt + abst_cnt),
                    "sev": sev,
                    "cls": sev_cls
                }
            ],
            "activity_id": format!("baseline-rule-{idx}"),
            "correlation_id": audit_ref.clone(),
            "evidence_digest": short_digest(&audit_digest),
            "source_revision": format!("ontology-rev-{max_rev}"),
            "withheld": if abst_cnt > 0 {
                format!("근거 부족으로 판단 보류 {abst_cnt}건")
            } else {
                String::from("없음")
            }
        }));
    }

    // When historical baseline-evaluation:outcomes:* rows were compacted, project live ontology Rule definitions
    if rg.rows.is_empty() {
        for (idx, r) in orules.rows.iter().enumerate() {
            let rule_id = cell_str(r, 0);
            let sev = cell_str(r, 1);
            let rtype = cell_str(r, 2);
            let remediates = cell_str(r, 3);
            let updated = cell_str(r, 4);
            let is_high = sev.eq_ignore_ascii_case("high") || sev.eq_ignore_ascii_case("critical");
            let icon = if rule_id.contains("network") || rule_id.contains("nsg") {
                "/azure-icons/virtual-network.svg"
            } else if rule_id.contains("kubernetes") || rule_id.contains("compute") {
                "/azure-icons/kubernetes-services.svg"
            } else if rule_id.contains("secret") || rule_id.contains("key") {
                "/azure-icons/key-vault.svg"
            } else {
                "/azure-icons/monitor.svg"
            };
            let rtype_ko = humanize_resource_type_ko(&rtype);
            let sev_ko = humanize_severity_ko(&sev);
            let rule_ko = humanize_rule_ko(&rule_id, &rtype);
            let rem_ko = humanize_remediation_ko(&remediates);
            reviews.push(json!({
                "id": format!("ont-rule-{idx}"),
                "review_key": rule_id.clone(),
                "display_ref": rule_ko.clone(),
                "raw_resource_type": rtype,
                "raw_remediation": remediates,
                "title": format!("{rule_ko} · 심각도 {sev_ko}"),
                "verdict": "clear",
                "verdict_label": if is_high { "고위험 규칙 · 위반 0건" } else { "기준선 규칙 · 정상" },
                "verdict_tone": "tone-live",
                "mode": "shadow",
                "finding_count": 0,
                "freshness": "최신",
                "before": [
                    format!("- 대상 규칙: {rule_ko}"),
                    format!("- 대상 리소스 유형: {rtype_ko}"),
                    format!("- 온톨로지 기준선: 리비전 {max_rev} (총 규칙 {rule_count}종)")
                ],
                "after": [
                    format!("+ 심각도: {sev_ko} · 권장 조치: {rem_ko}"),
                    format!("+ 최근 갱신: {updated}"),
                    "+ 운영 차단 여부: 없음 (격리 정책 시뮬레이션)"
                ],
                "resources": [
                    {
                        "ico": icon,
                        "name": rule_ko,
                        "sub": format!("대상 유형: {rtype_ko} · 권장 조치: {rem_ko}"),
                        "sev": sev_ko,
                        "cls": if is_high { "tone-sre" } else { "tone-live" }
                    }
                ],
                "activity_id": format!("ont-rule-{idx}"),
                "correlation_id": audit_ref.clone(),
                "evidence_digest": short_digest(&audit_digest),
                "source_revision": format!("ontology-rev-{max_rev}"),
                "withheld": "없음"
            }));
        }
    }

    let detail = match review_key {
        Some(req_key) => reviews
            .iter()
            .find(|item| {
                item["review_key"]
                    .as_str()
                    .is_some_and(|k| k.eq_ignore_ascii_case(req_key))
                    || item["id"]
                        .as_str()
                        .is_some_and(|k| k.eq_ignore_ascii_case(req_key))
            })
            .cloned()
            .unwrap_or_else(|| {
                json!({
                    "review_key": req_key,
                    "verdict": "not_found_in_postgres",
                    "verdict_label": "등록되지 않은 리뷰",
                    "verdict_tone": "tone-neutral",
                    "note": "요청한 리뷰가 저장된 사전 검증 목록에 없습니다."
                })
            }),
        None => reviews.first().cloned().unwrap_or(Value::Null),
    };

    let simulator_targets: Vec<Value> = sim_targets_res
        .map(|res| {
            res.rows
                .iter()
                .map(|r| {
                    let id = cell_str(r, 0);
                    let rtype = cell_str(r, 1);
                    let raw_name = cell_str(r, 2);
                    let link_cnt = cell_i64(r, 3).unwrap_or(0);
                    let label = short_subject_name(&raw_name);
                    json!({
                        "id": id,
                        "label": label,
                        "resource_type": rtype,
                        "link_count": link_cnt
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "posture": {
            "revision": format!("ontology-rev-{max_rev}"),
            "ontology_resource_count": ont_total,
            "cloud_resource_count": cloud_resources,
            "rule_count": rule_count,
            "policy_artifact_count": policy_count,
            "compliant_count": compliant_total,
            "violated_count": violated_total,
            "abstained_count": abstained_total,
            "evaluated_at": completed_at,
            "audit_ref": audit_ref,
            "audit_digest": short_digest(&audit_digest)
        },
        "reviews": reviews,
        "detail": detail,
        "simulator_targets": simulator_targets
    })
}

#[derive(Clone, Debug)]
pub struct TwinBlastNode {
    pub id: String,
    pub label: String,
    pub resource_type: String,
    pub hop: u8,
    pub via_link: String,
}

#[derive(Clone, Debug)]
pub struct TwinTargetBlastRadius {
    pub target_id: String,
    pub target_label: String,
    pub target_resource_type: String,
    pub ontology_revision: i64,
    pub direct_links: usize,
    /// Everything a change reaches within two steps. `two_hop_nodes` lists the nearest ones.
    pub total_affected: usize,
    pub two_hop_nodes: Vec<TwinBlastNode>,
}
