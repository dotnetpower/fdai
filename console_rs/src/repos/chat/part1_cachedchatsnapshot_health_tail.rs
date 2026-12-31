// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Included by part1_cachedchatsnapshot.rs to keep the parent source below the 2,000-line SRP ceiling.
pub async fn fetch_chat_health(db: &DbHandle) -> Value {
    // Single consolidated read-only aggregate query (7 PostgreSQL round-trips -> 1)
    let consolidated_sql = concat!(
        "SELECT \
        (SELECT count(*) FROM ontology_resource), \
        (SELECT max(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) FROM ontology_resource), \
        (SELECT count(*) FROM ontology_link), \
        (SELECT count(*) FROM audit_log), \
        (SELECT max(seq) FROM audit_log), \
        (SELECT max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) FROM audit_log), \
        (SELECT count(*) FROM operator_incident_projection WHERE ",
        crate::repos::overview::current_incident_sql!(),
        "), \
        (SELECT count(*) FROM conversation_outbound_delivery), \
        (SELECT count(*) FROM llm_invocation), \
        (SELECT count(*) FROM state_kv kv WHERE ",
        crate::repos::overview::hil_park_pending_predicate_sql!(),
        "), \
        (SELECT count(*) FROM operator_incident_projection WHERE ",
        crate::repos::overview::current_incident_sql!(),
        " AND ",
        crate::repos::overview::incident_state_sql!(),
        " NOT IN ('resolved', 'closed')), \
        (SELECT count(*) FROM ontology_resource WHERE ",
        crate::repos::resource_kinds::counted_resource_sql!(),
        ")"
    );

    match db.query_single_readonly(consolidated_sql).await {
        Ok(res) => {
            let row = res.rows.first().map(Vec::as_slice).unwrap_or(&[]);
            json!({
                "measurement_status": "measured",
                "measurement_state": "measured",
                "source": "postgres-direct",
                "domain": "chat",
                "available": true,
                "mode": "postgres-direct-readonly",
                "read_only_boundary": true,
                "unmeasured_never_zero": true,
                "sse_endpoint": "/api/v1/chat/stream",
                "counts": {
                    "ontology_resources": cell_i64(row, 0),
                    "resource_instances": cell_i64(row, 11),
                    "ontology_links": cell_i64(row, 2),
                    "audit_log": cell_i64(row, 3),
                    "incident_projections": cell_i64(row, 6),
                    "active_incidents": cell_i64(row, 10),
                    "outbound_deliveries": cell_i64(row, 7),
                    "llm_invocations": cell_i64(row, 8),
                    "hil_pending": cell_i64(row, 9)
                },
                "latest_audit_seq": cell_i64(row, 4),
                "latest_audit_at": cell_str(row, 5),
                "latest_resource_at": cell_str(row, 1)
            })
        }
        Err(_) => db.not_measured("chat", "/api/v1/chat/health", "postgres_unreachable"),
    }
}

/// Same rule as `INCIDENT_COUNTS_SQL`: everything but a resolved or closed incident is open.
#[must_use]
pub fn is_open_incident_state(raw: &str) -> bool {
    !matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "resolved" | "closed"
    )
}

#[must_use]
pub fn human_state_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "in_progress" | "active" | "open" | "running" => "진행 중",
        "resolved" | "closed" | "completed" => "해결됨",
        "pending" | "waiting" => "대기 중",
        "delivered" => "전달 완료",
        "failed" | "error" => "실패",
        "denied" | "blocked" => "차단됨",
        _ => "기록됨",
    }
}

#[must_use]
pub fn human_vertical_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "resilience" => "복원력",
        "change_safety" => "변경 안전",
        "cost_governance" => "비용 거버넌스",
        "security" => "보안",
        _ => "운영",
    }
}

#[must_use]
pub fn human_severity_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "critical" | "sev1" | "p0" => "긴급",
        "high" | "sev2" | "p1" => "높음",
        "medium" | "moderate" | "sev3" | "p2" => "보통",
        "low" | "sev4" | "p3" => "낮음",
        "info" | "informational" => "정보",
        _ => "미측정",
    }
}

#[must_use]
pub fn human_channel_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "web" => "웹 콘솔",
        "teams" => "Teams",
        "slack" => "Slack",
        "telegram" => "Telegram",
        "email" => "이메일",
        "webhook" => "웹훅",
        _ => "운영 채널",
    }
}

#[must_use]
pub fn human_mode_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "shadow" => "섀도 모드",
        "enforce" => "적용 모드",
        "dry_run" | "dry-run" => "모의 실행",
        "read_only" | "readonly" => "조회 전용",
        _ => "관측 모드",
    }
}

#[must_use]
pub fn human_actor_ko(raw: &str) -> &'static str {
    let k = raw.trim().to_ascii_lowercase();
    let has_tok = |needle: &str| {
        k.split(|c: char| !c.is_ascii_alphanumeric())
            .any(|tok| tok == needle)
    };
    // Fixed 15-agent pantheon token matching (token-boundary safe so e.g. "var" never matches "variable")
    if has_tok("odin") {
        "Odin (지식·오케스트레이션)"
    } else if has_tok("huginn") {
        "Huginn (인벤토리 수집기)"
    } else if has_tok("heimdall") {
        "Heimdall (관측 수집기)"
    } else if has_tok("forseti") {
        "Forseti (정책 심의 엔진)"
    } else if has_tok("var") {
        "Var (위험·승인 심사기)"
    } else if has_tok("thor") {
        "Thor (격리 실행기)"
    } else if has_tok("vidar") {
        "Vidar (실행 효과 검증기)"
    } else if has_tok("bragi") {
        "Bragi (운영 설명 어시스턴트)"
    } else if has_tok("njord") {
        "Njord (비용 거버넌스 분석기)"
    } else if has_tok("freyr") {
        "Freyr (예측·용량 분석기)"
    } else if has_tok("loki") {
        "Loki (카오스·복원력 검증기)"
    } else if has_tok("mimir") {
        "Mimir (규칙 평가기)"
    } else if has_tok("muninn") {
        "Muninn (온톨로지 저장소)"
    } else if has_tok("saga") {
        "Saga (운영 이력)"
    } else if has_tok("norns") {
        "Norns (학습·지식 증류기)"
    } else if k.starts_with("fdai.delivery.") {
        if has_tok("azure") {
            "Azure 수집·전달 어댑터"
        } else if has_tok("kubernetes") || has_tok("k8s") {
            "Kubernetes 수집·전달 어댑터"
        } else if has_tok("postgres") || has_tok("persistence") {
            "PostgreSQL 원장 어댑터"
        } else if has_tok("llm") {
            "LLM 추론 어댑터"
        } else if has_tok("hil") {
            "승인 전달 어댑터"
        } else {
            "FDAI 수집·전달 어댑터"
        }
    } else if has_tok("hil") || k.contains("hil_resume") || k.contains("hil-resume") {
        "승인 워크플로"
    } else if k.contains("control_loop") || k.contains("control-loop") {
        "자율 제어 루프"
    } else if has_tok("measurement") || has_tok("observer") {
        "관측 수집기"
    } else if has_tok("inventory") {
        "인벤토리 수집기"
    } else if has_tok("ontology") {
        "온톨로지 저장소"
    } else if has_tok("policy") {
        "정책 심의 엔진"
    } else if has_tok("audit") {
        "운영 이력"
    } else if has_tok("executor") {
        "격리 실행기"
    } else {
        "FDAI 운영 시스템"
    }
}

#[must_use]
pub fn human_action_ko(raw: &str) -> &'static str {
    let k = raw.trim().to_ascii_lowercase();
    match k.as_str() {
        "hil.requested" => "담당자 승인 요청 생성",
        "hil.approved" => "담당자 승인 완료",
        "hil.denied" => "담당자 승인 거절",
        "hil.timeout" => "승인 대기 만료",
        "hil.resumed" => "승인 후 작업 재개",
        "measurement.control_loop.v1" => "운영 상태 주기 측정",
        "control_loop.t0_evaluate" => "T0 OPA 정책 규칙 평가",
        "control_loop.t1_evaluate" => "실시간 정책·규칙 평가",
        "control_loop.abstain" => "근거 보류(자동 조치 중단)",
        "control_loop.compliant" => "정책 준수 확인",
        "analyzer.finding.detected" => "정책·이상 항목 탐지",
        "inventory.observer.sync" => "인벤토리 동기화",
        "risk_gate.unified" => "위험 등급 심사",
        "rca.hypothesis" => "근본 원인 추정",
        "chat_session_save" => "채팅 대화 저장",
        _ if k.starts_with("observation_campaign.") => "정기 관측 캠페인",
        _ if k.starts_with("analyzer.") => "정책·이상 항목 탐지",
        _ if k.starts_with("hil.") => "담당자 승인 절차 처리",
        _ if k.starts_with("measurement.") => "운영 상태 측정 기록",
        _ if k.starts_with("incident.") => "인시던트 대응 처리",
        _ if k.starts_with("security.") || k.starts_with("code_security.") => "보안 점검 수행",
        _ if k.starts_with("policy.") || k.starts_with("rule.") => "운영 규칙 평가",
        _ if k.starts_with("inventory.") || k.starts_with("ontology.") => "리소스 상태 갱신",
        _ => "운영 활동 기록",
    }
}

#[must_use]
pub fn human_rule_ko(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    let normalized = s.replace(" · ", ".").to_ascii_lowercase();
    match normalized.as_str() {
        "compute.vm.environment-tag.required" => "가상 머신 필수 environment 태그 기준".to_string(),
        "compute.vm.managed-identity.assigned" => "가상 머신 관리 ID 할당 기준".to_string(),
        "compute.vm-scale-set.zone-redundancy" => {
            "가상 머신 확장 집합 가용성 영역 이중화 기준".to_string()
        }
        "disk.snapshot-policy.required" => "디스크 스냅샷 정책 필수 기준".to_string(),
        "cache.zone-redundant" => "캐시 가용성 영역 이중화 기준".to_string(),
        "network.nsg.open-ssh" => "NSG 공용 SSH 포트 차단 기준".to_string(),
        "security.key-vault.public-access" => "Key Vault 공용 접근 차단 기준".to_string(),
        "kubernetes.cluster.private-cluster" => "AKS 비공개 클러스터 구성 기준".to_string(),
        "object-storage.private-endpoint.required" => {
            "스토리지 프라이빗 엔드포인트 필수 기준".to_string()
        }
        _ if normalized.contains("private-cluster") => "AKS 비공개 클러스터 구성 기준".to_string(),
        _ if normalized.contains("private-endpoint") => "프라이빗 엔드포인트 필수 기준".to_string(),
        _ if normalized.contains("environment-tag") => "필수 environment 태그 기준".to_string(),
        _ if normalized.contains("managed-identity") => "관리 ID 할당 기준".to_string(),
        _ if normalized.contains("snapshot-policy") || normalized.contains("snapshot") => {
            "디스크 스냅샷 정책 기준".to_string()
        }
        _ if normalized.contains("zone-redundan") => "가용성 영역 이중화 기준".to_string(),
        _ if normalized.contains("ssl-enforcement") => {
            "PostgreSQL SSL 암호화 필수 기준".to_string()
        }
        _ if normalized.contains("public-access") => "공용 접근 차단 기준".to_string(),
        _ if normalized.contains("ddos") => "DDoS 보호 정책 기준".to_string(),
        _ if normalized.contains("tag") => "리소스 태그 정책 기준".to_string(),
        _ if normalized.starts_with("defender.assessment.") => format!(
            "Defender 권장 사항 · {}",
            normalized["defender.assessment.".len()..].replace(['.', '_', '-'], " ")
        ),
        _ => s.replace(" · ", " ").replace(['.', '_', '-'], " "),
    }
}

#[must_use]
pub fn human_remediation_ko(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    let k = s.to_ascii_lowercase();
    match k.as_str() {
        "remediate.tag-add" => "필수 태그 자동 추가".to_string(),
        "remediate.tag-update" => "리소스 태그 보정".to_string(),
        "remediate.scale-out" => "노드 풀 수평 확장".to_string(),
        "remediate.restart" => "워크로드 재시작".to_string(),
        "remediate.revoke-access" => "임시 접근 권한 회수".to_string(),
        "remediate.restrict-network" => "네트워크 접근 제한".to_string(),
        _ if k.starts_with("remediate.") => {
            let tail = k
                .trim_start_matches("remediate.")
                .replace(['.', '_', '-'], " ");
            format!("{tail} 조치")
        }
        _ => human_action_ko(s).to_string(),
    }
}

/// Extract the affected resource short name from `operator_incident_projection.search_document`
/// (e.g. `"... resource:compute/vm/gpu-validation"` -> `"gpu-validation"`).
///
/// Collected incidents record a provider path instead of the `resource:` form. A bare
/// `scope-<hash>` is a whole subscription, so it yields no resource name.
#[must_use]
pub fn extract_incident_target_resource(search_doc: &str) -> String {
    let last_segment = |path: &str| -> Option<String> {
        let last = path.trim_end_matches('/').rsplit('/').next()?.trim();
        (!last.is_empty()).then(|| last.to_string())
    };
    let is_provider_path = |token: &&str| {
        let low = token.to_ascii_lowercase();
        (low.starts_with("scope-") || low.starts_with("/subscriptions/"))
            && low.contains("/providers/")
    };
    search_doc
        .split_whitespace()
        .find_map(|token| token.strip_prefix("resource:").and_then(last_segment))
        .or_else(|| {
            search_doc
                .split_whitespace()
                .find(is_provider_path)
                .and_then(last_segment)
        })
        .unwrap_or_default()
}

pub(super) fn is_leap_year(year: u32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

pub(super) fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}
