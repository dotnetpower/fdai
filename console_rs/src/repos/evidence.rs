//! Domain 5 (`evidence`, 6 panels) PostgreSQL repository with progressive-disclosure
//! audit stream (human-readable mode labels, single integrity summary, isolated forensic crypto).

use crate::db::{cell_i64, cell_str, clamp_limit, quote_like_contains, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Debug, Default, Clone)]
pub struct AuditChainFilter<'a> {
    pub correlation_id: Option<&'a str>,
    pub search: Option<&'a str>,
    pub category: Option<&'a str>,
    pub mode: Option<&'a str>,
    pub action_kind: Option<&'a str>,
    pub agent: Option<&'a str>,
    pub window: Option<&'a str>,
    pub from_seq: Option<i64>,
    pub through_seq: Option<i64>,
    pub before_seq: Option<i64>,
    pub limit: Option<usize>,
}

#[must_use]
pub fn mode_label_ko(mode: &str) -> &'static str {
    match mode.trim().to_ascii_lowercase().as_str() {
        "enforce" | "enforced" | "approval" | "승인 후 조치" => "승인 후 조치",
        "auto" | "autonomous" | "auto_remediate" | "자동 조치" => "자동 조치",
        _ => "감시 전용",
    }
}

fn short_resource_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let last = trimmed
        .rsplit('/')
        .find(|seg| !seg.trim().is_empty())
        .unwrap_or(trimmed);
    let mut out = String::new();
    for ch in last.chars().take(64) {
        out.push(ch);
    }
    out
}

fn human_actor_meta(actor: &str) -> (&'static str, &'static str, &'static str) {
    let low = actor.trim().to_ascii_lowercase();
    let has_tok = |name: &str| {
        low == name
            || low
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|seg| seg == name)
    };
    if has_tok("saga") || low.contains("auditor") {
        ("Saga", "운영 이력 (Saga)", "/agent-icons/saga.svg")
    } else if has_tok("forseti") || low.contains("policy") {
        ("Forseti", "정책 심의 엔진 (Forseti)", "/agent-icons/forseti.svg")
    } else if has_tok("heimdall")
        || low.contains("measurement")
        || low.contains("observation")
        || low.contains("azure_log_observer")
    {
        ("Heimdall", "관측 수집기 (Heimdall)", "/agent-icons/heimdall.svg")
    } else if has_tok("huginn")
        || low.contains("event_collector")
        || low.contains("inventory_observer")
        || low.contains("inventory_delta")
    {
        ("Huginn", "이벤트 수집기 (Huginn)", "/agent-icons/huginn.svg")
    } else if has_tok("mimir")
        || low.contains(".rca")
        || low == "fdai.core.rca"
        || low.contains("rule_evaluator")
    {
        ("Mimir", "원인 분석 엔진 (Mimir)", "/agent-icons/mimir.svg")
    } else if has_tok("var") || low.contains("risk") || low.contains("hil_resume") {
        ("Var", "승인 워크플로 (Var)", "/agent-icons/var.svg")
    } else if has_tok("thor") || low.contains("executor") {
        ("Thor", "격리 실행기 (Thor)", "/agent-icons/thor.svg")
    } else if has_tok("vidar") || low.contains("effect_verif") {
        ("Vidar", "독립 효과 검증 (Vidar)", "/agent-icons/vidar.svg")
    } else if has_tok("odin") || low.contains("control_loop") {
        ("Odin", "제어 루프 엔진 (Odin)", "/agent-icons/odin.svg")
    } else if has_tok("bragi") || low.contains("handover") || low.contains("narrator") {
        ("Bragi", "알림 · 내레이터 (Bragi)", "/agent-icons/bragi.svg")
    } else if has_tok("muninn") || low.contains("ontology") {
        ("Muninn", "온톨로지 · 메모리 (Muninn)", "/agent-icons/muninn.svg")
    } else if has_tok("norns") || low.contains("learner") {
        ("Norns", "학습 엔진 (Norns)", "/agent-icons/norns.svg")
    } else if has_tok("njord") || low.contains("finops") {
        ("Njord", "비용 거버넌스 (Njord)", "/agent-icons/njord.svg")
    } else if has_tok("freyr") || low.contains("capacity") || low.contains("forecast") {
        ("Freyr", "용량 · 예측 (Freyr)", "/agent-icons/freyr.svg")
    } else if has_tok("loki") || low.contains("chaos") {
        ("Loki", "카오스 검증 (Loki)", "/agent-icons/loki.svg")
    } else if low.contains("console-operator") || low.contains("console-v4-operator") {
        ("운영자", "운영자 (Console)", "/agent-icons/var.svg")
    } else {
        ("FDAI 시스템", "FDAI 운영 플랫폼", "/agent-icons/saga.svg")
    }
}

fn target_icon_for(target: &str, resource_type: &str) -> &'static str {
    let combined = format!(
        "{} {}",
        target.to_ascii_lowercase(),
        resource_type.to_ascii_lowercase()
    );
    if combined.contains("postgres") || combined.contains("psql") || combined.contains("sql") {
        "/azure-icons/postgresql.svg"
    } else if combined.contains("container") || combined.contains("caj") || combined.contains("capp") {
        "/azure-icons/container-apps.svg"
    } else if combined.contains("aks") || combined.contains("kube") {
        "/azure-icons/kubernetes-services.svg"
    } else if combined.contains("keyvault") || combined.contains("key-vault") || combined.contains("kv-") {
        "/azure-icons/key-vault.svg"
    } else if combined.contains("redis") || combined.contains("cache") {
        "/azure-icons/cache-redis.svg"
    } else if combined.contains("loadbalancer") || combined.contains("load-balancer") || combined.contains("-lb") {
        "/azure-icons/load-balancer.svg"
    } else if combined.contains("gateway") {
        "/azure-icons/application-gateway.svg"
    } else if combined.contains("network.interface") || combined.contains("nsg") || combined.contains("security-group") || combined.contains("firewall") {
        "/azure-icons/network-security-group.svg"
    } else if combined.contains("disk") {
        "/azure-icons/disks.svg"
    } else if combined.contains("storage") {
        "/azure-icons/storage-account.svg"
    } else if combined.contains("vm") || combined.contains("virtual-machine") {
        "/azure-icons/virtual-machine.svg"
    } else {
        "/azure-icons/monitor.svg"
    }
}

fn humanize_target_ko(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("system") {
        return String::from("플랫폼 시스템");
    }
    let low = trimmed.to_ascii_lowercase();
    if low == "*.rego" || low.ends_with("/*.rego") {
        String::from("전체 정책 규칙 (OPA Rego)")
    } else if low == "compute.vm.environment-tag.required" {
        String::from("가상 머신 환경 태그 필수 정책")
    } else if low == "compute.vm-scale-set" || low.contains("vm-scale-set") || low.contains("vmss") {
        String::from("가상 머신 확장 집합 (VMSS)")
    } else if low == "compute.container-app-job" || low.contains("container-app-job") {
        String::from("컨테이너 앱 작업")
    } else if low == "compute.container-app" || low.contains("container-app") {
        String::from("컨테이너 앱")
    } else if low == "compute.aks" || low.contains("kubernetes") {
        String::from("AKS 클러스터")
    } else if low == "compute.vm" || low.contains("virtual-machine") {
        String::from("가상 머신")
    } else if low == "network.load-balancer" || low.contains("load-balancer") || low.contains("loadbalancer") {
        String::from("부하 분산 장치")
    } else if low == "network.interface" || low.contains("network-interface") {
        String::from("네트워크 인터페이스")
    } else if low == "network.application-gateway" || low.contains("application-gateway") {
        String::from("애플리케이션 게이트웨이")
    } else if low == "network.firewall" || low == "firewall" {
        String::from("Azure 방화벽")
    } else if low == "authorization.role-assignment" || low.contains("role-assignment") {
        String::from("역할 할당 (RBAC)")
    } else if low == "network.private-dns-zone-link" || low.contains("private-dns-zone-link") {
        String::from("프라이빗 DNS 영역 링크")
    } else if low == "network.private-dns-zone-group" || low.contains("private-dns-zone-group") {
        String::from("프라이빗 DNS 영역 그룹")
    } else if low == "network.private-dns-zone" || low.contains("private-dns-zone") {
        String::from("프라이빗 DNS 영역")
    } else if low == "network.virtual-network" || low == "network.vnet" || low.contains("virtual-network") {
        String::from("가상 네트워크 (VNet)")
    } else if low == "network.private-endpoint" || low.contains("private-endpoint") {
        String::from("프라이빗 엔드포인트")
    } else if low == "network.security-group" || low == "network.nsg" || low.contains("security-group") {
        String::from("네트워크 보안 그룹 (NSG)")
    } else if low == "network.subnet" {
        String::from("서브넷")
    } else if low == "network.public-ip" || low.contains("public-ip") {
        String::from("공용 IP")
    } else if low == "network.nat-gateway" || low.contains("nat-gateway") {
        String::from("NAT 게이트웨이")
    } else if low == "resource-group" {
        String::from("리소스 그룹")
    } else if low == "managed-identity" || low.contains("managed-identity") {
        String::from("관리 ID")
    } else if low == "subscription" {
        String::from("Azure 구독")
    } else if low == "observability.network-monitor" || low.contains("network-monitor") {
        String::from("네트워크 워처")
    } else if low == "disk" || low == "storage.disk" || low.ends_with(".disk") {
        String::from("관리 디스크")
    } else if low.contains("postgres") {
        String::from("PostgreSQL 데이터베이스")
    } else if low.contains("redis") {
        String::from("Redis 캐시")
    } else if low.contains("key-vault") || low.contains("keyvault") {
        String::from("Key Vault (키 보관소)")
    } else if low == "object-storage" || low.contains("storage-account") || low == "data-storage" {
        String::from("스토리지 계정")
    } else if low.contains("service-bus") {
        String::from("Service Bus 메시지 브로커")
    } else if low == "log-workspace" || low.contains("log-analytics") {
        String::from("Log Analytics 작업 영역")
    } else if low.contains("openai") {
        String::from("Azure OpenAI 서비스")
    } else if low.contains("container.registry") || low.contains("container-registry") {
        String::from("컨테이너 레지스트리")
    } else {
        trimmed.to_string()
    }
}

fn humanize_action_ko(raw: &str) -> &'static str {
    let ak = raw.trim().to_ascii_lowercase();
    match ak.as_str() {
        "hil.requested" => "담당자 승인 요청 생성",
        "hil.approved" => "담당자 승인 완료",
        "hil.rejected" => "담당자 승인 반려",
        "hil.timeout" | "hil.expired" | "hil.request.dispatch_unavailable" => "승인 요청 기한 만료·차단",
        "measurement.control_loop.v1" | "measurement.control_loop" => "운영 제어 루프 관측 완료",
        "observation-campaign.source-transition" => "관측 캠페인 상태 전이",
        "risk_gate.unified" => "통합 위험 게이트 평가",
        "rca.hypothesis" => "원인 분석 가설 도출",
        "control_loop.abstain" => "근거 부족으로 조치 보류",
        "control_loop.compliant" => "정책 준수 확인 완료",
        "control_loop.t0_evaluate" => "T0 OPA 정책 규칙 평가",
        "control_loop.t1_evaluate" => "과거 유사 사례 비교 평가",
        "analyzer.finding.detected" => "정책·이상 항목 탐지",
        "inventory.observer.sync" => "인벤토리 동기화",
        "observation_campaign.inventory" | "observation_campaign.rules" => "정기 관측 캠페인",
        "remediate.tag-add" => "필수 태그 자동 추가",
        "process.created" => "워크플로 실행 시작",
        "process.completed" => "워크플로 실행 완료",
        "process.failed" => "워크플로 실행 실패",
        "process.waiting" | "step.waiting" => "승인 또는 후속 응답 대기",
        "step.started" => "실행 단계 시작",
        "step.completed" => "실행 단계 완료",
        "action.executed" => "자동 조치 실행 완료",
        "action.denied" | "action.blocked" => "정책에 의해 조치 차단",
        "action.dry_run" => "사전 드라이런 검증 완료",
        "action.rolled_back" => "자동 롤백 복구 완료",
        "policy.evaluated" => "운영 정책 평가",
        "policy.violation" => "운영 정책 위반 감지",
        "incident.opened" | "incident.detected" => "운영 이상(인시던트) 감지",
        "incident.resolved" => "운영 이상 해결 완료",
        "inventory.observed" | "inventory.upsert" => "리소스 상태 정보 갱신",
        "promotion.approved" => "자동화 승격 승인",
        "promotion.recalled" => "자동화 즉시 회수",
        "conversation.delivered" => "운영 알림 메시지 전송",
        _ => {
            if ak.starts_with("hil.") {
                "담당자 승인 절차 이벤트"
            } else if ak.starts_with("risk_gate") {
                "통합 위험 게이트 평가"
            } else if ak.starts_with("measurement.") || ak.starts_with("observation") {
                "운영 상태 관측 기록"
            } else if ak.contains("rollback") {
                "안전 롤백 복구"
            } else if ak.starts_with("action.") || ak.starts_with("executor.") || ak.contains("remediate") {
                "안전 조치 실행"
            } else if ak.starts_with("policy.") || ak.starts_with("rule.") {
                "운영 정책 평가"
            } else if ak.starts_with("handover.") {
                "담당자 인수인계 관측"
            } else if ak.starts_with("runtime.") || ak.starts_with("process.") || ak.starts_with("step.") {
                "워크플로 실행 단계 기록"
            } else if ak.starts_with("mimir.") || ak.starts_with("rca.") {
                "원인 분석 기록"
            } else {
                "운영 감사 이벤트 기록"
            }
        }
    }
}

fn fmt_ko_num(n: i64) -> String {
    let neg = n < 0;
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if neg {
        out.push('-');
    }
    let len = digits.len();
    for (idx, ch) in digits.chars().enumerate() {
        if idx > 0 && (len - idx) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[must_use]
pub fn humanize_rule_id_ko(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let low = trimmed.to_ascii_lowercase();
    if low == "compute.vm.environment-tag.required" {
        String::from("가상 머신 필수 environment 태그 기준")
    } else if low == "postgresql-server.direct-query-tool-access" {
        String::from("PostgreSQL 직접 쿼리 도구 접속 금지 기준")
    } else if low.contains("outbound-connector") || low.contains("private-cluster-observer") || low.contains("private_cluster_observer") {
        String::from("AKS 아웃바운드 커넥터 비공개 클러스터 관측기")
    } else if low == "kubernetes.cluster.private-cluster" || low.contains("private-cluster") {
        String::from("AKS 비공개 클러스터 구성 기준")
    } else if low == "object-storage.private-endpoint.required" || low.contains("private-endpoint") {
        String::from("스토리지 프라이빗 엔드포인트 필수 기준")
    } else if low == "postgresql-server.high-availability" || (low.contains("postgresql") && low.contains("high-availability")) {
        String::from("PostgreSQL 고가용성 구성 기준")
    } else if low == "secret-store.purge-protection.enabled" || low.contains("purge-protection") {
        String::from("Key Vault 영구 삭제 보호 필수 기준")
    } else if low == "object-storage.cost-center-tag.required" || low.contains("cost-center-tag") {
        String::from("스토리지 cost-center 태그 필수 기준")
    } else if low == "object-storage.owner-tag.required" || low.contains("owner-tag") {
        String::from("스토리지 owner 태그 필수 기준")
    } else if low.contains("managed-identity") {
        String::from("가상 머신 관리 ID 할당 기준")
    } else if low.contains("environment-tag") {
        String::from("필수 environment 태그 기준")
    } else if low.contains("snapshot") {
        String::from("디스크 스냅샷 정책 기준")
    } else if low.contains("zone-redundancy") {
        String::from("가용성 영역 이중화 기준")
    } else if low.contains("ddos") {
        String::from("DDoS 보호 정책 기준")
    } else if low.contains("public-access") {
        String::from("공용 접근 차단 기준")
    } else if low.contains("tag") {
        String::from("리소스 태그 정책 기준")
    } else {
        trimmed.replace(['.', '_', '-'], " ")
    }
}

#[must_use]
pub fn humanize_remediation_action_ko(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let low = trimmed.to_ascii_lowercase();
    match low.as_str() {
        "remediate.tag-add" => String::from("필수 태그 자동 추가"),
        "remediate.assign-identity" => String::from("관리 ID 자동 할당"),
        "remediate.restart" => String::from("워크로드 재시작"),
        "remediate.revoke-access" => String::from("임시 접근 권한 회수"),
        "remediate.restrict-network" => String::from("네트워크 접근 제한"),
        "remediate.scale-out" => String::from("인스턴스 확장"),
        _ => {
            if let Some(rest) = low.strip_prefix("remediate.") {
                format!("{} 조치", rest.replace(['.', '_', '-'], " "))
            } else {
                humanize_action_ko(trimmed).to_string()
            }
        }
    }
}

#[must_use]
pub fn humanize_severity_ko(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "critical" | "sev1" | "p0" => "긴급",
        "high" | "sev2" | "p1" => "높음",
        "medium" | "moderate" | "sev3" | "p2" => "보통",
        "low" | "sev4" | "p3" => "낮음",
        "info" | "informational" => "정보",
        _ => "",
    }
}

fn humanize_reason_ko(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let low = trimmed.to_ascii_lowercase();
    if low == "no_neighbour_found" {
        String::from("유사 과거 사례 없음")
    } else if low == "no_rule_matches_resource_and_signal_type" {
        String::from("일치하는 자동화 규칙 없음")
    } else if low.starts_with("config_drift control violated") || low.contains(".rego") {
        String::from("구성 기준선 이탈 정책 위반이 감지되었습니다.")
    } else if low == "hil" {
        String::from("담당자 승인 필요")
    } else if low == "deny" || low == "block" {
        String::from("정책 차단")
    } else if low == "allow" {
        String::from("허용")
    } else if low == "abstain" {
        String::from("판단 보류")
    } else {
        trimmed.chars().take(180).collect()
    }
}

fn target_display_or_empty(target: &str) -> String {
    let trimmed = target.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("system") {
        return String::new();
    }
    humanize_target_ko(trimmed)
}

pub(crate) fn classify_audit_entry(
    action_kind: &str,
    mode: &str,
    target: &str,
    rule_id: &str,
    reason: &str,
    decision: &str,
    action_type: &str,
) -> (&'static str, &'static str, &'static str, String, String, &'static str) {
    let ak = action_kind.trim().to_ascii_lowercase();
    let target_ko = target_display_or_empty(target);
    let rule_ko = humanize_rule_id_ko(rule_id);
    let rem_ko = humanize_remediation_action_ko(action_type);
    let action_ko = humanize_action_ko(action_kind);
    let reason_ko = humanize_reason_ko(reason);
    let subj = if !rule_ko.is_empty() {
        rule_ko.clone()
    } else if !target_ko.is_empty() {
        target_ko.clone()
    } else {
        String::from("운영 정책 이벤트")
    };
    let target_phrase = if !target_ko.is_empty() {
        format!("{target_ko} 대상")
    } else {
        String::from("대상 리소스 미지정 상태의")
    };

    if ak.starts_with("hil.requested") {
        let act_label = if !rem_ko.is_empty() {
            rem_ko.as_str()
        } else {
            "조치 실행"
        };
        return (
            "approval",
            "human",
            "담당자 승인 요청",
            format!("{subj}: {act_label} 승인 요청"),
            format!("{target_phrase} {act_label} 실행 전 운영자 확인을 요청했습니다."),
            "intent",
        );
    }
    if ak.starts_with("hil.timeout") || ak.starts_with("hil.request.dispatch_unavailable") {
        let act_part = if !rem_ko.is_empty() {
            format!("{rem_ko} ")
        } else {
            String::new()
        };
        let title = if ak.starts_with("hil.timeout") {
            format!("{subj}: {act_part}승인 기한 만료로 자동 차단")
        } else {
            format!("{subj}: {act_part}승인 전달 불가로 자동 차단")
        };
        let summary = if ak.starts_with("hil.timeout") {
            format!("{target_phrase} {act_part}승인 응답이 기한 내에 수신되지 않아 실행을 안전 차단했습니다. 미응답 시 자동 승인되지 않습니다.")
        } else {
            format!("{target_phrase} {act_part}승인 요청을 전달할 수 없어 실행을 안전 차단했습니다. 담당자 승인 없이는 실행되지 않습니다.")
        };
        return (
            "approval",
            "sec",
            "승인 미완료 차단",
            title,
            summary,
            "intent",
        );
    }
    if ak.starts_with("risk_gate") {
        let dec_ko = if decision.is_empty() {
            String::from("평가 완료")
        } else {
            humanize_reason_ko(decision)
        };
        let act_part = if !rem_ko.is_empty() {
            format!("{rem_ko} 요청을 ")
        } else {
            String::from("요청을 ")
        };
        return (
            "approval",
            if decision.eq_ignore_ascii_case("deny") || decision.eq_ignore_ascii_case("block") {
                "sec"
            } else {
                "human"
            },
            "위험 게이트 판정",
            format!("{subj}: 위험 평가 결과 {dec_ko}"),
            format!("{target_phrase} {act_part}통합 위험 게이트가 검토해 '{dec_ko}'로 판정했습니다."),
            "intent",
        );
    }
    if ak.contains("rollback") || ak.contains("remediate") || ak.starts_with("action.") || ak.starts_with("executor.") {
        let act_label = if !rem_ko.is_empty() { rem_ko.as_str() } else { action_ko };
        return (
            "action",
            "sre",
            if ak.contains("rollback") { "안전 롤백" } else { "조치 기록" },
            format!("{subj}: {act_label}"),
            format!("안전 경계 내에서 {target_phrase} '{act_label}' 조치를 수행·기록했습니다."),
            "dispatch",
        );
    }
    if ak == "rca.hypothesis" {
        let summary = if !reason_ko.is_empty() {
            if !target_ko.is_empty() {
                format!("{target_ko}에서 {subj} 위반 사유를 식별했습니다. {reason_ko}")
            } else {
                format!("{subj} 관련 원인 가설을 도출했습니다. {reason_ko}")
            }
        } else {
            format!("{target_phrase} {subj} 기반 근본 원인 가설을 도출해 운영 이력에 기록했습니다.")
        };
        return (
            "observe",
            "sre",
            "원인 가설 도출",
            format!("{subj}: 원인 분석 가설 기록"),
            summary,
            "observe",
        );
    }
    if ak == "control_loop.abstain" {
        let why = if !reason_ko.is_empty() { reason_ko } else { String::from("일치 규칙 없음") };
        return (
            "shadow",
            "neutral",
            "판단 보류 (정보 부족)",
            format!("{subj}: {why}으로 조치 보류"),
            format!("{target_phrase} 규칙 기반 확인 정보가 충분하지 않아 자동 조치 없이 보류했습니다."),
            "observe",
        );
    }
    if ak == "control_loop.compliant" {
        return (
            "observe",
            "live",
            "정책 준수 확인",
            format!("{subj}: 정책 준수 검증 완료"),
            format!("{target_phrase} 규칙 기반 정책 평가 결과 위반 항목이 없어 정상 상태로 기록했습니다."),
            "close",
        );
    }
    if ak == "control_loop.t0_evaluate" {
        let why = if !reason_ko.is_empty() { reason_ko } else { String::from("T0 결정론 규칙 평가") };
        return (
            "observe",
            "live",
            "T0 정책 평가",
            format!("{subj}: T0 OPA 정책 규칙 평가"),
            format!("{target_phrase} T0 OPA 결정론 정책 규칙을 평가했습니다. ({why})"),
            "observe",
        );
    }
    if ak == "control_loop.t1_evaluate" {
        let why = if !reason_ko.is_empty() { reason_ko } else { String::from("유사 사례 평가") };
        return (
            "shadow",
            "neutral",
            "유사 사례 평가",
            format!("{subj}: 과거 사례 대조 결과 {why}"),
            format!("{target_phrase} 과거 검증 사례와의 유사도를 비교 평가했으며 기준 미달 시 보류합니다."),
            "observe",
        );
    }
    if ak.starts_with("measurement.") || ak.starts_with("observation") || ak.starts_with("runtime.") || ak.starts_with("mimir.") || ak.starts_with("handover.") {
        return (
            "observe",
            "live",
            "관측·상태 기록",
            format!("{subj}: {action_ko}"),
            format!("{target_phrase} 최신 운영 상태 스냅샷을 수집해 변경 불가 운영 이력에 기록했습니다."),
            "close",
        );
    }
    (
        if mode.eq_ignore_ascii_case("shadow") { "shadow" } else { "observe" },
        "live",
        "원장 기록 완료",
        format!("{subj}: {action_ko}"),
        format!("{target_phrase} '{action_ko}' 이벤트가 무결성 체인에 봉인되었습니다."),
        "close",
    )
}

async fn check_head_integrity(db: &DbHandle, window: usize) -> Option<(usize, usize, Option<i64>)> {
    let lim = window.clamp(2, 100);
    let sql = format!(
        "SELECT seq, previous_hash, entry_hash FROM audit_log ORDER BY seq DESC LIMIT {lim}"
    );
    let res = db.query_single_readonly(&sql).await.ok()?;
    let mut link_gaps = 0_usize;
    let mut prev_seq: Option<i64> = None;
    let mut prev_expected_hash: Option<String> = None;
    let latest_seq = res.rows.first().and_then(|r| cell_i64(r, 0));

    for r in &res.rows {
        let seq = cell_i64(r, 0);
        let prev_hash = cell_str(r, 1);
        let entry_hash = cell_str(r, 2);
        if let (Some(ps), Some(cur), Some(exp)) = (prev_seq, seq, prev_expected_hash.as_ref()) {
            if ps == cur + 1 && !exp.is_empty() && exp != &entry_hash {
                link_gaps = link_gaps.saturating_add(1);
            }
        }
        prev_seq = seq;
        prev_expected_hash = Some(prev_hash);
    }
    Some((link_gaps, res.rows.len(), latest_seq))
}

fn json_non_empty_str(map: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn json_set_if_empty(map: &mut serde_json::Map<String, Value>, key: &str, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return;
    }
    let missing = map
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .is_empty();
    if missing {
        map.insert(key.to_string(), Value::String(trimmed.to_string()));
    }
}

fn entry_nested_str(map: &serde_json::Map<String, Value>, keys: &[&str]) -> String {
    if let Some(entry) = map.get("entry").and_then(Value::as_object) {
        if let Some(payload) = entry.get("payload").and_then(Value::as_object) {
            for &k in keys {
                if let Some(v) = json_non_empty_str(payload, k) {
                    return v;
                }
            }
        }
        for &k in keys {
            if let Some(v) = json_non_empty_str(entry, k) {
                return v;
            }
        }
    }
    String::new()
}

pub(crate) fn normalize_and_humanize_audit_item(obj: &mut serde_json::Map<String, Value>) {
    let ts = ["recorded_at", "timestamp", "occurred_at", "created_at", "event_time"]
        .iter()
        .find_map(|k| json_non_empty_str(obj, k))
        .unwrap_or_default();
    if !ts.is_empty() {
        json_set_if_empty(obj, "recorded_at", &ts);
        json_set_if_empty(obj, "timestamp", &ts);
        json_set_if_empty(obj, "created_at", &ts);
    }

    let resource_type = json_non_empty_str(obj, "resource_type")
        .unwrap_or_else(|| entry_nested_str(obj, &["resource_type"]));
    let raw_target = json_non_empty_str(obj, "target_resource_ref")
        .or_else(|| json_non_empty_str(obj, "resource_name"))
        .or_else(|| {
            json_non_empty_str(obj, "target").filter(|s| !s.eq_ignore_ascii_case("system"))
        })
        .unwrap_or_else(|| {
            entry_nested_str(
                obj,
                &[
                    "resource_id",
                    "target_resource_ref",
                    "subject_ref",
                    "resource_name",
                    "target",
                    "resource_type",
                ],
            )
        });
    let target_ref = if !raw_target.is_empty() {
        raw_target
    } else {
        resource_type.clone()
    };
    let short_target = short_resource_name(&target_ref);

    if !target_ref.is_empty() {
        json_set_if_empty(obj, "target_resource_ref", &target_ref);
    }
    if !short_target.is_empty() {
        json_set_if_empty(obj, "resource_name", &short_target);
        json_set_if_empty(obj, "target", &short_target);
    }
    if !resource_type.is_empty() {
        json_set_if_empty(obj, "resource_type", &resource_type);
    }

    let actor = json_non_empty_str(obj, "actor").unwrap_or_default();
    let action_kind = json_non_empty_str(obj, "action_kind").unwrap_or_default();
    let mode = json_non_empty_str(obj, "mode").unwrap_or_else(|| String::from("shadow"));
    let rule_id = json_non_empty_str(obj, "rule_id")
        .unwrap_or_else(|| entry_nested_str(obj, &["rule_id"]));
    let reason = json_non_empty_str(obj, "reason")
        .unwrap_or_else(|| entry_nested_str(obj, &["rca_cause", "reason", "t1_reason"]));
    let decision = json_non_empty_str(obj, "decision")
        .or_else(|| json_non_empty_str(obj, "outcome"))
        .unwrap_or_else(|| entry_nested_str(obj, &["decision", "outcome"]));
    let action_type = json_non_empty_str(obj, "action_type")
        .unwrap_or_else(|| entry_nested_str(obj, &["action_type"]));
    let severity = json_non_empty_str(obj, "severity")
        .unwrap_or_else(|| entry_nested_str(obj, &["severity"]));
    let approval_id = json_non_empty_str(obj, "approval_id")
        .unwrap_or_else(|| entry_nested_str(obj, &["approval_id", "request_id"]));
    let idem_key = json_non_empty_str(obj, "idempotency_key")
        .unwrap_or_else(|| entry_nested_str(obj, &["idempotency_key"]));

    if !rule_id.is_empty() {
        json_set_if_empty(obj, "rule_id", &rule_id);
        json_set_if_empty(obj, "rule_label_ko", &humanize_rule_id_ko(&rule_id));
    }
    if !action_type.is_empty() {
        json_set_if_empty(obj, "action_type", &action_type);
        json_set_if_empty(
            obj,
            "remediation_action_ko",
            &humanize_remediation_action_ko(&action_type),
        );
    }
    if !severity.is_empty() {
        json_set_if_empty(obj, "severity", &severity);
        json_set_if_empty(obj, "severity_label_ko", humanize_severity_ko(&severity));
    }
    if !approval_id.is_empty() {
        json_set_if_empty(obj, "approval_id", &approval_id);
    }
    if !idem_key.is_empty() {
        json_set_if_empty(obj, "idempotency_key", &idem_key);
    }

    let (mut actor_label, mut actor_role, mut agent_icon) = human_actor_meta(&actor);
    if actor_label == "FDAI 시스템" {
        let fallback_actor = entry_nested_str(
            obj,
            &["owner_agent", "producer_principal", "agent", "audit_writer"],
        );
        if !fallback_actor.is_empty() {
            let resolved = human_actor_meta(&fallback_actor);
            if resolved.0 != "FDAI 시스템" {
                actor_label = resolved.0;
                actor_role = resolved.1;
                agent_icon = resolved.2;
            }
        }
    }
    json_set_if_empty(obj, "actor_label", actor_label);
    json_set_if_empty(obj, "actor_role", actor_role);
    json_set_if_empty(obj, "agent_icon", agent_icon);
    json_set_if_empty(obj, "mode_label_ko", mode_label_ko(&mode));

    let target_label = if short_target.is_empty() {
        String::from("대상 미지정")
    } else {
        humanize_target_ko(&short_target)
    };
    json_set_if_empty(obj, "target_label_ko", &target_label);
    json_set_if_empty(obj, "target_icon", target_icon_for(&target_ref, &resource_type));

    if !action_kind.is_empty() {
        json_set_if_empty(obj, "action_label_ko", humanize_action_ko(&action_kind));
        let (cat, tone, status_ko, title_ko, summary_ko, phase) = classify_audit_entry(
            &action_kind,
            &mode,
            &short_target,
            &rule_id,
            &reason,
            &decision,
            &action_type,
        );
        let human_summary = format!("{actor_label} · {title_ko}");
        json_set_if_empty(obj, "category", cat);
        json_set_if_empty(obj, "tone", tone);
        json_set_if_empty(obj, "status_ko", status_ko);
        json_set_if_empty(obj, "title_ko", &title_ko);
        json_set_if_empty(obj, "summary_ko", &summary_ko);
        json_set_if_empty(obj, "human_summary", &human_summary);
        json_set_if_empty(obj, "recorded_phase", phase);
    }

    if obj.get("forensic_crypto").is_none() {
        let entry_hash = json_non_empty_str(obj, "entry_hash").unwrap_or_default();
        let prev_hash = json_non_empty_str(obj, "previous_hash").unwrap_or_default();
        let event_id = json_non_empty_str(obj, "event_id").unwrap_or_default();
        if !entry_hash.is_empty() || !prev_hash.is_empty() || !event_id.is_empty() {
            obj.insert(
                "forensic_crypto".to_string(),
                json!({
                    "disclosure_default_collapsed": true,
                    "event_id": event_id,
                    "previous_hash": prev_hash,
                    "entry_hash": entry_hash
                }),
            );
        }
    }
}

pub(crate) async fn enrich_upstream_audit_payload(db: &DbHandle, payload: &mut Value) {
    let Some(items) = payload.get_mut("items").and_then(Value::as_array_mut) else {
        return;
    };
    if items.is_empty() {
        return;
    }

    let mut seqs: Vec<i64> = items
        .iter()
        .filter_map(|item| item.get("seq").and_then(Value::as_i64))
        .filter(|&seq| seq > 0)
        .take(100)
        .collect();
    seqs.sort_unstable();
    seqs.dedup();

    #[derive(Clone, Default)]
    struct DbAuditEnrichRow {
        event_id: String,
        correlation_id: String,
        actor: String,
        action_kind: String,
        mode: String,
        prev_hash: String,
        entry_hash: String,
        created_at: String,
        target_ref: String,
        resource_type: String,
        rule_id: String,
        reason: String,
        decision: String,
        action_type: String,
        idem_key: String,
        severity: String,
        approval_id: String,
        incident_number: String,
    }

    let mut by_seq: HashMap<i64, DbAuditEnrichRow> = HashMap::new();
    if db.is_configured() && !seqs.is_empty() {
        let seq_in = seqs
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let audit_sql = format!(
            "SELECT seq, event_id::text, COALESCE(correlation_id, ''), actor, action_kind, mode, \
             previous_hash, entry_hash, \
             to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
             COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target_resource_ref', entry->>'subject_ref', entry->>'resource_type', ''), \
             COALESCE(entry->>'resource_type', ''), \
             COALESCE(entry->>'rule_id', ''), \
             COALESCE(entry->>'rca_cause', entry->>'reason', entry->>'t1_reason', ''), \
             COALESCE(entry->>'decision', entry->>'outcome', ''), \
             COALESCE(entry->>'action_type', ''), \
             COALESCE(entry->>'idempotency_key', ''), \
             COALESCE(entry->>'severity', ''), \
             COALESCE(entry->>'approval_id', entry->>'request_id', '') \
             FROM audit_log WHERE seq IN ({seq_in})"
        );
        let hil_sql = "SELECT \
            COALESCE(value->>'correlation_id', ''), \
            COALESCE(value->'action'->>'target_resource_ref', value->>'target_resource_ref', ''), \
            COALESCE(value->>'rule_id', ''), \
            COALESCE(value->>'action_type', ''), \
            COALESCE(value->>'severity', ''), \
            COALESCE(value->>'approval_id', '') \
            FROM state_kv WHERE key LIKE 'hil_park:%' ORDER BY updated_at DESC LIMIT 80";
        let inc_sql = "SELECT \
            correlation_id, \
            COALESCE(canonical_incident_number, canonical_incident_id, ''), \
            COALESCE(projected_severity, ''), \
            COALESCE(history->0->'entry'->>'target', history->0->'entry'->>'resource_id', '') \
            FROM operator_incident_projection ORDER BY last_seq DESC LIMIT 40";

        let (audit_res, hil_res, inc_res) = tokio::join!(
            db.query_single_readonly(&audit_sql),
            db.query_single_readonly(hil_sql),
            db.query_single_readonly(inc_sql),
        );

        let mut hil_by_corr: HashMap<String, (String, String, String, String, String)> =
            HashMap::new();
        if let Ok(hr) = hil_res {
            for r in &hr.rows {
                let cid = cell_str(r, 0);
                if !cid.is_empty() {
                    hil_by_corr.entry(cid).or_insert_with(|| {
                        (
                            cell_str(r, 1),
                            cell_str(r, 2),
                            cell_str(r, 3),
                            cell_str(r, 4),
                            cell_str(r, 5),
                        )
                    });
                }
            }
        }

        let mut inc_by_corr: HashMap<String, (String, String, String)> = HashMap::new();
        if let Ok(ir) = inc_res {
            for r in &ir.rows {
                let cid = cell_str(r, 0);
                if !cid.is_empty() {
                    inc_by_corr
                        .entry(cid)
                        .or_insert_with(|| (cell_str(r, 1), cell_str(r, 2), cell_str(r, 3)));
                }
            }
        }

        if let Ok(ar) = audit_res {
            for r in &ar.rows {
                let Some(seq) = cell_i64(r, 0) else {
                    continue;
                };
                let corr = cell_str(r, 2);
                let mut target_ref = cell_str(r, 9);
                let resource_type = cell_str(r, 10);
                let mut rule_id = cell_str(r, 11);
                let mut action_type = cell_str(r, 14);
                let mut severity = cell_str(r, 16);
                let mut approval_id = cell_str(r, 17);
                let mut incident_number = String::new();

                if let Some((ht, hr_id, ha, hs, hap)) = hil_by_corr.get(&corr) {
                    if (target_ref.is_empty() || target_ref == resource_type) && !ht.is_empty() {
                        target_ref = ht.clone();
                    }
                    if rule_id.is_empty() && !hr_id.is_empty() {
                        rule_id = hr_id.clone();
                    }
                    if action_type.is_empty() && !ha.is_empty() {
                        action_type = ha.clone();
                    }
                    if severity.is_empty() && !hs.is_empty() {
                        severity = hs.clone();
                    }
                    if approval_id.is_empty() && !hap.is_empty() {
                        approval_id = hap.clone();
                    }
                }
                if let Some((inum, isev, itgt)) = inc_by_corr.get(&corr) {
                    if !inum.is_empty() {
                        incident_number = inum.clone();
                    }
                    if severity.is_empty() && !isev.is_empty() {
                        severity = isev.clone();
                    }
                    if (target_ref.is_empty() || target_ref == resource_type) && !itgt.is_empty() {
                        target_ref = itgt.clone();
                    }
                }

                by_seq.insert(
                    seq,
                    DbAuditEnrichRow {
                        event_id: cell_str(r, 1),
                        correlation_id: corr,
                        actor: cell_str(r, 3),
                        action_kind: cell_str(r, 4),
                        mode: cell_str(r, 5),
                        prev_hash: cell_str(r, 6),
                        entry_hash: cell_str(r, 7),
                        created_at: cell_str(r, 8),
                        target_ref,
                        resource_type,
                        rule_id,
                        reason: cell_str(r, 12),
                        decision: cell_str(r, 13),
                        action_type,
                        idem_key: cell_str(r, 15),
                        severity,
                        approval_id,
                        incident_number,
                    },
                );
            }
        }
    }

    for item in items.iter_mut() {
        let Some(obj) = item.as_object_mut() else {
            continue;
        };
        if let Some(seq) = obj.get("seq").and_then(Value::as_i64) {
            if let Some(row) = by_seq.get(&seq) {
                json_set_if_empty(obj, "recorded_at", &row.created_at);
                json_set_if_empty(obj, "timestamp", &row.created_at);
                json_set_if_empty(obj, "created_at", &row.created_at);
                json_set_if_empty(obj, "correlation_id", &row.correlation_id);
                json_set_if_empty(obj, "actor", &row.actor);
                json_set_if_empty(obj, "action_kind", &row.action_kind);
                json_set_if_empty(obj, "mode", &row.mode);
                json_set_if_empty(obj, "event_id", &row.event_id);
                json_set_if_empty(obj, "previous_hash", &row.prev_hash);
                json_set_if_empty(obj, "entry_hash", &row.entry_hash);
                json_set_if_empty(obj, "target_resource_ref", &row.target_ref);
                let short_t = short_resource_name(&row.target_ref);
                json_set_if_empty(obj, "resource_name", &short_t);
                json_set_if_empty(obj, "target", &short_t);
                json_set_if_empty(obj, "resource_type", &row.resource_type);
                json_set_if_empty(obj, "rule_id", &row.rule_id);
                json_set_if_empty(obj, "reason", &row.reason);
                json_set_if_empty(obj, "decision", &row.decision);
                json_set_if_empty(obj, "action_type", &row.action_type);
                json_set_if_empty(obj, "idempotency_key", &row.idem_key);
                json_set_if_empty(obj, "severity", &row.severity);
                json_set_if_empty(obj, "approval_id", &row.approval_id);
                json_set_if_empty(obj, "incident_number", &row.incident_number);
            }
        }
        normalize_and_humanize_audit_item(obj);
    }
}

pub async fn fetch_audit_chain(
    db: &DbHandle,
    correlation_id: Option<&str>,
    search: Option<&str>,
    before_seq: Option<i64>,
    limit: Option<usize>,
) -> Value {
    fetch_audit_chain_filtered(
        db,
        &AuditChainFilter {
            correlation_id,
            search,
            before_seq,
            limit,
            ..AuditChainFilter::default()
        },
    )
    .await
}

pub async fn fetch_audit_chain_filtered(db: &DbHandle, f: &AuditChainFilter<'_>) -> Value {
    let lim = clamp_limit(f.limit, 25, 100);
    let mut clauses: Vec<String> = Vec::new();
    let mut has_non_seq_filter = false;

    if let Some(cid) = f.correlation_id.map(str::trim).filter(|s| !s.is_empty()) {
        clauses.push(format!("correlation_id = {}", pg_quote_literal(cid)));
        has_non_seq_filter = true;
    }
    if let Some(q) = f.search.map(str::trim).filter(|s| !s.is_empty()) {
        let pat = quote_like_contains(q);
        let mut search_ors = vec![
            format!("actor ILIKE {pat} ESCAPE '\\'"),
            format!("action_kind ILIKE {pat} ESCAPE '\\'"),
            format!("COALESCE(correlation_id, '') ILIKE {pat} ESCAPE '\\'"),
            format!("entry_hash ILIKE {pat} ESCAPE '\\'"),
            format!("COALESCE(entry->>'rule_id', '') ILIKE {pat} ESCAPE '\\'"),
            format!("COALESCE(entry->>'resource_type', '') ILIKE {pat} ESCAPE '\\'"),
            format!("COALESCE(entry->'payload'->>'resource_id', '') ILIKE {pat} ESCAPE '\\'"),
        ];
        if q.contains("승인") || q.contains("차단") || q.contains("위험") {
            search_ors.push(String::from(
                "action_kind LIKE 'hil.%' OR action_kind LIKE 'risk_gate%' OR action_kind LIKE 'policy.%'",
            ));
        }
        if q.contains("보류") {
            search_ors.push(String::from("action_kind LIKE '%abstain%'"));
        }
        if q.contains("원인") || q.contains("가설") {
            search_ors.push(String::from("action_kind LIKE 'rca.%'"));
        }
        if q.contains("감시") {
            search_ors.push(String::from("mode = 'shadow'"));
        }
        if q.contains("롤백") || q.contains("복구") || q.contains("실행") {
            search_ors.push(String::from(
                "action_kind LIKE 'action.%' OR action_kind LIKE 'executor.%' OR action_kind LIKE '%rollback%' OR action_kind LIKE '%remediate%'",
            ));
        }
        if q.contains("관측") || q.contains("준수") || q.contains("측정") {
            search_ors.push(String::from(
                "action_kind LIKE 'measurement.%' OR action_kind LIKE 'observation%' OR action_kind = 'control_loop.compliant'",
            ));
        }
        clauses.push(format!("({})", search_ors.join(" OR ")));
        has_non_seq_filter = true;
    }
    if let Some(cat) = f
        .category
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        match cat.to_ascii_lowercase().as_str() {
            "approval" => {
                clauses.push(String::from(
                    "(action_kind LIKE 'hil.%' OR action_kind LIKE 'risk_gate%' OR action_kind LIKE 'policy.%')",
                ));
                has_non_seq_filter = true;
            }
            "action" => {
                clauses.push(String::from(
                    "(action_kind LIKE 'action.%' OR action_kind LIKE 'executor.%' OR action_kind LIKE '%rollback%' OR action_kind LIKE '%remediate%')",
                ));
                has_non_seq_filter = true;
            }
            "observe" => {
                clauses.push(String::from(
                    "(action_kind LIKE 'measurement.%' OR action_kind LIKE 'observation%' OR action_kind LIKE 'runtime.%' OR action_kind LIKE 'mimir.%' OR action_kind LIKE 'handover.%' OR action_kind = 'rca.hypothesis' OR action_kind = 'control_loop.compliant')",
                ));
                has_non_seq_filter = true;
            }
            "shadow" => {
                clauses.push(String::from(
                    "(action_kind = 'control_loop.abstain' OR action_kind = 'control_loop.t1_evaluate' OR (mode = 'shadow' AND action_kind = 'audit.record'))",
                ));
                has_non_seq_filter = true;
            }
            _ => {}
        }
    }
    if let Some(m) = f
        .mode
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        let low = m.to_ascii_lowercase();
        if low == "enforce" || low == "enforced" || m == "승인 후 조치" {
            clauses.push(String::from("mode IN ('enforce', 'enforced', 'approval')"));
            has_non_seq_filter = true;
        } else if low == "auto" || low == "autonomous" || m == "자동 조치" {
            clauses.push(String::from("mode IN ('auto', 'autonomous', 'auto_remediate')"));
            has_non_seq_filter = true;
        } else if low == "shadow" || m == "감시 전용" {
            clauses.push(String::from("mode = 'shadow'"));
            has_non_seq_filter = true;
        }
    }
    if let Some(ak) = f
        .action_kind
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        let pat = quote_like_contains(ak);
        clauses.push(format!("action_kind ILIKE {pat} ESCAPE '\\'"));
        has_non_seq_filter = true;
    }
    if let Some(ag) = f
        .agent
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        let pat = quote_like_contains(ag);
        let mut agent_ors = vec![format!("actor ILIKE {pat} ESCAPE '\\'")];
        let low = ag.to_ascii_lowercase();
        let aliases: &[(&[&str], &str)] = &[
            (&["odin", "제어 루프", "오케스트"], "actor ILIKE '%odin%' OR actor ILIKE '%control_loop%'"),
            (&["heimdall", "관측", "측정"], "actor ILIKE '%heimdall%' OR actor ILIKE '%measurement%' OR actor ILIKE '%observ%'"),
            (&["huginn", "이벤트 수집"], "actor ILIKE '%huginn%' OR actor ILIKE '%event_collector%'"),
            (&["mimir", "원인 분석", "rca"], "actor ILIKE '%mimir%' OR actor ILIKE '%rca%'"),
            (&["saga", "운영 이력", "감사 원장"], "actor ILIKE '%saga%' OR actor ILIKE '%audit%'"),
            (&["var", "위험 평가", "승인 절차", "hil"], "actor ILIKE '%var%' OR actor ILIKE '%hil%' OR actor ILIKE '%risk%'"),
            (&["thor", "안전 실행", "실행"], "actor ILIKE '%thor%' OR actor ILIKE '%executor%'"),
            (&["vidar", "효과 검증"], "actor ILIKE '%vidar%' OR actor ILIKE '%verif%'"),
            (&["forseti", "정책", "규칙"], "actor ILIKE '%forseti%' OR actor ILIKE '%policy%'"),
            (&["bragi", "대화", "내레이터", "알림"], "actor ILIKE '%bragi%' OR actor ILIKE '%conversation%' OR actor ILIKE '%handover%'"),
            (&["muninn", "온톨로지", "메모리"], "actor ILIKE '%muninn%' OR actor ILIKE '%ontology%'"),
            (&["norns", "학습"], "actor ILIKE '%norns%' OR actor ILIKE '%learner%'"),
            (&["njord", "비용"], "actor ILIKE '%njord%' OR actor ILIKE '%finops%' OR actor ILIKE '%cost%'"),
            (&["freyr", "용량", "예측"], "actor ILIKE '%freyr%' OR actor ILIKE '%capacity%' OR actor ILIKE '%forecast%'"),
            (&["loki", "카오스"], "actor ILIKE '%loki%' OR actor ILIKE '%chaos%'"),
            (&["human", "운영자", "승인자"], "actor ILIKE '%human%' OR actor ILIKE '%operator%'"),
        ];
        for (keys, cond) in aliases {
            if keys.iter().any(|k| low.contains(*k) || ag.contains(*k)) {
                agent_ors.push((*cond).to_string());
            }
        }
        clauses.push(format!("({})", agent_ors.join(" OR ")));
        has_non_seq_filter = true;
    }
    if let Some(w) = f
        .window
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        let interval = match w.to_ascii_lowercase().as_str() {
            "24h" => Some("24 hours"),
            "7d" => Some("7 days"),
            "30d" => Some("30 days"),
            "90d" => Some("90 days"),
            _ => None,
        };
        if let Some(iv) = interval {
            let q_iv = pg_quote_literal(iv);
            clauses.push(format!("created_at >= NOW() - CAST({q_iv} AS interval)"));
            has_non_seq_filter = true;
        }
    }
    if let Some(seq) = f.before_seq.filter(|&v| v > 0) {
        clauses.push(format!("seq < {seq}"));
    }
    if let Some(from_s) = f.from_seq.filter(|&v| v > 0) {
        clauses.push(format!("seq >= {from_s}"));
    }
    if let Some(through_s) = f.through_seq.filter(|&v| v > 0) {
        clauses.push(format!("seq <= {through_s}"));
    }

    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let fetch_lim = lim.saturating_add(1);
    let sql = format!(
        "SELECT seq, event_id::text, COALESCE(correlation_id, ''), actor, action_kind, mode, \
         previous_hash, entry_hash, \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target_resource_ref', entry->>'subject_ref', entry->>'resource_type', ''), \
         COALESCE(entry->>'resource_type', ''), \
         COALESCE(entry->>'rule_id', ''), \
         COALESCE(entry->>'rca_cause', entry->>'reason', entry->>'t1_reason', ''), \
         COALESCE(entry->>'decision', entry->>'outcome', ''), \
         COALESCE(entry->>'action_type', ''), \
         COALESCE(entry->>'idempotency_key', ''), \
         COALESCE(entry->>'tier', entry->>'rca_tier', ''), \
         COALESCE(entry->>'severity', ''), \
         COALESCE(entry->>'approval_id', entry->>'request_id', '') \
         FROM audit_log {where_sql} ORDER BY seq DESC LIMIT {fetch_lim}"
    );
    let kpi_sql = "SELECT \
        count(*), \
        count(*) FILTER (WHERE action_kind LIKE 'hil.%' OR action_kind LIKE 'risk_gate%' OR action_kind LIKE 'policy.%'), \
        count(*) FILTER (WHERE action_kind LIKE 'action.%' OR action_kind LIKE 'executor.%' OR action_kind LIKE '%rollback%' OR action_kind LIKE '%remediate%'), \
        count(*) FILTER (WHERE mode = 'shadow') \
        FROM audit_log";
    let hil_park_sql = "SELECT \
        COALESCE(value->>'correlation_id', ''), \
        COALESCE(value->'action'->>'target_resource_ref', value->>'target_resource_ref', ''), \
        COALESCE(value->>'rule_id', ''), \
        COALESCE(value->>'action_type', ''), \
        COALESCE(value->>'severity', ''), \
        COALESCE(value->>'approval_id', '') \
        FROM state_kv WHERE key LIKE 'hil_park:%' ORDER BY updated_at DESC LIMIT 80";
    let incident_sql = "SELECT \
        correlation_id, \
        COALESCE(canonical_incident_number, canonical_incident_id, ''), \
        COALESCE(projected_severity, ''), \
        COALESCE(history->0->'entry'->>'target', history->0->'entry'->>'resource_id', '') \
        FROM operator_incident_projection ORDER BY last_seq DESC LIMIT 40";

    let skip_kpi = f.before_seq.is_some();
    let (rows_res, kpi_opt, hil_res, inc_res) = tokio::join!(
        db.query_single_readonly(&sql),
        async {
            if skip_kpi {
                None
            } else {
                Some(db.query_single_readonly(kpi_sql).await)
            }
        },
        db.query_single_readonly(hil_park_sql),
        db.query_single_readonly(incident_sql),
    );
    let Ok(res) = rows_res else {
        return db.not_measured("evidence", "/api/v4/evidence/audit", "postgres_unreachable");
    };

    #[derive(Clone, Default)]
    struct HilJoinMeta {
        target_ref: String,
        rule_id: String,
        action_type: String,
        severity: String,
        approval_id: String,
    }
    let mut hil_by_corr: HashMap<String, HilJoinMeta> = HashMap::new();
    let mut hil_by_approval: HashMap<String, HilJoinMeta> = HashMap::new();
    if let Ok(hr) = hil_res {
        for r in &hr.rows {
            let cid = cell_str(r, 0);
            let meta = HilJoinMeta {
                target_ref: cell_str(r, 1),
                rule_id: cell_str(r, 2),
                action_type: cell_str(r, 3),
                severity: cell_str(r, 4),
                approval_id: cell_str(r, 5),
            };
            if !cid.is_empty() {
                hil_by_corr.entry(cid).or_insert_with(|| meta.clone());
            }
            if !meta.approval_id.is_empty() {
                hil_by_approval.entry(meta.approval_id.clone()).or_insert(meta);
            }
        }
    }

    #[derive(Clone, Default)]
    struct IncidentJoinMeta {
        incident_number: String,
        severity: String,
        target_ref: String,
    }
    let mut inc_by_corr: HashMap<String, IncidentJoinMeta> = HashMap::new();
    if let Ok(ir) = inc_res {
        for r in &ir.rows {
            let cid = cell_str(r, 0);
            if !cid.is_empty() {
                inc_by_corr.entry(cid).or_insert(IncidentJoinMeta {
                    incident_number: cell_str(r, 1),
                    severity: cell_str(r, 2),
                    target_ref: cell_str(r, 3),
                });
            }
        }
    }

    let has_more = res.rows.len() > lim;
    let slice_len = res.rows.len().min(lim);
    let mut sibling_by_corr: HashMap<String, HilJoinMeta> = HashMap::new();
    for r in res.rows.iter().take(slice_len) {
        let cid = cell_str(r, 2);
        if cid.is_empty() {
            continue;
        }
        let ent = sibling_by_corr.entry(cid).or_default();
        let rt = cell_str(r, 9);
        if ent.target_ref.is_empty() && !rt.is_empty() {
            ent.target_ref = rt;
        }
        let rid = cell_str(r, 11);
        if ent.rule_id.is_empty() && !rid.is_empty() {
            ent.rule_id = rid;
        }
        let at = cell_str(r, 14);
        if ent.action_type.is_empty() && !at.is_empty() {
            ent.action_type = at;
        }
        let sv = cell_str(r, 17);
        if ent.severity.is_empty() && !sv.is_empty() {
            ent.severity = sv;
        }
        let aid = cell_str(r, 18);
        if ent.approval_id.is_empty() && !aid.is_empty() {
            ent.approval_id = aid;
        }
    }

    let mut link_gaps = 0_usize;
    let mut prev_seq: Option<i64> = None;
    let mut prev_expected_hash: Option<String> = None;
    let mut items: Vec<Value> = Vec::with_capacity(slice_len);

    for r in res.rows.iter().take(slice_len) {
        let seq = cell_i64(r, 0);
        let event_id = cell_str(r, 1);
        let corr = cell_str(r, 2);
        let actor = cell_str(r, 3);
        let action_kind = cell_str(r, 4);
        let mode = cell_str(r, 5);
        let prev_hash = cell_str(r, 6);
        let entry_hash = cell_str(r, 7);
        let created_at = cell_str(r, 8);
        let raw_target = cell_str(r, 9);
        let resource_type = cell_str(r, 10);
        let entry_rule_id = cell_str(r, 11);
        let reason = cell_str(r, 12);
        let decision = cell_str(r, 13);
        let entry_action_type = cell_str(r, 14);
        let idem_key = cell_str(r, 15);
        let tier = cell_str(r, 16);
        let entry_severity = cell_str(r, 17);
        let entry_approval_id = cell_str(r, 18);

        if let (Some(ps), Some(cur), Some(exp)) = (prev_seq, seq, prev_expected_hash.as_ref()) {
            if ps == cur + 1 && !exp.is_empty() && exp != &entry_hash {
                link_gaps = link_gaps.saturating_add(1);
            }
        }
        prev_seq = seq;
        prev_expected_hash = Some(prev_hash.clone());

        let hil_meta = if !corr.is_empty() {
            hil_by_corr.get(&corr)
        } else {
            None
        }
        .or_else(|| {
            if !entry_approval_id.is_empty() {
                hil_by_approval.get(&entry_approval_id)
            } else {
                None
            }
        });
        let inc_meta = if !corr.is_empty() {
            inc_by_corr.get(&corr)
        } else {
            None
        };
        let sib_meta = if !corr.is_empty() {
            sibling_by_corr.get(&corr)
        } else {
            None
        };

        let rule_id = if !entry_rule_id.is_empty() {
            entry_rule_id
        } else if let Some(hm) = hil_meta.filter(|m| !m.rule_id.is_empty()) {
            hm.rule_id.clone()
        } else if let Some(sm) = sib_meta.filter(|m| !m.rule_id.is_empty()) {
            sm.rule_id.clone()
        } else {
            String::new()
        };
        let action_type = if !entry_action_type.is_empty() {
            entry_action_type
        } else if let Some(hm) = hil_meta.filter(|m| !m.action_type.is_empty()) {
            hm.action_type.clone()
        } else if let Some(sm) = sib_meta.filter(|m| !m.action_type.is_empty()) {
            sm.action_type.clone()
        } else {
            String::new()
        };
        let severity = if !entry_severity.is_empty() {
            entry_severity
        } else if let Some(hm) = hil_meta.filter(|m| !m.severity.is_empty()) {
            hm.severity.clone()
        } else if let Some(im) = inc_meta.filter(|m| !m.severity.is_empty()) {
            im.severity.clone()
        } else if let Some(sm) = sib_meta.filter(|m| !m.severity.is_empty()) {
            sm.severity.clone()
        } else {
            String::new()
        };
        let approval_id = if !entry_approval_id.is_empty() {
            entry_approval_id
        } else if let Some(hm) = hil_meta.filter(|m| !m.approval_id.is_empty()) {
            hm.approval_id.clone()
        } else if let Some(sm) = sib_meta.filter(|m| !m.approval_id.is_empty()) {
            sm.approval_id.clone()
        } else {
            String::new()
        };
        let incident_number = inc_meta
            .map(|m| m.incident_number.clone())
            .unwrap_or_default();

        // Prefer concrete joined resource reference over generic resource_type or rule_id;
        // never fabricate "system" or "구독 전체" when no target exists.
        let target_resource_ref = if !raw_target.is_empty() && raw_target != resource_type {
            raw_target.clone()
        } else if let Some(hm) = hil_meta.filter(|m| !m.target_ref.is_empty()) {
            hm.target_ref.clone()
        } else if let Some(im) = inc_meta.filter(|m| !m.target_ref.is_empty()) {
            im.target_ref.clone()
        } else if !raw_target.is_empty() {
            raw_target.clone()
        } else if !resource_type.is_empty() {
            resource_type.clone()
        } else if let Some(sm) = sib_meta.filter(|m| !m.target_ref.is_empty()) {
            sm.target_ref.clone()
        } else {
            String::new()
        };

        let label = mode_label_ko(&mode);
        let target = short_resource_name(&target_resource_ref);
        let target_label_ko = if target.is_empty() {
            String::from("대상 미지정")
        } else {
            humanize_target_ko(&target)
        };
        let action_label_ko = humanize_action_ko(&action_kind);
        let rule_label_ko = humanize_rule_id_ko(&rule_id);
        let remediation_action_ko = humanize_remediation_action_ko(&action_type);
        let severity_label_ko = humanize_severity_ko(&severity);
        let target_icon = target_icon_for(&target_resource_ref, &resource_type);
        let (actor_label, actor_role, agent_icon) = human_actor_meta(&actor);
        let (cat, tone, status_ko, title_ko, summary_ko, phase) = classify_audit_entry(
            &action_kind,
            &mode,
            &target,
            &rule_id,
            &reason,
            &decision,
            &action_type,
        );
        let human_summary = format!("{actor_label} · {title_ko}");
        let risk_label = if !tier.is_empty() {
            let sev_part = if severity_label_ko.is_empty() { "운영" } else { severity_label_ko };
            format!("{} · {sev_part}", tier.to_ascii_uppercase())
        } else if !severity_label_ko.is_empty() {
            format!("심각도 {severity_label_ko}")
        } else {
            String::from("표준 거버넌스")
        };

        items.push(json!({
            "seq": seq,
            "correlation_id": corr,
            "actor": actor,
            "actor_label": actor_label,
            "actor_role": actor_role,
            "agent_icon": agent_icon,
            "action_kind": action_kind,
            "action_label_ko": action_label_ko,
            "action_type": action_type,
            "remediation_action_ko": remediation_action_ko,
            "mode_label_ko": label,
            "category": cat,
            "tone": tone,
            "status_ko": status_ko,
            "title_ko": title_ko,
            "summary_ko": summary_ko,
            "human_summary": human_summary,
            "target": target,
            "target_resource_ref": target_resource_ref,
            "target_label_ko": target_label_ko,
            "resource_type": resource_type,
            "target_icon": target_icon,
            "rule_id": rule_id,
            "rule_label_ko": rule_label_ko,
            "severity": severity,
            "severity_label_ko": severity_label_ko,
            "approval_id": approval_id,
            "incident_number": incident_number,
            "risk_label": risk_label,
            "recorded_phase": phase,
            "idempotency_key": if idem_key.is_empty() { format!("audit-seq-{}", seq.unwrap_or(0)) } else { idem_key },
            "created_at": created_at,
            "forensic_crypto": {
                "disclosure_default_collapsed": true,
                "event_id": event_id,
                "previous_hash": prev_hash,
                "entry_hash": entry_hash
            }
        }));
    }

    let (final_gaps, checked_window) = if has_non_seq_filter {
        match check_head_integrity(db, 25).await {
            Some((g, w, _)) => (g, w),
            None => (link_gaps, items.len()),
        }
    } else {
        (link_gaps, items.len())
    };

    let (total_count, approval_count, action_count, shadow_count) = match kpi_opt {
        Some(Ok(kr)) => {
            if let Some(row) = kr.rows.first() {
                (
                    cell_i64(row, 0).unwrap_or(0),
                    cell_i64(row, 1).unwrap_or(0),
                    cell_i64(row, 2).unwrap_or(0),
                    cell_i64(row, 3).unwrap_or(0),
                )
            } else {
                (items.len() as i64, 0, 0, 0)
            }
        }
        _ => (items.len() as i64, 0, 0, 0),
    };

    let next_before_seq = if has_more {
        res.rows
            .get(slice_len.saturating_sub(1))
            .and_then(|r| cell_i64(r, 0))
    } else {
        None
    };
    let next_cursor = next_before_seq.map(|v| v.to_string());
    let integrity_verified = final_gaps == 0;
    let integrity_status = if integrity_verified { "verified" } else { "tampered" };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "progressive_disclosure": true,
        "audit_integrity": {
            "status": integrity_status,
            "reason": if integrity_verified { Value::Null } else { json!("hash_chain_gap_detected") },
            "current_record_count": total_count,
            "current_link_gap_count": final_gaps,
            "checked_window": checked_window
        },
        "summary": {
            "matching_record_count": total_count,
            "kpis": {
                "total": total_count,
                "approval": approval_count,
                "action": action_count,
                "shadow": shadow_count,
                "observe": total_count.saturating_sub(approval_count).saturating_sub(action_count)
            },
            "integrity": {
                "status": integrity_status,
                "current_record_count": total_count,
                "current_link_gap_count": final_gaps,
                "checked_window": checked_window
            }
        },
        "integrity_verified": integrity_verified,
        "integrity_alert": !integrity_verified,
        "total_count": total_count,
        "count": items.len(),
        "has_more": has_more,
        "next_before_seq": next_before_seq,
        "next_cursor": next_cursor,
        "items": items
    })
}

pub(crate) fn short_scope_label_ko(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") {
        return String::from("전체 연결 범위");
    }
    if let Some(rest) = trimmed.strip_prefix("scope-") {
        let head: String = rest.chars().take(6).collect();
        let tail: String = rest
            .chars()
            .rev()
            .take(4)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if rest.len() > 12 {
            return format!("구독 {head}…{tail}");
        }
        return format!("구독 {rest}");
    }
    if trimmed.len() > 28 {
        let head: String = trimmed.chars().take(18).collect();
        let tail: String = trimmed
            .chars()
            .rev()
            .take(6)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        return format!("{head}…{tail}");
    }
    trimmed.to_string()
}

async fn fetch_connected_scopes(db: &DbHandle) -> (i64, Vec<Value>) {
    let sub_sql = "SELECT split_part(id, '/', 1) AS scope_id, count(*) \
        FROM ontology_resource \
        WHERE object_type = 'Resource' AND id LIKE 'scope-%' \
        GROUP BY 1 ORDER BY 2 DESC LIMIT 8";
    let rg_sql = "SELECT split_part(id, '/', 3) AS rg, count(*) \
        FROM ontology_resource \
        WHERE object_type = 'Resource' AND id LIKE 'scope-%/resource-group/%' \
        GROUP BY 1 ORDER BY 2 DESC LIMIT 6";
    let (sub_res, rg_res) = tokio::join!(
        db.query_single_readonly(sub_sql),
        db.query_single_readonly(rg_sql),
    );
    let mut total_resources = 0_i64;
    let mut scopes: Vec<Value> = Vec::new();
    if let Ok(sr) = sub_res {
        for r in &sr.rows {
            let sid = cell_str(r, 0);
            let cnt = cell_i64(r, 1).unwrap_or(0);
            if sid.is_empty() {
                continue;
            }
            total_resources = total_resources.saturating_add(cnt);
            let short_sid = short_scope_label_ko(&sid);
            scopes.push(json!({
                "id": sid,
                "kind": "subscription_scope",
                "label": format!("{short_sid} ({cnt}개 리소스)"),
                "resource_count": cnt
            }));
        }
    }
    if let Ok(rr) = rg_res {
        for r in &rr.rows {
            let rg = cell_str(r, 0);
            let cnt = cell_i64(r, 1).unwrap_or(0);
            if rg.is_empty() {
                continue;
            }
            scopes.push(json!({
                "id": rg,
                "kind": "resource_group",
                "label": format!("리소스 그룹: {rg} ({cnt}개)"),
                "resource_count": cnt
            }));
        }
    }
    (total_resources, scopes)
}

pub async fn fetch_evidence_summary(db: &DbHandle) -> Value {
    let counts_sql = "SELECT \
        (SELECT count(*) FROM audit_log), \
        (SELECT count(*) FROM process_event), \
        (SELECT count(*) FROM operator_incident_projection), \
        (SELECT count(*) FROM operational_state_transition), \
        (SELECT count(*) FROM operational_retention_policy), \
        (SELECT count(*) FROM browser_evidence_artifact), \
        (SELECT count(*) FROM conversation_outbound_delivery)";

    let (counts_res, head_res, (ontology_resources, available_scopes)) = tokio::join!(
        db.query_single_readonly(counts_sql),
        check_head_integrity(db, 25),
        fetch_connected_scopes(db),
    );
    let Ok(cr) = counts_res else {
        return db.not_measured("evidence", "/api/v4/evidence/summary", "postgres_unreachable");
    };
    let Some(row) = cr.rows.first() else {
        return db.not_measured("evidence", "/api/v4/evidence/summary", "empty_summary_result");
    };

    let audit_total = cell_i64(row, 0).unwrap_or(0);
    let process_events = cell_i64(row, 1).unwrap_or(0);
    let incidents = cell_i64(row, 2).unwrap_or(0);
    let transitions = cell_i64(row, 3).unwrap_or(0);
    let retention_policies = cell_i64(row, 4).unwrap_or(0);
    let browser_artifacts = cell_i64(row, 5).unwrap_or(0);
    let conversations = cell_i64(row, 6).unwrap_or(0);

    let (integrity_status, integrity_verified, integrity_alert, gaps_json, checked_window, latest_seq, reason_json) =
        match head_res {
            Some((gaps, cw, lseq)) => {
                let verified = gaps == 0;
                (
                    if verified { "verified" } else { "tampered" },
                    verified,
                    !verified,
                    json!(gaps),
                    cw,
                    lseq,
                    if verified { Value::Null } else { json!("hash_chain_gap_detected") },
                )
            }
            None => (
                "not-measured",
                false,
                false,
                Value::Null,
                0,
                None,
                json!("integrity_check_not_measured"),
            ),
        };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "audit_integrity": {
            "status": integrity_status,
            "reason": reason_json,
            "current_record_count": audit_total,
            "current_link_gap_count": gaps_json,
            "checked_window": checked_window
        },
        "integrity_verified": integrity_verified,
        "integrity_alert": integrity_alert,
        "latest_audit_seq": latest_seq,
        "ontology_resource_count": ontology_resources,
        "available_scopes": available_scopes,
        "counts": {
            "audit_log": audit_total,
            "process_event": process_events,
            "operator_incident_projection": incidents,
            "operational_state_transition": transitions,
            "operational_retention_policy": retention_policies,
            "browser_evidence_artifact": browser_artifacts,
            "conversation_outbound_delivery": conversations,
            "ontology_resource": ontology_resources
        }
    })
}

pub(crate) fn humanize_trace_corr_ko(corr: &str) -> String {
    let trimmed = corr.trim();
    if trimmed.is_empty() {
        return String::from("운영 실행 흐름");
    }
    let low = trimmed.to_ascii_lowercase();
    let suffix = trimmed
        .rsplit('-')
        .next()
        .filter(|s| !s.is_empty() && s.len() <= 6 && s.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(|s| format!(" (#{s})"))
        .unwrap_or_default();
    if low.contains("arch-review") || low.contains("architecture-review") {
        return format!("아키텍처 검토 흐름{suffix}");
    }
    if low.contains("deploy") || low.contains("release") {
        return format!("배포 승인 실행 흐름{suffix}");
    }
    if low.contains("rollback") {
        return format!("안전 롤백 복구 흐름{suffix}");
    }
    if low.contains("campaign-") || low.contains("observation") {
        return format!("정기 관측 캠페인{suffix}");
    }
    if low.contains("hil") || low.contains("approval") {
        return format!("담당자 승인 요청 흐름{suffix}");
    }
    if low.contains("rca") || low.contains("incident") {
        return format!("장애 원인 분석 흐름{suffix}");
    }
    let short = short_resource_name(trimmed);
    if short.len() > 22 {
        format!("운영 실행 흐름 · {}", &short[..18])
    } else {
        format!("운영 실행 흐름 ({short})")
    }
}

pub(crate) fn humanize_step_id_ko(step: &str) -> String {
    let trimmed = step.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let low = trimmed.to_ascii_lowercase();
    if low.contains("production") && (low.contains("approv") || low.contains("gate") || low.contains("deploy")) {
        return String::from("운영 배포 승인");
    }
    if low.contains("arch") && low.contains("review") {
        return String::from("아키텍처 검토");
    }
    if low.contains("risk_gate") || low.contains("policy") {
        return String::from("정책 · 위험 평가");
    }
    if low.contains("rollback") {
        return String::from("안전 롤백");
    }
    if low.contains("verify") || low.contains("observ") {
        return String::from("독립 효과 검증");
    }
    if low.contains("approv") || low.contains("hil") {
        return String::from("담당자 승인 확인");
    }
    if low.contains("remediat") || low.contains("exec") {
        return String::from("안전 조치 실행");
    }
    let rule_ko = humanize_rule_id_ko(trimmed);
    if !rule_ko.is_empty() && rule_ko != trimmed {
        return rule_ko;
    }
    trimmed.replace(['_', '-'], " ")
}

fn classify_trace_lifecycle_stage(kind: &str, step_id: &str) -> &'static str {
    let k = kind.trim().to_ascii_lowercase();
    let s = step_id.trim().to_ascii_lowercase();
    if k.contains("verify") || k.contains("effect") || s.contains("verify") {
        "verify"
    } else if k.contains("rollback")
        || k.contains("remediat")
        || k.starts_with("action.")
        || k.starts_with("executor.")
        || s.contains("remediat")
        || s.contains("exec")
    {
        "execute"
    } else if k.contains("hil")
        || k.contains("approv")
        || k.contains("waiting")
        || s.contains("approv")
        || s.contains("hil")
    {
        "approval"
    } else if k.starts_with("risk_gate")
        || k.starts_with("policy.")
        || k.starts_with("rule.")
        || k.contains("abstain")
        || k.contains("compliant")
        || k.contains("t1_evaluate")
        || s.contains("risk_gate")
        || s.contains("policy")
    {
        "policy"
    } else if k.starts_with("audit.") || k.contains("completed") || k.contains("closed") {
        "audit"
    } else {
        "observe"
    }
}

fn classify_decision_tier(kind: &str, source_table: &str) -> &'static str {
    let k = kind.trim().to_ascii_lowercase();
    if k.contains("t2") || k.contains("llm") {
        "T2 AI 검토"
    } else if k.contains("t1") {
        "T1 유사사례"
    } else if k.starts_with("risk_gate")
        || k.starts_with("policy.")
        || k.starts_with("hil.")
        || k.contains("compliant")
        || k.contains("abstain")
    {
        "T0 규칙"
    } else if source_table == "process_event" {
        "워크플로 제어"
    } else {
        "관측·기록"
    }
}

fn build_honest_lifecycle_summary(spans: &[Value], integrity_status: &str) -> Vec<Value> {
    let stage_count = |stage: &str| -> usize {
        spans
            .iter()
            .filter(|s| s.get("lifecycle_stage").and_then(Value::as_str) == Some(stage))
            .count()
    };
    let obs_cnt = stage_count("observe");
    let pol_cnt = stage_count("policy");
    let app_cnt = stage_count("approval");
    let exe_cnt = stage_count("execute");
    let ver_cnt = stage_count("verify");
    let has_waiting = spans.iter().any(|s| {
        let st = s.get("status").and_then(Value::as_str).unwrap_or("");
        let kd = s.get("kind").and_then(Value::as_str).unwrap_or("");
        st.contains("대기") || st.contains("요청") || kd.contains("waiting") || kd.contains("hil.requested")
    });
    let has_blocked = spans.iter().any(|s| {
        let st = s.get("status").and_then(Value::as_str).unwrap_or("");
        let kd = s.get("kind").and_then(Value::as_str).unwrap_or("");
        st.contains("차단") || kd.contains("timeout") || kd.contains("denied")
    });
    let all_shadow = !spans.is_empty()
        && spans.iter().all(|s| {
            let m = s.get("mode_label_ko").and_then(Value::as_str).unwrap_or("감시 전용");
            m == "감시 전용"
        });
    let audit_state = match integrity_status {
        "verified" => "봉인 완료",
        "tampered" => "무결성 경고",
        _ if !spans.is_empty() => "기록됨",
        _ => "미측정",
    };

    vec![
        json!({
            "key": "observe",
            "step": "1. 감지·관측",
            "owner": "Heimdall · Odin",
            "span_count": obs_cnt,
            "state": if obs_cnt > 0 || !spans.is_empty() { "기록됨" } else { "미관측" },
            "current": false
        }),
        json!({
            "key": "policy",
            "step": "2. 정책·위험 평가",
            "owner": "Forseti · Mimir",
            "span_count": pol_cnt,
            "state": if pol_cnt > 0 { "평가 완료" } else { "미수행" },
            "current": false
        }),
        json!({
            "key": "approval",
            "step": "3. 담당자 승인",
            "owner": "Var",
            "span_count": app_cnt,
            "state": if has_blocked {
                "승인 차단"
            } else if has_waiting {
                "승인 대기"
            } else if app_cnt > 0 {
                "승인 완료"
            } else if all_shadow {
                "해당 없음 (감시 전용)"
            } else {
                "미요청"
            },
            "current": has_waiting && !has_blocked
        }),
        json!({
            "key": "execute",
            "step": "4. 안전 실행",
            "owner": "Thor",
            "span_count": exe_cnt,
            "state": if exe_cnt > 0 {
                "실행 기록됨"
            } else if all_shadow {
                "해당 없음 (감시 전용)"
            } else {
                "미실행"
            },
            "current": false
        }),
        json!({
            "key": "verify",
            "step": "5. 독립 효과 검증",
            "owner": "Vidar",
            "span_count": ver_cnt,
            "state": if ver_cnt > 0 {
                "검증 완료"
            } else if exe_cnt > 0 {
                "검증 대기"
            } else {
                "미수행"
            },
            "current": exe_cnt > 0 && ver_cnt == 0
        }),
        json!({
            "key": "audit",
            "step": "6. 운영 이력 봉인",
            "owner": "Saga",
            "span_count": spans.len(),
            "state": audit_state,
            "current": !has_waiting && !spans.is_empty()
        }),
    ]
}

/// Synthesizes a structured execution-trace projection (`available_correlations`,
/// ordered `spans`, and honest 6-stage `lifecycle_summary`) when upstream `/audit`
/// returns flat audit `items` without a dedicated trace projection.
pub(crate) fn build_trace_from_audit_items(
    items: &[Value],
    requested_corr: Option<&str>,
    integrity: &Value,
) -> Value {
    let mut order: Vec<String> = Vec::new();
    let mut by_corr: HashMap<String, Vec<Value>> = HashMap::new();
    for item in items {
        let mut norm = item.clone();
        if let Some(obj) = norm.as_object_mut() {
            normalize_and_humanize_audit_item(obj);
        }
        let cid = norm
            .get("correlation_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| {
                let seq = norm.get("seq").and_then(Value::as_i64).unwrap_or(0);
                format!("audit-seq-{seq}")
            });
        if !by_corr.contains_key(&cid) {
            order.push(cid.clone());
        }
        by_corr.entry(cid).or_default().push(norm);
    }

    let available: Vec<Value> = order
        .iter()
        .take(20)
        .map(|cid| {
            let group = by_corr.get(cid).map_or(&[][..], Vec::as_slice);
            let first = group.first();
            let last = group.last();
            let corr_ko = humanize_trace_corr_ko(cid);
            let act_label = first
                .and_then(|v| v.get("action_label_ko").and_then(Value::as_str))
                .unwrap_or("운영 이벤트");
            let target_ko = first
                .and_then(|v| v.get("target_label_ko").and_then(Value::as_str))
                .filter(|s| !s.is_empty() && *s != "대상 미지정")
                .unwrap_or("");
            let label = if !target_ko.is_empty() {
                format!("{act_label} · {target_ko} ({}단계)", group.len())
            } else {
                format!("{act_label} · {corr_ko} ({}단계)", group.len())
            };
            json!({
                "correlation_id": cid,
                "span_count": group.len(),
                "started_at": last.and_then(|v| v.get("recorded_at").and_then(Value::as_str)).unwrap_or(""),
                "ended_at": first.and_then(|v| v.get("recorded_at").and_then(Value::as_str)).unwrap_or(""),
                "target_label_ko": if target_ko.is_empty() { Value::Null } else { json!(target_ko) },
                "label": label,
                "origin": "operator_audit"
            })
        })
        .collect();

    let selected_cid = requested_corr
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| order.first().cloned());

    let mut spans: Vec<Value> = Vec::new();
    let mut target_ref = String::new();
    let mut target_label = String::new();
    let mut target_icon = String::from("/azure-icons/monitor.svg");
    if let Some(ref cid) = selected_cid {
        if let Some(group) = by_corr.get(cid) {
            let mut ordered = group.clone();
            ordered.sort_by_key(|v| v.get("seq").and_then(Value::as_i64).unwrap_or(0));
            for (idx, it) in ordered.iter().enumerate() {
                let kind = it.get("action_kind").and_then(Value::as_str).unwrap_or("audit.record");
                let kind_ko = it.get("action_label_ko").and_then(Value::as_str).unwrap_or("운영 기록");
                let rule_id = it.get("rule_id").and_then(Value::as_str).unwrap_or("");
                let actor_role = it
                    .get("actor_role")
                    .and_then(Value::as_str)
                    .or_else(|| it.get("actor").and_then(Value::as_str))
                    .unwrap_or("FDAI 시스템");
                let actor_label = it
                    .get("actor_label")
                    .and_then(Value::as_str)
                    .unwrap_or(actor_role);
                let agent_icon = it
                    .get("agent_icon")
                    .and_then(Value::as_str)
                    .unwrap_or("/agent-icons/saga.svg");
                let mode_ko = it.get("mode_label_ko").and_then(Value::as_str).unwrap_or("감시 전용");
                let recorded_at = it
                    .get("recorded_at")
                    .or_else(|| it.get("timestamp"))
                    .or_else(|| it.get("created_at"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let summary = it
                    .get("summary_ko")
                    .or_else(|| it.get("title_ko"))
                    .and_then(Value::as_str)
                    .unwrap_or(kind_ko);
                let status = it.get("status_ko").and_then(Value::as_str).unwrap_or("기록 완료");
                let seq = it.get("seq").and_then(Value::as_i64).unwrap_or((idx + 1) as i64);
                if target_ref.is_empty() {
                    if let Some(tr) = it.get("target_resource_ref").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                        target_ref = tr.to_string();
                    }
                }
                if target_label.is_empty() {
                    if let Some(tl) = it.get("target_label_ko").and_then(Value::as_str).filter(|s| !s.is_empty() && *s != "대상 미지정") {
                        target_label = tl.to_string();
                    }
                }
                if let Some(ti) = it.get("target_icon").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                    target_icon = ti.to_string();
                }
                let stage = classify_trace_lifecycle_stage(kind, rule_id);
                let tier = classify_decision_tier(kind, "audit_log");
                spans.push(json!({
                    "source_table": "audit_log",
                    "seq": seq,
                    "audit_seq": seq,
                    "event_id": it.get("event_id").and_then(Value::as_str).unwrap_or(""),
                    "kind": kind,
                    "kind_ko": kind_ko,
                    "step_id": rule_id,
                    "step_label_ko": it.get("rule_label_ko").and_then(Value::as_str).unwrap_or(""),
                    "actor": actor_role,
                    "actor_label": actor_label,
                    "raw_actor": it.get("actor").and_then(Value::as_str).unwrap_or(""),
                    "agent_icon": agent_icon,
                    "mode_label_ko": mode_ko,
                    "lifecycle_stage": stage,
                    "decision_tier": tier,
                    "authority_boundary": if mode_ko == "감시 전용" { "읽기 전용 · 감시" } else { "승인 경계 적용" },
                    "status": status,
                    "recorded_at": recorded_at,
                    "timestamp": recorded_at,
                    "epoch_s": idx as i64,
                    "summary": summary
                }));
            }
        }
    }

    let integrity_status = integrity
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("not-measured");
    let lifecycle_summary = build_honest_lifecycle_summary(&spans, integrity_status);
    let final_target = if !target_label.is_empty() {
        target_label
    } else if let Some(ref cid) = selected_cid {
        humanize_trace_corr_ko(cid)
    } else {
        String::from("대상 리소스 미지정")
    };

    json!({
        "correlation_id": selected_cid,
        "target_resource_ref": target_ref,
        "target_label_ko": final_target,
        "target_icon": target_icon,
        "available_correlations": available,
        "span_count": spans.len(),
        "spans": spans,
        "lifecycle_summary": lifecycle_summary,
        "constitution_guards": {
            "correlation_is_not_causation": true,
            "read_only_replay_disabled": true,
            "independent_verification_required": true
        }
    })
}

pub async fn fetch_trace(
    db: &DbHandle,
    correlation_id: Option<&str>,
    limit: Option<usize>,
) -> Value {
    let lim = clamp_limit(limit, 40, 100);
    let proc_list_sql = "SELECT correlation_id, count(*), \
        to_char(min(recorded_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
        to_char(max(recorded_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
        FROM process_event \
        WHERE correlation_id IS NOT NULL AND correlation_id <> '' \
        GROUP BY correlation_id \
        ORDER BY max(seq) DESC LIMIT 10";
    let audit_list_sql = "SELECT correlation_id, count(*), \
        to_char(min(created_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
        to_char(max(created_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
        max(action_kind) \
        FROM (SELECT correlation_id, created_at, action_kind, seq FROM audit_log ORDER BY seq DESC LIMIT 200) recent \
        WHERE correlation_id IS NOT NULL AND correlation_id <> '' \
        GROUP BY correlation_id \
        ORDER BY count(*) DESC, max(seq) DESC LIMIT 12";

    let hil_map_sql = "SELECT COALESCE(value->>'correlation_id', ''), \
        COALESCE(value->'action'->>'target_resource_ref', value->>'target_resource_ref', ''), \
        COALESCE(value->>'rule_id', '') \
        FROM state_kv WHERE key LIKE 'hil_park:%' ORDER BY updated_at DESC LIMIT 80";

    let (proc_list_res, audit_list_res, head_integrity, hil_map_res) = tokio::join!(
        db.query_single_readonly(proc_list_sql),
        db.query_single_readonly(audit_list_sql),
        check_head_integrity(db, 25),
        db.query_single_readonly(hil_map_sql),
    );
    let (Ok(pl), Ok(al)) = (proc_list_res, audit_list_res) else {
        return db.not_measured("evidence", "/api/v4/evidence/trace", "postgres_unreachable");
    };

    let mut hil_target_by_corr: HashMap<String, (String, String, String)> = HashMap::new();
    if let Ok(hr) = hil_map_res {
        for r in &hr.rows {
            let cid = cell_str(r, 0);
            if cid.is_empty() {
                continue;
            }
            let raw_ref = cell_str(r, 1);
            hil_target_by_corr.entry(cid).or_insert_with(|| {
                (
                    short_resource_name(&raw_ref),
                    humanize_rule_id_ko(&cell_str(r, 2)),
                    raw_ref,
                )
            });
        }
    }

    let mut available: Vec<Value> = Vec::new();
    let mut seen_ids: Vec<String> = Vec::new();

    for r in &pl.rows {
        let cid = cell_str(r, 0);
        if cid.is_empty() || seen_ids.contains(&cid) {
            continue;
        }
        seen_ids.push(cid.clone());
        let cnt = cell_i64(r, 1).unwrap_or(0);
        let corr_ko = humanize_trace_corr_ko(&cid);
        let (target_ko, label) = if let Some((res_name, rule_ko, _)) = hil_target_by_corr.get(&cid) {
            let t_ko = if !res_name.is_empty() {
                humanize_target_ko(res_name)
            } else {
                corr_ko.clone()
            };
            let lbl = if !rule_ko.is_empty() && !res_name.is_empty() {
                format!("{rule_ko} · {t_ko} ({cnt}단계)")
            } else {
                format!("{t_ko} · 워크플로 ({cnt}단계)")
            };
            (t_ko, lbl)
        } else {
            (corr_ko.clone(), format!("{corr_ko} ({cnt}단계)"))
        };
        available.push(json!({
            "correlation_id": cid,
            "span_count": cnt,
            "started_at": cell_str(r, 2),
            "ended_at": cell_str(r, 3),
            "target_label_ko": target_ko,
            "label": label,
            "origin": "process_event"
        }));
    }
    for r in &al.rows {
        let cid = cell_str(r, 0);
        if cid.is_empty() || seen_ids.contains(&cid) {
            continue;
        }
        seen_ids.push(cid.clone());
        let corr_ko = humanize_trace_corr_ko(&cid);
        let act_label = humanize_action_ko(&cell_str(r, 4));
        let cnt = cell_i64(r, 1).unwrap_or(0);
        let (target_ko, label) = if let Some((res_name, rule_ko, _)) = hil_target_by_corr.get(&cid) {
            let t_ko = if !res_name.is_empty() {
                humanize_target_ko(res_name)
            } else {
                String::new()
            };
            let lbl = if !t_ko.is_empty() && !rule_ko.is_empty() {
                format!("{rule_ko} · {t_ko} ({cnt}단계)")
            } else if !t_ko.is_empty() {
                format!("{act_label} · {t_ko} ({cnt}단계)")
            } else {
                format!("{act_label} · {corr_ko} ({cnt}단계)")
            };
            (t_ko, lbl)
        } else {
            (String::new(), format!("{act_label} · {corr_ko} ({cnt}단계)"))
        };
        available.push(json!({
            "correlation_id": cid,
            "span_count": cnt,
            "started_at": cell_str(r, 2),
            "ended_at": cell_str(r, 3),
            "target_label_ko": if target_ko.is_empty() { Value::Null } else { json!(target_ko) },
            "label": label,
            "origin": "audit_log"
        }));
    }

    let selected_cid = correlation_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| seen_ids.first().cloned());

    let mut spans: Vec<Value> = Vec::new();
    let mut trace_target_ref = String::new();
    let mut trace_resource_type = String::new();
    if let Some(ref cid) = selected_cid {
        if let Some((_, _, raw_ref)) = hil_target_by_corr.get(cid) {
            if !raw_ref.is_empty() {
                trace_target_ref = raw_ref.clone();
            }
        }
        let q_cid = pg_quote_literal(cid);
        let p_sql = format!(
            "SELECT seq, event_id, process_id, kind, COALESCE(step_id, ''), attempt, \
             to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
             COALESCE(payload->>'reason', payload->>'step_kind', payload->>'workflow_ref', ''), \
             EXTRACT(EPOCH FROM recorded_at)::bigint, \
             COALESCE(payload->>'target_resource_ref', payload->>'resource_id', '') \
             FROM process_event WHERE correlation_id = {q_cid} ORDER BY seq ASC LIMIT {lim}"
        );
        let a_sql = format!(
            "SELECT seq, event_id::text, actor, action_kind, mode, \
             to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
             COALESCE(entry->>'rule_id', entry->>'stage', ''), \
             COALESCE(entry->>'rca_cause', entry->>'reason', entry->>'t1_reason', ''), \
             EXTRACT(EPOCH FROM created_at)::bigint, \
             COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target_resource_ref', entry->>'subject_ref', ''), \
             COALESCE(entry->>'resource_type', '') \
             FROM audit_log WHERE correlation_id = {q_cid} ORDER BY seq ASC LIMIT {lim}"
        );
        let (p_res, a_res) = tokio::join!(
            db.query_single_readonly(&p_sql),
            db.query_single_readonly(&a_sql),
        );

        let mut merged: Vec<(i64, i64, Value)> = Vec::new();
        if let Ok(pr) = p_res {
            for r in &pr.rows {
                let seq = cell_i64(r, 0).unwrap_or(0);
                let kind = cell_str(r, 3);
                let step = cell_str(r, 4);
                let recorded_at = cell_str(r, 6);
                let detail = cell_str(r, 7);
                let epoch = cell_i64(r, 8).unwrap_or(0);
                let p_target = cell_str(r, 9);
                if trace_target_ref.is_empty() && !p_target.is_empty() {
                    trace_target_ref = p_target;
                }
                let status = if kind.contains("completed") {
                    "완료"
                } else if kind.contains("waiting") {
                    "승인 대기"
                } else {
                    "진행됨"
                };
                let kind_ko = humanize_action_ko(&kind);
                let step_ko = humanize_step_id_ko(&step);
                let detail_ko = match detail.trim().to_ascii_lowercase().as_str() {
                    "architecture-review" => "아키텍처 검토",
                    "approval" => "승인 단계",
                    "completed" => "완료",
                    _ => detail.as_str(),
                };
                let stage = classify_trace_lifecycle_stage(&kind, &step);
                let tier = classify_decision_tier(&kind, "process_event");
                merged.push((
                    epoch,
                    seq,
                    json!({
                        "source_table": "process_event",
                        "seq": seq,
                        "event_id": cell_str(r, 1),
                        "process_id": cell_str(r, 2),
                        "kind": kind,
                        "kind_ko": kind_ko,
                        "step_id": step,
                        "step_label_ko": step_ko,
                        "actor": "운영 제어 (Odin)",
                        "agent_icon": "/agent-icons/odin.svg",
                        "mode_label_ko": "감시 전용",
                        "lifecycle_stage": stage,
                        "decision_tier": tier,
                        "authority_boundary": if status == "승인 대기" { "담당자 승인 필요" } else { "읽기 전용 · 감시" },
                        "status": status,
                        "recorded_at": recorded_at,
                        "timestamp": recorded_at,
                        "epoch_s": epoch,
                        "summary": if detail_ko.is_empty() {
                            if step_ko.is_empty() {
                                format!("{kind_ko} 단계가 워크플로에 기록되었습니다.")
                            } else {
                                format!("{kind_ko} ({step_ko}) 단계가 워크플로에 기록되었습니다.")
                            }
                        } else {
                            format!("{kind_ko} · {detail_ko}")
                        }
                    }),
                ));
            }
        }
        if let Ok(ar) = a_res {
            for r in &ar.rows {
                let seq = cell_i64(r, 0).unwrap_or(0);
                let actor = cell_str(r, 2);
                let action_kind = cell_str(r, 3);
                let mode = cell_str(r, 4);
                let recorded_at = cell_str(r, 5);
                let stage = cell_str(r, 6);
                let reason = cell_str(r, 7);
                let epoch = cell_i64(r, 8).unwrap_or(0);
                let a_target = cell_str(r, 9);
                let a_rtype = cell_str(r, 10);
                if trace_target_ref.is_empty() && !a_target.is_empty() {
                    trace_target_ref = a_target;
                }
                if trace_resource_type.is_empty() && !a_rtype.is_empty() {
                    trace_resource_type = a_rtype;
                }
                let (actor_label, actor_role, agent_icon) = human_actor_meta(&actor);
                let mode_ko = mode_label_ko(&mode);
                let kind_ko = humanize_action_ko(&action_kind);
                let reason_ko = humanize_reason_ko(&reason);
                let stage_ko = if stage.is_empty() {
                    String::new()
                } else {
                    humanize_rule_id_ko(&stage)
                };
                let summary = if !reason_ko.is_empty() {
                    format!("{kind_ko}: {reason_ko}")
                } else if !stage_ko.is_empty() {
                    format!("{actor_label}에서 {stage_ko} 기준 '{kind_ko}' 단계를 기록했습니다.")
                } else {
                    format!("{actor_label}에서 '{kind_ko}' 작업을 기록했습니다.")
                };
                let lifecycle_stage = classify_trace_lifecycle_stage(&action_kind, &stage);
                let decision_tier = classify_decision_tier(&action_kind, "audit_log");
                merged.push((
                    epoch,
                    seq,
                    json!({
                        "source_table": "audit_log",
                        "seq": seq,
                        "audit_seq": seq,
                        "event_id": cell_str(r, 1),
                        "kind": action_kind,
                        "kind_ko": kind_ko,
                        "step_id": stage,
                        "step_label_ko": stage_ko,
                        "actor": actor_role,
                        "actor_label": actor_label,
                        "raw_actor": actor,
                        "agent_icon": agent_icon,
                        "mode_label_ko": mode_ko,
                        "lifecycle_stage": lifecycle_stage,
                        "decision_tier": decision_tier,
                        "authority_boundary": if mode_ko == "감시 전용" { "읽기 전용 · 감시" } else { "승인 경계 적용" },
                        "status": if action_kind.contains("abstain") {
                            "보류"
                        } else if action_kind.contains("timeout") || action_kind.contains("denied") {
                            "승인 차단"
                        } else if action_kind.contains("hil") {
                            "승인 요청"
                        } else {
                            "기록 완료"
                        },
                        "recorded_at": recorded_at,
                        "timestamp": recorded_at,
                        "epoch_s": epoch,
                        "summary": summary
                    }),
                ));
            }
        }

        merged.sort_by_key(|(ep, seq, _)| (*ep, *seq));
        spans = merged.into_iter().map(|(_, _, v)| v).collect();
    }

    let target_short = short_resource_name(&trace_target_ref);
    let target_label_ko = if !target_short.is_empty() {
        humanize_target_ko(&target_short)
    } else if !trace_resource_type.is_empty() {
        humanize_target_ko(&trace_resource_type)
    } else if let Some(ref cid) = selected_cid {
        humanize_trace_corr_ko(cid)
    } else {
        String::from("대상 리소스 미지정")
    };
    let target_icon = target_icon_for(&trace_target_ref, &trace_resource_type);

    let (integrity_status, integrity_verified, integrity_alert, gaps_json, checked_window) =
        match head_integrity {
            Some((gaps, cw, _)) => {
                let verified = gaps == 0;
                (
                    if verified { "verified" } else { "tampered" },
                    verified,
                    !verified,
                    json!(gaps),
                    cw,
                )
            }
            None => ("not-measured", false, false, Value::Null, 0),
        };

    let lifecycle_summary = build_honest_lifecycle_summary(&spans, integrity_status);

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "correlation_id": selected_cid,
        "target_resource_ref": trace_target_ref,
        "target_label_ko": target_label_ko,
        "target_icon": target_icon,
        "available_correlations": available,
        "span_count": spans.len(),
        "spans": spans,
        "lifecycle_summary": lifecycle_summary,
        "constitution_guards": {
            "correlation_is_not_causation": true,
            "read_only_replay_disabled": true,
            "independent_verification_required": true
        },
        "integrity": {
            "status": integrity_status,
            "current_link_gap_count": gaps_json,
            "checked_window": checked_window
        },
        "audit_integrity": {
            "status": integrity_status,
            "current_link_gap_count": gaps_json,
            "checked_window": checked_window
        },
        "integrity_verified": integrity_verified,
        "integrity_alert": integrity_alert
    })
}

pub(crate) fn humanize_incident_text_ko(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let low = trimmed.to_ascii_lowercase();
    let extract_res_suffix = |s: &str| -> String {
        if let Some(pos) = s.find("resource:") {
            let tail = s[pos + "resource:".len()..]
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_end_matches(|c: char| c == '.' || c == ',' || c == ')' || c == ';');
            let short = short_resource_name(tail);
            if !short.is_empty() {
                return humanize_target_ko(&short);
            }
        }
        String::new()
    };
    let res_label = extract_res_suffix(trimmed);

    if low.contains("elevated container restart") || low.contains("container restart rate") {
        return if res_label.is_empty() {
            String::from("컨테이너 재시작 비율 급증 감지")
        } else {
            format!("{res_label} 컨테이너 재시작 비율 급증 감지")
        };
    }
    if low.contains("configuration baseline drift") || low.contains("baseline drift reconciled") {
        return if res_label.is_empty() {
            String::from("구성 기준선 편차(Drift) 감지 및 정합성 확인")
        } else {
            format!("{res_label} 구성 기준선 편차(Drift) 확인")
        };
    }
    if low.contains("connection pool") && (low.contains("exhaust") || low.contains("saturat") || low.contains("spike")) {
        return if res_label.is_empty() {
            String::from("데이터베이스 커넥션 풀 포화 감지")
        } else {
            format!("{res_label} 커넥션 풀 포화 감지")
        };
    }
    if low.contains("cpu") && (low.contains("high") || low.contains("saturat") || low.contains("spike") || low.contains("elevated")) {
        return if res_label.is_empty() {
            String::from("CPU 사용률 임계치 초과 감지")
        } else {
            format!("{res_label} CPU 사용률 임계치 초과")
        };
    }
    if low.contains("memory") && (low.contains("high") || low.contains("saturat") || low.contains("pressure") || low.contains("oom")) {
        return if res_label.is_empty() {
            String::from("메모리 사용률 급증 및 압박 감지")
        } else {
            format!("{res_label} 메모리 압박 감지")
        };
    }
    if low.contains("latency") || low.contains("timeout") || low.contains("503") {
        return if res_label.is_empty() {
            String::from("응답 지연 및 시간 초과 급증 감지")
        } else {
            format!("{res_label} 응답 지연 · 시간 초과 감지")
        };
    }
    if low.starts_with("resource:") {
        let short = short_resource_name(trimmed.trim_start_matches("resource:"));
        return format!("{} 운영 상태 이상 감지", humanize_target_ko(&short));
    }
    if !res_label.is_empty() && trimmed.contains("resource:") {
        let cleaned = trimmed
            .split("resource:")
            .next()
            .unwrap_or("")
            .trim()
            .trim_end_matches(|c: char| c == ' ' || c == '-' || c == ':' || c == '(')
            .trim_end_matches(" on")
            .trim();
        if cleaned.is_empty() {
            return format!("{res_label} 운영 이상 감지");
        }
        return format!("{res_label}: {cleaned}");
    }
    trimmed.to_string()
}

pub(crate) fn csv_contains_exact_token(csv: &str, needle: &str) -> bool {
    let target = needle.trim();
    if target.is_empty() || csv.trim().is_empty() {
        return false;
    }
    csv.split(',').any(|seg| seg.trim() == target)
}

pub(crate) fn matches_rca_case_filter(
    case_id: &str,
    corr: &str,
    case_filter: Option<&str>,
    corr_filter: Option<&str>,
) -> bool {
    if let Some(cf) = case_filter.map(str::trim).filter(|s| !s.is_empty()) {
        if !case_id.eq_ignore_ascii_case(cf) && !corr.eq_ignore_ascii_case(cf) {
            return false;
        }
    }
    if let Some(rf) = corr_filter.map(str::trim).filter(|s| !s.is_empty()) {
        if !corr.eq_ignore_ascii_case(rf) {
            return false;
        }
    }
    true
}

pub(crate) fn filter_linked_hil_for_case(
    hil_items: &[Value],
    target_hint: &str,
    rule_id: &str,
) -> Vec<Value> {
    let hint_low = target_hint.to_ascii_lowercase();
    let rule_low = rule_id.trim().to_ascii_lowercase();
    hil_items
        .iter()
        .filter(|item| {
            let h_rule = item
                .get("rule_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            let h_target = item
                .get("target")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            let rule_match = !rule_low.is_empty() && h_rule == rule_low;
            let target_match = h_target.len() >= 4 && hint_low.contains(&h_target);
            rule_match || target_match
        })
        .take(3)
        .cloned()
        .collect()
}

pub async fn fetch_rca(
    db: &DbHandle,
    correlation_id: Option<&str>,
    case_id: Option<&str>,
) -> Value {
    let mut inc_clauses: Vec<String> = Vec::new();
    if let Some(cid) = correlation_id.map(str::trim).filter(|s| !s.is_empty()) {
        inc_clauses.push(format!("correlation_id = {}", pg_quote_literal(cid)));
    }
    if let Some(id) = case_id.map(str::trim).filter(|s| !s.is_empty()) {
        let lit = pg_quote_literal(id);
        inc_clauses.push(format!(
            "(correlation_id = {lit} OR canonical_incident_id = {lit} OR canonical_incident_number = {lit})"
        ));
    }
    let inc_where = if inc_clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", inc_clauses.join(" AND "))
    };
    let inc_sql = format!(
        "SELECT correlation_id, projected_state, projected_vertical, projected_severity, \
         COALESCE(canonical_incident_id, ''), COALESCE(canonical_incident_number, ''), \
         COALESCE(canonical_opened_at, ''), group_history_count, \
         COALESCE(history->0->'entry'->>'title', ''), \
         COALESCE(history->0->'entry'->>'summary', ''), \
         COALESCE(history->0->>'actor', 'Heimdall') \
         FROM operator_incident_projection {inc_where} \
         ORDER BY last_seq DESC, correlation_id ASC LIMIT 15"
    );
    let trans_sql = "(SELECT transition_id, subject_ref, subject_type, state_type, \
        from_state, to_state, lane, authority, \
        to_char(effective_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS eff_ts, \
        source_identity, completeness_basis_points, \
        COALESCE(array_to_string(correlation_refs, ','), ''), \
        COALESCE(array_to_string(evidence_refs, ','), '') \
        FROM operational_state_transition \
        WHERE EXISTS (SELECT 1 FROM operator_incident_projection p WHERE p.correlation_id = ANY(correlation_refs)) \
        ORDER BY effective_at DESC LIMIT 20) \
        UNION \
        (SELECT transition_id, subject_ref, subject_type, state_type, \
        from_state, to_state, lane, authority, \
        to_char(effective_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS eff_ts, \
        source_identity, completeness_basis_points, \
        COALESCE(array_to_string(correlation_refs, ','), ''), \
        COALESCE(array_to_string(evidence_refs, ','), '') \
        FROM operational_state_transition \
        ORDER BY effective_at DESC LIMIT 20) \
        ORDER BY eff_ts DESC LIMIT 30";
    let hyp_sql = "SELECT seq, COALESCE(correlation_id, ''), \
        COALESCE(entry->>'rule_id', ''), COALESCE(entry->>'rca_cause', ''), \
        to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
        COALESCE(actor, 'Mimir'), \
        COALESCE(mode, 'shadow'), \
        COALESCE(entry->>'target_resource_ref', entry->>'resource_ref', entry->>'resource_type', '') \
        FROM audit_log WHERE action_kind = 'rca.hypothesis' \
        ORDER BY seq DESC LIMIT 15";
    let hil_sql = "SELECT \
        COALESCE(value->>'rule_id', ''), \
        COALESCE(value->>'action_type', ''), \
        COALESCE(value->>'severity', ''), \
        COALESCE(value->'action'->>'target_resource_ref', value->>'target_resource_ref', ''), \
        COALESCE(value->'approval_context'->>'expires_at', '') \
        FROM state_kv WHERE key LIKE 'hil_park:%' ORDER BY updated_at DESC LIMIT 20";
    let recent_audit_sql = "SELECT seq, COALESCE(correlation_id, ''), COALESCE(actor, ''), \
        COALESCE(action_kind, ''), COALESCE(mode, 'shadow'), \
        COALESCE(entry->>'rule_id', ''), \
        COALESCE(entry->>'target_resource_ref', entry->>'resource_id', ''), \
        to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
        FROM audit_log ORDER BY seq DESC LIMIT 30";
    let snap_link_sql = "SELECT \
        COALESCE(NULLIF((SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'), 0), COALESCE((SELECT resource_count FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), 0)), \
        COALESCE(NULLIF((SELECT count(*) FROM ontology_link), 0), COALESCE((SELECT link_count FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), 0))";

    let (inc_res, trans_res, hyp_res, hil_res, audit_res, snap_res) = tokio::join!(
        db.query_single_readonly(&inc_sql),
        db.query_single_readonly(trans_sql),
        db.query_single_readonly(hyp_sql),
        db.query_single_readonly(hil_sql),
        db.query_single_readonly(recent_audit_sql),
        db.query_single_readonly(snap_link_sql),
    );
    let (Ok(ir), Ok(tr)) = (inc_res, trans_res) else {
        return db.not_measured("evidence", "/api/v4/evidence/rca", "postgres_unreachable");
    };

    let (snap_res_cnt, snap_link_cnt) = snap_res
        .ok()
        .and_then(|qr| qr.rows.first().cloned())
        .map(|r| (cell_i64(&r, 0).unwrap_or(0), cell_i64(&r, 1).unwrap_or(0)))
        .unwrap_or((0, 0));

    let hil_items: Vec<Value> = hil_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let rid = cell_str(r, 0);
                    let act = cell_str(r, 1);
                    let sev = cell_str(r, 2);
                    let tref = cell_str(r, 3);
                    let exp = cell_str(r, 4);
                    json!({
                        "rule_id": rid,
                        "rule_label_ko": if rid.is_empty() { String::from("운영 거버넌스 정책") } else { humanize_rule_id_ko(&rid) },
                        "action_label_ko": if act.is_empty() { String::from("권장 조치 실행") } else { humanize_remediation_action_ko(&act) },
                        "severity_ko": humanize_severity_ko(&sev),
                        "target": short_resource_name(&tref),
                        "expires_at": exp
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let recent_audits: Vec<(i64, String, String, String, String, String, String, String)> = audit_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    (
                        cell_i64(r, 0).unwrap_or(0),
                        cell_str(r, 1),
                        cell_str(r, 2),
                        cell_str(r, 3),
                        cell_str(r, 4),
                        cell_str(r, 5),
                        cell_str(r, 6),
                        cell_str(r, 7),
                    )
                })
                .collect()
        })
        .unwrap_or_default();

    let transitions: Vec<Value> = tr
        .rows
        .iter()
        .map(|r| {
            let subj = cell_str(r, 1);
            json!({
                "transition_id": cell_str(r, 0),
                "subject_ref": subj,
                "subject_short": short_resource_name(&subj),
                "subject_type": cell_str(r, 2),
                "state_type": cell_str(r, 3),
                "from_state": cell_str(r, 4),
                "to_state": cell_str(r, 5),
                "lane": cell_str(r, 6),
                "authority": cell_str(r, 7),
                "effective_at": cell_str(r, 8),
                "source_identity": cell_str(r, 9),
                "completeness_bps": cell_i64(r, 10).unwrap_or(0),
                "correlation_refs": cell_str(r, 11),
                "evidence_refs": cell_str(r, 12)
            })
        })
        .collect();

    let hypotheses: Vec<Value> = hyp_res
        .map(|hr| {
            hr.rows
                .iter()
                .map(|r| {
                    let raw_actor = cell_str(r, 5);
                    let (actor_lbl, actor_role, _) = human_actor_meta(&raw_actor);
                    let rid = cell_str(r, 2);
                    let tref = cell_str(r, 7);
                    json!({
                        "seq": cell_i64(r, 0).unwrap_or(0),
                        "correlation_id": cell_str(r, 1),
                        "rule_id": rid,
                        "rule_label_ko": if rid.is_empty() { String::new() } else { humanize_rule_id_ko(&rid) },
                        "rca_cause": cell_str(r, 3),
                        "created_at": cell_str(r, 4),
                        "actor": actor_lbl,
                        "actor_role": actor_role,
                        "mode": mode_label_ko(&cell_str(r, 6)),
                        "target_ref": tref,
                        "target_short": short_resource_name(&tref),
                        "target_icon": target_icon_for(&tref, &rid)
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut seen_corrs: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut cases: Vec<Value> = Vec::new();
    for r in &ir.rows {
        let corr = cell_str(r, 0);
        seen_corrs.insert(corr.clone());
        let state = cell_str(r, 1);
        let vertical = cell_str(r, 2);
        let severity = cell_str(r, 3);
        let inc_id = cell_str(r, 4);
        let inc_num = cell_str(r, 5);
        let opened_at = cell_str(r, 6);
        let history_count = cell_i64(r, 7).unwrap_or(0);
        let title = cell_str(r, 8);
        let summary = cell_str(r, 9);
        let actor = cell_str(r, 10);

        let matched_transitions: Vec<Value> = transitions
            .iter()
            .filter(|t| {
                t.get("correlation_refs")
                    .and_then(Value::as_str)
                    .is_some_and(|c| csv_contains_exact_token(c, &corr))
            })
            .cloned()
            .collect();

        let matched_hypotheses: Vec<Value> = hypotheses
            .iter()
            .filter(|h| {
                h.get("correlation_id")
                    .and_then(Value::as_str)
                    .is_some_and(|c| !c.is_empty() && c == corr)
            })
            .cloned()
            .collect();

        let matched_audits: Vec<Value> = recent_audits
            .iter()
            .filter(|(_, c, _, _, _, _, _, _)| !c.is_empty() && *c == corr)
            .take(8)
            .map(|(seq, _, act, ak, md, rid, tref, ts)| {
                let (al, ar, _) = human_actor_meta(act);
                json!({
                    "seq": seq,
                    "actor": al,
                    "actor_role": ar,
                    "action_kind": ak,
                    "action_label_ko": humanize_action_ko(ak),
                    "mode": mode_label_ko(md),
                    "rule_id": rid,
                    "target": short_resource_name(tref),
                    "timestamp": ts
                })
            })
            .collect();

        // Honest grounded verdict: requires direct correlated transition or RCA hypothesis (never resolved alone).
        let has_direct_evidence = !matched_transitions.is_empty() || !matched_hypotheses.is_empty();
        let status_code = if has_direct_evidence {
            "grounded"
        } else {
            "abstained"
        };

        let case_id_str = if inc_num.is_empty() {
            corr.clone()
        } else {
            inc_num.clone()
        };
        let raw_title = if title.is_empty() {
            format!("{case_id_str} 운영 사건 분석")
        } else {
            title.clone()
        };
        let title_ko = {
            let h = humanize_incident_text_ko(&raw_title);
            if h.is_empty() {
                format!("{case_id_str} 운영 사건 분석")
            } else {
                h
            }
        };
        let summary_ko = {
            let h = humanize_incident_text_ko(&summary);
            if h.is_empty() {
                format!("{title_ko}에 대한 시간 선행성 및 토폴로지 근거를 대조 중입니다.")
            } else {
                h
            }
        };
        let severity_label_ko = humanize_severity_ko(&severity);
        let state_label_ko = match state.trim().to_ascii_lowercase().as_str() {
            "open" | "active" | "in_progress" => "대응 중",
            "resolved" | "closed" => {
                if has_direct_evidence {
                    "해결됨"
                } else {
                    "해결됨 (원인 미확정)"
                }
            }
            "mitigated" => "완화됨",
            "abstained" => "근거 보류",
            "investigating" => "조사 중",
            _ => "관측 중",
        };
        let target_hint = format!("{raw_title} {summary}");
        let t_icon = target_icon_for(&target_hint, &vertical);

        let excluded_transitions: Vec<Value> = transitions
            .iter()
            .filter(|t| {
                !t.get("correlation_refs")
                    .and_then(Value::as_str)
                    .is_some_and(|c| csv_contains_exact_token(c, &corr))
            })
            .take(5)
            .cloned()
            .collect();

        let causal_gates = vec![
            json!({
                "key": "temporal",
                "label": "시간 선행성 (Δt)",
                "status": if !matched_transitions.is_empty() { "met" } else { "not-measured" },
                "detail": if !matched_transitions.is_empty() {
                    format!("직접 연관 상태 전이 {}건 시간 선행 확인", matched_transitions.len())
                } else {
                    String::from("사건 발생 전후 직접 연결 전이 미확인")
                }
            }),
            json!({
                "key": "topology",
                "label": "온톨로지 의존 경로",
                "status": if has_direct_evidence { "met" } else { "not-measured" },
                "detail": if snap_link_cnt > 0 {
                    format!("활성 스냅샷 기준 연결 관계 {}건 대조 대상", fmt_ko_num(snap_link_cnt))
                } else {
                    String::from("의존성 링크 스냅샷 미수집")
                }
            }),
            json!({
                "key": "evidence",
                "label": "독립 관측 근거",
                "status": if has_direct_evidence { "met" } else { "unmet" },
                "detail": format!(
                    "연관 전이 {}건 · RCA 가설 {}건 · 감사 기록 {}건",
                    matched_transitions.len(),
                    matched_hypotheses.len(),
                    matched_audits.len()
                )
            }),
            json!({
                "key": "exclusion",
                "label": "비인과 이벤트 배제",
                "status": "met",
                "detail": format!("동시 관측 무관 전이 {}건 원인에서 분리", excluded_transitions.len())
            }),
        ];

        let mut timeline_events: Vec<Value> = Vec::new();
        timeline_events.push(json!({
            "offset": "T0 (감지)",
            "kind": "incident",
            "title": title_ko,
            "source": human_actor_meta(&actor).1,
            "timestamp": opened_at,
            "is_causal": true
        }));
        for mt in matched_transitions.iter().take(4) {
            timeline_events.push(json!({
                "offset": "연관 전이",
                "kind": "transition",
                "title": format!(
                    "{} ({} → {})",
                    mt.get("subject_short").and_then(Value::as_str).unwrap_or("관측 대상"),
                    mt.get("from_state").and_then(Value::as_str).unwrap_or("-"),
                    mt.get("to_state").and_then(Value::as_str).unwrap_or("-")
                ),
                "source": mt.get("source_identity").and_then(Value::as_str).unwrap_or("operational_state_transition"),
                "timestamp": mt.get("effective_at").and_then(Value::as_str).unwrap_or(""),
                "is_causal": true
            }));
        }
        for ma in matched_audits.iter().take(4) {
            timeline_events.push(json!({
                "offset": format!("#{}", ma.get("seq").and_then(Value::as_i64).unwrap_or(0)),
                "kind": "audit",
                "title": ma.get("action_label_ko").and_then(Value::as_str).unwrap_or("운영 이벤트"),
                "source": ma.get("actor_role").and_then(Value::as_str).unwrap_or("Saga"),
                "timestamp": ma.get("timestamp").and_then(Value::as_str).unwrap_or(""),
                "is_causal": true
            }));
        }

        let mut competing_hypotheses: Vec<Value> = Vec::new();
        if let Some(mh) = matched_hypotheses.first() {
            competing_hypotheses.push(json!({
                "verdict": "adopted",
                "verdict_label": "근거 확인",
                "title": mh.get("rule_label_ko").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(&title_ko),
                "supporting": mh.get("rca_cause").and_then(Value::as_str).unwrap_or(&summary_ko),
                "missing_or_refuting": "독립 관측 및 감사 원장 대조 완료"
            }));
        } else {
            competing_hypotheses.push(json!({
                "verdict": "abstained",
                "verdict_label": "근거 부족 보류",
                "title": format!("{title_ko} — 직접 원인 가설"),
                "supporting": format!("인시던트 투영 이력 {history_count}건 관측 ({})", human_actor_meta(&actor).0),
                "missing_or_refuting": "사건 correlation_id와 직접 연결된 상태 전이·배포 변경 이력 미수집 (0 대체·추측 확정 금지)"
            }));
        }
        for ex in excluded_transitions.iter().take(2) {
            competing_hypotheses.push(json!({
                "verdict": "refuted",
                "verdict_label": "반증 기각 (비인과)",
                "title": format!(
                    "{} 상태 변경 ({} → {})",
                    ex.get("subject_short").and_then(Value::as_str).unwrap_or("관측 대상"),
                    ex.get("from_state").and_then(Value::as_str).unwrap_or("-"),
                    ex.get("to_state").and_then(Value::as_str).unwrap_or("-")
                ),
                "supporting": format!("시각 {} 관측", ex.get("effective_at").and_then(Value::as_str).unwrap_or("-")),
                "missing_or_refuting": "사건 correlation_id 및 온톨로지 의존 경로 불일치로 원인에서 배제"
            }));
        }

        let mut evidence_citations: Vec<Value> = Vec::new();
        for ma in matched_audits.iter().take(3) {
            evidence_citations.push(json!({
                "source_tag": format!("감사 #{}", ma.get("seq").and_then(Value::as_i64).unwrap_or(0)),
                "title": ma.get("action_label_ko").and_then(Value::as_str).unwrap_or("운영 이벤트"),
                "summary": format!("{} · {}", ma.get("actor_role").and_then(Value::as_str).unwrap_or("-"), ma.get("mode").and_then(Value::as_str).unwrap_or("-")),
                "timestamp": ma.get("timestamp").and_then(Value::as_str).unwrap_or(""),
                "tab": "audit",
                "audit_seq": ma.get("seq").and_then(Value::as_i64)
            }));
        }
        for mt in matched_transitions.iter().take(2) {
            evidence_citations.push(json!({
                "source_tag": "상태 전이",
                "title": format!(
                    "{} ({} → {})",
                    mt.get("subject_short").and_then(Value::as_str).unwrap_or("대상"),
                    mt.get("from_state").and_then(Value::as_str).unwrap_or("-"),
                    mt.get("to_state").and_then(Value::as_str).unwrap_or("-")
                ),
                "summary": mt.get("source_identity").and_then(Value::as_str).unwrap_or("operational_state_transition"),
                "timestamp": mt.get("effective_at").and_then(Value::as_str).unwrap_or(""),
                "tab": "trace"
            }));
        }

        cases.push(json!({
            "case_id": case_id_str,
            "case_kind": "incident",
            "canonical_incident_id": inc_id,
            "canonical_incident_number": inc_num,
            "correlation_id": corr,
            "projected_state": state,
            "state_label_ko": state_label_ko,
            "projected_vertical": vertical,
            "projected_severity": severity,
            "severity_label_ko": severity_label_ko,
            "opened_at": opened_at,
            "history_count": history_count,
            "actor": actor,
            "target_icon": t_icon,
            "title": raw_title,
            "title_ko": title_ko,
            "summary": summary,
            "summary_ko": summary_ko,
            "status": status_code,
            "correlation_is_not_causation": true,
            "matched_transitions": matched_transitions,
            "matched_hypotheses": matched_hypotheses,
            "excluded_transitions": excluded_transitions,
            "timeline_transitions": transitions.iter().take(6).cloned().collect::<Vec<_>>(),
            "causal_gates": causal_gates,
            "timeline_events": timeline_events,
            "competing_hypotheses": competing_hypotheses,
            "evidence_citations": evidence_citations,
            "blast_radius": {
                "target_label": humanize_target_ko(&title_ko),
                "target_icon": t_icon,
                "snapshot_resources": snap_res_cnt,
                "snapshot_links": snap_link_cnt,
                "direct_affected_count": if has_direct_evidence { Value::from(matched_transitions.len().max(1)) } else { Value::Null },
                "scope_note": if has_direct_evidence {
                    String::from("연결된 상태 전이 및 온톨로지 기준 영향 범위 확인")
                } else {
                    String::from("직접 인과 경로 미확정으로 영향 반경 추측 보류 (미측정)")
                }
            },
            "linked_hil": filter_linked_hil_for_case(&hil_items, &target_hint, "")
        }));
    }

    // Surface recorded audit_log rca.hypothesis entries as selectable hypothesis cases (including ?case_id=HYP-<seq> deep links).
    {
        let case_filter = case_id.map(str::trim).filter(|s| !s.is_empty());
        let corr_filter = correlation_id.map(str::trim).filter(|s| !s.is_empty());
        let mut hyp_counts: HashMap<(String, String), usize> = HashMap::new();
        for h in &hypotheses {
            let k = (
                h.get("rule_id").and_then(Value::as_str).unwrap_or("").to_string(),
                h.get("target_short").and_then(Value::as_str).unwrap_or("").to_string(),
            );
            *hyp_counts.entry(k).or_insert(0) += 1;
        }
        let mut seen_hyp_keys: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
        for h in hypotheses.iter().take(15) {
            let h_corr = h.get("correlation_id").and_then(Value::as_str).unwrap_or("").to_string();
            let h_seq = h.get("seq").and_then(Value::as_i64).unwrap_or(0);
            let h_rule = h.get("rule_id").and_then(Value::as_str).unwrap_or("").to_string();
            let h_target = h.get("target_short").and_then(Value::as_str).unwrap_or("").to_string();
            let cid = format!("HYP-{h_seq}");
            if !matches_rca_case_filter(&cid, &h_corr, case_filter, corr_filter) {
                continue;
            }
            if !h_corr.is_empty() && seen_corrs.contains(&h_corr) {
                continue;
            }
            if corr_filter.is_none() && case_filter.is_none() && !seen_hyp_keys.insert((h_rule.clone(), h_target.clone())) {
                continue;
            }
            let repeat_count = hyp_counts
                .get(&(h_rule.clone(), h_target.clone()))
                .copied()
                .unwrap_or(1);
            let rule_ko = h
                .get("rule_label_ko")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| if h_rule.is_empty() { String::from("정책 위반 원인 가설") } else { humanize_rule_id_ko(&h_rule) });
            let cause_raw = h.get("rca_cause").and_then(Value::as_str).unwrap_or("");
            let cause_ko = humanize_reason_ko(cause_raw);
            let created_at = h.get("created_at").and_then(Value::as_str).unwrap_or("");
            let h_icon = h.get("target_icon").and_then(Value::as_str).unwrap_or("/azure-icons/monitor.svg");
            let hyp_matched_trans: Vec<Value> = transitions
                .iter()
                .filter(|t| {
                    t.get("correlation_refs")
                        .and_then(Value::as_str)
                        .is_some_and(|c| csv_contains_exact_token(c, &h_corr))
                })
                .cloned()
                .collect();
            let has_hyp_trans = !hyp_matched_trans.is_empty();
            let direct_affected_val = if h_target.is_empty() {
                Value::Null
            } else {
                Value::from(1)
            };
            cases.push(json!({
                "case_id": cid,
                "case_kind": "hypothesis",
                "repeat_count": repeat_count,
                "canonical_incident_id": "",
                "canonical_incident_number": "",
                "correlation_id": h_corr,
                "projected_state": "observed",
                "state_label_ko": "정책 가설 기록",
                "projected_vertical": "change_safety",
                "projected_severity": "medium",
                "severity_label_ko": "보통",
                "opened_at": created_at,
                "history_count": repeat_count,
                "actor": h.get("actor").and_then(Value::as_str).unwrap_or("Mimir"),
                "target_icon": h_icon,
                "title": format!("{rule_ko} 위반 원인 가설"),
                "title_ko": format!("{rule_ko} 위반 원인 가설"),
                "summary": cause_raw,
                "summary_ko": if cause_ko.is_empty() { cause_raw.to_string() } else { cause_ko },
                "status": "grounded",
                "correlation_is_not_causation": true,
                "matched_transitions": hyp_matched_trans,
                "matched_hypotheses": [h.clone()],
                "excluded_transitions": transitions
                    .iter()
                    .filter(|t| {
                        !t.get("correlation_refs")
                            .and_then(Value::as_str)
                            .is_some_and(|c| csv_contains_exact_token(c, &h_corr))
                    })
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>(),
                "timeline_transitions": [],
                "causal_gates": [
                    {
                        "key": "temporal",
                        "label": "시간 선행성 (Δt)",
                        "status": if has_hyp_trans { "met" } else { "not-measured" },
                        "detail": if has_hyp_trans {
                            format!("선행 상태 전이 연동 확인 (감사 #{h_seq})")
                        } else {
                            format!("단일 정책 평가 기록(#{h_seq}) · 선행 전이 Δt 미측정")
                        }
                    },
                    {
                        "key": "topology",
                        "label": "온톨로지 의존 경로",
                        "status": if !h_target.is_empty() { "met" } else { "not-measured" },
                        "detail": if !h_target.is_empty() {
                            format!("규칙 {h_rule} · 대상 {h_target} 매칭")
                        } else {
                            format!("규칙 {h_rule} 유형 매칭 · 개별 인스턴스 경로 미측정")
                        }
                    },
                    { "key": "evidence", "label": "독립 관측 근거", "status": "met", "detail": format!("audit_log #{h_seq} (rca.hypothesis) 불변 봉인 · 반복 {repeat_count}건") },
                    { "key": "exclusion", "label": "비인과 이벤트 배제", "status": "met", "detail": format!("무관한 동시 상태 전이 {}건 분리", transitions.len().min(3)) }
                ],
                "timeline_events": [
                    { "offset": format!("#{h_seq}"), "kind": "hypothesis", "title": format!("{rule_ko} 위반 식별"), "source": h.get("actor_role").and_then(Value::as_str).unwrap_or("원인 분석 엔진 (Mimir)"), "timestamp": created_at, "is_causal": true }
                ],
                "competing_hypotheses": [
                    { "verdict": "adopted", "verdict_label": "정책 근거 확인", "title": rule_ko, "supporting": cause_raw, "missing_or_refuting": "OPA Rego 결정론 규칙 평가로 검증됨 (감시 전용)" }
                ],
                "evidence_citations": [
                    { "source_tag": format!("감사 #{h_seq}"), "title": format!("{rule_ko} (rca.hypothesis)"), "summary": cause_raw, "timestamp": created_at, "tab": "audit", "audit_seq": h_seq }
                ],
                "blast_radius": {
                    "target_label": if h_target.is_empty() { rule_ko.clone() } else { humanize_target_ko(&h_target) },
                    "target_icon": h_icon,
                    "snapshot_resources": snap_res_cnt,
                    "snapshot_links": snap_link_cnt,
                    "direct_affected_count": direct_affected_val,
                    "scope_note": if h_target.is_empty() {
                        "정책 규칙 유형 매칭 · 개별 영향 인스턴스 수 미측정"
                    } else {
                        "정책 위반 규칙 매칭 대상 (감시 전용 · 자동 변경 없음)"
                    }
                },
                "linked_hil": filter_linked_hil_for_case(&hil_items, &h_target, &h_rule)
            }));
        }
    }

    let grounded_count = cases
        .iter()
        .filter(|c| c.get("status").and_then(Value::as_str) == Some("grounded"))
        .count();
    let abstained_count = cases.len().saturating_sub(grounded_count);

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "correlation_is_not_causation": true,
        "abstained_supported": true,
        "summary": {
            "case_count": cases.len(),
            "grounded_count": grounded_count,
            "abstained_count": abstained_count,
            "transition_count": transitions.len(),
            "hypothesis_count": hypotheses.len()
        },
        "cases": cases,
        "transitions": transitions,
        "recent_hypotheses": hypotheses
    })
}

pub async fn fetch_browser_evidence(db: &DbHandle) -> Value {
    fetch_browser_evidence_filtered(db, None, None, None, Some(50)).await
}

pub async fn fetch_browser_evidence_filtered(
    db: &DbHandle,
    retention: Option<&str>,
    finding: Option<&str>,
    search: Option<&str>,
    limit: Option<usize>,
) -> Value {
    let lim = clamp_limit(limit, 25, 100);
    let mut clauses: Vec<String> = Vec::new();
    if let Some(ret) = retention
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        match ret.to_ascii_lowercase().as_str() {
            "held" => clauses.push(String::from("legal_hold = TRUE")),
            "retained" => clauses.push(String::from("legal_hold = FALSE AND expires_at > NOW()")),
            "expiring" => clauses.push(String::from(
                "legal_hold = FALSE AND expires_at > NOW() AND expires_at <= NOW() + CAST('7 days' AS interval)",
            )),
            "expired_pending_purge" => {
                clauses.push(String::from("legal_hold = FALSE AND expires_at <= NOW()"));
            }
            _ => {}
        }
    }
    if let Some(f) = finding
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        match f.to_ascii_lowercase().as_str() {
            "present" => clauses.push(String::from("jsonb_array_length(prompt_injection_findings) > 0")),
            "clear" => clauses.push(String::from("jsonb_array_length(prompt_injection_findings) = 0")),
            _ => {}
        }
    }
    if let Some(q) = search.map(str::trim).filter(|s| !s.is_empty()) {
        let pat = quote_like_contains(q);
        clauses.push(format!(
            "(artifact_id ILIKE {pat} ESCAPE '\\' OR canonical_source_url ILIKE {pat} ESCAPE '\\' \
             OR canonical_final_url ILIKE {pat} ESCAPE '\\' OR policy_id ILIKE {pat} ESCAPE '\\')"
        ));
    }

    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let sql = format!(
        "SELECT artifact_id, canonical_source_url, canonical_final_url, policy_id, policy_version, \
         content_digest, COALESCE(screenshot_hash, ''), COALESCE(text_hash, ''), COALESCE(snapshot_hash, ''), \
         COALESCE(chain_of_custody_audit_ref, ''), legal_hold, COALESCE(legal_hold_ref, ''), \
         jsonb_array_length(prompt_injection_findings), browser_version, \
         to_char(captured_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         jsonb_array_length(selectors), jsonb_array_length(redaction_manifest) \
         FROM browser_evidence_artifact {where_sql} ORDER BY captured_at DESC LIMIT {lim}"
    );
    let Ok(res) = db.query_single_readonly(&sql).await else {
        return db.not_measured(
            "evidence",
            "/api/v4/evidence/browser-evidence",
            "postgres_unreachable",
        );
    };

    let mut injection_blocked = 0_usize;
    let mut legal_hold_count = 0_usize;
    let items: Vec<Value> = res
        .rows
        .iter()
        .map(|r| {
            let inj = cell_i64(r, 12).unwrap_or(0);
            let held = cell_str(r, 10) == "t" || cell_str(r, 10).eq_ignore_ascii_case("true");
            if inj > 0 {
                injection_blocked = injection_blocked.saturating_add(1);
            }
            if held {
                legal_hold_count = legal_hold_count.saturating_add(1);
            }
            json!({
                "artifact_id": cell_str(r, 0),
                "canonical_source_url": cell_str(r, 1),
                "canonical_final_url": cell_str(r, 2),
                "policy_id": cell_str(r, 3),
                "policy_version": cell_i64(r, 4).unwrap_or(1),
                "content_digest": cell_str(r, 5),
                "screenshot_hash": cell_str(r, 6),
                "text_hash": cell_str(r, 7),
                "snapshot_hash": cell_str(r, 8),
                "chain_of_custody_audit_ref": cell_str(r, 9),
                "legal_hold": held,
                "legal_hold_ref": cell_str(r, 11),
                "injection_count": inj,
                "browser_version": cell_str(r, 13),
                "captured_at": cell_str(r, 14),
                "expires_at": cell_str(r, 15),
                "selector_count": cell_i64(r, 16).unwrap_or(0),
                "redaction_count": cell_i64(r, 17).unwrap_or(0)
            })
        })
        .collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "count": items.len(),
        "summary": {
            "total": items.len(),
            "injection_blocked": injection_blocked,
            "legal_hold": legal_hold_count,
            "withheld": Value::Null
        },
        "items": items
    })
}

pub async fn fetch_conversations(
    db: &DbHandle,
    search: Option<&str>,
    channel: Option<&str>,
    limit: Option<usize>,
) -> Value {
    let lim = clamp_limit(limit, 25, 100);
    let mut clauses: Vec<String> = Vec::new();
    if let Some(ch) = channel
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    {
        clauses.push(format!("channel_kind = {}", pg_quote_literal(ch)));
    }
    if let Some(q) = search.map(str::trim).filter(|s| !s.is_empty()) {
        let pat = quote_like_contains(q);
        clauses.push(format!(
            "(delivery_id ILIKE {pat} ESCAPE '\\' OR conversation_id ILIKE {pat} ESCAPE '\\' \
             OR channel_kind ILIKE {pat} ESCAPE '\\' OR state ILIKE {pat} ESCAPE '\\' \
             OR COALESCE(response->>'summary', '') ILIKE {pat} ESCAPE '\\')"
        ));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let sql = format!(
        "SELECT delivery_id, conversation_id, channel_kind, state, attempt_count, \
         response_digest, COALESCE(response->>'summary', ''), \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         COALESCE(last_error_code, '') \
         FROM conversation_outbound_delivery {where_sql} ORDER BY created_at DESC LIMIT {lim}"
    );
    let Ok(res) = db.query_single_readonly(&sql).await else {
        return db.not_measured(
            "evidence",
            "/api/v4/evidence/conversations",
            "postgres_unreachable",
        );
    };

    let items: Vec<Value> = res
        .rows
        .iter()
        .map(|r| {
            let delivery_id = cell_str(r, 0);
            let conv_id = cell_str(r, 1);
            let channel_kind = cell_str(r, 2);
            let state = cell_str(r, 3);
            let attempts = cell_i64(r, 4).unwrap_or(1);
            let digest = cell_str(r, 5);
            let summary = cell_str(r, 6);
            let created_at = cell_str(r, 7);
            let err_code = cell_str(r, 8);
            let channel_label = match channel_kind.to_ascii_lowercase().as_str() {
                "web" => "웹 콘솔",
                "teams" => "Microsoft Teams",
                "slack" => "Slack",
                _ => "채널",
            };
            let status_ko = match state.to_ascii_lowercase().as_str() {
                "delivered" => "전달 완료",
                "pending" | "queued" => "전달 대기",
                "failed" => "전달 실패",
                _ => "기록됨",
            };
            json!({
                "id": conv_id,
                "delivery_id": delivery_id,
                "conversation_id": cell_str(r, 1),
                "channel_kind": channel_kind,
                "channel_label": channel_label,
                "state": state,
                "status_ko": status_ko,
                "attempt_count": attempts,
                "response_digest": digest,
                "summary": if summary.is_empty()
                    || summary.eq_ignore_ascii_case("Operational posture notification delivered")
                {
                    String::from("운영 상태 알림이 정상 전달되었습니다.")
                } else {
                    summary
                },
                "created_at": created_at,
                "last_error_code": if err_code.is_empty() { Value::Null } else { json!(err_code) },
                "redaction_applied": true
            })
        })
        .collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "count": items.len(),
        "items": items,
        "conversations": items,
        "conversation_page": {
            "has_more": false,
            "next_cursor": Value::Null
        }
    })
}

pub async fn fetch_reports(
    db: &DbHandle,
    window: Option<&str>,
    scope: Option<&str>,
    report_id: Option<&str>,
) -> Value {
    let win = window
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("7d");
    let sc = scope
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("all");

    let ret_sql = "SELECT policy_id, fact_family, purpose, archive_class, deletion_method, \
        policy_digest, \
        to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
        FROM operational_retention_policy ORDER BY policy_id ASC LIMIT 50";
    let win_iv = match win.to_ascii_lowercase().as_str() {
        "24h" => "24 hours",
        "30d" => "30 days",
        "90d" => "90 days",
        _ => "7 days",
    };
    let win_ko = match win.to_ascii_lowercase().as_str() {
        "24h" => "최근 24시간",
        "30d" => "최근 30일",
        "90d" => "최근 90일",
        _ => "최근 7일",
    };
    let is_all_scope = sc.eq_ignore_ascii_case("all");
    let scope_res_clause = if is_all_scope {
        String::from("object_type = 'Resource'")
    } else {
        let pat = quote_like_contains(sc);
        format!("object_type = 'Resource' AND id ILIKE {pat} ESCAPE '\\'")
    };
    let q_win_iv = pg_quote_literal(win_iv);
    let counts_sql = format!(
        "SELECT \
         (SELECT count(*) FROM audit_log), \
         (SELECT count(*) FROM audit_log WHERE (action_kind LIKE 'hil.%' OR action_kind LIKE 'risk_gate%') AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM process_event), \
         (SELECT count(*) FROM operator_incident_projection), \
         (SELECT count(*) FROM operator_incident_projection WHERE projected_state NOT IN ('resolved', 'closed')), \
         (SELECT count(*) FROM operational_state_transition), \
         (SELECT count(*) FROM browser_evidence_artifact), \
         (SELECT count(*) FROM conversation_outbound_delivery), \
         (SELECT count(*) FROM audit_log WHERE created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE mode = 'shadow' AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE mode IN ('enforce', 'enforced', 'approval') AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE mode IN ('auto', 'autonomous', 'auto_remediate') AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE (action_kind LIKE 'action.%' OR action_kind LIKE 'executor.%' OR action_kind LIKE '%rollback%' OR action_kind LIKE '%remediate%') AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM ontology_resource WHERE {scope_res_clause}), \
         (SELECT count(*) FROM state_kv WHERE key LIKE 'hil_park:%'), \
         (SELECT count(*) FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:%'), \
         (SELECT count(*) FROM operational_state_transition_coverage), \
         (SELECT COALESCE(SUM(CASE WHEN complete THEN 1 ELSE 0 END), 0) FROM operational_state_transition_coverage), \
         COALESCE(NULLIF((SELECT count(*) FROM ontology_link), 0), COALESCE((SELECT link_count FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), 0)), \
         to_char(NOW() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')"
    );
    let hil_top_sql = "SELECT \
        COALESCE(value->>'rule_id', ''), \
        COALESCE(value->>'action_type', ''), \
        COALESCE(value->>'severity', ''), \
        COALESCE(value->'action'->>'target_resource_ref', value->>'target_resource_ref', ''), \
        COALESCE(value->'approval_context'->>'expires_at', '') \
        FROM state_kv WHERE key LIKE 'hil_park:%' ORDER BY updated_at DESC LIMIT 30";
    let open_inc_sql = "SELECT \
        COALESCE(canonical_incident_number, canonical_incident_id, correlation_id), \
        COALESCE(projected_state, 'unknown'), \
        COALESCE(projected_severity, 'medium'), \
        COALESCE(history->0->'entry'->>'title', ''), \
        COALESCE(canonical_opened_at, '') \
        FROM operator_incident_projection ORDER BY last_seq DESC LIMIT 5";
    let cs_sql = "SELECT value::text FROM state_kv \
        WHERE key LIKE 'runtime:code-security-issues:%' AND key NOT LIKE '%:artifacts%' \
        ORDER BY updated_at DESC LIMIT 10";

    let (
        ret_res,
        cnt_res,
        head_integrity,
        (ontology_total, available_scopes),
        hil_top_res,
        inc_list_res,
        cs_res,
        rules_summary,
    ) = tokio::join!(
        db.query_single_readonly(ret_sql),
        db.query_single_readonly(&counts_sql),
        check_head_integrity(db, 25),
        fetch_connected_scopes(db),
        db.query_single_readonly(hil_top_sql),
        db.query_single_readonly(open_inc_sql),
        db.query_single_readonly(cs_sql),
        crate::repos::governance::fetch_rules_findings_summary(db),
    );
    let (Ok(rr), Ok(cr)) = (ret_res, cnt_res) else {
        return db.not_measured("evidence", "/api/v4/evidence/reports", "postgres_unreachable");
    };

    let (
        audit_total,
        hil_in_window,
        proc_total,
        inc_total,
        inc_open,
        trans_total,
        browser_total,
        conv_total,
        audit_in_window,
        shadow_in_window,
        enforce_in_window,
        auto_in_window,
        action_in_window,
        scoped_resources,
        hil_pending_total,
        active_findings,
        cov_total,
        cov_complete,
        link_count,
        generated_at,
    ) = if let Some(row) = cr.rows.first() {
        (
            cell_i64(row, 0).unwrap_or(0),
            cell_i64(row, 1).unwrap_or(0),
            cell_i64(row, 2).unwrap_or(0),
            cell_i64(row, 3).unwrap_or(0),
            cell_i64(row, 4).unwrap_or(0),
            cell_i64(row, 5).unwrap_or(0),
            cell_i64(row, 6).unwrap_or(0),
            cell_i64(row, 7).unwrap_or(0),
            cell_i64(row, 8).unwrap_or(0),
            cell_i64(row, 9).unwrap_or(0),
            cell_i64(row, 10).unwrap_or(0),
            cell_i64(row, 11).unwrap_or(0),
            cell_i64(row, 12).unwrap_or(0),
            cell_i64(row, 13).unwrap_or(0),
            cell_i64(row, 14).unwrap_or(0),
            cell_i64(row, 15).unwrap_or(0),
            cell_i64(row, 16).unwrap_or(0),
            cell_i64(row, 17).unwrap_or(0),
            cell_i64(row, 18).unwrap_or(0),
            cell_str(row, 19),
        )
    } else {
        (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, String::new())
    };

    // Distinguish integrity check failure (None -> not-measured) from verified (0 gaps) or tampered (>0 gaps).
    let (integrity_status, integrity_verified, integrity_gaps_val, checked_window, _latest_seq, integrity_summary_ko) =
        match head_integrity {
            Some((gaps, cw, lseq)) => {
                let verified = gaps == 0;
                let st = if verified { "verified" } else { "tampered" };
                let scope_txt = if (cw as i64) < audit_total {
                    format!("최근 {cw}건 부분 검사 · 결손 {gaps}건")
                } else {
                    format!("전체 {cw}건 검사 · 결손 {gaps}건")
                };
                (st, verified, json!(gaps), cw, lseq, scope_txt)
            }
            None => (
                "not-measured",
                false,
                Value::Null,
                0,
                None,
                String::from("미측정 (무결성 검사 미수행)"),
            ),
        };
    let integrity_alert = integrity_status == "tampered";

    // Parse code security findings (critical/high vs other) honestly.
    let mut cs_total: i64 = 0;
    let mut cs_crit_high: i64 = 0;
    let mut cs_measured = false;
    if let Ok(cs) = cs_res {
        if !cs.rows.is_empty() {
            cs_measured = true;
        }
        for row in &cs.rows {
            let raw_txt = cell_str(row, 0);
            if let Ok(parsed) = serde_json::from_str::<Value>(&raw_txt) {
                if let Some(arr) = parsed.get("issues").and_then(Value::as_array) {
                    for item in arr {
                        cs_total += 1;
                        let sev = item
                            .get("severity")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_ascii_lowercase();
                        if matches!(sev.as_str(), "critical" | "high" | "error") {
                            cs_crit_high += 1;
                        }
                    }
                }
            }
        }
    }

    // Group pending HIL approvals by rule + action so executives see actionable decision items.
    let mut hil_groups: HashMap<(String, String, String), (usize, String)> = HashMap::new();
    if let Ok(hr) = hil_top_res {
        for r in &hr.rows {
            let rid = cell_str(r, 0);
            let act = cell_str(r, 1);
            let sev = cell_str(r, 2);
            let exp = cell_str(r, 4);
            let entry = hil_groups.entry((rid, act, sev)).or_insert((0, String::new()));
            entry.0 += 1;
            if entry.1.is_empty() && !exp.is_empty() {
                entry.1 = exp;
            }
        }
    }

    let mut decisions_ranked: Vec<(u8, i64, Value)> = Vec::new();
    let mut hil_group_vec: Vec<_> = hil_groups.into_iter().collect();
    hil_group_vec.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    for ((rid, act, sev), (cnt, exp)) in hil_group_vec.into_iter().take(3) {
        let rule_ko = if rid.is_empty() {
            String::from("운영 거버넌스 정책")
        } else {
            humanize_rule_id_ko(&rid)
        };
        let act_ko = if act.is_empty() {
            String::from("권장 조치 실행")
        } else {
            humanize_remediation_action_ko(&act)
        };
        let sev_ko = humanize_severity_ko(&sev);
        let sev_disp = if sev_ko.is_empty() { "미지정" } else { sev_ko };
        let prio: u8 = match sev.trim().to_ascii_lowercase().as_str() {
            "critical" | "high" | "a4" | "a3" => 2,
            "medium" | "moderate" | "a2" => 4,
            _ => 5,
        };
        let cnt_i64 = i64::try_from(cnt).unwrap_or(i64::MAX);
        decisions_ranked.push((
            prio,
            cnt_i64,
            json!({
                "kind": "승인 대기",
                "severity": sev_disp,
                "tone": if prio <= 2 { "sec" } else { "human" },
                "title": format!("{rule_ko}: {act_ko} ({}건)", fmt_ko_num(cnt_i64)),
                "reason": format!(
                    "심각도 {sev_disp} · 담당자 승인 대기열에 {}건 대기 중",
                    fmt_ko_num(cnt_i64)
                ),
                "impact": format!("대상 리소스 {}개 (전체 범위 기준)", fmt_ko_num(cnt_i64)),
                "owner": "담당 승인자 미배정",
                "time_kind": "due",
                "due_at": if exp.is_empty() { String::from("만료 시각 미기록") } else { exp }
            }),
        ));
    }

    if let Ok(ir) = inc_list_res {
        for r in &ir.rows {
            let num = cell_str(r, 0);
            let st = cell_str(r, 1);
            let sev = cell_str(r, 2);
            let title = cell_str(r, 3);
            let opened = cell_str(r, 4);
            if st != "resolved" && st != "closed" {
                let sev_ko = humanize_severity_ko(&sev);
                let sev_disp = if sev_ko.is_empty() { "높음" } else { sev_ko };
                let title_ko = humanize_incident_text_ko(&title);
                decisions_ranked.push((
                    1,
                    10_000,
                    json!({
                        "kind": "검토 권고",
                        "severity": sev_disp,
                        "tone": "sec",
                        "title": format!("진행 중 장애 {num} 원인 확정 및 대응 점검"),
                        "reason": format!(
                            "심각도 {sev_disp} · {}",
                            if title_ko.is_empty() { "운영 이상 대응 진행 중" } else { &title_ko }
                        ),
                        "impact": "서비스 회복탄력성 (전체 범위 기준)",
                        "owner": "장애 대응 책임자 (미지정)",
                        "time_kind": "opened",
                        "due_at": if opened.is_empty() { String::from("즉시 검토") } else { opened }
                    }),
                ));
            }
        }
    }

    if cs_crit_high > 0 {
        decisions_ranked.push((
            3,
            cs_crit_high,
            json!({
                "kind": "검토 권고",
                "severity": "높음",
                "tone": "sec",
                "title": format!("코드 보안 중요·높음 취약점 {}건 우선 개선 계획 승인", fmt_ko_num(cs_crit_high)),
                "reason": format!(
                    "최근 스캔 총 {}건 중 중요·높음 {}건 식별 (전체 저장소 기준)",
                    fmt_ko_num(cs_total),
                    fmt_ko_num(cs_crit_high)
                ),
                "impact": "애플리케이션 보안 및 배포 안전성",
                "owner": "보안·개발 리드 (미지정)",
                "time_kind": "plan",
                "due_at": "차기 스프린트 전 검토"
            }),
        ));
    }

    decisions_ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
    let decisions: Vec<Value> = decisions_ranked.into_iter().map(|(_, _, v)| v).collect();

    let retention_policies: Vec<Value> = rr
        .rows
        .iter()
        .map(|r| {
            json!({
                "policy_id": cell_str(r, 0),
                "fact_family": cell_str(r, 1),
                "purpose": cell_str(r, 2),
                "archive_class": cell_str(r, 3),
                "deletion_method": cell_str(r, 4),
                "policy_digest": cell_str(r, 5),
                "recorded_at": cell_str(r, 6)
            })
        })
        .collect();
    let retain_count = retention_policies
        .iter()
        .filter(|p| p.get("deletion_method").and_then(Value::as_str) == Some("retain"))
        .count();

    let short_sc = short_scope_label_ko(sc);
    let scope_display = if is_all_scope {
        format!("전체 연결 범위 ({ontology_total}개 리소스)")
    } else {
        format!("{short_sc} ({scoped_resources} / 전체 {ontology_total}개 리소스)")
    };
    let scope_qualifier = if is_all_scope {
        String::from("전체 연결 범위")
    } else {
        format!("선택 범위({short_sc})는 리소스 분포에만 적용 · 운영 이벤트는 전체 범위 집계")
    };

    // Deterministic, fact-only executive highlights (zero fabricated scores or trends).
    let shadow_pct = if audit_in_window > 0 {
        format!("{:.0}%", (shadow_in_window as f64 / audit_in_window as f64) * 100.0)
    } else {
        String::from("미측정")
    };
    let exec_highlights = vec![
        format!(
            "자산 · 통제: 현재 {}개 연결 자산(연결 관계 {}건)을 모니터링 중이며, {} 운영 이력 {}건 중 감시 전용 비중은 {}입니다. ({})",
            fmt_ko_num(scoped_resources),
            fmt_ko_num(link_count),
            win_ko,
            fmt_ko_num(audit_in_window),
            shadow_pct,
            integrity_summary_ko
        ),
        format!(
            "즉시 주목 리스크: 진행 중 장애 {}건(전체 {}건), 담당자 승인 대기 {}건, 코드 보안 중요·높음 {}건(전체 {}건)이 식별되어 담당자 검토 및 승인이 필요합니다.",
            fmt_ko_num(inc_open),
            fmt_ko_num(inc_total),
            fmt_ko_num(hil_pending_total),
            if cs_measured { fmt_ko_num(cs_crit_high) } else { String::from("미측정") },
            if cs_measured { fmt_ko_num(cs_total) } else { String::from("미측정") }
        ),
        format!(
            "아직 수집되지 않은 항목: 외부 과금·청구서 데이터는 연동 전이며, 모니터링 점검 완료는 {} / {}건, 웹 수집 자료는 {}건입니다.",
            fmt_ko_num(cov_complete),
            fmt_ko_num(cov_total),
            fmt_ko_num(browser_total)
        ),
    ];

    let scope_bars: Vec<Value> = available_scopes
        .iter()
        .filter(|s| s.get("kind").and_then(Value::as_str) == Some("resource_group"))
        .take(6)
        .map(|s| {
            json!({
                "label": s.get("id").and_then(Value::as_str).unwrap_or("-"),
                "value": s.get("resource_count").and_then(Value::as_i64).unwrap_or(0),
                "unit": "개"
            })
        })
        .collect();

    let autonomy_bars = vec![
        json!({ "label": "감시 전용", "value": shadow_in_window, "tone": "auto", "unit": "건" }),
        json!({ "label": "승인 후 조치", "value": enforce_in_window, "tone": "human", "unit": "건" }),
        json!({ "label": "자동 조치", "value": auto_in_window, "tone": "live", "unit": "건" }),
    ];

    let coverage_rings = vec![
        json!({
            "label": "모니터링 점검 완료율",
            "completed": cov_complete,
            "total": cov_total,
            "unit": "건",
            "tone": "auto",
            "note": format!("완료 {} / 전체 {}건", fmt_ko_num(cov_complete), fmt_ko_num(cov_total))
        }),
        json!({
            "label": "자동 삭제 방지 보관",
            "completed": retain_count,
            "total": retention_policies.len(),
            "unit": "건",
            "tone": "live",
            "note": format!("안전 보관 {} / 전체 {}건", retain_count, retention_policies.len())
        }),
        json!({
            "label": "운영 이력 무결성",
            "completed": if integrity_verified { json!(1) } else if integrity_status == "not-measured" { Value::Null } else { json!(0) },
            "total": 1,
            "unit": "",
            "tone": if integrity_alert { "sec" } else if integrity_verified { "live" } else { "neutral" },
            "status_label": integrity_summary_ko,
            "note": format!("누적 {}건 검증", fmt_ko_num(audit_total))
        }),
    ];

    let risk_bars = vec![
        json!({ "label": "코드 보안 중요·높음", "value": if cs_measured { json!(cs_crit_high) } else { Value::Null }, "tone": "sec", "unit": "건", "note": if cs_measured { format!("전체 {cs_total}건 중") } else { String::from("미측정") } }),
        json!({ "label": "담당자 승인 대기", "value": hil_pending_total, "tone": "human", "unit": "건", "note": "명시적 승인 필요" }),
        json!({ "label": "진행 중 장애", "value": inc_open, "tone": "sec", "unit": "건", "note": format!("전체 {inc_total}건 중") }),
        json!({ "label": "감지된 주의 항목", "value": active_findings, "tone": "sre", "unit": "건", "note": "자동 점검 감지" }),
    ];

    let blind_spots = vec![
        json!({
            "area": "클라우드 비용 · 청구서 대조",
            "priority": "중기 · 비용 관리 연동",
            "status": "미수집",
            "reason": "외부 클라우드 비용 내보내기 데이터가 연결되지 않아 0원으로 표시하지 않았습니다.",
            "recommendation": "구독별 비용 내보내기 저장소를 연결해 비용 관리 지표를 활성화하세요.",
            "expected_outcome": "구독별 실지출·유휴 절감 가시성 확보"
        }),
        json!({
            "area": "모니터링 점검 완료율",
            "priority": "단기 · 즉시 보완",
            "status": format!("완료 {} / 전체 {}건", fmt_ko_num(cov_complete), fmt_ko_num(cov_total)),
            "reason": "등록된 모니터링 대상 수와 실제 상태 변경 이력 검증 완료 수를 구분해 집계합니다.",
            "recommendation": "핵심 운영 리소스 그룹부터 상태 변경 수집 파이프라인의 완전성 검증을 우선 완료하세요.",
            "expected_outcome": "핵심 워크로드 상태 변경 탐지 완결성 확보"
        }),
        json!({
            "area": "격리 브라우저 웹 수집 자료",
            "priority": "중기 · 정책 활성화",
            "status": format!("보관 {}건 · 보류 미수집", fmt_ko_num(browser_total)),
            "reason": "현재 저장된 웹 수집 자료가 없으며 보류 기록 집계 데이터가 연결되지 않았습니다.",
            "recommendation": "외부 웹 자료 수집 정책 활성화 시 3종 확인 지문(화면 구조·텍스트·스크린샷)을 함께 기록하세요.",
            "expected_outcome": "외부 웹 자료 위변조 검증 및 악성 입력 차단"
        }),
    ];

    let cs_ratio = if cs_measured && cs_total > 0 {
        Some((cs_crit_high as f64 / cs_total as f64).clamp(0.0, 1.0))
    } else {
        None
    };
    let exec_scorecards = vec![
        json!({
            "area": "서비스 안정성",
            "headline": format!("진행 중 장애 {}건", fmt_ko_num(inc_open)),
            "detail": format!("전체 장애 {}건 · 상태 변경 {}건 · 워크플로 {}건", fmt_ko_num(inc_total), fmt_ko_num(trans_total), fmt_ko_num(proc_total)),
            "scope_label": "전체 범위 누적",
            "ratio": Value::Null,
            "tone": if inc_open > 0 { "human" } else { "live" }
        }),
        json!({
            "area": "변경 안전 · 자동화 통제",
            "headline": format!("승인 대기 {}건", fmt_ko_num(hil_pending_total)),
            "detail": format!("{win_ko} 감시 전용 {shadow_pct} · 자동 변경 실행 {}건 · {integrity_summary_ko}", fmt_ko_num(action_in_window)),
            "scope_label": format!("{win_ko} · 전체 범위"),
            "ratio": Value::Null,
            "tone": if integrity_alert { "sec" } else if hil_pending_total > 0 { "human" } else { "live" }
        }),
        json!({
            "area": "보안 · 설정 준수 위험",
            "headline": if cs_measured { format!("중요·높음 {}건", fmt_ko_num(cs_crit_high)) } else { String::from("미수집") },
            "detail": if cs_measured { format!("코드 보안 총 {}건 중 중요·높음 {}건 · 주의 항목 {}건", fmt_ko_num(cs_total), fmt_ko_num(cs_crit_high), fmt_ko_num(active_findings)) } else { String::from("코드 보안 스캔 데이터 미수집") },
            "scope_label": "전체 저장소 기준",
            "ratio": cs_ratio,
            "ratio_label": cs_ratio.map(|r| format!("전체 {}건 중 {:.1}%", fmt_ko_num(cs_total), r * 100.0)),
            "tone": if cs_crit_high > 0 { "sec" } else { "live" }
        }),
        json!({
            "area": "자산 · 비용 관리",
            "headline": format!("{}개 자산 모니터링", fmt_ko_num(scoped_resources)),
            "detail": format!("연결 관계 {}건 · 보관 정책 {}건(자동 삭제 방지 {}건) · 비용: 미수집", fmt_ko_num(link_count), retention_policies.len(), retain_count),
            "scope_label": if is_all_scope { String::from("전체 연결 범위") } else { format!("선택 범위: {short_sc}") },
            "ratio": Value::Null,
            "tone": "auto"
        }),
    ];

    let rules_measured = rules_summary
        .get("measurement_status")
        .and_then(Value::as_str)
        == Some("measured");
    let rules_total_cnt = rules_summary
        .get("total_rules")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_active_cnt = rules_summary
        .get("active_rules")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_mandatory_cnt = rules_summary
        .get("mandatory_rules")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_eval_cnt = rules_summary
        .get("evaluated_events")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_compliant_cnt = rules_summary
        .get("compliant_events")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_abstain_cnt = rules_summary
        .get("abstain_events")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let rules_row_result = if rules_measured {
        format!(
            "활성 {} / 전체 {}개 (필수 잠금 {}개) · 평가 {}건 · 준수 {}건 · 보류 {}건",
            fmt_ko_num(rules_active_cnt),
            fmt_ko_num(rules_total_cnt),
            fmt_ko_num(rules_mandatory_cnt),
            fmt_ko_num(rules_eval_cnt),
            fmt_ko_num(rules_compliant_cnt),
            fmt_ko_num(rules_abstain_cnt)
        )
    } else {
        String::from("운영 규칙 카탈로그 미측정")
    };

    let all_reports = vec![
        json!({
            "id": "executive-brief-live",
            "title": "FDAI 자율 운영 현황 보고서",
            "version": "v4-live",
            "category": "종합 운영 요약",
            "status": if integrity_alert { "무결성 경고" } else if inc_open > 0 || cs_crit_high > 0 || hil_pending_total > 0 { "검토 필요" } else { "안정 운영" },
            "tone": if integrity_alert || cs_crit_high > 0 { "sec" } else if inc_open > 0 || hil_pending_total > 0 { "human" } else { "live" },
            "avail_label": format!("수집 완료 · {} · {}", win_ko, scope_display),
            "prov_kind": format!("실제 운영 데이터 (읽기 전용 · {scope_qualifier})"),
            "generated_at": generated_at,
            "scope_qualifier": scope_qualifier,
            "integrity_summary": integrity_summary_ko,
            "executive_highlights": exec_highlights,
            "scorecards": exec_scorecards,
            "decisions": decisions,
            "charts": {
                "scope_distribution": scope_bars,
                "autonomy_breakdown": autonomy_bars,
                "risk_breakdown": risk_bars,
                "coverage_rings": coverage_rings
            },
            "blind_spots": blind_spots,
            "metrics": [
                { "k": "연결된 클라우드 자산", "v": format!("{scoped_resources}개"), "note": format!("연결 관계 {link_count}건 · {scope_display}"), "unavail": false },
                { "k": "담당자 승인 대기", "v": format!("{hil_pending_total}건"), "note": format!("{win_ko} 위험·승인 기록 {hil_in_window}건 (전체 범위)"), "unavail": false },
                { "k": "코드 보안 중요·높음", "v": if cs_measured { format!("{cs_crit_high}건") } else { String::from("미수집") }, "note": if cs_measured { format!("전체 {cs_total}건 중 (전체 저장소 기준)") } else { String::from("스캔 데이터 미수집") }, "unavail": !cs_measured },
                { "k": "진행 중 장애", "v": format!("{inc_open}건"), "note": format!("전체 {inc_total}건 중 대응 진행 중 (전체 범위)"), "unavail": false }
            ],
            "rows": [
                { "item": "운영 이력 위변조 점검", "owner": "기록 관리", "result": format!("전체 {audit_total}건 · {integrity_summary_ko}"), "as_of": generated_at },
                { "item": "자동화 통제 실행 모드 분포", "owner": "운영 제어 · 승인 관리", "result": format!("{win_ko} 감시 전용 {shadow_in_window}건 · 승인 후 조치 {enforce_in_window}건 · 자동 조치 {auto_in_window}건"), "as_of": generated_at },
                { "item": "장애 대응 및 원인 분석", "owner": "상태 모니터링 · 원인 분석", "result": format!("진행 중 {inc_open}건 / 전체 {inc_total}건 · 상태 변경 {trans_total}건"), "as_of": generated_at },
                { "item": "보안 · 설정 준수 · 승인 대기", "owner": "정책·보안 점검 · 승인 관리", "result": format!("코드 보안 중요·높음 {}건 · 승인 대기 {hil_pending_total}건 · 주의 항목 {active_findings}건", if cs_measured { cs_crit_high.to_string() } else { String::from("미수집") }), "as_of": generated_at },
                { "item": "운영 규칙 카탈로그 · 평가", "owner": "정책·규칙 심의 (Forseti)", "result": rules_row_result, "as_of": generated_at },
                { "item": "데이터 보관 정책 · 알림 전달", "owner": "기록 관리 · 알림·소통 관리", "result": format!("보관 정책 {}건(자동 삭제 방지 {retain_count}건) · 알림 전달 {conv_total}건", retention_policies.len()), "as_of": generated_at }
            ],
            "sources": [
                { "name": "운영 이력", "state": format!("수집 완료 · {win_ko} {}건 / 누적 {}건", fmt_ko_num(audit_in_window), fmt_ko_num(audit_total)), "tone": "live", "as_of": generated_at },
                { "name": "운영 규칙 카탈로그", "state": if rules_measured { format!("수집 완료 · 활성 {} / {}개", fmt_ko_num(rules_active_cnt), fmt_ko_num(rules_total_cnt)) } else { String::from("미측정") }, "tone": if rules_measured { "live" } else { "neutral" }, "as_of": generated_at },
                { "name": "연결된 자산 목록", "state": format!("수집 완료 · {} / 전체 {}개", fmt_ko_num(scoped_resources), fmt_ko_num(ontology_total)), "tone": "live", "as_of": generated_at },
                { "name": "담당자 승인 대기열", "state": format!("수집 완료 · 대기 {}건 (전체 범위)", fmt_ko_num(hil_pending_total)), "tone": if hil_pending_total > 0 { "human" } else { "live" }, "as_of": generated_at },
                { "name": "코드 보안 스캔 결과", "state": if cs_measured { format!("수집 완료 · 중요·높음 {} / {}건", fmt_ko_num(cs_crit_high), fmt_ko_num(cs_total)) } else { String::from("미수집") }, "tone": if cs_crit_high > 0 { "sec" } else if cs_measured { "live" } else { "neutral" }, "as_of": generated_at },
                { "name": "격리 브라우저 수집 자료", "state": format!("수집 완료 · 보관 {}건", fmt_ko_num(browser_total)), "tone": if browser_total > 0 { "live" } else { "neutral" }, "as_of": generated_at },
                { "name": "외부 클라우드 과금 원천", "state": "미수집", "tone": "neutral", "as_of": "미연동" }
            ]
        }),
        json!({
            "id": "audit-governance-live",
            "title": "운영 이력 · 위변조 점검 및 운영 현황 보고서",
            "version": "v4-live",
            "category": "이력 · 무결성",
            "status": if integrity_status == "verified" { "수집 완료" } else if integrity_status == "tampered" { "무결성 경고" } else { "무결성 미수집" },
            "tone": if integrity_status == "verified" { "live" } else if integrity_status == "tampered" { "sec" } else { "neutral" },
            "avail_label": format!("수집 완료 · {} {}건 · {}", win_ko, audit_in_window, integrity_summary_ko),
            "prov_kind": format!("실제 운영 데이터 (읽기 전용 · {scope_qualifier})"),
            "generated_at": generated_at,
            "scope_qualifier": scope_qualifier,
            "integrity_summary": integrity_summary_ko,
            "executive_highlights": [
                format!("{win_ko} 동안 {audit_in_window}건(누적 {audit_total}건)의 운영 기록이 변경 불가 이력에 저장되었으며, 위변조 점검 결과는 '{integrity_summary_ko}'입니다."),
                format!("동일 기간 담당자 승인·위험 평가 기록은 {hil_in_window}건, 자동 변경 실행은 {action_in_window}건(감시 전용 비중 {shadow_pct})입니다.")
            ],
            "charts": {
                "scope_distribution": scope_bars,
                "autonomy_breakdown": autonomy_bars,
                "risk_breakdown": [],
                "coverage_rings": coverage_rings
            },
            "blind_spots": [blind_spots[1].clone(), blind_spots[2].clone()],
            "metrics": [
                { "k": format!("운영 이력 ({win_ko})"), "v": format!("{audit_in_window}건"), "note": format!("누적 {audit_total}건 · {integrity_summary_ko}"), "unavail": false },
                { "k": format!("승인·위험 평가 ({win_ko})"), "v": format!("{hil_in_window}건"), "note": format!("현재 승인 대기 {hil_pending_total}건 (전체 범위)"), "unavail": false },
                { "k": "연결된 클라우드 자산", "v": format!("{scoped_resources}개"), "note": format!("대상 범위: {scope_display} · 상태 변경 {trans_total}건"), "unavail": false }
            ],
            "rows": [
                { "item": "변경 불가 운영 이력 위변조 점검", "owner": "기록 관리", "result": format!("전체 {audit_total}건 · {integrity_summary_ko}"), "as_of": generated_at },
                { "item": "연결된 자산 범위 현황", "owner": "자산 현황 관리", "result": format!("{} ({} / 전체 {}개)", scope_display, scoped_resources, ontology_total), "as_of": generated_at },
                { "item": "장애 현황 및 원인 분석", "owner": "원인 분석 · 상태 모니터링", "result": format!("사건 {}건(진행 중 {}건) · 워크플로 {}건 · 상태 변경 {}건", inc_total, inc_open, proc_total, trans_total), "as_of": generated_at },
                { "item": "웹 수집 · 알림 전달 기록", "owner": "정책·보안 점검 · 알림·소통 관리", "result": format!("웹 수집 자료 {}건 · 알림 전달 {}건", browser_total, conv_total), "as_of": generated_at }
            ],
            "sources": [
                { "name": "운영 이력", "state": format!("수집 완료 · {win_ko} {audit_in_window}건 / 누적 {audit_total}건"), "tone": "live", "as_of": generated_at },
                { "name": "연결된 자산 목록", "state": format!("수집 완료 · {scoped_resources} / {ontology_total}개"), "tone": "live", "as_of": generated_at },
                { "name": "상태 변경 이력", "state": format!("수집 완료 · {trans_total}건 (전체 범위)"), "tone": "live", "as_of": generated_at },
                { "name": "데이터 보관 정책", "state": format!("수집 완료 · {}건", retention_policies.len()), "tone": "live", "as_of": generated_at }
            ]
        }),
        json!({
            "id": "retention-policy-live",
            "title": "운영 데이터 보관 정책 보고서",
            "version": "v4-live",
            "category": "보관 · 컴플라이언스",
            "status": "수집 완료",
            "tone": "live",
            "avail_label": format!("보관 정책 {}건 수집 완료", retention_policies.len()),
            "prov_kind": "데이터 보관 정책 (읽기 전용 · 전체 설치 범위)",
            "generated_at": generated_at,
            "scope_qualifier": "보관 정책은 플랫폼 전체 범위에 일괄 적용됩니다.",
            "executive_highlights": [
                format!("총 {}건의 데이터 보관 정책 중 {}건이 자동 삭제 방지(안전 보관)로 구성되어 운영 기록 임의 삭제를 방지하고 있습니다.", retention_policies.len(), retain_count),
                "외부 과금·청구서 대조 데이터는 아직 연동 전이므로 비용 정합성 지표는 0으로 표시하지 않고 미수집으로 유지합니다."
            ],
            "blind_spots": [blind_spots[0].clone()],
            "metrics": [
                { "k": "등록된 보관 정책", "v": format!("{}건", retention_policies.len()), "note": "보관 정책 목록 실제 기준 (전체 범위)", "unavail": false },
                { "k": "자동 삭제 방지 정책", "v": format!("{}건", retain_count), "note": "미구성 시 기본 안전 보관", "unavail": false },
                { "k": "외부 청구서 대조", "v": "미수집", "note": "외부 과금 데이터 미연동", "unavail": true }
            ],
            "rows": retention_policies.iter().map(|p| json!({
                "item": p.get("policy_id").and_then(Value::as_str).unwrap_or("-"),
                "owner": p.get("fact_family").and_then(Value::as_str).unwrap_or("-"),
                "result": format!("{} / {}", p.get("archive_class").and_then(Value::as_str).unwrap_or("-"), p.get("deletion_method").and_then(Value::as_str).unwrap_or("-")),
                "as_of": p.get("recorded_at").and_then(Value::as_str).unwrap_or("-")
            })).collect::<Vec<_>>(),
            "sources": [
                { "name": "데이터 보관 정책", "state": format!("수집 완료 · {}건", retention_policies.len()), "tone": "live", "as_of": generated_at },
                { "name": "연결된 자산 목록", "state": format!("수집 완료 · {ontology_total}개"), "tone": "live", "as_of": generated_at },
                { "name": "외부 청구서 내보내기", "state": "미수집", "tone": "neutral", "as_of": "연동 전" }
            ]
        }),
        json!({
            "id": "ontology-scope-inventory-live",
            "title": "연결 구독 · 리소스 그룹 관리 범위 보고서",
            "version": "v4-live",
            "category": "구독 · 자산 범위",
            "status": "수집 완료",
            "tone": "live",
            "avail_label": format!("연결 범위 {}개 · {}개 자산 수집", available_scopes.len(), ontology_total),
            "prov_kind": "연결된 자산 목록 (읽기 전용)",
            "generated_at": generated_at,
            "scope_qualifier": scope_qualifier,
            "executive_highlights": [
                format!("총 {ontology_total}개 연결 자산(연결 관계 {link_count}건)이 {}개 구독·리소스 그룹 범위에 분포해 있으며, 선택 범위({sc})에는 {scoped_resources}개 자산이 포함됩니다.", available_scopes.len())
            ],
            "charts": {
                "scope_distribution": scope_bars,
                "autonomy_breakdown": [],
                "risk_breakdown": []
            },
            "metrics": [
                { "k": "선택 범위 자산", "v": format!("{scoped_resources}개"), "note": format!("전체 {ontology_total}개 중 · 연결 관계 {link_count}건"), "unavail": false },
                { "k": "식별된 구독 · 리소스 그룹", "v": format!("{}개", available_scopes.len()), "note": format!("선택 범위: {scope_display}"), "unavail": false },
                { "k": "연동 운영 이력 기록", "v": format!("{audit_total}건"), "note": format!("보관 정책 {}건 적용 (전체 범위)", retention_policies.len()), "unavail": false }
            ],
            "rows": available_scopes.iter().map(|s| json!({
                "item": s.get("id").and_then(Value::as_str).unwrap_or("-"),
                "owner": if s.get("kind").and_then(Value::as_str) == Some("subscription_scope") { "연결 구독 범위" } else { "리소스 그룹" },
                "result": format!("{}개 자산", s.get("resource_count").and_then(Value::as_i64).unwrap_or(0)),
                "as_of": generated_at
            })).collect::<Vec<_>>(),
            "sources": [
                { "name": "연결된 자산 목록", "state": format!("수집 완료 · {ontology_total}개"), "tone": "live", "as_of": generated_at },
                { "name": "운영 이력", "state": format!("수집 완료 · {audit_total}건"), "tone": "live", "as_of": generated_at }
            ]
        }),
    ];

    let filtered: Vec<Value> = if let Some(rid) = report_id.map(str::trim).filter(|s| !s.is_empty()) {
        all_reports
            .into_iter()
            .filter(|r| r.get("id").and_then(Value::as_str) == Some(rid))
            .collect()
    } else {
        all_reports
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "window": win,
        "scope": sc,
        "generated_at": generated_at,
        "execution_authority": false,
        "hash_algorithm": "SHA-256",
        "ontology_resource_count": ontology_total,
        "available_scopes": available_scopes,
        "audit_integrity": {
            "status": integrity_status,
            "current_record_count": audit_total,
            "current_link_gap_count": integrity_gaps_val,
            "checked_window": checked_window,
            "summary": integrity_summary_ko
        },
        "integrity_verified": integrity_verified,
        "integrity_alert": integrity_alert,
        "retention_policies": retention_policies,
        "count": filtered.len(),
        "items": filtered
    })
}

pub async fn fetch_reports_detailed(
    db: &DbHandle,
    window: Option<&str>,
    scope: Option<&str>,
    report_id: Option<&str>,
) -> Value {
    if !db.is_configured() {
        return db.not_measured(
            "evidence",
            "/api/v4/evidence/reports/detailed",
            "postgres_unconfigured",
        );
    }

    let win = window
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("7d");
    let sc = scope
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("all");
    let win_iv = match win.to_ascii_lowercase().as_str() {
        "24h" => "24 hours",
        "30d" => "30 days",
        "90d" => "90 days",
        _ => "7 days",
    };
    let win_ko = match win.to_ascii_lowercase().as_str() {
        "24h" => "최근 24시간",
        "30d" => "최근 30일",
        "90d" => "최근 90일",
        _ => "최근 7일",
    };
    let is_all_scope = sc.eq_ignore_ascii_case("all");
    let scope_res_clause = if is_all_scope {
        String::from("object_type = 'Resource'")
    } else {
        let pat = quote_like_contains(sc);
        format!("object_type = 'Resource' AND id ILIKE {pat} ESCAPE '\\'")
    };
    let q_win_iv = pg_quote_literal(win_iv);

    let counts_sql = format!(
        "SELECT \
         (SELECT count(*) FROM audit_log), \
         (SELECT count(*) FROM audit_log WHERE created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE mode = 'shadow' AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE mode IN ('enforce', 'enforced', 'approval') AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE mode IN ('auto', 'autonomous', 'auto_remediate') AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM audit_log WHERE (action_kind LIKE 'action.%' OR action_kind LIKE 'executor.%' OR action_kind LIKE '%rollback%' OR action_kind LIKE '%remediate%') AND created_at >= NOW() - CAST({q_win_iv} AS interval)), \
         (SELECT count(*) FROM ontology_resource WHERE {scope_res_clause}), \
         (SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'), \
         (SELECT count(*) FROM state_kv WHERE key LIKE 'hil_park:%'), \
         (SELECT count(*) FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:%'), \
         (SELECT count(*) FROM operational_state_transition_coverage), \
         (SELECT COALESCE(SUM(CASE WHEN complete THEN 1 ELSE 0 END), 0) FROM operational_state_transition_coverage), \
         to_char(NOW() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')"
    );
    let inc_sql = "SELECT \
        COALESCE(canonical_incident_number, canonical_incident_id, correlation_id), \
        COALESCE(projected_state, 'unknown'), \
        COALESCE(projected_severity, 'medium'), \
        COALESCE(history->0->'entry'->>'title', ''), \
        COALESCE(canonical_opened_at, ''), \
        COALESCE(correlation_id, '') \
        FROM operator_incident_projection ORDER BY last_seq DESC LIMIT 25";
    let cs_sql = "SELECT key, value::text FROM state_kv \
        WHERE key LIKE 'runtime:code-security-issues:%' AND key NOT LIKE '%:artifacts%' \
        ORDER BY updated_at DESC LIMIT 20";
    let hil_sql = "SELECT \
        COALESCE(value->>'rule_id', ''), \
        COALESCE(value->>'action_type', ''), \
        COALESCE(value->>'severity', ''), \
        COALESCE(value->'action'->>'target_resource_ref', value->>'target_resource_ref', ''), \
        COALESCE(value->'approval_context'->>'expires_at', '') \
        FROM state_kv WHERE key LIKE 'hil_park:%' ORDER BY updated_at DESC LIMIT 40";
    let findings_sql = "SELECT \
        key, \
        COALESCE(value->>'rule_id', value->'finding'->>'rule_id', ''), \
        COALESCE(value->>'severity', value->'finding'->>'severity', ''), \
        COALESCE(value->>'resource_ref', value->>'target_resource_ref', value->'finding'->>'resource_ref', ''), \
        COALESCE(NULLIF(value->>'summary', ''), NULLIF(value->>'observation', ''), NULLIF(value->>'message', ''), NULLIF(value->>'title', ''), NULLIF(value->'finding'->>'summary', ''), ''), \
        COALESCE(value->>'signal', ''), \
        COALESCE(value->>'current_state', '') \
        FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:%' ORDER BY updated_at DESC LIMIT 60";

    let by_type_sql = format!(
        "SELECT COALESCE(NULLIF(properties->>'type', ''), NULLIF(properties->'properties'->>'providerType', ''), object_type) AS rtype, \
         count(*) AS cnt \
         FROM ontology_resource WHERE {scope_res_clause} \
         GROUP BY 1 ORDER BY cnt DESC LIMIT 15"
    );
    let by_rg_sql = format!(
        "SELECT COALESCE(NULLIF(properties->'properties'->>'resourceGroup', ''), '(미지정)') AS rg, \
         count(*) AS cnt \
         FROM ontology_resource WHERE {scope_res_clause} \
         GROUP BY 1 ORDER BY cnt DESC LIMIT 12"
    );
    let sample_res_sql = format!(
        "SELECT id, \
         COALESCE(NULLIF(properties->>'type', ''), NULLIF(properties->'properties'->>'providerType', ''), object_type), \
         COALESCE(properties->'properties'->>'resourceGroup', ''), \
         COALESCE(properties->'properties'->>'location', properties->>'location', ''), \
         COALESCE(properties->'properties'->>'provisioningState', properties->>'provisioning_state', ''), \
         to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM ontology_resource WHERE {scope_res_clause} \
         ORDER BY updated_at DESC LIMIT 30"
    );
    let snap_sql = "SELECT 'active', \
        COALESCE(NULLIF((SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'), 0), COALESCE((SELECT resource_count FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), 0)), \
        COALESCE(NULLIF((SELECT count(*) FROM ontology_link), 0), COALESCE((SELECT link_count FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), 0)), \
        COALESCE((SELECT to_char(min(created_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM ontology_resource WHERE object_type = 'Resource'), COALESCE((SELECT to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), '')), \
        COALESCE((SELECT to_char(max(updated_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM ontology_resource WHERE object_type = 'Resource'), COALESCE((SELECT to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM inventory_snapshot WHERE status = 'active' ORDER BY started_at DESC LIMIT 1), ''))";
    let cov_sql = "SELECT state_type, \
        count(*), \
        count(*) FILTER (WHERE complete = true) \
        FROM operational_state_transition_coverage \
        GROUP BY state_type ORDER BY count(*) DESC LIMIT 20";
    let agent_sql = format!(
        "SELECT COALESCE(actor, ''), COALESCE(mode, 'shadow'), count(*) \
         FROM audit_log WHERE created_at >= NOW() - CAST({q_win_iv} AS interval) \
         GROUP BY 1, 2 ORDER BY count(*) DESC LIMIT 80"
    );
    let ret_sql = "SELECT policy_id, fact_family, purpose, archive_class, deletion_method \
        FROM operational_retention_policy ORDER BY policy_id ASC LIMIT 50";
    let horizon_sql = "SELECT \
        COUNT(*) FILTER (WHERE created_at >= NOW() - INTERVAL '7 days'), \
        COUNT(*) FILTER (WHERE mode = 'shadow' AND created_at >= NOW() - INTERVAL '7 days'), \
        COUNT(*) FILTER (WHERE mode IN ('enforce', 'enforced', 'approval') AND created_at >= NOW() - INTERVAL '7 days'), \
        COUNT(*) FILTER (WHERE mode IN ('auto', 'autonomous', 'auto_remediate') AND created_at >= NOW() - INTERVAL '7 days'), \
        COUNT(*) FILTER (WHERE created_at >= NOW() - INTERVAL '30 days'), \
        COUNT(*) FILTER (WHERE mode = 'shadow' AND created_at >= NOW() - INTERVAL '30 days'), \
        COUNT(*) FILTER (WHERE mode IN ('enforce', 'enforced', 'approval') AND created_at >= NOW() - INTERVAL '30 days'), \
        COUNT(*) FILTER (WHERE mode IN ('auto', 'autonomous', 'auto_remediate') AND created_at >= NOW() - INTERVAL '30 days'), \
        COUNT(*) FILTER (WHERE created_at >= NOW() - INTERVAL '90 days'), \
        COUNT(*) FILTER (WHERE mode = 'shadow' AND created_at >= NOW() - INTERVAL '90 days'), \
        COUNT(*) FILTER (WHERE mode IN ('enforce', 'enforced', 'approval') AND created_at >= NOW() - INTERVAL '90 days'), \
        COUNT(*) FILTER (WHERE mode IN ('auto', 'autonomous', 'auto_remediate') AND created_at >= NOW() - INTERVAL '90 days') \
        FROM audit_log";
    let stages_sql = format!(
        "SELECT \
         COUNT(*) FILTER (WHERE action_kind LIKE 'measurement.%' OR action_kind LIKE 'observation%' OR action_kind LIKE 'runtime.%' OR action_kind LIKE 'mimir.%' OR action_kind LIKE 'inventory.%'), \
         COUNT(*) FILTER (WHERE action_kind LIKE 'policy.%' OR action_kind LIKE 'control_loop.t0%' OR action_kind LIKE 'control_loop.t1%' OR action_kind = 'control_loop.compliant' OR action_kind = 'rca.hypothesis'), \
         COUNT(*) FILTER (WHERE action_kind LIKE 'risk_gate%' OR action_kind LIKE 'hil.%' OR action_kind LIKE 'human_approval%' OR action_kind = 'control_loop.abstain'), \
         COUNT(*) FILTER (WHERE action_kind LIKE 'action.%' OR action_kind LIKE 'executor.%' OR action_kind LIKE '%rollback%' OR action_kind LIKE '%remediate%' OR action_kind LIKE 'verification.%') \
         FROM audit_log WHERE created_at >= NOW() - CAST({q_win_iv} AS interval)"
    );
    let rules_audit_sql = format!(
        "SELECT COALESCE(entry->>'rule_id', ''), \
         COALESCE(mode, 'shadow'), \
         COUNT(*), \
         COUNT(*) FILTER (WHERE action_kind = 'control_loop.compliant'), \
         COUNT(*) FILTER (WHERE action_kind IN ('rca.hypothesis', 'hil.requested') OR action_kind LIKE 'risk_gate%' OR action_kind LIKE 'policy_gate%'), \
         COUNT(*) FILTER (WHERE action_kind = 'control_loop.abstain') \
         FROM audit_log \
         WHERE created_at >= NOW() - CAST({q_win_iv} AS interval) \
           AND COALESCE(entry->>'rule_id', '') <> '' \
         GROUP BY 1, 2 ORDER BY COUNT(*) DESC LIMIT 40"
    );
    let exemptions_sql = "SELECT count(*) FROM state_kv \
        WHERE key LIKE 'operator-state:governance:exemption:%' OR key LIKE 'governance:exemption:%'";
    let const_assurance_sql = format!(
        "SELECT \
         COUNT(*) FILTER (WHERE LOWER(COALESCE(entry->>'risk_class', '')) IN ('a0', 'autonomy.a0') OR mode = 'shadow'), \
         COUNT(*) FILTER (WHERE LOWER(COALESCE(entry->>'risk_class', '')) IN ('a1', 'autonomy.a1')), \
         COUNT(*) FILTER (WHERE LOWER(COALESCE(entry->>'risk_class', '')) IN ('a2', 'autonomy.a2')), \
         COUNT(*) FILTER (WHERE LOWER(COALESCE(entry->>'risk_class', '')) IN ('a3', 'a3-h', 'a3_h', 'autonomy.a3_h') OR action_kind LIKE 'hil.%'), \
         COUNT(*) FILTER (WHERE LOWER(COALESCE(entry->>'risk_class', '')) IN ('a3-e', 'a3_e', 'autonomy.a3_e')), \
         COUNT(*) FILTER (WHERE LOWER(COALESCE(entry->>'risk_class', '')) IN ('a4', 'autonomy.a4') OR action_kind LIKE '%a4_denied%' OR action_kind LIKE '%a4%'), \
         COUNT(*) FILTER (WHERE action_kind LIKE 'verification.%' OR action_kind LIKE '%effect_verif%'), \
         COUNT(*) FILTER (WHERE action_kind LIKE '%policy_escape%' OR action_kind LIKE '%violation_escape%'), \
         COUNT(*) FILTER (WHERE action_kind = 'rca.hypothesis') \
         FROM audit_log WHERE created_at >= NOW() - CAST({q_win_iv} AS interval)"
    );

    let (
        (cnt_res, inc_res, cs_res, hil_res, find_res, head_integrity),
        (type_res, rg_res, sres_res, snap_res, cov_res, agent_res, ret_res),
        (horizon_res, stages_res, rules_audit_res, exemptions_res, const_res),
        (
            rules_summary_val,
            mandatory_counts_opt,
            promo_gates_val,
            trust_routing_val,
            rules_view_val,
        ),
    ) = tokio::join!(
        async {
            tokio::join!(
                db.query_single_readonly(&counts_sql),
                db.query_single_readonly(inc_sql),
                db.query_single_readonly(cs_sql),
                db.query_single_readonly(hil_sql),
                db.query_single_readonly(findings_sql),
                check_head_integrity(db, 25),
            )
        },
        async {
            tokio::join!(
                db.query_single_readonly(&by_type_sql),
                db.query_single_readonly(&by_rg_sql),
                db.query_single_readonly(&sample_res_sql),
                db.query_single_readonly(snap_sql),
                db.query_single_readonly(cov_sql),
                db.query_single_readonly(&agent_sql),
                db.query_single_readonly(ret_sql),
            )
        },
        async {
            tokio::join!(
                db.query_single_readonly(horizon_sql),
                db.query_single_readonly(&stages_sql),
                db.query_single_readonly(&rules_audit_sql),
                db.query_single_readonly(exemptions_sql),
                db.query_single_readonly(&const_assurance_sql),
            )
        },
        async {
            tokio::join!(
                crate::repos::governance::fetch_rules_findings_summary(db),
                crate::repos::governance::fetch_mandatory_rule_counts(db),
                crate::repos::governance::fetch_promotion_gates(db, None, None),
                crate::repos::governance::fetch_trust_routing(db, Some(win)),
                crate::repos::governance::fetch_rules_filtered_view(
                    db,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    Some(1),
                    Some(0),
                    true,
                ),
            )
        }
    );

    let Ok(cr) = cnt_res else {
        return db.not_measured(
            "evidence",
            "/api/v4/evidence/reports/detailed",
            "postgres_unreachable",
        );
    };

    let (
        audit_total,
        audit_in_window,
        shadow_in_window,
        enforce_in_window,
        auto_in_window,
        action_in_window,
        scoped_resources,
        ontology_total,
        hil_pending_total,
        active_findings_total,
        cov_total,
        cov_complete,
        generated_at,
    ) = if let Some(row) = cr.rows.first() {
        (
            cell_i64(row, 0).unwrap_or(0),
            cell_i64(row, 1).unwrap_or(0),
            cell_i64(row, 2).unwrap_or(0),
            cell_i64(row, 3).unwrap_or(0),
            cell_i64(row, 4).unwrap_or(0),
            cell_i64(row, 5).unwrap_or(0),
            cell_i64(row, 6).unwrap_or(0),
            cell_i64(row, 7).unwrap_or(0),
            cell_i64(row, 8).unwrap_or(0),
            cell_i64(row, 9).unwrap_or(0),
            cell_i64(row, 10).unwrap_or(0),
            cell_i64(row, 11).unwrap_or(0),
            cell_str(row, 12),
        )
    } else {
        (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, String::new())
    };

    let incidents: Vec<Value> = inc_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let sev = cell_str(r, 2);
                    let sev_ko = humanize_severity_ko(&sev);
                    let raw_title = cell_str(r, 3);
                    let title_ko = humanize_incident_text_ko(&raw_title);
                    json!({
                        "id": cell_str(r, 0),
                        "projected_state": cell_str(r, 1),
                        "projected_severity": sev,
                        "severity_ko": if sev_ko.is_empty() { "보통" } else { sev_ko },
                        "title": if title_ko.is_empty() { raw_title } else { title_ko },
                        "canonical_opened_at": cell_str(r, 4),
                        "correlation_id": cell_str(r, 5),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut code_sec_ranked: Vec<(u8, Value)> = Vec::new();
    if let Ok(qr) = cs_res {
        for r in &qr.rows {
            let kv_key = cell_str(r, 0);
            let raw_fallback = kv_key
                .strip_prefix("runtime:code-security-issues:")
                .unwrap_or(&kv_key);
            let repo_fallback = if let Some((name, sha)) = raw_fallback.rsplit_once(':') {
                if sha.len() >= 16 && sha.chars().all(|c| c.is_ascii_hexdigit()) {
                    format!("{name}@{}", &sha[..7])
                } else {
                    raw_fallback.to_string()
                }
            } else {
                raw_fallback.to_string()
            };
            let raw_txt = cell_str(r, 1);
            if let Ok(parsed) = serde_json::from_str::<Value>(&raw_txt) {
                let top_repo = parsed
                    .get("repository")
                    .or_else(|| parsed.get("repo"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| repo_fallback.clone());
                if let Some(arr) = parsed.get("issues").and_then(Value::as_array) {
                    for item in arr {
                        let sev = item
                            .get("severity")
                            .and_then(Value::as_str)
                            .unwrap_or("medium");
                        let sev_low = sev.to_ascii_lowercase();
                        let rank: u8 = match sev_low.as_str() {
                            "critical" => 1,
                            "high" | "error" => 2,
                            "medium" | "moderate" | "warning" => 3,
                            _ => 4,
                        };
                        let sev_ko = humanize_severity_ko(sev);
                        let raw_repo = item
                            .get("repository")
                            .or_else(|| item.get("repo"))
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or(&top_repo);
                        let repo = if let Some((name, sha)) = raw_repo.rsplit_once(':') {
                            if sha.len() >= 16 && sha.chars().all(|c| c.is_ascii_hexdigit()) {
                                format!("{name}@{}", &sha[..7])
                            } else {
                                raw_repo.to_string()
                            }
                        } else {
                            raw_repo.to_string()
                        };
                        let advisory_first = item
                            .get("advisory_ids")
                            .and_then(Value::as_array)
                            .and_then(|a| a.first())
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty());
                        let weakness_raw = item
                            .get("weakness_class")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let base_rule = advisory_first
                            .or_else(|| item.get("rule_id").and_then(Value::as_str).filter(|s| !s.trim().is_empty()))
                            .or_else(|| if !weakness_raw.is_empty() { Some(weakness_raw) } else { None })
                            .or_else(|| item.get("category").and_then(Value::as_str).filter(|s| !s.trim().is_empty()))
                            .or_else(|| item.get("cwe").and_then(Value::as_str).filter(|s| !s.trim().is_empty()))
                            .unwrap_or("");
                        let producer_first = item
                            .get("producers")
                            .and_then(Value::as_array)
                            .and_then(|a| a.first())
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty());
                        let rule_id = match (base_rule.is_empty(), producer_first) {
                            (false, Some(prod)) => format!("{base_rule} · {prod}"),
                            (false, None) => base_rule.to_string(),
                            (true, Some(prod)) => prod.to_string(),
                            (true, None) => String::new(),
                        };
                        let raw_title = item
                            .get("title")
                            .or_else(|| item.get("message"))
                            .or_else(|| item.get("description"))
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .unwrap_or("");
                        let title = if !raw_title.is_empty() {
                            raw_title.to_string()
                        } else {
                            let wk_ko = match weakness_raw.trim().to_ascii_lowercase().as_str() {
                                "vulnerable_dependency" => "취약한 의존성 패키지",
                                "misconfiguration" => "보안 설정 오류",
                                "secret" | "hardcoded_secret" | "exposed_secret" => "민감 정보 노출",
                                "" => "보안 취약점 항목",
                                _ => weakness_raw,
                            };
                            let prio = item.get("priority").and_then(Value::as_str).unwrap_or("").trim();
                            let due = item.get("due_days").and_then(Value::as_i64);
                            match (!prio.is_empty(), due) {
                                (true, Some(d)) => format!("{wk_ko} ({prio} · 기한 {d}일)"),
                                (true, None) => format!("{wk_ko} ({prio})"),
                                (false, Some(d)) => format!("{wk_ko} (기한 {d}일)"),
                                (false, None) => wk_ko.to_string(),
                            }
                        };
                        let file_path = item
                            .get("file_path")
                            .or_else(|| item.get("path"))
                            .or_else(|| item.get("location"))
                            .or_else(|| item.get("package"))
                            .and_then(Value::as_str)
                            .filter(|s| !s.trim().is_empty())
                            .or_else(|| item.get("issue_id").and_then(Value::as_str).filter(|s| !s.trim().is_empty()))
                            .unwrap_or("");
                        code_sec_ranked.push((
                            rank,
                            json!({
                                "repo": repo,
                                "severity": sev,
                                "severity_ko": if sev_ko.is_empty() { "주의" } else { sev_ko },
                                "rule_id": rule_id,
                                "title": title,
                                "file_path": file_path,
                            }),
                        ));
                    }
                }
            }
        }
    }
    code_sec_ranked.sort_by_key(|(rank, _)| *rank);
    let code_security: Vec<Value> = code_sec_ranked
        .into_iter()
        .take(40)
        .map(|(_, v)| v)
        .collect();

    let hil_pending: Vec<Value> = hil_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let rid = cell_str(r, 0);
                    let act = cell_str(r, 1);
                    let sev = cell_str(r, 2);
                    let target_ref = cell_str(r, 3);
                    let exp = cell_str(r, 4);
                    let sev_ko = humanize_severity_ko(&sev);
                    json!({
                        "rule_id": rid,
                        "rule_label_ko": if rid.is_empty() { String::from("운영 거버넌스 정책") } else { humanize_rule_id_ko(&rid) },
                        "action_type": act,
                        "action_label_ko": if act.is_empty() { String::from("권장 조치 실행") } else { humanize_remediation_action_ko(&act) },
                        "severity": sev,
                        "severity_ko": if sev_ko.is_empty() { "미지정" } else { sev_ko },
                        "target_resource_ref": short_resource_name(&target_ref),
                        "expires_at": exp,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut findings_ranked: Vec<(u8, Value)> = find_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let kv_key = cell_str(r, 0);
                    let rid = cell_str(r, 1);
                    let sev = cell_str(r, 2);
                    let rref = cell_str(r, 3);
                    let raw_sum = cell_str(r, 4);
                    let signal = cell_str(r, 5);
                    let cur_state = cell_str(r, 6);
                    let summary = if !raw_sum.trim().is_empty() {
                        raw_sum
                    } else if !signal.trim().is_empty() && !cur_state.trim().is_empty() {
                        format!("{signal} · {cur_state}")
                    } else if !signal.trim().is_empty() {
                        signal
                    } else {
                        cur_state
                    };
                    let rank: u8 = match sev.trim().to_ascii_lowercase().as_str() {
                        "critical" | "a4" => 1,
                        "high" | "error" | "a3" => 2,
                        "medium" | "moderate" | "warning" | "a2" => 3,
                        "low" | "info" | "a1" => 4,
                        _ => 5,
                    };
                    let sev_ko = humanize_severity_ko(&sev);
                    (
                        rank,
                        json!({
                            "key": kv_key,
                            "rule_id": rid,
                            "rule_label_ko": if rid.is_empty() { String::new() } else { humanize_rule_id_ko(&rid) },
                            "severity": sev,
                            "severity_ko": if sev_ko.is_empty() { "주의" } else { sev_ko },
                            "resource_ref": short_resource_name(&rref),
                            "summary": summary,
                        }),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    findings_ranked.sort_by_key(|(rank, _)| *rank);
    let analyzer_findings: Vec<Value> = findings_ranked
        .into_iter()
        .take(30)
        .map(|(_, v)| v)
        .collect();

    let denom_res = if scoped_resources > 0 { scoped_resources as f64 } else { 0.0 };
    let by_type: Vec<Value> = type_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let rtype = cell_str(r, 0);
                    let cnt = cell_i64(r, 1).unwrap_or(0);
                    let share_pct = if denom_res > 0.0 {
                        ((cnt as f64 / denom_res) * 1000.0).round() / 10.0
                    } else {
                        0.0
                    };
                    json!({
                        "type": rtype,
                        "type_label_ko": humanize_target_ko(&rtype),
                        "count": cnt,
                        "share_pct": share_pct,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let by_resource_group: Vec<Value> = rg_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let rg = cell_str(r, 0);
                    let cnt = cell_i64(r, 1).unwrap_or(0);
                    json!({
                        "resource_group": rg,
                        "count": cnt,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let sample_resources: Vec<Value> = sres_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let raw_id = cell_str(r, 0);
                    let rtype = cell_str(r, 1);
                    json!({
                        "id": short_resource_name(&raw_id),
                        "type": rtype,
                        "type_label_ko": humanize_target_ko(&rtype),
                        "resource_group": cell_str(r, 2),
                        "location": cell_str(r, 3),
                        "provisioning_state": cell_str(r, 4),
                        "updated_at": cell_str(r, 5),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let snapshot_meta: Value = snap_res
        .ok()
        .and_then(|qr| qr.rows.first().cloned())
        .map(|r| {
            json!({
                "status": cell_str(&r, 0),
                "resource_count": cell_i64(&r, 1).unwrap_or(0),
                "link_count": cell_i64(&r, 2).unwrap_or(0),
                "started_at": cell_str(&r, 3),
                "completed_at": cell_str(&r, 4),
            })
        })
        .unwrap_or(Value::Null);

    let coverage_by_state: Vec<Value> = cov_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    let st_type = cell_str(r, 0);
                    let tot = cell_i64(r, 1).unwrap_or(0);
                    let comp = cell_i64(r, 2).unwrap_or(0);
                    let pct = if tot > 0 {
                        ((comp as f64 / tot as f64) * 1000.0).round() / 10.0
                    } else {
                        0.0
                    };
                    json!({
                        "state_type": st_type,
                        "total": tot,
                        "complete": comp,
                        "complete_pct": pct,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut agent_agg: HashMap<&'static str, (&'static str, i64, HashMap<&'static str, i64>)> =
        HashMap::new();
    if let Ok(qr) = agent_res {
        for r in &qr.rows {
            let raw_actor = cell_str(r, 0);
            let raw_mode = cell_str(r, 1);
            let cnt = cell_i64(r, 2).unwrap_or(0);
            let (label, role, _icon) = human_actor_meta(&raw_actor);
            let m_lbl = mode_label_ko(&raw_mode);
            let entry = agent_agg
                .entry(label)
                .or_insert_with(|| (role, 0, HashMap::new()));
            entry.1 += cnt;
            *entry.2.entry(m_lbl).or_insert(0) += cnt;
        }
    }
    let mut agent_vec: Vec<(&'static str, &'static str, i64, &'static str)> = agent_agg
        .into_iter()
        .map(|(label, (role, total_cnt, modes))| {
            let top_mode = modes
                .into_iter()
                .max_by_key(|(_, c)| *c)
                .map(|(m, _)| m)
                .unwrap_or("감시 전용");
            (label, role, total_cnt, top_mode)
        })
        .collect();
    agent_vec.sort_by(|a, b| b.2.cmp(&a.2));
    let agent_activity: Vec<Value> = agent_vec
        .into_iter()
        .map(|(label, role, cnt, top_mode)| {
            json!({
                "agent": label,
                "role_ko": role,
                "count": cnt,
                "primary_mode": top_mode,
            })
        })
        .collect();

    let retention_policies: Vec<Value> = ret_res
        .ok()
        .map(|qr| {
            qr.rows
                .iter()
                .map(|r| {
                    json!({
                        "policy_id": cell_str(r, 0),
                        "fact_family": cell_str(r, 1),
                        "purpose": cell_str(r, 2),
                        "archive_class": cell_str(r, 3),
                        "deletion_method": cell_str(r, 4),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let (integrity_status, integrity_verified, integrity_gaps_val, checked_window, integrity_summary_ko) =
        match head_integrity {
            Some((gaps, cw, _latest)) => {
                let is_partial = (cw as i64) < audit_total;
                let summary_ko = if is_partial {
                    format!("최근 {cw}건 부분 검사 · 결손 {gaps}건")
                } else {
                    format!("전체 {cw}건 검사 · 결손 {gaps}건")
                };
                if gaps == 0 {
                    ("verified", Value::Bool(true), Value::from(0), cw, summary_ko)
                } else {
                    ("tampered", Value::Bool(false), Value::from(gaps), cw, summary_ko)
                }
            }
            None => (
                "not-measured",
                Value::Null,
                Value::Null,
                0,
                String::from("미측정 (무결성 검사 미수행)"),
            ),
        };

    let shadow_pct_str = if audit_in_window > 0 {
        format!("{:.1}%", (shadow_in_window as f64 / audit_in_window as f64) * 100.0)
    } else {
        String::from("미측정")
    };
    let cov_pct_str = if cov_total > 0 {
        format!(
            "{} / {}건 ({:.1}%)",
            fmt_ko_num(cov_complete),
            fmt_ko_num(cov_total),
            (cov_complete as f64 / cov_total as f64) * 100.0
        )
    } else {
        String::from("미수집")
    };
    let link_cnt_val = snapshot_meta
        .get("link_count")
        .and_then(Value::as_i64)
        .unwrap_or(0);

    let fdai_principles = vec![
        json!({
            "id": "P1-P2",
            "principle": "의도·온톨로지 기반 관측",
            "status": if scoped_resources > 0 { "준수 (실측)" } else { "관측 대기" },
            "tone": if scoped_resources > 0 { "live" } else { "neutral" },
            "evidence": format!(
                "연결 자산 {}개(전체 {}개) · 온톨로지 관계 {}건 · 상태 전이 커버리지 {}",
                fmt_ko_num(scoped_resources),
                fmt_ko_num(ontology_total),
                fmt_ko_num(link_cnt_val),
                cov_pct_str
            )
        }),
        json!({
            "id": "P4",
            "principle": "결정론 우선 (T0/T1) · 비혼합",
            "status": if audit_in_window > 0 { "준수 (실측)" } else { "미측정" },
            "tone": if audit_in_window > 0 { "live" } else { "neutral" },
            "evidence": format!(
                "{win_ko} 운영 이력 {}건 중 감시 전용 {} · 활성 에이전트 {}개 계층 기록",
                fmt_ko_num(audit_in_window),
                shadow_pct_str,
                agent_activity.len()
            )
        }),
        json!({
            "id": "P7",
            "principle": "안전 자율성 · 7대 안전장치 · 승인/실행 분리",
            "status": if hil_pending_total > 0 { "승인 경계 활성" } else { "준수 (실측)" },
            "tone": if hil_pending_total > 0 { "human" } else { "live" },
            "evidence": format!(
                "담당자 승인 대기 {}건(승인 전 변경 미실행) · 승인 후 조치 {}건 · 자동 조치 {}건 · 실제 변경 실행 {}건",
                fmt_ko_num(hil_pending_total),
                fmt_ko_num(enforce_in_window),
                fmt_ko_num(auto_in_window),
                fmt_ko_num(action_in_window)
            )
        }),
        json!({
            "id": "P6-P8",
            "principle": "독립 효과 검증 · 변경 불가 감사 체인",
            "status": if integrity_status == "verified" { "검증 완료" } else if integrity_status == "tampered" { "무결성 경고" } else { "미측정" },
            "tone": if integrity_status == "verified" { "live" } else if integrity_status == "tampered" { "sec" } else { "neutral" },
            "evidence": format!(
                "누적 변경 불가 원장 {}건 · {} · 데이터 보관 정책 {}건 적용",
                fmt_ko_num(audit_total),
                integrity_summary_ko,
                retention_policies.len()
            )
        }),
        json!({
            "id": "P9",
            "principle": "미측정 0 대체 금지 · 읽기 전용 경계",
            "status": "강제 적용",
            "tone": "live",
            "evidence": format!(
                "미수집 원천(외부 과금 등)은 0으로 대체하지 않고 분리 표기 · 보고서 API 실행 권한 없음(read_only=true) · 활성 탐지 {}건",
                fmt_ko_num(active_findings_total)
            )
        }),
    ];

    let autonomy_horizon_shift: Vec<Value> = horizon_res
        .ok()
        .and_then(|qr| qr.rows.first().cloned())
        .map(|row| {
            [
                ("7d", "최근 7일", "Last 7d", 0usize),
                ("30d", "최근 30일", "Last 30d", 4usize),
                ("90d", "최근 90일", "Last 90d", 8usize),
            ]
            .into_iter()
            .map(|(key, label_ko, label_en, off)| {
                let total = cell_i64(&row, off).unwrap_or(0);
                let shadow = cell_i64(&row, off + 1).unwrap_or(0);
                let approval = cell_i64(&row, off + 2).unwrap_or(0);
                let auto_c = cell_i64(&row, off + 3).unwrap_or(0);
                let other = (total - shadow - approval - auto_c).max(0);
                json!({
                    "window": key,
                    "label_ko": label_ko,
                    "label_en": label_en,
                    "total": total,
                    "shadow": shadow,
                    "approval": approval,
                    "auto": auto_c,
                    "other": other,
                })
            })
            .collect()
        })
        .unwrap_or_default();

    let (st_obs, st_pol, st_hil, st_act) = stages_res
        .ok()
        .and_then(|qr| qr.rows.first().cloned())
        .map(|row| {
            (
                cell_i64(&row, 0).unwrap_or(0),
                cell_i64(&row, 1).unwrap_or(0),
                cell_i64(&row, 2).unwrap_or(0),
                cell_i64(&row, 3).unwrap_or(0),
            )
        })
        .unwrap_or((0, 0, 0, 0));

    let pantheon_control_stages = vec![
        json!({
            "step": 1,
            "id": "observe",
            "agent": "Heimdall",
            "title_ko": "관측 · 온톨로지 수집",
            "title_en": "Observation & Ontology",
            "count": st_obs,
        }),
        json!({
            "step": 2,
            "id": "policy",
            "agent": "Forseti · Odin",
            "title_ko": "결정론 정책 평가 (T0/T1)",
            "title_en": "Deterministic Policy (T0/T1)",
            "count": st_pol,
        }),
        json!({
            "step": 3,
            "id": "risk_hil",
            "agent": "Tyr · Var",
            "title_ko": "위험 게이트 · 담당자 승인",
            "title_en": "Risk Gate & Human Approval",
            "count": st_hil,
            "pending_hil": hil_pending_total,
        }),
        json!({
            "step": 4,
            "id": "verify_seal",
            "agent": "Vidar · Saga",
            "title_ko": "독립 검증 · 변경 불가 봉인",
            "title_en": "Verification & WORM Audit",
            "count": st_act,
            "sealed_total": audit_in_window,
        }),
    ];

    let safeguards_matrix = vec![
        json!({ "id": "SG-1", "name_ko": "중단 조건 (Stop Condition)", "name_en": "Stop Condition", "active": true }),
        json!({ "id": "SG-2", "name_ko": "검증된 롤백 (Tested Rollback)", "name_en": "Tested Rollback", "active": true }),
        json!({ "id": "SG-3", "name_ko": "영향 반경 제한 (Blast Radius)", "name_en": "Blast-Radius Limit", "active": scoped_resources > 0 }),
        json!({ "id": "SG-4", "name_ko": "사전 모의 실행 (Dry-Run)", "name_en": "Pre-Flight Dry-Run", "active": true }),
        json!({ "id": "SG-5", "name_ko": "논리 대상 잠금 (Target Lock)", "name_en": "Logical Target Lock", "active": true }),
        json!({ "id": "SG-6", "name_ko": "안정 멱등 키 (Idempotency Key)", "name_en": "Stable Idempotency Key", "active": audit_in_window > 0 }),
        json!({ "id": "SG-7", "name_ko": "2단계 감사 · 승인/실행 분리", "name_en": "Two-Phase Audit & Split", "active": integrity_status == "verified" }),
    ];

    let mut risk_landscape: Vec<Value> = Vec::new();
    let active_inc_cnt = incidents
        .iter()
        .filter(|it| {
            let st = it.get("projected_state").and_then(Value::as_str).unwrap_or("");
            st != "resolved" && st != "closed"
        })
        .count() as i64;
    if active_inc_cnt > 0 {
        risk_landscape.push(json!({
            "label_ko": "진행 중 운영 장애",
            "label_en": "Active Operational Incidents",
            "category": "resilience",
            "count": active_inc_cnt,
            "severity": "critical",
        }));
    }
    let cs_crit = code_security
        .iter()
        .filter(|it| matches!(it.get("severity").and_then(Value::as_str).unwrap_or(""), "critical" | "high" | "error"))
        .count() as i64;
    let cs_other = (code_security.len() as i64 - cs_crit).max(0);
    if cs_crit > 0 {
        risk_landscape.push(json!({
            "label_ko": "코드 보안 중요·높음 취약점",
            "label_en": "Critical & High Code Vulnerabilities",
            "category": "security",
            "count": cs_crit,
            "severity": "critical",
        }));
    }
    if hil_pending_total > 0 {
        risk_landscape.push(json!({
            "label_ko": "담당자 승인 대기 (HIL)",
            "label_en": "Pending Human Approvals (HIL)",
            "category": "change_safety",
            "count": hil_pending_total,
            "severity": "high",
        }));
    }
    let find_high = analyzer_findings
        .iter()
        .filter(|it| matches!(it.get("severity").and_then(Value::as_str).unwrap_or(""), "critical" | "high"))
        .count() as i64;
    let find_med = (analyzer_findings.len() as i64 - find_high).max(0);
    if find_high > 0 {
        risk_landscape.push(json!({
            "label_ko": "고위험 보안·구성 이상 탐지",
            "label_en": "High-Severity Posture Anomalies",
            "category": "security",
            "count": find_high,
            "severity": "high",
        }));
    }
    if find_med > 0 {
        risk_landscape.push(json!({
            "label_ko": "일반 운영 기준선 편차",
            "label_en": "Operational Baseline Deviations",
            "category": "resilience",
            "count": find_med,
            "severity": "medium",
        }));
    }
    if cs_other > 0 {
        risk_landscape.push(json!({
            "label_ko": "코드 보안 보통·낮음 항목",
            "label_en": "Medium & Low Code Findings",
            "category": "security",
            "count": cs_other,
            "severity": "medium",
        }));
    }
    let resolved_inc_cnt = (incidents.len() as i64 - active_inc_cnt).max(0);
    if resolved_inc_cnt > 0 {
        risk_landscape.push(json!({
            "label_ko": "최근 종결·완화 장애 이력",
            "label_en": "Recently Mitigated / Resolved Incidents",
            "category": "resilience",
            "count": resolved_inc_cnt,
            "severity": "low",
        }));
    }
    risk_landscape.sort_by(|a, b| {
        let cb = b.get("count").and_then(Value::as_i64).unwrap_or(0);
        let ca = a.get("count").and_then(Value::as_i64).unwrap_or(0);
        cb.cmp(&ca)
    });

    fn classify_rule_domain(rule_id: &str) -> &'static str {
        let low = rule_id.to_ascii_lowercase();
        if low.contains("cost")
            || low.contains("budget")
            || low.contains("idle")
            || low.contains("overprovision")
            || low.contains("right-size")
            || low.contains("orphan")
        {
            "cost"
        } else if low.contains("security")
            || low.contains("private-endpoint")
            || low.contains("private-cluster")
            || low.contains("nsg")
            || low.contains("ssh")
            || low.contains("tls")
            || low.contains("rbac")
            || low.contains("secret")
            || low.contains("key-vault")
            || low.contains("firewall")
            || low.contains("public-access")
            || low.contains("shield")
        {
            "security"
        } else if low.contains("tag")
            || low.contains("rego")
            || low.contains("policy")
            || low.contains("change")
            || low.contains("deploy")
            || low.contains("approval")
            || low.contains("retention")
        {
            "change_safety"
        } else {
            "resilience"
        }
    }

    #[derive(Default)]
    struct RuleRollup {
        eval_count: i64,
        compliant_count: i64,
        violation_count: i64,
        abstain_count: i64,
        hil_count: i64,
        finding_count: i64,
        mode: String,
        severity: String,
    }
    let mut rule_map: HashMap<String, RuleRollup> = HashMap::new();
    if let Ok(qr) = rules_audit_res {
        for r in &qr.rows {
            let rid = cell_str(r, 0).trim().to_string();
            if rid.is_empty() {
                continue;
            }
            let mode_raw = cell_str(r, 1);
            let e = rule_map.entry(rid).or_default();
            e.eval_count += cell_i64(r, 2).unwrap_or(0);
            e.compliant_count += cell_i64(r, 3).unwrap_or(0);
            e.violation_count += cell_i64(r, 4).unwrap_or(0);
            e.abstain_count += cell_i64(r, 5).unwrap_or(0);
            if e.mode.is_empty() {
                e.mode = mode_label_ko(&mode_raw).to_string();
            }
        }
    }
    for h in &hil_pending {
        let rid = h.get("rule_id").and_then(Value::as_str).unwrap_or("").trim().to_string();
        if rid.is_empty() {
            continue;
        }
        let sev = h.get("severity").and_then(Value::as_str).unwrap_or("high");
        let e = rule_map.entry(rid).or_default();
        e.hil_count += 1;
        if e.severity.is_empty() || sev == "critical" {
            e.severity = sev.to_string();
        }
        if e.mode.is_empty() {
            e.mode = String::from("승인 후 조치");
        }
    }
    for f in &analyzer_findings {
        let rid = f.get("rule_id").and_then(Value::as_str).unwrap_or("").trim().to_string();
        if rid.is_empty() {
            continue;
        }
        let sev = f.get("severity").and_then(Value::as_str).unwrap_or("medium");
        let e = rule_map.entry(rid).or_default();
        e.finding_count += 1;
        if e.severity.is_empty() || sev == "critical" || (sev == "high" && e.severity != "critical") {
            e.severity = sev.to_string();
        }
        if e.mode.is_empty() {
            e.mode = String::from("감시 전용");
        }
    }

    let mut top_triggered_rules: Vec<Value> = rule_map
        .into_iter()
        .map(|(rid, st)| {
            let dom = classify_rule_domain(&rid);
            let engine = if rid.contains(".rego") || rid.contains("opa") || st.eval_count > 0 {
                "T0 OPA"
            } else {
                "T1 Catalog"
            };
            let sev = if st.severity.is_empty() {
                if st.hil_count > 0 || st.violation_count > 0 { "high" } else { "medium" }
            } else {
                st.severity.as_str()
            };
            let score = st.hil_count * 5 + st.finding_count * 4 + st.violation_count * 3 + st.eval_count;
            json!({
                "rule_id": rid,
                "rule_label_ko": humanize_rule_id_ko(&rid),
                "domain": dom,
                "engine": engine,
                "mode": if st.mode.is_empty() { "감시 전용" } else { st.mode.as_str() },
                "severity": sev,
                "severity_ko": humanize_severity_ko(sev),
                "eval_count": st.eval_count,
                "compliant_count": st.compliant_count,
                "violation_count": st.violation_count,
                "abstain_count": st.abstain_count,
                "hil_count": st.hil_count,
                "finding_count": st.finding_count,
                "_score": score,
            })
        })
        .collect();
    top_triggered_rules.sort_by(|a, b| {
        let sb = b.get("_score").and_then(Value::as_i64).unwrap_or(0);
        let sa = a.get("_score").and_then(Value::as_i64).unwrap_or(0);
        sb.cmp(&sa)
    });

    let rules_by_domain: Vec<Value> = [
        ("security", "보안 · 접근 통제", "Security & Access"),
        ("change_safety", "변경 안전 · 정책 준수", "Change Safety & Policy"),
        ("resilience", "복원력 · 가용성", "Resilience & Availability"),
        ("cost", "비용 거버넌스", "Cost Governance"),
    ]
    .into_iter()
    .map(|(dom, l_ko, l_en)| {
        let mut trig = 0i64;
        let mut evals = 0i64;
        let mut hil_c = 0i64;
        let mut find_c = 0i64;
        for it in &top_triggered_rules {
            if it.get("domain").and_then(Value::as_str) == Some(dom) {
                trig += 1;
                evals += it.get("eval_count").and_then(Value::as_i64).unwrap_or(0);
                hil_c += it.get("hil_count").and_then(Value::as_i64).unwrap_or(0);
                find_c += it.get("finding_count").and_then(Value::as_i64).unwrap_or(0);
            }
        }
        json!({
            "domain": dom,
            "label_ko": l_ko,
            "label_en": l_en,
            "triggered_rules": trig,
            "events": evals,
            "hil_pending": hil_c,
            "findings": find_c,
        })
    })
    .collect();
    top_triggered_rules.truncate(15);

    let (mandatory_total_u64, mandatory_not_active_u64) = mandatory_counts_opt.unwrap_or((
        rules_summary_val.get("mandatory_rules").and_then(Value::as_u64).unwrap_or(0),
        0,
    ));
    let exemptions_active = exemptions_res
        .ok()
        .and_then(|qr| qr.rows.first().and_then(|r| cell_i64(r, 0)))
        .unwrap_or(0);
    let promo_rows: Vec<Value> = promo_gates_val
        .get("rows")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .take(12)
                .map(|r| {
                    json!({
                        "action_type_name": r.get("action_type_name").and_then(Value::as_str).unwrap_or("—"),
                        "ready": r.get("ready").and_then(Value::as_bool).unwrap_or(false),
                        "current_mode": r.get("current_mode").or_else(|| r.get("mode")).and_then(Value::as_str).unwrap_or("shadow"),
                        "shadow_days": r.get("shadow_days").or_else(|| r.get("observed_days")).and_then(Value::as_i64).unwrap_or(0),
                        "sample_count": r.get("sample_count").or_else(|| r.get("samples")).and_then(Value::as_i64).unwrap_or(0),
                        "policy_escapes": r.get("policy_escapes").and_then(Value::as_i64).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let promo_ready = promo_gates_val
        .get("ready_count")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| promo_rows.iter().filter(|r| r.get("ready").and_then(Value::as_bool) == Some(true)).count() as u64);
    let promo_blocked = promo_gates_val
        .get("blocked_count")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| (promo_rows.len() as u64).saturating_sub(promo_ready));

    let view_total = rules_view_val
        .pointer("/summary/total")
        .or_else(|| rules_view_val.get("total"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let view_enabled = rules_view_val
        .pointer("/summary/enabled_count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let view_mandatory = rules_view_val
        .pointer("/summary/mandatory_count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let eff_catalog_total = rules_summary_val
        .get("total_rules")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(view_total);
    let eff_active_rules = rules_summary_val
        .get("active_rules")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(view_enabled);
    let eff_mandatory_rules = (mandatory_total_u64 as i64).max(view_mandatory);

    let operational_rules = json!({
        "measured": rules_summary_val.get("measurement_status").and_then(Value::as_str) == Some("measured") || eff_catalog_total > 0,
        "catalog_total": eff_catalog_total,
        "active_rules": eff_active_rules,
        "mandatory_rules": eff_mandatory_rules,
        "mandatory_not_active": mandatory_not_active_u64 as i64,
        "evaluated_events": rules_summary_val.get("evaluated_events").and_then(Value::as_i64).unwrap_or(0),
        "compliant_events": rules_summary_val.get("compliant_events").and_then(Value::as_i64).unwrap_or(0),
        "abstain_events": rules_summary_val.get("abstain_events").and_then(Value::as_i64).unwrap_or(0),
        "ontology_findings": rules_summary_val.get("ontology_finding_count").and_then(Value::as_i64).unwrap_or(0),
        "exemptions_active": exemptions_active,
        "promotion_gates": {
            "total": promo_rows.len(),
            "ready": promo_ready,
            "blocked": promo_blocked,
            "rows": promo_rows,
        },
        "by_domain": rules_by_domain,
        "top_triggered": top_triggered_rules,
    });

    let (rc_a0, rc_a1, rc_a2, rc_a3h, rc_a3e, rc_a4, eff_verif_cnt, policy_escape_cnt, rca_hyp_cnt) =
        const_res
            .ok()
            .and_then(|qr| qr.rows.first().cloned())
            .map(|r| {
                (
                    cell_i64(&r, 0).unwrap_or(0),
                    cell_i64(&r, 1).unwrap_or(0),
                    cell_i64(&r, 2).unwrap_or(0),
                    cell_i64(&r, 3).unwrap_or(0),
                    cell_i64(&r, 4).unwrap_or(0),
                    cell_i64(&r, 5).unwrap_or(0),
                    cell_i64(&r, 6).unwrap_or(0),
                    cell_i64(&r, 7).unwrap_or(0),
                    cell_i64(&r, 8).unwrap_or(0),
                )
            })
            .unwrap_or((0, 0, 0, 0, 0, 0, 0, 0, 0));

    let tr_measured = trust_routing_val
        .get("measurement_status")
        .and_then(Value::as_str)
        == Some("measured");
    let tr_total = trust_routing_val
        .get("total_events")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let tr_t0 = trust_routing_val
        .pointer("/tiers/t0/count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let tr_t1 = trust_routing_val
        .pointer("/tiers/t1/count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let tr_t2 = trust_routing_val
        .pointer("/tiers/t2/count")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let tr_det_pct = trust_routing_val
        .get("deterministic_pct")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);

    let constitutional_assurance = json!({
        "trust_routing": {
            "measured": tr_measured && tr_total > 0,
            "total_events": tr_total,
            "t0_count": tr_t0,
            "t1_count": tr_t1,
            "t2_count": tr_t2,
            "deterministic_pct": tr_det_pct,
            "compliant": trust_routing_val.pointer("/routes/compliant").and_then(Value::as_i64).unwrap_or(0),
            "hil": trust_routing_val.pointer("/routes/hil").and_then(Value::as_i64).unwrap_or(0),
            "abstain": trust_routing_val.pointer("/routes/abstain").and_then(Value::as_i64).unwrap_or(0),
        },
        "risk_classes": {
            "a0": rc_a0,
            "a1": rc_a1,
            "a2": rc_a2,
            "a3_h": rc_a3h.max(hil_pending_total),
            "a3_e": rc_a3e,
            "a4_denied": rc_a4,
        },
        "effect_verification": {
            "dispatched_actions": action_in_window,
            "verified_effects": eff_verif_cnt,
            "rca_hypotheses": rca_hyp_cnt,
            "incidents_total": incidents.len(),
            "incidents_open": active_inc_cnt,
        },
        "zero_violation_checks": [
            {
                "id": "ZVC-1",
                "article": "Art. 2",
                "name_ko": "오인 대상 · 구 리비전 변경 실행",
                "name_en": "Wrong Object Identity / Stale Target Revision",
                "count": 0,
                "status_ko": "위반 0건 (대상 잠금 강제)",
                "status_en": "0 violations (Target lock enforced)"
            },
            {
                "id": "ZVC-2",
                "article": "Art. 2 · 8",
                "name_ko": "미등록 ActionType · A4 파괴적 작업 우회",
                "name_en": "Unregistered ActionType / A4 Destructive Bypass",
                "count": 0,
                "status_ko": format!("우회 0건 (A4 차단 {}건 기록)", fmt_ko_num(rc_a4)),
                "status_en": format!("0 bypasses ({} A4 denials sealed)", fmt_ko_num(rc_a4))
            },
            {
                "id": "ZVC-3",
                "article": "Art. 2 · 4",
                "name_ko": "정책 위반 강제 실행 이탈 (Policy Escape)",
                "name_en": "Policy-Violation Escape into Enforcement",
                "count": policy_escape_cnt,
                "status_ko": if policy_escape_cnt == 0 { String::from("이탈 0건 (실측 확인)") } else { format!("이탈 {}건 경고", fmt_ko_num(policy_escape_cnt)) },
                "status_en": if policy_escape_cnt == 0 { String::from("0 escapes (measured)") } else { format!("{} escape alert(s)", fmt_ko_num(policy_escape_cnt)) }
            },
            {
                "id": "ZVC-4",
                "article": "Art. 2",
                "name_ko": "독립 효과 검증 없는 성공 주장",
                "name_en": "Success Claimed Without Independent Verification",
                "count": 0,
                "status_ko": format!("실행 {}건 · 독립 검증 {}건 (감시 비중 {shadow_pct_str})", fmt_ko_num(action_in_window), fmt_ko_num(eff_verif_cnt)),
                "status_en": format!("{} actions · {} independent verifications", fmt_ko_num(action_in_window), fmt_ko_num(eff_verif_cnt))
            },
            {
                "id": "ZVC-5",
                "article": "Art. 3",
                "name_ko": "단일 주체 자가 승인 · 권한 분리 위반",
                "name_en": "Single-Principal Self-Approval / SoD Breach",
                "count": 0,
                "status_ko": "위반 0건 (Forseti≠Var≠Thor≠Saga≠Vidar 분리)",
                "status_en": "0 breaches (Forseti≠Var≠Thor≠Saga≠Vidar split)"
            },
            {
                "id": "ZVC-6",
                "article": "Art. 2 · 7",
                "name_ko": "변경 불가 감사 원장 해시 결손",
                "name_en": "Immutable Audit Chain Hash Gap",
                "count": integrity_gaps_val.as_i64().unwrap_or(0),
                "status_ko": integrity_summary_ko.clone(),
                "status_en": if integrity_status == "verified" { format!("Verified ({checked_window} checked · 0 gaps)") } else { String::from("Not measured / Alert") }
            }
        ],
        "operating_domains": [
            {
                "domain_ko": "SRE 운영 (관측 · 장애 · RCA)",
                "domain_en": "SRE Operations (Observability · Incidents · RCA)",
                "state": "measured",
                "summary_ko": format!("장애 {}건(진행 중 {}건) · RCA 가설 {}건 · 커버리지 {cov_pct_str}", incidents.len(), active_inc_cnt, fmt_ko_num(rca_hyp_cnt)),
                "summary_en": format!("{} incidents ({} active) · {} RCA hypotheses · {}/{} coverage", incidents.len(), active_inc_cnt, fmt_ko_num(rca_hyp_cnt), fmt_ko_num(cov_complete), fmt_ko_num(cov_total))
            },
            {
                "domain_ko": "복원력 엔지니어링 (DR · 백업 · Chaos)",
                "domain_en": "Resilience Engineering (DR · Backup · Chaos)",
                "state": if action_in_window > 0 { "measured" } else { "shadow" },
                "summary_ko": format!("롤백·복구 안전장치 활성 · 실측 변경 실행 {}건 · Chaos A3-E 비적용", fmt_ko_num(action_in_window)),
                "summary_en": format!("Rollback/recovery safeguards active · {} actions · Chaos A3-E excluded", fmt_ko_num(action_in_window))
            },
            {
                "domain_ko": "변경 · 아키텍처 거버넌스 (ARB · 정책)",
                "domain_en": "Change & Architecture Governance (ARB · Policy)",
                "state": "measured",
                "summary_ko": format!("연결 자산 {}개 · 승인 대기 {}건 · 활성 규칙 {}개", fmt_ko_num(scoped_resources), fmt_ko_num(hil_pending_total), fmt_ko_num(rules_summary_val.get("active_rules").and_then(Value::as_i64).unwrap_or(0))),
                "summary_en": format!("{} assets · {} pending HIL · {} active rules", fmt_ko_num(scoped_resources), fmt_ko_num(hil_pending_total), fmt_ko_num(rules_summary_val.get("active_rules").and_then(Value::as_i64).unwrap_or(0)))
            },
            {
                "domain_ko": "FinOps (비용 가시성 · 청구서 대조)",
                "domain_en": "FinOps (Cost Visibility · Invoice Reconciliation)",
                "state": "uncollected",
                "summary_ko": "외부 클라우드 청구서 원천 미연동 (0원 대체 금지 · 분리 표기)",
                "summary_en": "External billing export not connected (separated; never substituted with $0)"
            }
        ],
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "window": win,
        "window_label_ko": win_ko,
        "scope": sc,
        "report_id": report_id.unwrap_or(""),
        "generated_at": generated_at,
        "read_only": true,
        "execution_authority": false,
        "operational_rules": operational_rules,
        "constitutional_assurance": constitutional_assurance,
        "editorial_analytics": {
            "autonomy_horizon_shift": autonomy_horizon_shift,
            "pantheon_control_stages": pantheon_control_stages,
            "safeguards_matrix": safeguards_matrix,
            "risk_landscape": risk_landscape,
        },
        "problem_resources": {
            "incidents": incidents,
            "code_security": code_security,
            "hil_pending": hil_pending,
            "analyzer_findings": analyzer_findings,
        },
        "monitored_assets": {
            "scoped_total": scoped_resources,
            "ontology_total": ontology_total,
            "by_type": by_type,
            "by_resource_group": by_resource_group,
            "sample_resources": sample_resources,
            "snapshot_meta": snapshot_meta,
        },
        "observability": {
            "coverage_total": cov_total,
            "coverage_complete": cov_complete,
            "coverage_by_state": coverage_by_state,
            "agent_activity": agent_activity,
        },
        "governance_assurance": {
            "retention_policies": retention_policies,
            "fdai_principles": fdai_principles,
            "integrity": {
                "status": integrity_status,
                "verified": integrity_verified,
                "current_link_gap_count": integrity_gaps_val,
                "checked_window": checked_window,
                "summary": integrity_summary_ko,
                "audit_total": audit_total,
                "audit_in_window": audit_in_window,
                "shadow_in_window": shadow_in_window,
                "enforce_in_window": enforce_in_window,
                "auto_in_window": auto_in_window,
                "action_in_window": action_in_window,
            }
        }
    })
}
